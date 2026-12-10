//! Launcher plugin for Disk Space Map & Dev Cache Hunter (`Scope::DiskCacheHunter`).

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use flash_search::{
    Candidate, DefaultMatcher, FoldedQuery, Hit, Matcher, NO_KEY, Pass, Query, Sink, Tier,
};

use super::scan::{CacheEntry, DiskCacheState, format_bytes};
use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch, Speed};
use crate::row_actions::{
    ActionsOut, ENTER, PRIMARY_ENTER, ROW_ACTION_FLAG_DESTRUCTIVE, RowAction, RowPlace, Shortcut,
};
use crate::sync::lock;

const ACT_RESCAN: &str = "act:rescan";
const CACHE_PREFIX: &str = "cache:";

const RESCAN_ACTIONS: [RowAction; 1] = [RowAction::activate(
    Pick::Primary,
    ENTER,
    "Rescan Dev Caches",
    "Rescan",
)];

const ITEM_ACTIONS: [RowAction; 4] = [
    RowAction::activate(Pick::Primary, ENTER, "Reveal Cache Folder", "Reveal"),
    RowAction::activate(Pick::Alternate, PRIMARY_ENTER, "Copy Path", "Copy Path"),
    RowAction::activate_unkeyed(Pick::Action3, "Open Folder", "Open"),
    RowAction::activate_unkeyed(Pick::Action4, "Clean Cache Folder", "Clean")
        .with_flags(ROW_ACTION_FLAG_DESTRUCTIVE),
];

/// Built-in plugin serving Dev Cache Hunter rows.
pub struct DiskCachePlugin {
    enabled: bool,
    state: Arc<DiskCacheState>,
}

impl std::fmt::Debug for DiskCachePlugin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DiskCachePlugin")
            .field("enabled", &self.enabled)
            .finish_non_exhaustive()
    }
}

impl DiskCachePlugin {
    /// Creates the plugin backed by `state`.
    #[must_use]
    pub(crate) fn new(enabled: bool, state: Arc<DiskCacheState>) -> Self {
        Self { enabled, state }
    }
}

impl Plugin for DiskCachePlugin {
    fn id(&self) -> u16 {
        PluginId::DISK_CACHE_HUNTER
    }

    fn name(&self) -> &'static str {
        "disk_cache"
    }

    fn speed(&self) -> Speed {
        Speed::Fast
    }

    fn learns(&self) -> bool {
        false
    }

    fn answers_in(&self, scope: Scope) -> bool {
        scope == Scope::DiskCacheHunter
    }

    fn runs_for(&self, scope: Scope, _folded: &FoldedQuery) -> bool {
        self.enabled && scope == Scope::DiskCacheHunter
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        let table: &[RowAction] = if stable_id == ACT_RESCAN {
            &RESCAN_ACTIONS
        } else if stable_id.starts_with(CACHE_PREFIX) {
            &ITEM_ACTIONS
        } else {
            return;
        };
        for action in table {
            out.push(action.clone());
        }
    }

    fn shortcuts(&self, _out: &mut Vec<Shortcut>) {}

    fn view(&self) -> Arc<dyn PluginView> {
        // The scan itself waits for `search`, which can stop it; other callers of `view` only
        // need a cheap handle.
        Arc::new(DiskCacheView {
            state: self.enabled.then(|| Arc::clone(&self.state)),
            cached: Mutex::new(None),
        })
    }

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        if !self.enabled {
            return Err(Error::NotFound { what: "disk_cache" });
        }
        if stable_id == ACT_RESCAN {
            if pick != Pick::Primary {
                return Err(Error::InvalidArgument { what: "pick" });
            }
            let scanned = self.state.rescan();
            let total: u64 = scanned.iter().map(|e| e.bytes).sum();
            return Ok(Action::ShowMessage(format!(
                "Found {} dev caches ({})",
                scanned.len(),
                format_bytes(total)
            )));
        }
        let Some(raw_path) = stable_id.strip_prefix(CACHE_PREFIX) else {
            return Err(Error::NotFound { what: "disk_cache" });
        };
        match pick {
            Pick::Primary => Ok(Action::RevealFile(raw_path.to_owned())),
            Pick::Alternate => Ok(Action::CopyText(raw_path.to_owned())),
            Pick::Action3 => Ok(Action::OpenFile(raw_path.to_owned())),
            Pick::Action4 => {
                let path = PathBuf::from(raw_path);
                let freed = self.state.clean_path(&path)?;
                Ok(Action::ShowMessage(format!(
                    "Cleaned cache folder ({} freed)",
                    format_bytes(freed)
                )))
            }
            _ => Err(Error::InvalidArgument { what: "pick" }),
        }
    }
}

#[derive(Clone)]
struct PreparedCacheRow {
    stable_id: String,
    title: String,
    subtitle: String,
    accessory: String,
    kind: RecordKind,
    tier: Tier,
    score: u16,
}

struct DiskCacheView {
    state: Option<Arc<DiskCacheState>>,
    cached: Mutex<Option<(String, Vec<PreparedCacheRow>)>>,
}

impl DiskCacheView {
    fn entries(&self, is_cancelled: &dyn Fn() -> bool) -> Option<Vec<CacheEntry>> {
        match &self.state {
            Some(state) => state.entries(is_cancelled),
            None => Some(Vec::new()),
        }
    }

    fn evaluate(entries: &[CacheEntry], raw: &str) -> Vec<PreparedCacheRow> {
        let trimmed = raw.trim();
        let has_filter = !trimmed.is_empty();
        let mut rows = Vec::with_capacity(entries.len() + 1);

        if !has_filter {
            let total: u64 = entries.iter().map(|e| e.bytes).sum();
            rows.push(PreparedCacheRow {
                stable_id: ACT_RESCAN.to_owned(),
                title: "Rescan Dev Caches".to_owned(),
                subtitle: format!(
                    "{} reclaimable folders totaling {}",
                    entries.len(),
                    format_bytes(total)
                ),
                accessory: format_bytes(total),
                kind: RecordKind::Command,
                tier: Tier::Exact,
                score: u16::MAX,
            });
        }

        let mut folded = FoldedQuery::new();
        let mut matcher = DefaultMatcher::new();
        if has_filter {
            folded.set(trimmed);
            matcher.prepare(&folded);
        }
        let mut cand_buf: Vec<Candidate> = Vec::with_capacity(3);

        for (idx, entry) in entries.iter().enumerate() {
            let title = format!("{}/{}", entry.project_name, entry.kind);
            let path_str = entry.path.to_string_lossy().into_owned();
            let score = if has_filter {
                let t_low = title.to_ascii_lowercase();
                let k_low = entry.kind.to_ascii_lowercase();
                let p_low = path_str.to_ascii_lowercase();
                cand_buf.clear();
                matcher.match_batch(
                    &[t_low.as_str(), k_low.as_str(), p_low.as_str()],
                    0,
                    Pass::Exact,
                    &mut cand_buf,
                );
                let Some(best) = cand_buf.iter().map(|c| c.score).max() else {
                    continue;
                };
                best
            } else {
                u16::MAX
                    .saturating_sub(10)
                    .saturating_sub(u16::try_from(idx).unwrap_or(u16::MAX))
            };
            rows.push(PreparedCacheRow {
                stable_id: format!("{CACHE_PREFIX}{path_str}"),
                title,
                subtitle: path_str,
                accessory: format!("{} · {} files", format_bytes(entry.bytes), entry.file_count),
                kind: RecordKind::Dir,
                tier: Tier::Prefix,
                score,
            });
        }
        rows
    }
}

impl PluginView for DiskCacheView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        let mut guard = lock(&self.cached);
        let rows = match guard.as_ref() {
            Some((cached_raw, rows)) if cached_raw == q.raw => rows,
            _ => {
                // The first look walks the roots on the search thread. Only a newer query or
                // closing stops it: the per-plugin time budget would cut every walk short.
                let Some(entries) = self.entries(&|| out.superseded()) else {
                    return;
                };
                let evaluated = Self::evaluate(&entries, q.raw);
                &guard.insert((q.raw.to_owned(), evaluated)).1
            }
        };
        for (idx, row) in rows.iter().enumerate() {
            out.push(Hit {
                plugin: PluginId::DISK_CACHE_HUNTER,
                slot: u32::try_from(idx).unwrap_or(u32::MAX),
                key_index: NO_KEY,
                key: "",
                tier: row.tier,
                score: row.score,
                title_len: u16::try_from(row.title.len()).unwrap_or(u16::MAX),
                pick: f64::NEG_INFINITY,
                frecency: f64::NEG_INFINITY,
                exactness: 0,
            });
        }
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        input: &RowInput<'a>,
        scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        let mut guard = lock(&self.cached);
        if guard
            .as_ref()
            .is_none_or(|(cached_raw, _)| cached_raw != input.raw)
        {
            // A row may reuse a finished scan but never starts a walk of its own.
            let entries = self.entries(&|| true)?;
            let evaluated = Self::evaluate(&entries, input.raw);
            *guard = Some((input.raw.to_owned(), evaluated));
        }
        let item = guard.as_ref()?.1.get(hit.slot as usize)?.clone();
        drop(guard);

        scratch.title = item.title;
        scratch.subtitle = item.subtitle;
        scratch.accessory = item.accessory;
        "files.disk_cache".clone_into(&mut scratch.icon_key);
        scratch.stable_id = item.stable_id;

        Some(Row {
            kind: item.kind,
            title: &scratch.title,
            subtitle: &scratch.subtitle,
            icon_key: &scratch.icon_key,
            accessory: &scratch.accessory,
            stable_id: &scratch.stable_id,
            title_is_key: false,
            arg: "",
        })
    }
}
