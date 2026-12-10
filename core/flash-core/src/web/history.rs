//! Web history plugin: records pages opened in Flash's web panel and searches them in
//! `Scope::WebHistory`, newest first.
//!
//! The RAM view is built lazily on scope entry and dropped as soon as the user leaves the scope
//! or opens Home, so unused history occupies zero memory. Nothing here logs addresses or titles.

use std::cmp::Reverse;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use arc_swap::ArcSwapOption;
use flash_http::{WebTargetKind, check_web_url, normalize_web_url};
use flash_search::{Hit, KeySet, NO_KEY, Query, RecencyKeys, Sink, Tier, search_keys_by_recency};
use flash_store::{LazyReader, WebHistoryRow, WebHistoryVisit, WriteOp};

use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::clock::{CoreClock, age_of};
use crate::error::Error;
use crate::plugin::{Plugin, PluginEvent, PluginView, Reply, Row, RowInput, RowScratch, Speed};
use crate::row_actions::{
    ActionSpec, ActionsOut, ENTER, PRIMARY_ENTER, ROW_ACTION_FLAG_DESTRUCTIVE, RowAction,
    RowActionKind, RowPlace, SHORTCUT_MOD_SHIFT, Shortcut, ShortcutKey, shortcuts_of,
};
use crate::settings::Schema;
use crate::sync::lock;
use crate::writer::WriterHandle;

use super::WEB_SCHEMA;

/// Maximum web history entries retained on disk and in the scope view: large enough to find any
/// recent page while keeping a full scope view build within a single frame.
pub const HISTORY_MAX_ENTRIES: usize = 10_000;

/// Maximum age of web history entries in days (90 days, matching browser history retention).
pub const HISTORY_MAX_DAYS: i64 = 90;

/// Milliseconds in `HISTORY_MAX_DAYS`.
const HISTORY_MAX_AGE_MS: i64 = HISTORY_MAX_DAYS * 86_400 * 1000;

/// Maximum UTF-8 bytes stored per web history page title (1 KiB).
pub const HISTORY_TITLE_BYTES: usize = 1024;

/// Maximum rows returned per query in `Scope::WebHistory` (matches the files scope cap).
pub const HISTORY_SCOPE_ROWS: usize = 50;

/// Longest key head scanned by recency search in `Scope::WebHistory`, matching frizbee's
/// 1024-byte non-greedy limit.
const HISTORY_MAX_KEY_BYTES: usize = HISTORY_TITLE_BYTES;

const ACTIONS: &[ActionSpec] = &[
    ActionSpec::Fixed(RowAction::activate(
        Pick::Primary,
        ENTER,
        "Open in Flash",
        "Open in Flash",
    )),
    ActionSpec::Fixed(RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Open in Browser",
        "Open in Browser",
    )),
    ActionSpec::Fixed(RowAction::other(
        RowActionKind::CopyUrl,
        Some(Shortcut::primary(
            ShortcutKey::Letter(b'C'),
            SHORTCUT_MOD_SHIFT,
        )),
        "Copy URL",
    )),
    ActionSpec::Fixed(
        RowAction::other(
            RowActionKind::DeleteWebPage,
            Some(Shortcut::primary(ShortcutKey::Backspace, 0)),
            "Delete from History",
        )
        .with_flags(ROW_ACTION_FLAG_DESTRUCTIVE),
    ),
];

struct HistoryEntry {
    id: i64,
    stable_id: String,
    url: String,
    display_title: String,
    subtitle: String,
    last_ms: i64,
    visits: i64,
}

impl HistoryEntry {
    fn from_row(row: WebHistoryRow) -> Self {
        let host_and_path = strip_scheme(&row.url).to_owned();
        let display_title = if row.title.is_empty() {
            extract_host(&row.url).to_owned()
        } else {
            row.title
        };
        Self {
            id: row.id,
            stable_id: row.id.to_string(),
            url: row.url,
            display_title,
            subtitle: host_and_path,
            last_ms: row.last_ms,
            visits: row.visits,
        }
    }
}

fn strip_scheme(url: &str) -> &str {
    url.split_once("://").map_or(url, |(_, rest)| rest)
}

fn extract_host(url: &str) -> &str {
    let checked = check_web_url(url);
    if checked.target == WebTargetKind::Panel {
        url.get(checked.host_offset..checked.host_offset + checked.host_len)
            .unwrap_or(url)
    } else {
        url
    }
}

struct HistorySnapshot {
    entries: Vec<HistoryEntry>,
    keys: KeySet,
    // Rank stamp per slot derived from `(last_ms, visits)` so hits sort newest-first, then by
    // visits, within each match tier.
    recency: Vec<f64>,
}

impl HistorySnapshot {
    fn build(rows: Vec<WebHistoryRow>) -> Self {
        let mut entries: Vec<HistoryEntry> = rows.into_iter().map(HistoryEntry::from_row).collect();
        entries.sort_by_key(|e| (Reverse(e.last_ms), Reverse(e.visits), Reverse(e.id)));
        let mut builder = KeySet::builder();
        for entry in &entries {
            builder.push_item(&entry.display_title, &[entry.subtitle.as_str()]);
        }
        let keys = builder.build();
        let mut recency = Vec::with_capacity(entries.len());
        let mut rank = i64::try_from(entries.len()).unwrap_or(i64::MAX);
        let mut prev: Option<(i64, i64)> = None;
        for entry in &entries {
            let key = (entry.last_ms, entry.visits);
            if let Some(last) = prev
                && last != key
            {
                rank -= 1;
            }
            #[expect(
                clippy::cast_precision_loss,
                reason = "monotonic slot ranks stay at most 10_000, well below 2^53"
            )]
            recency.push(rank as f64);
            prev = Some(key);
        }
        Self {
            entries,
            keys,
            recency,
        }
    }
}

struct HistoryState {
    clock: Arc<CoreClock>,
    reader: Mutex<LazyReader>,
    loaded: ArcSwapOption<HistorySnapshot>,
    // Prevents a concurrent in-flight load from re-publishing a snapshot invalidated before it
    // finished reading SQLite.
    publish_guard: Mutex<()>,
    drop_gen: AtomicU64,
    write_gen: AtomicU64,
    #[cfg(test)]
    load_hold: std::sync::OnceLock<std::path::PathBuf>,
}

impl HistoryState {
    fn invalidate(&self, is_write: bool) -> bool {
        let _guard = lock(&self.publish_guard);
        if is_write {
            self.write_gen.fetch_add(1, Ordering::AcqRel);
        } else {
            self.drop_gen.fetch_add(1, Ordering::AcqRel);
        }
        self.loaded.swap(None).is_some()
    }

    fn load_snapshot(&self) -> Arc<HistorySnapshot> {
        if let Some(existing) = self.loaded.load_full() {
            return existing;
        }
        let d0 = self.drop_gen.load(Ordering::Acquire);
        let mut w0 = self.write_gen.load(Ordering::Acquire);
        loop {
            let (rows, has_reader) = {
                let mut guard = lock(&self.reader);
                match guard.get_or_open() {
                    Ok(Some(reader)) => {
                        let min_last_ms = self.clock.now_ms().saturating_sub(HISTORY_MAX_AGE_MS);
                        let rows = reader
                            .load_web_history(min_last_ms, HISTORY_MAX_ENTRIES)
                            .map_or_else(|_| Vec::new(), |(rows, _)| rows);
                        (rows, true)
                    }
                    Ok(None) | Err(_) => (Vec::new(), false),
                }
            };
            let snap = Arc::new(HistorySnapshot::build(rows));
            #[cfg(test)]
            if let Some(path) = self.load_hold.get() {
                crate::test_support::load_hold::wait(path);
            }
            let _publish = lock(&self.publish_guard);
            if !has_reader || self.drop_gen.load(Ordering::Acquire) != d0 {
                return snap;
            }
            let w1 = self.write_gen.load(Ordering::Acquire);
            if w1 != w0 {
                w0 = w1;
                continue;
            }
            self.loaded.store(Some(Arc::clone(&snap)));
            return snap;
        }
    }
}

struct Attached {
    writer: WriterHandle,
}

/// Web history plugin (`Scope::WebHistory`, `PluginId::WEB_HISTORY`).
pub struct WebHistoryPlugin {
    enabled: bool,
    record_enabled: AtomicBool,
    state: Arc<HistoryState>,
    attached: OnceLock<Attached>,
}

impl WebHistoryPlugin {
    /// Creates an unattached web history plugin.
    #[must_use]
    pub fn new(enabled: bool, clock: Arc<CoreClock>) -> Self {
        Self {
            enabled,
            record_enabled: AtomicBool::new(true),
            state: Arc::new(HistoryState {
                clock,
                reader: Mutex::new(LazyReader::default()),
                loaded: ArcSwapOption::empty(),
                publish_guard: Mutex::new(()),
                drop_gen: AtomicU64::new(0),
                write_gen: AtomicU64::new(0),
                #[cfg(test)]
                load_hold: std::sync::OnceLock::new(),
            }),
            attached: OnceLock::new(),
        }
    }

    /// Applies the `[web]` settings table on start-up and on runtime changes.
    pub(crate) fn apply_settings(&self, values: &crate::settings::Table) {
        let on = values
            .get("history")
            .and_then(crate::settings::Value::as_bool)
            .unwrap_or(true);
        self.record_enabled.store(on, Ordering::Release);
    }

    /// Attaches the writer handle and lazy database directory before `Core::new` returns.
    pub(crate) fn attach(&self, writer: WriterHandle, db_dir: PathBuf) {
        *lock(&self.state.reader) = LazyReader::new(db_dir);
        let state = Arc::downgrade(&self.state);
        writer.set_on_web_visit_committed(Arc::new(move || {
            state.upgrade().is_some_and(|s| s.invalidate(true))
        }));
        let _ = self.attached.set(Attached { writer });
    }

    /// Closes the read-only connection before the writer stops so the WAL checkpoints cleanly.
    pub(crate) fn detach_reader(&self) {
        lock(&self.state.reader).close();
        self.state.invalidate(false);
    }

    #[cfg(test)]
    pub(crate) fn is_reader_open(&self) -> bool {
        lock(&self.state.reader).is_open()
    }

    /// Drops the RAM scope view when leaving `Scope::WebHistory` or opening Home.
    pub(crate) fn drop_view(&self) {
        self.state.invalidate(false);
    }

    /// Installs a deterministic test pause before publishing a loaded snapshot.
    #[cfg(test)]
    pub(crate) fn set_load_hold(&self, path: std::path::PathBuf) {
        let _ = self.state.load_hold.set(path);
    }

    /// Returns true if the scope view is currently loaded in RAM.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn has_view(&self) -> bool {
        self.state.loaded.load().is_some()
    }

    /// Prunes expired and excess history entries at startup.
    pub(crate) fn prune_startup(&self) {
        if !self.enabled {
            return;
        }
        let Some(att) = self.attached.get() else {
            return;
        };
        let min_last_ms = self.state.clock.now_ms().saturating_sub(HISTORY_MAX_AGE_MS);
        let _ = att
            .writer
            .prune_web_history(min_last_ms, HISTORY_MAX_ENTRIES);
    }

    /// Queues a web panel visit (or title-only update) for the writer thread. View invalidation
    /// and `RESULTS_STALE` run after the writer commits so any subsequent read observes the row.
    pub(crate) fn record_visit(&self, url: &str, title: &str, title_only: bool) {
        if !self.enabled || !self.record_enabled.load(Ordering::Acquire) {
            return;
        }
        let Some(normalized) = normalize_web_url(url) else {
            return;
        };
        let Some(att) = self.attached.get() else {
            return;
        };
        let cut_title = truncate_utf8(title.trim(), HISTORY_TITLE_BYTES).to_owned();
        if title_only && cut_title.is_empty() {
            return;
        }
        let now_ms = self.state.clock.now_ms();
        let min_last_ms = now_ms.saturating_sub(HISTORY_MAX_AGE_MS);
        att.writer.send(WriteOp::WebHistoryVisit(WebHistoryVisit {
            url: normalized,
            title: cut_title,
            at_ms: now_ms,
            title_only,
            max_entries: HISTORY_MAX_ENTRIES,
            min_last_ms,
        }));
    }

    /// Deletes one history row by id, waiting for the writer commit.
    pub(crate) fn delete(&self, id: i64) -> Result<(), Error> {
        if id <= 0 {
            return Err(Error::InvalidArgument { what: "id" });
        }
        let att = self.attached.get().ok_or_else(|| Error::Internal {
            message: "web history plugin was used before it was attached".to_owned(),
        })?;
        let removed = att.writer.delete_web_history(id)?;
        if !removed {
            return Err(Error::NotFound {
                what: "web_history",
            });
        }
        self.state.invalidate(true);
        Ok(())
    }

    /// Clears every web history row, waiting for the writer commit, and returns how many went.
    pub(crate) fn clear(&self) -> Result<u64, Error> {
        let att = self.attached.get().ok_or_else(|| Error::Internal {
            message: "web history plugin was used before it was attached".to_owned(),
        })?;
        let removed = att.writer.clear_web_history()?;
        self.state.invalidate(true);
        Ok(removed)
    }
}

fn truncate_utf8(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

struct WebHistoryView {
    fast: Option<Arc<HistorySnapshot>>,
    slow: OnceLock<Arc<HistorySnapshot>>,
    state: Arc<HistoryState>,
}

impl WebHistoryView {
    fn snapshot(&self) -> Option<&HistorySnapshot> {
        self.fast
            .as_deref()
            .or_else(|| self.slow.get().map(Arc::as_ref))
    }

    fn emit<'v>(snap: &'v HistorySnapshot, q: &mut Query<'_>, out: &mut Sink<'v>) {
        if q.folded.is_empty() {
            for (idx, _entry) in snap.entries.iter().take(HISTORY_SCOPE_ROWS).enumerate() {
                if out.cancelled() {
                    return;
                }
                let slot = u32::try_from(idx).unwrap_or(u32::MAX);
                let recency = snap.recency.get(idx).copied().unwrap_or(0.0);
                out.push(Hit {
                    tier: Tier::Exact,
                    score: u16::MAX.saturating_sub(u16::try_from(idx).unwrap_or(u16::MAX)),
                    title_len: 0,
                    key: "",
                    plugin: PluginId::WEB_HISTORY,
                    slot,
                    key_index: NO_KEY,
                    pick: f64::NEG_INFINITY,
                    frecency: recency,
                    exactness: 0,
                });
            }
            return;
        }
        search_keys_by_recency(
            &snap.keys,
            PluginId::WEB_HISTORY,
            RecencyKeys {
                recency: &snap.recency,
                max_key_bytes: HISTORY_MAX_KEY_BYTES,
            },
            q,
            out,
        );
    }
}

impl PluginView for WebHistoryView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        let Some(snap) = self.fast.as_deref() else {
            return;
        };
        Self::emit(snap, q, out);
    }

    fn search_slow<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        if self.fast.is_some() {
            return;
        }
        let loaded = self.state.load_snapshot();
        let snap = self.slow.get_or_init(|| loaded);
        Self::emit(snap, q, out);
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        _input: &RowInput<'a>,
        scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        let snap = self.snapshot()?;
        let entry = snap.entries.get(hit.slot as usize)?;
        age_of(
            self.state.clock.now_ms(),
            entry.last_ms,
            &mut scratch.accessory,
        );
        Some(Row {
            kind: RecordKind::WebPage,
            title: &entry.display_title,
            subtitle: &entry.subtitle,
            icon_key: &entry.url,
            accessory: &scratch.accessory,
            stable_id: &entry.stable_id,
            title_is_key: false,
            arg: &entry.url,
        })
    }
}

impl Plugin for WebHistoryPlugin {
    fn id(&self) -> u16 {
        PluginId::WEB_HISTORY
    }

    fn name(&self) -> &'static str {
        "webhistory"
    }

    fn speed(&self) -> Speed {
        Speed::FastThenSlow
    }

    fn slow_on_browse(&self) -> bool {
        self.state.loaded.load().is_none()
    }

    fn scope(&self) -> Scope {
        Scope::WebHistory
    }

    fn row_cap(&self, scope: Scope) -> Option<usize> {
        (scope == Scope::WebHistory).then_some(HISTORY_SCOPE_ROWS)
    }

    fn settings(&self) -> Option<&'static Schema> {
        Some(&WEB_SCHEMA)
    }

    fn on_event(&self, event: &PluginEvent<'_>) -> Result<Reply, Error> {
        let PluginEvent::SettingsChanged { section, values } = event else {
            return Ok(Reply::None);
        };
        if *section != WEB_SCHEMA.section {
            return Ok(Reply::None);
        }
        self.apply_settings(values);
        Ok(Reply::None)
    }

    fn view(&self) -> Arc<dyn PluginView> {
        Arc::new(WebHistoryView {
            fast: self.state.loaded.load_full(),
            slow: OnceLock::new(),
            state: Arc::clone(&self.state),
        })
    }

    fn row_actions(&self, _stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        out.extend(ACTIONS);
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        shortcuts_of(ACTIONS, out);
    }

    fn activate(&self, _stable_id: &str, arg: &str, pick: Pick) -> Result<Action, Error> {
        if !self.enabled {
            return Err(Error::NotFound {
                what: "web_history",
            });
        }
        if pick == Pick::PlainText {
            return Err(Error::InvalidArgument { what: "pick" });
        }
        if arg.is_empty() {
            return Err(Error::NotFound {
                what: "web_history",
            });
        }
        Ok(if pick == Pick::Alternate {
            Action::OpenUrl(arg.to_owned())
        } else {
            Action::OpenWebPanel(arg.to_owned())
        })
    }

    fn learns(&self) -> bool {
        false
    }
}
