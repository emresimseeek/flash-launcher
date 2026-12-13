//! Immutable search and scoped views over stored quicklinks.

use std::collections::HashMap;
use std::sync::Arc;

use flash_search::{Hit, KeySet, NO_KEY, Query, Sink, Tier, fold, search_keys};

use crate::abi::{PluginId, RecordKind};
use crate::plugin::{PluginView, Row, RowInput, RowScratch};
use crate::plugins::snippets::template::{ArgumentSpec, extract_arguments, has_explicit_argument};
use crate::plugins::user_items::parse_id;
use crate::tags::folded_tags;

use super::quicklinks::{PLACEHOLDER, Quicklink, inline_argument};

pub(in crate::plugins) struct Entry {
    pub(super) link: Quicklink,
    pub(super) stable_id: Box<str>,
    pub(super) takes_argument: bool,
    // True when the link takes one distinct argument without options (eligible fallback with ARGUMENTS).
    pub(super) is_single_arg_fallback: bool,
    // Distinct arguments for `flash_item_arguments` (empty for `{query}`-only links).
    pub(super) arguments: Vec<ArgumentSpec>,
    pub(super) folded_tags: Vec<String>,
}

/// One immutable snapshot of the quicklinks, sorted by id.
pub(crate) struct QuicklinksView {
    pub(super) entries: Vec<Entry>,
    keys: KeySet,
    // Folded single-word names to their slots: the keyword pass looks the first atom up here.
    single_word: HashMap<Box<str>, Vec<u32>>,
    // Slot indices sorted by folded name (then id) for empty-query Search Quicklinks browsing.
    name_order: Vec<u32>,
}

impl QuicklinksView {
    pub(super) fn build(mut links: Vec<Quicklink>, allow_arguments: bool) -> QuicklinksView {
        links.sort_by_key(|l| l.id);
        let mut builder = KeySet::builder();
        let mut single_word: HashMap<Box<str>, Vec<u32>> = HashMap::new();
        let mut entries = Vec::with_capacity(links.len());
        let mut name_sort: Vec<(String, i64, u32)> = Vec::with_capacity(links.len());
        for (slot, link) in (0_u32..).zip(links) {
            builder.push_item(&link.name, &[]);
            let folded = fold(&link.name);
            if !folded.is_empty() && !folded.contains(' ') {
                single_word
                    .entry(folded.clone().into_boxed_str())
                    .or_default()
                    .push(slot);
            }
            name_sort.push((folded, link.id, slot));
            let has_explicit_arg = allow_arguments && has_explicit_argument(&link.url_template);
            let all_args = if allow_arguments && link.url_template.as_bytes().contains(&b'{') {
                extract_arguments(&link.url_template, true)
            } else {
                Vec::new()
            };
            let is_single_arg_fallback = if allow_arguments {
                all_args.len() == 1 && all_args[0].options.is_empty()
            } else {
                link.url_template.contains(PLACEHOLDER)
            };
            let takes_argument = link.url_template.contains(PLACEHOLDER)
                || (allow_arguments && !all_args.is_empty());
            let arguments = if has_explicit_arg {
                all_args
            } else {
                Vec::new()
            };
            let folded_tags = folded_tags(&link.tags);
            entries.push(Entry {
                stable_id: link.id.to_string().into_boxed_str(),
                takes_argument,
                is_single_arg_fallback,
                arguments,
                folded_tags,
                link,
            });
        }
        name_sort.sort_unstable_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        let name_order = name_sort.into_iter().map(|(_, _, slot)| slot).collect();
        QuicklinksView {
            entries,
            keys: builder.build(),
            single_word,
            name_order,
        }
    }

    fn index_of(&self, id: i64) -> Option<usize> {
        self.entries.binary_search_by_key(&id, |e| e.link.id).ok()
    }

    pub(in crate::plugins) fn by_id(&self, id: i64) -> Option<&Entry> {
        self.entries.get(self.index_of(id)?)
    }

    pub(in crate::plugins) fn by_slot(&self, slot: u32) -> Option<&Entry> {
        self.entries.get(slot as usize)
    }

    pub(in crate::plugins) fn slots_and_links(&self) -> impl Iterator<Item = (u32, &Quicklink)> {
        self.entries
            .iter()
            .enumerate()
            .filter_map(|(i, e)| u32::try_from(i).ok().map(|slot| (slot, &e.link)))
    }

    pub(super) fn links(&self) -> impl Iterator<Item = &Quicklink> {
        self.entries.iter().map(|e| &e.link)
    }

    /// Every quicklink eligible as a fallback entry, in id order.
    pub(crate) fn query_links(&self) -> impl Iterator<Item = &Quicklink> {
        self.entries
            .iter()
            .filter(|e| e.is_single_arg_fallback)
            .map(|e| &e.link)
    }

    /// Returns `(url_template, open_with, opens_in, prefer_existing_tab)` for quicklink `id` when
    /// it is an eligible fallback.
    pub(crate) fn fallback_entry(&self, id: i64) -> Option<(&str, &str, u32, bool)> {
        self.by_id(id)
            .filter(|e| e.is_single_arg_fallback)
            .map(|e| {
                (
                    e.link.url_template.as_str(),
                    e.link.open_with.as_str(),
                    e.link.opens_in,
                    e.link.prefer_existing_tab,
                )
            })
    }

    fn keyword_hit<'v>(&'v self, slot: u32, tier: Tier, q: &Query<'_>, out: &mut Sink<'v>) -> bool {
        if !self
            .entries
            .get(slot as usize)
            .is_some_and(|e| e.takes_argument)
        {
            return false;
        }
        let (pick, frecency) = q.boosts.get(slot);
        out.push(Hit {
            tier,
            score: 0,
            title_len: self.keys.title_len(slot),
            key: self.keys.key(self.keys.title_key(slot)),
            plugin: PluginId::QUICKLINKS,
            slot,
            key_index: NO_KEY,
            pick,
            frecency,
            exactness: 0,
        });
        true
    }

    fn keyword_pass<'v>(&'v self, q: &Query<'_>, out: &mut Sink<'v>) -> bool {
        if q.folded.atom_count() < 2 {
            return false;
        }
        // Keyword pass: `gh rust` means the `gh` quicklink with an argument, so name
        // matches are skipped once a keyword hit exists.
        let keyword = q.boosts.keyword();
        let mut pushed = keyword.is_some_and(|slot| self.keyword_hit(slot, Tier::Alias, q, out));
        let Some(first) = q.folded.atoms().next() else {
            return pushed;
        };
        let Some(slots) = self.single_word.get(first) else {
            return pushed;
        };
        for &slot in slots {
            if Some(slot) != keyword {
                pushed |= self.keyword_hit(slot, Tier::Exact, q, out);
            }
        }
        pushed
    }

    fn row_of<'a>(entry: &'a Entry, arg: &'a str, title_is_key: bool) -> Row<'a> {
        Row {
            kind: RecordKind::Quicklink,
            title: &entry.link.name,
            subtitle: &entry.link.url_template,
            icon_key: "",
            accessory: arg,
            stable_id: &entry.stable_id,
            title_is_key,
            arg,
        }
    }
}

impl PluginView for QuicklinksView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        if self.entries.is_empty() || self.keyword_pass(q, out) {
            return;
        }
        search_keys(&self.keys, PluginId::QUICKLINKS, q, out);
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        input: &RowInput<'a>,
        _scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        let entry = self.entries.get(hit.slot as usize)?;
        let keyword = hit.key_index == NO_KEY && input.folded.atom_count() >= 2;
        let arg = if keyword {
            inline_argument(input.raw)
        } else {
            ""
        };
        Some(Self::row_of(
            entry,
            arg,
            hit.key_index == self.keys.title_key(hit.slot),
        ))
    }

    fn slot_of(&self, stable_id: &str) -> Option<u32> {
        let id = parse_id(stable_id)?;
        u32::try_from(self.index_of(id)?).ok()
    }

    // No argument: a pinned `{query}` link opens with its placeholder empty, as Enter on it does
    // after typing only its name.
    fn item_row<'a>(&'a self, slot: u32, _scratch: &'a mut RowScratch) -> Option<Row<'a>> {
        let entry = self.entries.get(slot as usize)?;
        Some(Self::row_of(entry, "", false))
    }

    fn item_row_with_arg<'a>(
        &'a self,
        slot: u32,
        arg: &'a str,
        _scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        let entry = self.entries.get(slot as usize)?;
        let effective = if entry.takes_argument { arg } else { "" };
        Some(Self::row_of(entry, effective, false))
    }
}

pub(super) struct ScopedQuicklinksView {
    pub(super) inner: Arc<QuicklinksView>,
    pub(super) tag: Option<Box<str>>,
}

impl PluginView for ScopedQuicklinksView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        if self.inner.entries.is_empty() {
            return;
        }
        let tag = self.tag.as_deref();
        if q.folded.is_empty() {
            #[expect(
                clippy::cast_precision_loss,
                reason = "MAX_QUICKLINKS is bounded well below 2^52"
            )]
            let mut rank = self.inner.name_order.len() as f64;
            for &slot in &self.inner.name_order {
                if out.cancelled() {
                    return;
                }
                let entry = &self.inner.entries[slot as usize];
                if let Some(t) = tag
                    && !entry.folded_tags.iter().any(|et| et == t)
                {
                    continue;
                }
                let key = self.inner.keys.key(self.inner.keys.title_key(slot));
                out.push(Hit {
                    tier: Tier::Exact,
                    score: 0,
                    title_len: self.inner.keys.title_len(slot),
                    key,
                    plugin: PluginId::QUICKLINKS,
                    slot,
                    key_index: NO_KEY,
                    pick: f64::NEG_INFINITY,
                    frecency: rank,
                    exactness: 0,
                });
                rank -= 1.0;
            }
            return;
        }
        let Some(tag) = tag else {
            self.inner.search(q, out);
            return;
        };
        let mut temp = flash_search::Sink::new(self.inner.entries.len());
        self.inner.search(q, &mut temp);
        for hit in temp.finish() {
            if out.cancelled() {
                return;
            }
            if let Some(entry) = self.inner.entries.get(hit.slot as usize)
                && entry.folded_tags.iter().any(|et| et == tag)
            {
                out.push(*hit);
            }
        }
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        input: &RowInput<'a>,
        scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        self.inner.row(hit, input, scratch)
    }

    fn slot_of(&self, stable_id: &str) -> Option<u32> {
        self.inner.slot_of(stable_id)
    }

    fn item_row<'a>(&'a self, slot: u32, scratch: &'a mut RowScratch) -> Option<Row<'a>> {
        self.inner.item_row(slot, scratch)
    }
}
