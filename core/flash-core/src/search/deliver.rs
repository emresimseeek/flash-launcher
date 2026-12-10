//! Result block delivery: formats ranked hits into a result block and hands it to the app.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::Ordering;

use flash_search::{
    DefaultMatcher, FoldedQuery, HighlightScratch, Highlighter, Hit, Matcher, Tier, highlight_atoms,
};
use tracing::error;

use super::{BlockSections, LastBlock, Pending, Shared, TIER_STRIDE, set_block_no};
use crate::abi::{PluginId, Scope};
use crate::core::{Event, EventSink};
use crate::plugin::{Plugin, PluginView, RowInput, RowScratch};
use crate::results::{BlockBuilder, RecordIn};
use crate::sync::lock;

#[derive(Default)]
pub(super) struct Output {
    builder: BlockBuilder,
    scratch: RowScratch,
    highlight: HighlightScratch,
    matches: Vec<(u16, u16)>,
    // The ranked hits' indices in section order (Results, then Files), reused per block.
    order: Vec<u32>,
    // The spare swapped with one of `Shared.last` on every delivery.
    last: LastBlock,
}

pub(super) struct Deliver<'a> {
    pub(super) shared: &'a Shared,
    pub(super) events: Option<&'a EventSink>,
    pub(super) plugins: &'a [Arc<dyn Plugin>],
    pub(super) id_to_index: &'a [Option<usize>],
    pub(super) core_id: u64,
    pub(super) job: &'a Pending,
}

/// The buffers one block's rows are written through, reused from block to block.
struct RowBuffers<'b> {
    builder: &'b mut BlockBuilder,
    scratch: &'b mut RowScratch,
    highlight_scratch: &'b mut HighlightScratch,
    row_matches: &'b mut Vec<(u16, u16)>,
    last: &'b mut LastBlock,
}

impl Deliver<'_> {
    /// Writes one hit's row into the block and records its item key; false when the row is
    /// skipped (no view, no row, a panic, a full block).
    fn write_row(
        &self,
        hit: &Hit<'_>,
        input: &RowInput<'_>,
        views: &[Option<Arc<dyn PluginView>>],
        matcher: &mut DefaultMatcher,
        RowBuffers {
            builder,
            scratch,
            highlight_scratch,
            row_matches,
            last,
        }: RowBuffers<'_>,
    ) -> bool {
        let folded = input.folded;
        let Some(index) = self
            .id_to_index
            .get(usize::from(hit.plugin))
            .copied()
            .flatten()
        else {
            return false;
        };
        let (Some(plugin), Some(Some(view))) = (self.plugins.get(index), views.get(index)) else {
            return false;
        };
        // Same rule as for search: a panicking row costs that row, not the whole block.
        scratch.clear();
        let row_scratch = &mut *scratch;
        // Moving the borrow out makes the closure FnOnce, so the row may borrow the scratch.
        let row = match catch_unwind(AssertUnwindSafe(move || {
            let row_scratch = row_scratch;
            view.row(hit, input, row_scratch)
        })) {
            Ok(Some(row)) => row,
            Ok(None) => return false,
            Err(_) => {
                error!(target: "flash::core", core_id = self.core_id, plugin = plugin.name(), "plugin row panicked");
                return false;
            }
        };
        row_matches.clear();
        if view.marks_atoms_in_title() {
            highlight_atoms(folded, row.title, highlight_scratch, row_matches);
        } else if row.title_is_key {
            let mut highlighter = Highlighter {
                matcher: matcher as &mut dyn Matcher,
                scratch: highlight_scratch,
            };
            highlighter.highlight(folded, hit.tier, hit.key, row.title, row_matches);
        }
        // Display and debug only: the order itself comes from the sink.
        let score = f32::from(hit.tier as u8) * TIER_STRIDE + f32::from(hit.score);
        let pushed = builder.push(&RecordIn {
            slot: hit.slot,
            plugin: hit.plugin,
            kind: row.kind,
            score,
            title: row.title,
            subtitle: row.subtitle,
            icon_key: row.icon_key,
            matches: row_matches,
            accessory: row.accessory,
        });
        if let Err(err) = pushed {
            error!(target: "flash::core", core_id = self.core_id, error = %err, "result row dropped");
            return false;
        }
        last.push(plugin.name(), row.stable_id, row.arg);
        true
    }

    /// Writes the visible window of `hits` into one block, records its item keys, then hands the
    /// block to the app with no lock held. A root block holds its Results rows, then its Files rows
    /// (each part in rank order), then at offset 0 the `tail` rows, which count toward no limit.
    pub(super) fn deliver(
        &self,
        out: &mut Output,
        folded: &FoldedQuery,
        matcher: &mut DefaultMatcher,
        hits: &[Hit<'_>],
        tail: &[Hit<'_>],
        views: &[Option<Arc<dyn PluginView>>],
    ) {
        let job = self.job;
        let Output {
            builder,
            scratch,
            highlight: highlight_scratch,
            matches,
            order,
            last,
        } = out;
        // The number is taken once the block is really handed over; 0 until then.
        builder.begin(job.query_no, 0);
        let root = job.scope == Scope::Root;
        last.reset(job.query_no, 0, root, folded.text(), &job.text);
        last.scope = Some(job.scope);
        last.plugin_scope = match job.scope {
            Scope::Plugin if !job.plugin.is_empty() => Some((job.plugin.clone(), false)),
            Scope::PluginPage if !job.plugin.is_empty() => Some((job.plugin.clone(), true)),
            _ => None,
        };
        let input = RowInput {
            raw: &job.text,
            folded,
            query_no: job.query_no,
        };
        // A stable partition into reused storage: one pass per part over at most `limit + offset`
        // hits, so the order inside each part stays the sink's.
        order.clear();
        let indices = 0..u32::try_from(hits.len()).unwrap_or(u32::MAX);
        if root {
            order.extend(indices.clone().filter(|&i| !in_files(&hits[i as usize])));
            order.extend(indices.filter(|&i| in_files(&hits[i as usize])));
        } else {
            order.extend(indices);
        }
        let mut sections = BlockSections::default();
        let window = order
            .iter()
            .skip(job.offset as usize)
            .take(job.limit as usize)
            .map(|&i| &hits[i as usize]);
        let tail = if job.offset == 0 { tail } else { &[] };
        let part_of = |h: &Hit<'_>| {
            if root && in_files(h) {
                Part::Files
            } else {
                Part::Results
            }
        };
        for (hit, part) in window
            .map(|h| (h, part_of(h)))
            .chain(tail.iter().map(|h| (h, Part::Fallbacks)))
        {
            let buffers = RowBuffers {
                builder: &mut *builder,
                scratch: &mut *scratch,
                highlight_scratch: &mut *highlight_scratch,
                row_matches: &mut *matches,
                last: &mut *last,
            };
            if self.write_row(hit, &input, views, matcher, buffers) {
                match part {
                    Part::Results => {
                        sections.results += 1;
                        if job.scope == Scope::Clipboard
                            && hit.plugin == PluginId::CLIPBOARD
                            && hit.tier == Tier::Pinned
                        {
                            sections.pinned += 1;
                        }
                    }
                    Part::Files => sections.files += 1,
                    Part::Fallbacks => sections.fallbacks += 1,
                }
            }
        }
        last.search_sections = sections;
        let mut block = match builder.finish() {
            Ok(block) => block,
            Err(err) => {
                error!(target: "flash::core", core_id = self.core_id, error = %err, "result block dropped");
                return;
            }
        };
        #[cfg(test)]
        {
            let pause = lock(&self.shared.delivery_pause).clone();
            if let Some(pause) = pause {
                pause();
            }
        }
        let mut kept = lock(&self.shared.last);
        // Checked under the lock an empty-window call keeps its block under, so of the two only
        // the newest query's block stays resolvable. A superseded block is dropped unseen.
        if self.shared.latest.load(Ordering::Acquire) != job.query_no {
            return;
        }
        let block_no = self.shared.take_block_no();
        set_block_no(&mut block, block_no);
        last.block_no = block_no;
        // Kept before the callback runs, because the callback may activate a row inline.
        kept.keep(last);
        drop(kept);
        if let Some(events) = self.events {
            events(Event::Results(block));
        }
    }
}

/// The part of a block a row is written into.
#[derive(Clone, Copy)]
enum Part {
    Results,
    Files,
    Fallbacks,
}

/// A root hit of the files plugin below the alias tier goes into Files; a file the user aliased
/// still leads in Results.
fn in_files(hit: &Hit<'_>) -> bool {
    hit.plugin == PluginId::FILES && hit.tier < Tier::Alias
}
