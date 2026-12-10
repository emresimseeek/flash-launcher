//! `Scope::ArchiveInspector` plugin implementation.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use flash_search::{FoldedQuery, Hit, NO_KEY, Query, Sink, Tier};

use super::parser::{
    ArchiveSummary, extract_to_sibling, format_bytes, format_contents_manifest,
    inspect_archive_file,
};
use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch, Speed};
use crate::row_actions::{ActionsOut, ENTER, PRIMARY_ENTER, RowAction, RowPlace, Shortcut};
use crate::sync::lock;

const EXTRACT_ID: &str = "archive:extract";
const MANIFEST_ID: &str = "archive:manifest";
const PROMPT_ID: &str = "archive:prompt";
const ENTRY_PREFIX: &str = "archive:entry:";

const SUMMARY_ACTIONS: [RowAction; 4] = [
    RowAction::activate(Pick::Primary, ENTER, "Extract to Sibling Folder", "Extract"),
    RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Copy Contents Manifest",
        "Copy Manifest",
    ),
    RowAction::activate_unkeyed(Pick::Action3, "Reveal Archive", "Reveal"),
    RowAction::activate_unkeyed(Pick::Action4, "Copy Path", "Copy Path"),
];

const ENTRY_ACTIONS: [RowAction; 4] = [
    RowAction::activate(Pick::Primary, ENTER, "Extract to Sibling Folder", "Extract"),
    RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Copy Contents Manifest",
        "Copy Manifest",
    ),
    RowAction::activate_unkeyed(Pick::Action3, "Reveal Archive", "Reveal"),
    RowAction::activate_unkeyed(Pick::Action4, "Copy Path", "Copy Path"),
];

/// Shared state for `ArchiveInspectorPlugin` with cached inspection summary.
pub struct ArchiveInspectorState {
    selected_archive: Mutex<Option<PathBuf>>,
    cached_summary: Mutex<Option<ArchiveSummary>>,
}

impl std::fmt::Debug for ArchiveInspectorState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ArchiveInspectorState")
            .finish_non_exhaustive()
    }
}

impl Default for ArchiveInspectorState {
    fn default() -> Self {
        Self::new()
    }
}

impl ArchiveInspectorState {
    /// Creates an empty archive inspector state.
    #[must_use]
    pub fn new() -> Self {
        Self {
            selected_archive: Mutex::new(None),
            cached_summary: Mutex::new(None),
        }
    }

    /// Sets an archive path explicitly (used by tests and programmatic inspection).
    pub fn set_archive_path(&self, path: PathBuf) {
        *lock(&self.selected_archive) = Some(path);
        *lock(&self.cached_summary) = None;
    }

    /// Inspects `path` (or returns cached inspection for the same path). `Ok(None)` when
    /// `is_cancelled` stopped the read; nothing is cached then.
    pub fn inspect_path(
        &self,
        path: &Path,
        is_cancelled: &dyn Fn() -> bool,
    ) -> Result<Option<ArchiveSummary>, String> {
        {
            let guard = lock(&self.cached_summary);
            if let Some(existing) = guard.as_ref()
                && existing.path == path
            {
                return Ok(Some(existing.clone()));
            }
        }
        let Some(summary) = inspect_archive_file(path, is_cancelled)? else {
            return Ok(None);
        };
        *lock(&self.selected_archive) = Some(path.to_path_buf());
        *lock(&self.cached_summary) = Some(summary.clone());
        Ok(Some(summary))
    }

    /// Returns the most recently inspected archive summary, if any, reading the selected archive
    /// again when its summary is gone; `None` also when `is_cancelled` stopped that read.
    #[must_use]
    pub fn current_summary(&self, is_cancelled: &dyn Fn() -> bool) -> Option<ArchiveSummary> {
        if let Some(cached) = lock(&self.cached_summary).clone() {
            return Some(cached);
        }
        let path = lock(&self.selected_archive).clone()?;
        self.inspect_path(&path, is_cancelled).ok().flatten()
    }
}

/// Built-in plugin exposing Pack-30 #27 Universal Archive Inspector & Safe Extractor.
pub struct ArchiveInspectorPlugin {
    enabled: bool,
    state: Arc<ArchiveInspectorState>,
}

impl ArchiveInspectorPlugin {
    /// Creates the plugin backed by `state`.
    #[must_use]
    pub fn new(enabled: bool, state: Arc<ArchiveInspectorState>) -> Self {
        Self { enabled, state }
    }
}

impl Plugin for ArchiveInspectorPlugin {
    fn id(&self) -> u16 {
        PluginId::ARCHIVE_INSPECTOR
    }

    fn name(&self) -> &'static str {
        "archive_inspector"
    }

    fn speed(&self) -> Speed {
        Speed::Fast
    }

    fn learns(&self) -> bool {
        false
    }

    fn answers_in(&self, scope: Scope) -> bool {
        scope == Scope::ArchiveInspector
    }

    fn runs_for(&self, scope: Scope, _folded: &FoldedQuery) -> bool {
        self.enabled && scope == Scope::ArchiveInspector
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        let list: &[RowAction] = if stable_id == EXTRACT_ID || stable_id == MANIFEST_ID {
            &SUMMARY_ACTIONS
        } else if stable_id.starts_with(ENTRY_PREFIX) {
            &ENTRY_ACTIONS
        } else {
            return;
        };
        for action in list {
            out.push(action.clone());
        }
    }

    fn shortcuts(&self, _out: &mut Vec<Shortcut>) {}

    fn view(&self) -> Arc<dyn PluginView> {
        Arc::new(ArchiveInspectorView {
            state: Arc::clone(&self.state),
            cached: Mutex::new(None),
        })
    }

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        if !self.enabled {
            return Err(Error::InvalidArgument {
                what: "archive_inspector",
            });
        }
        if stable_id == PROMPT_ID {
            return Ok(Action::ShowMessage(
                "Paste or type a .zip or .tar path to inspect its contents".to_owned(),
            ));
        }
        // A pick reads the archive again only within the inspection caps.
        let Some(summary) = self.state.current_summary(&|| false) else {
            return Err(Error::NotFound {
                what: "archive_inspector",
            });
        };

        if stable_id == MANIFEST_ID && pick == Pick::Primary {
            return Ok(Action::CopyText(format_contents_manifest(&summary)));
        }

        match pick {
            Pick::Primary => {
                if summary.has_security_issues() {
                    return Ok(Action::ShowMessage(format!(
                        "Blocked extraction: {} security warning(s) detected",
                        summary.warnings.len() + summary.unsafe_entry_count(),
                    )));
                }
                match extract_to_sibling(&summary.path) {
                    Ok(done) => Ok(Action::ShowMessage(format!(
                        "Extracted {} files ({}) to {}",
                        done.files_extracted,
                        format_bytes(done.bytes_extracted),
                        done.output_dir.display(),
                    ))),
                    Err(Error::InvalidArgument {
                        what: "compressed_zip_method",
                    }) => Ok(Action::ShowMessage(
                        "ZIP Deflate extraction is not enabled; Stored ZIP and TAR archives can be extracted safely".to_owned(),
                    )),
                    Err(err) => Err(err),
                }
            }
            Pick::Alternate => Ok(Action::CopyText(format_contents_manifest(&summary))),
            Pick::Action3 => Ok(Action::RevealFile(summary.path.display().to_string())),
            Pick::Action4 => Ok(Action::CopyText(summary.path.display().to_string())),
            _ => Err(Error::InvalidArgument { what: "pick" }),
        }
    }
}

#[derive(Clone)]
struct PreparedArchiveRow {
    stable_id: String,
    title: String,
    subtitle: String,
    accessory: String,
}

struct ArchiveInspectorView {
    state: Arc<ArchiveInspectorState>,
    cached: Mutex<Option<(String, Vec<PreparedArchiveRow>)>>,
}

impl ArchiveInspectorView {
    fn rows_for_query(
        &self,
        raw: &str,
        is_cancelled: &dyn Fn() -> bool,
    ) -> Option<Vec<PreparedArchiveRow>> {
        {
            let guard = lock(&self.cached);
            if let Some((prev_q, rows)) = guard.as_ref()
                && prev_q == raw
            {
                return Some(rows.clone());
            }
        }
        let rows = self.build_rows(raw.trim(), is_cancelled)?;
        *lock(&self.cached) = Some((raw.to_owned(), rows.clone()));
        Some(rows)
    }

    /// The row `search` prepared for `raw`; a row never starts reading an archive.
    fn cached_row(&self, raw: &str, slot: u32) -> Option<PreparedArchiveRow> {
        let guard = lock(&self.cached);
        let (prev_q, rows) = guard.as_ref()?;
        if prev_q != raw {
            return None;
        }
        rows.get(slot as usize).cloned()
    }

    fn build_rows(
        &self,
        trimmed: &str,
        is_cancelled: &dyn Fn() -> bool,
    ) -> Option<Vec<PreparedArchiveRow>> {
        let candidate = Path::new(trimmed.trim_matches('"'));
        let summary_result = if !trimmed.is_empty() && candidate.is_file() {
            self.state.inspect_path(candidate, is_cancelled).transpose()
        } else if let Some(existing) = self.state.current_summary(is_cancelled) {
            Some(Ok(existing))
        } else if !trimmed.is_empty() {
            Some(Err(format!("Archive not found: {trimmed}")))
        } else {
            None
        };
        if is_cancelled() {
            return None;
        }

        let Some(res) = summary_result else {
            return Some(vec![PreparedArchiveRow {
                stable_id: PROMPT_ID.to_owned(),
                title: "Type or paste a .zip or .tar file path".to_owned(),
                subtitle: "Inspects ZIP Central Directory & TAR headers without extracting"
                    .to_owned(),
                accessory: "Archive".to_owned(),
            }]);
        };

        let summary = match res {
            Ok(s) => s,
            Err(err) => {
                return Some(vec![PreparedArchiveRow {
                    stable_id: PROMPT_ID.to_owned(),
                    title: "Cannot inspect archive".to_owned(),
                    subtitle: err,
                    accessory: "Error".to_owned(),
                }]);
            }
        };

        let mut rows = Vec::with_capacity(summary.entries.len() + 2);
        let extract_title = if summary.has_security_issues() {
            format!(
                "Security Warning: {} unsafe item(s), extraction blocked",
                summary.warnings.len() + summary.unsafe_entry_count()
            )
        } else {
            format!(
                "Extract to Sibling Folder ({} entries, {})",
                summary.entries.len(),
                format_bytes(summary.total_uncompressed),
            )
        };
        rows.push(PreparedArchiveRow {
            stable_id: EXTRACT_ID.to_owned(),
            title: extract_title,
            subtitle: summary.path.display().to_string(),
            accessory: summary.format.label().to_owned(),
        });
        rows.push(PreparedArchiveRow {
            stable_id: MANIFEST_ID.to_owned(),
            title: "Copy Contents Manifest".to_owned(),
            subtitle: format!(
                "{} entries · {} compressed -> {} uncompressed",
                summary.entries.len(),
                format_bytes(summary.total_compressed),
                format_bytes(summary.total_uncompressed),
            ),
            accessory: "Manifest".to_owned(),
        });

        let filter = if candidate.is_file() { "" } else { trimmed };
        let needle = filter.to_ascii_lowercase();

        for (idx, entry) in summary.entries.iter().enumerate() {
            if !needle.is_empty() && !entry.name.to_ascii_lowercase().contains(&needle) {
                continue;
            }
            let subtitle = if let Some(warn) = &entry.security_warning {
                format!("UNSAFE: {warn}")
            } else if entry.is_dir {
                format!("Folder · {}", entry.method.label())
            } else {
                format!(
                    "{} · {} -> {}",
                    entry.method.label(),
                    format_bytes(entry.compressed_size),
                    format_bytes(entry.uncompressed_size),
                )
            };
            let accessory = if entry.security_warning.is_some() {
                "UNSAFE".to_owned()
            } else if entry.is_dir {
                "DIR".to_owned()
            } else {
                entry.method.label().to_owned()
            };
            rows.push(PreparedArchiveRow {
                stable_id: format!("{ENTRY_PREFIX}{idx}"),
                title: entry.name.clone(),
                subtitle,
                accessory,
            });
        }

        Some(rows)
    }
}

impl PluginView for ArchiveInspectorView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        // Reading an archive runs on the search thread. Only a newer query or closing stops it:
        // the per-plugin time budget would cut every read of a large archive short.
        let Some(rows) = self.rows_for_query(q.raw, &|| out.superseded()) else {
            return;
        };
        let cap = out.capacity();
        for (idx, row) in rows.iter().take(cap).enumerate() {
            out.push(Hit {
                plugin: PluginId::ARCHIVE_INSPECTOR,
                slot: u32::try_from(idx).unwrap_or(u32::MAX),
                key_index: NO_KEY,
                key: "",
                tier: if q.folded.text().is_empty() {
                    Tier::Exact
                } else {
                    Tier::Substring
                },
                score: u16::MAX.saturating_sub(u16::try_from(idx).unwrap_or(u16::MAX)),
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
        let item = self.cached_row(input.raw, hit.slot)?;
        scratch.title.clone_from(&item.title);
        scratch.subtitle.clone_from(&item.subtitle);
        scratch.accessory.clone_from(&item.accessory);
        "files.archive_inspector".clone_into(&mut scratch.icon_key);
        scratch.stable_id.clone_from(&item.stable_id);

        Some(Row {
            kind: RecordKind::Command,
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
