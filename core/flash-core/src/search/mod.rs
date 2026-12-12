//! The search thread.
//!
//! The app's call only drops the query into a "latest slot" and returns; one thread per core
//! takes the newest query, runs the plugins one after another (fast before slow) and hands the
//! result block to the event sink. A newer query makes the running one stop at its next chunk.

mod deliver;
#[cfg(test)]
mod tests;
mod worker;

use std::collections::VecDeque;
use std::mem::size_of;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};

use tracing::warn;

use crate::abi::{BLOCK_NO_AT, CLIP_KINDS_MASK, DEFAULT_LIMIT, MAX_LIMIT, MAX_WINDOW, Scope};
use crate::core::EventSink;
use crate::dangling::DanglingShortcuts;
use crate::error::Error;
use crate::home::HomeSections;
use crate::notice::{NOTICE_CAP, Notice};
use crate::plugin::Plugin;
use crate::ranking::Ranking;
use crate::root::RootRulesHolder;
use crate::shortcuts::Shortcuts;
use crate::sync::lock;

pub(crate) use self::worker::spawn;

/// Multiplier that places a row's ranking tier above its 16-bit match score in the display score.
pub(crate) const TIER_STRIDE: f32 = 65_536.0;

/// The item-key prefix of plugin rows, the only keys whose argument an action list needs.
const PLUGIN_ROWS_PREFIX: &str = "pluginrows:";

/// One search as the app asked for it.
#[derive(Debug, Clone, Copy)]
pub struct SearchRequest<'a> {
    /// The typed text; the core keeps at most [`crate::abi::MAX_QUERY_BYTES`] of it, or
    /// [`crate::abi::MAX_MULTILINE_QUERY_BYTES`] in a plugin scope whose reply asked for multiline
    /// input.
    pub text: &'a str,
    /// Where to look.
    pub scope: Scope,
    /// Rows wanted; 0 means 50, at most 50.
    pub limit: u32,
    /// Rows to skip; `offset + limit` at most 500.
    pub offset: u32,
    /// The installed plugin a [`Scope::Plugin`] search asks; empty in every other scope, where it
    /// is ignored.
    pub plugin: &'a str,
    /// `CLIP_KINDS_*` bitmask narrowing [`Scope::Clipboard`] queries; 0 means every kind.
    /// Ignored outside [`Scope::Clipboard`].
    pub clip_kinds: u32,
    /// Optional tag filter for [`Scope::Snippets`] and [`Scope::Quicklinks`] (folded compare);
    /// empty returns every item; ignored outside those two scopes.
    pub tag: &'a str,
}

impl SearchRequest<'_> {
    /// The text to search and the effective `(limit, offset)`, or `InvalidArgument`.
    ///
    /// Text over `max_text` bytes is cut at the last whole char at or below the limit and
    /// searched, not refused: a pasted paragraph still finds something,
    /// and the work per keystroke stays bounded. `max_text` comes from the core's own state for
    /// the scope, never from the request, so an app cannot widen it.
    pub(crate) fn window(&self, max_text: usize) -> Result<(&str, u32, u32), Error> {
        let text = if self.text.len() > max_text {
            self.text
                .get(..self.text.floor_char_boundary(max_text))
                .unwrap_or("")
        } else {
            self.text
        };
        let limit = if self.limit == 0 {
            DEFAULT_LIMIT
        } else {
            self.limit
        };
        if limit > MAX_LIMIT {
            return Err(Error::InvalidArgument {
                what: "request.limit",
            });
        }
        if u64::from(self.offset) + u64::from(limit) > u64::from(MAX_WINDOW) {
            return Err(Error::InvalidArgument {
                what: "request.offset",
            });
        }
        Ok((text, limit, self.offset))
    }
}

pub(super) struct Pending {
    pub(super) query_no: u64,
    pub(super) scope: Scope,
    pub(super) text: String,
    // The plugin of a plugin-scope search; empty otherwise, so other scopes allocate nothing.
    pub(super) plugin: String,
    pub(super) clip_kinds: u32,
    // Folded tag filter for snippets/quicklinks scopes; empty otherwise.
    pub(super) tag: String,
    pub(super) limit: u32,
    pub(super) offset: u32,
}

pub(super) struct Slot {
    // A new query overwrites one the thread has not started: only the newest matters.
    pub(super) pending: Option<Pending>,
    pub(super) is_stale: bool,
    // Fired by the search thread before its next query, oldest first.
    pub(super) notices: VecDeque<Notice>,
    // The newest dangling-shortcut pair to report, outside the capped queue so no notice flood
    // can evict it and a caught panic cannot clear it. Fired after the queued notices.
    pub(super) dangling: Option<DanglingShortcuts>,
    // The last pair the app received; an equal pair is never sent again. `None` until the first.
    pub(super) last_fired: Option<DanglingShortcuts>,
    pub(super) is_closing: bool,
    pub(super) last_plugin: Option<String>,
    next_no: u64,
    // The text buffer of a queued search an empty-window call dropped, reused by the next search.
    spare_text: String,
}

impl Slot {
    // Numbered under the slot lock, so the number in the slot is always the newest one.
    fn take_query_no(&mut self, latest: &AtomicU64) -> u64 {
        let query_no = self.next_no;
        self.next_no += 1;
        latest.store(query_no, Ordering::Release);
        query_no
    }
}

/// The item keys of one delivered block, so `activate` resolves exactly what the user saw, the
/// folded query the block answered, so a pick is remembered for that text, and each
/// row's activation argument. `block_no` tells the fast and the slow block of one query
/// apart.
#[derive(Debug, Default)]
pub(crate) struct LastBlock {
    query_no: u64,
    pub(super) block_no: u64,
    // An empty-window block: picks from it teach frecency only, never a pick for the empty text.
    is_home: bool,
    // Whether the block is a single-row link confirmation block: resolves like a search block for
    // sections and row actions, but records a use without a query pick on activation.
    is_link: bool,
    // Whether the block answered a root search, so activation can record its raw query for recall.
    is_root: bool,
    // Search scope that produced this block (`None` for empty-window home and link blocks).
    pub(super) scope: Option<Scope>,
    // The parts of an empty-window block, so a row's place is known without storing one per row.
    sections: Option<HomeSections>,
    // The parts of a search block: its Results rows, then its Files rows, then its fallback rows.
    pub(super) search_sections: BlockSections,
    // The plugin id and whether this block was for `Scope::PluginPage`, even when 0 rows matched.
    pub(super) plugin_scope: Option<(String, bool)>,
    folded: String,
    raw_query: String,
    keys: String,
    ends: Vec<u32>,
    args: String,
    arg_ends: Vec<u32>,
}

impl LastBlock {
    pub(crate) fn reset(
        &mut self,
        query_no: u64,
        block_no: u64,
        is_root: bool,
        folded: &str,
        raw_query: &str,
    ) {
        self.query_no = query_no;
        self.block_no = block_no;
        self.is_home = false;
        self.is_link = false;
        self.is_root = is_root;
        self.scope = None;
        self.sections = None;
        self.search_sections = BlockSections::default();
        self.plugin_scope = None;
        self.folded.clear();
        self.folded.push_str(folded);
        self.raw_query.clear();
        self.raw_query.push_str(raw_query);
        self.keys.clear();
        self.ends.clear();
        self.args.clear();
        self.arg_ends.clear();
    }

    /// Marks this block as an empty-window block with these parts, once its rows are written.
    pub(crate) fn set_home(&mut self, sections: HomeSections) {
        self.is_home = true;
        self.is_link = false;
        self.is_root = false;
        self.scope = None;
        self.sections = Some(sections);
    }

    /// Marks this block as a single-row link confirmation block: one Results row, Search place,
    /// no query pick or query-history entry on activation.
    pub(crate) fn set_link(&mut self) {
        self.is_home = false;
        self.is_link = true;
        self.is_root = false;
        self.scope = None;
        self.sections = None;
        self.search_sections = BlockSections {
            results: 1,
            files: 0,
            fallbacks: 0,
            pinned: 0,
        };
    }

    pub(crate) fn push(&mut self, plugin: &str, stable_id: &str, arg: &str) {
        self.keys.push_str(plugin);
        self.keys.push(':');
        self.keys.push_str(stable_id);
        self.ends
            .push(u32::try_from(self.keys.len()).unwrap_or(u32::MAX));
        self.args.push_str(arg);
        self.arg_ends
            .push(u32::try_from(self.args.len()).unwrap_or(u32::MAX));
    }

    fn key(&self, row: usize) -> Option<&str> {
        slice(&self.keys, &self.ends, row)
    }

    fn arg(&self, row: usize) -> Option<&str> {
        slice(&self.args, &self.arg_ends, row)
    }
}

fn key_at(last: &LastBlock, row: u32) -> Result<String, Error> {
    last.key(row as usize)
        .map(str::to_owned)
        .ok_or(Error::InvalidArgument { what: "row" })
}

/// How the rows of one search block split into its parts, in row order: Results, then Files, then
/// the fallback rows. A block outside the root scope has only Results.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BlockSections {
    /// Rows `0 .. results`.
    pub results: u32,
    /// The file rows after them.
    pub files: u32,
    /// The fallback rows that end the block.
    pub fallbacks: u32,
    /// Of the `results` rows, how many lead a clipboard block as pinned clips; 0 elsewhere.
    pub pinned: u32,
}

/// Every block delivered for the latest delivered query: the first, and the slow block that
/// replaced it. Both stay resolvable, so a click on a fast row that lands after the slow
/// block arrived still opens what the user saw.
#[derive(Debug, Default)]
pub(super) struct Kept {
    first: LastBlock,
    second: LastBlock,
    // 0 before any delivery, 1 or 2 after.
    count: u8,
}

impl Kept {
    /// Takes `block` in and hands back a spare in its place, so delivery reuses three buffers
    /// and allocates nothing once warm. A block of a new query starts the set again.
    pub(super) fn keep(&mut self, block: &mut LastBlock) {
        if self.count >= 1 && self.first.query_no == block.query_no {
            std::mem::swap(&mut self.second, block);
            self.count = 2;
        } else {
            std::mem::swap(&mut self.first, block);
            self.count = 1;
        }
    }

    fn find(&self, query_no: u64, block_no: u64) -> Result<&LastBlock, Error> {
        if query_no == 0 || self.count == 0 || self.first.query_no != query_no {
            return Err(Error::NotFound { what: "query" });
        }
        let blocks: &[&LastBlock] = if self.count == 2 {
            &[&self.first, &self.second]
        } else {
            &[&self.first]
        };
        blocks
            .iter()
            .find(|b| block_no != 0 && b.block_no == block_no)
            .copied()
            .ok_or(Error::NotFound { what: "block" })
    }
}

// Entry `row` of an arena of strings stored back to back with their end offsets.
fn slice<'a>(arena: &'a str, ends: &[u32], row: usize) -> Option<&'a str> {
    let end = *ends.get(row)? as usize;
    let start = match row.checked_sub(1) {
        Some(prev) => *ends.get(prev)? as usize,
        None => 0,
    };
    arena.get(start..end)
}

/// What the app threads and the search thread share.
pub(crate) struct Shared {
    pub(super) slot: Mutex<Slot>,
    pub(super) wake: Condvar,
    pub(super) latest: Arc<AtomicU64>,
    pub(super) is_closing: AtomicBool,
    pub(super) last: Mutex<Kept>,
    // One counter for search and empty-window blocks, so a number never names two blocks.
    next_block: AtomicU64,
    // Runs between a search's last cancellation check and its keep, so a test can land an
    // empty-window call exactly there.
    #[cfg(test)]
    pub(super) delivery_pause: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
}

/// What a picked row resolves to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Resolved {
    /// The item key, `plugin:stable-id`.
    pub(crate) key: String,
    /// The folded query the block answered; empty for an empty-window block.
    pub(crate) folded: String,
    /// The raw query as typed; empty for an empty-window block.
    pub(crate) raw_query: String,
    /// The row's activation argument.
    pub(crate) arg: String,
    /// Whether the row came from an empty-window block.
    pub(crate) is_home: bool,
    /// Whether the row came from a root search block (not home and not a sub-scope).
    pub(crate) is_root_search: bool,
}

/// A row's item key and the parts of its block, for the row's action list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ResolvedKey {
    /// The item key, `plugin:stable-id`.
    pub(crate) key: String,
    /// The row's argument, copied only for plugin rows, whose argument names their reply.
    pub(crate) arg: String,
    /// The row's index in its block.
    pub(crate) row: u32,
    /// The parts of an empty-window block; `None` for a search block.
    pub(crate) sections: Option<HomeSections>,
}

impl Shared {
    /// Runs `f` while this lock is held, for the key-path independence test.
    #[cfg(test)]
    pub(crate) fn test_while_locked(&self, f: impl FnOnce()) {
        let _held = lock(&self.slot);
        f();
    }

    pub(crate) fn new() -> Arc<Shared> {
        Arc::new(Shared {
            slot: Mutex::new(Slot {
                pending: None,
                is_stale: false,
                notices: VecDeque::new(),
                dangling: None,
                last_fired: None,
                is_closing: false,
                last_plugin: None,
                next_no: 1,
                spare_text: String::new(),
            }),
            wake: Condvar::new(),
            latest: Arc::new(AtomicU64::new(0)),
            is_closing: AtomicBool::new(false),
            last: Mutex::new(Kept::default()),
            next_block: AtomicU64::new(1),
            #[cfg(test)]
            delivery_pause: Mutex::new(None),
        })
    }

    /// Returns a clone of the shared `latest` query counter.
    pub(crate) fn latest_arc(&self) -> Arc<AtomicU64> {
        Arc::clone(&self.latest)
    }

    /// Queues a query and returns its number at once (test helper).
    #[cfg(test)]
    pub(crate) fn submit(&self, req: &SearchRequest<'_>) -> Result<u64, Error> {
        self.submit_with_plugin_options(req, crate::abi::MAX_QUERY_BYTES, "", "")
    }

    /// Queues a query whose text is cut to `max_text` bytes, with optional plugin header `filter`
    /// and pagination `cursor` (`api >= 1.12`).
    pub(crate) fn submit_with_plugin_options(
        &self,
        req: &SearchRequest<'_>,
        max_text: usize,
        filter: &str,
        cursor: &str,
    ) -> Result<u64, Error> {
        let (query, limit, offset) = req.window(max_text)?;
        if req.scope == Scope::Plugin && req.plugin.is_empty() {
            return Err(Error::InvalidArgument {
                what: "request.plugin",
            });
        }
        if req.clip_kinds & !CLIP_KINDS_MASK != 0 {
            return Err(Error::InvalidArgument {
                what: "request.clip_kinds",
            });
        }
        let clip_kinds = if req.scope == Scope::Clipboard {
            req.clip_kinds
        } else {
            0
        };
        let plugin_wanted = if matches!(req.scope, Scope::Plugin | Scope::PluginPage) {
            req.plugin
        } else {
            ""
        };
        let tag_wanted = if matches!(
            req.scope,
            Scope::Snippets | Scope::Quicklinks | Scope::Emoji | Scope::Clipboard
        ) {
            crate::tags::parse_tag_filter(req.tag)?.unwrap_or_default()
        } else if matches!(req.scope, Scope::Plugin | Scope::PluginPage)
            && (!filter.is_empty() || !cursor.is_empty())
        {
            if filter.len() > 128 || filter.contains('\0') {
                return Err(Error::InvalidArgument {
                    what: "request.filter",
                });
            }
            if cursor.len() > 256 || cursor.contains('\0') {
                return Err(Error::InvalidArgument {
                    what: "request.cursor",
                });
            }
            format!("{filter}\0{cursor}")
        } else {
            String::new()
        };
        let mut slot = lock(&self.slot);
        if slot.is_closing {
            return Err(Error::ShuttingDown);
        }
        let query_no = slot.take_query_no(&self.latest);
        let spare = std::mem::take(&mut slot.spare_text);
        let (mut text, mut plugin) = slot
            .pending
            .take()
            .map_or((spare, String::new()), |p| (p.text, p.plugin));
        text.clear();
        text.push_str(query);
        plugin.clear();
        plugin.push_str(plugin_wanted);
        slot.last_plugin = if matches!(req.scope, Scope::Plugin | Scope::PluginPage)
            && !plugin_wanted.is_empty()
        {
            Some(plugin_wanted.to_owned())
        } else {
            None
        };
        slot.pending = Some(Pending {
            query_no,
            scope: req.scope,
            text,
            plugin,
            clip_kinds,
            tag: tag_wanted,
            limit,
            offset,
        });
        drop(slot);
        self.wake.notify_one();
        Ok(query_no)
    }

    /// The number of the newest query submitted.
    pub(crate) fn latest(&self) -> u64 {
        self.latest.load(Ordering::Acquire)
    }

    /// The plugin id of the newest `Scope::Plugin` query, or `None` when another scope is active.
    pub(crate) fn latest_plugin(&self) -> Option<String> {
        lock(&self.slot).last_plugin.clone()
    }

    /// Takes a query number for work that is no search of the app's (a plugin's refresh), so its
    /// rows answer no older query; the latest query stays what it is.
    pub(crate) fn reserve_query_no(&self) -> u64 {
        let mut slot = lock(&self.slot);
        let query_no = slot.next_no;
        slot.next_no += 1;
        query_no
    }

    /// Asks the search thread to send one `ResultsStale`; changes before it wakes coalesce.
    pub(crate) fn mark_stale(&self) {
        let mut slot = lock(&self.slot);
        if slot.is_closing {
            return;
        }
        slot.is_stale = true;
        drop(slot);
        self.wake.notify_one();
    }

    /// Queues a background notice for the search thread to fire before its next query.
    /// After close it is dropped: nothing may reach the app once shutdown began.
    pub(crate) fn post(&self, notice: Notice) {
        let mut slot = lock(&self.slot);
        if slot.is_closing {
            return;
        }
        if let Notice::IndexProgress(status) = &notice
            && let Some(waiting) = slot
                .notices
                .iter_mut()
                .find(|n| matches!(n, Notice::IndexProgress(_)))
        {
            *waiting = Notice::IndexProgress(*status);
            drop(slot);
            self.wake.notify_one();
            return;
        }
        if matches!(notice, Notice::PluginsChanged)
            && slot
                .notices
                .iter()
                .any(|n| matches!(n, Notice::PluginsChanged))
        {
            return;
        }
        slot.notices.push_back(notice);
        if slot.notices.len() > NOTICE_CAP {
            slot.notices.pop_front();
            drop(slot);
            warn!(target: "flash::core", dropped = 1, "notice queue full; the oldest notice was dropped");
        } else {
            drop(slot);
        }
        self.wake.notify_one();
    }

    #[cfg(test)]
    pub(crate) fn take_notices(&self) -> Vec<Notice> {
        let mut slot = lock(&self.slot);
        slot.notices.drain(..).collect()
    }

    /// Stores the newest dangling-shortcut pair; one still waiting is replaced. After close
    /// it is dropped.
    pub(crate) fn store_dangling(&self, pair: DanglingShortcuts) {
        let mut slot = lock(&self.slot);
        if slot.is_closing {
            return;
        }
        slot.dangling = Some(pair);
        drop(slot);
        self.wake.notify_one();
    }

    /// Stops the thread at its next checkpoint and refuses new queries.
    pub(crate) fn close(&self) {
        let mut slot = lock(&self.slot);
        slot.is_closing = true;
        self.is_closing.store(true, Ordering::Release);
        drop(slot);
        self.wake.notify_all();
    }

    /// The item key behind row `row` of block `block_no` of the latest delivered query, the folded
    /// query of that block and the row's activation argument.
    /// A query other than the latest delivered one, or a block it did not deliver, is `NotFound`.
    pub(crate) fn resolve(
        &self,
        query_no: u64,
        block_no: u64,
        row: u32,
    ) -> Result<Resolved, Error> {
        let kept = lock(&self.last);
        let last = kept.find(query_no, block_no)?;
        let key = key_at(last, row)?;
        let arg = last.arg(row as usize).unwrap_or("").to_owned();
        Ok(Resolved {
            key,
            folded: last.folded.clone(),
            raw_query: last.raw_query.clone(),
            arg,
            is_home: last.is_home || last.is_link,
            is_root_search: last.is_root && !last.is_home && !last.is_link,
        })
    }

    /// The item key behind a row and the parts of its block, under the rules of [`Shared::resolve`],
    /// without copying the folded query or the argument.
    pub(crate) fn resolve_key(
        &self,
        query_no: u64,
        block_no: u64,
        row: u32,
    ) -> Result<ResolvedKey, Error> {
        let kept = lock(&self.last);
        let last = kept.find(query_no, block_no)?;
        let key = key_at(last, row)?;
        let arg = if key.starts_with(PLUGIN_ROWS_PREFIX)
            || key.starts_with("translate:")
            || key.starts_with("define:")
            || key.starts_with("calendar:")
        {
            last.arg(row as usize).unwrap_or("").to_owned()
        } else {
            String::new()
        };
        Ok(ResolvedKey {
            key,
            arg,
            row,
            sections: last.sections,
        })
    }

    /// The parts of block `block_no` of the latest delivered query, under the rules of
    /// [`Shared::resolve`]; an empty-window block is `InvalidArgument`, since `flash_home` gives
    /// its parts. Takes only the `last` lock and allocates nothing.
    pub(crate) fn block_sections(
        &self,
        query_no: u64,
        block_no: u64,
    ) -> Result<BlockSections, Error> {
        let kept = lock(&self.last);
        let last = kept.find(query_no, block_no)?;
        if last.is_home {
            return Err(Error::InvalidArgument {
                what: "an empty-window block",
            });
        }
        Ok(last.search_sections)
    }

    /// Returns `(plugin_id, is_page_scope)` when block `(query_no, block_no)` holds plugin scope
    /// or plugin list-page rows; `Ok(None)` for any other search block; `InvalidArgument` for a
    /// home block; `NotFound` for a superseded block.
    pub(crate) fn block_plugin_scope(
        &self,
        query_no: u64,
        block_no: u64,
    ) -> Result<Option<(String, bool)>, Error> {
        let kept = lock(&self.last);
        let last = kept.find(query_no, block_no)?;
        if last.is_home {
            return Err(Error::InvalidArgument {
                what: "an empty-window block",
            });
        }
        Ok(last.plugin_scope.clone())
    }

    /// Returns the row stable ids when block `(query_no, block_no)` holds `Scope::Calendar` rows.
    pub(crate) fn block_calendar_rows(
        &self,
        query_no: u64,
        block_no: u64,
    ) -> Result<Option<Vec<String>>, Error> {
        let kept = lock(&self.last);
        let last = kept.find(query_no, block_no)?;
        if last.is_home {
            return Err(Error::InvalidArgument {
                what: "an empty-window block",
            });
        }
        if last.scope != Some(Scope::Calendar) || last.ends.is_empty() {
            return Ok(None);
        }
        let mut ids = Vec::with_capacity(last.ends.len());
        for idx in 0..last.ends.len() {
            let Some(k) = last.key(idx) else {
                return Ok(None);
            };
            let Some(id) = k.strip_prefix("calendar:") else {
                return Ok(None);
            };
            ids.push(id.to_owned());
        }
        Ok(Some(ids))
    }

    /// Starts an empty-window block: it takes the next query number, so it is the latest query
    /// and every older search stops at its next check; a search still queued never runs. Once
    /// closing it is [`Error::ShuttingDown`].
    pub(crate) fn begin_home(&self) -> Result<u64, Error> {
        let mut slot = lock(&self.slot);
        if slot.is_closing {
            return Err(Error::ShuttingDown);
        }
        let query_no = slot.take_query_no(&self.latest);
        if let Some(dropped) = slot.pending.take() {
            slot.spare_text = dropped.text;
        }
        Ok(query_no)
    }

    /// Numbers a finished empty-window block and keeps its item keys while it is still the latest
    /// query; a search submitted during the build wins, and the block then resolves nothing.
    /// Returns the block number written into `block`.
    pub(crate) fn keep_home(&self, block: &mut [u8], last: &mut LastBlock) -> u64 {
        let mut kept = lock(&self.last);
        let block_no = self.take_block_no();
        set_block_no(block, block_no);
        last.block_no = block_no;
        if self.latest.load(Ordering::Acquire) == last.query_no {
            kept.keep(last);
        }
        block_no
    }

    // Taken only for a block that is handed over, under the `last` lock, so numbers follow the
    // order blocks became resolvable in. 0 is the test block's number and is never given out.
    pub(super) fn take_block_no(&self) -> u64 {
        let n = self.next_block.fetch_add(1, Ordering::Relaxed);
        if n == 0 {
            self.next_block.fetch_add(1, Ordering::Relaxed)
        } else {
            n
        }
    }

    /// Runs `pause` in every search delivery between its last cancellation check and the keep.
    #[cfg(test)]
    pub(crate) fn test_pause_delivery(&self, pause: Option<Arc<dyn Fn() + Send + Sync>>) {
        *lock(&self.delivery_pause) = pause;
    }

    /// Whether a submitted query is still queued waiting for the search thread to pick it up.
    #[cfg(test)]
    pub(crate) fn has_pending_query(&self) -> bool {
        lock(&self.slot).pending.is_some()
    }
}

/// Writes `block_no` into a finished block's header.
pub(super) fn set_block_no(block: &mut [u8], block_no: u64) {
    if let Some(field) = block.get_mut(BLOCK_NO_AT..BLOCK_NO_AT + size_of::<u64>()) {
        field.copy_from_slice(&block_no.to_le_bytes());
    }
}

/// Inputs to [`spawn`].
pub(crate) struct SearchStart {
    pub(crate) shared: Arc<Shared>,
    pub(crate) plugins: Arc<[Arc<dyn Plugin>]>,
    pub(crate) ranking: Arc<Ranking>,
    pub(crate) shortcuts: Arc<Shortcuts>,
    pub(crate) root_rules: Arc<RootRulesHolder>,
    pub(crate) passwords: Option<Arc<crate::plugins::passwords::Passwords>>,
    pub(crate) events: Option<EventSink>,
    pub(crate) core_id: u64,
}
