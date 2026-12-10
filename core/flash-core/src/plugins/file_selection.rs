//! Selected items (or current folder) of the frontmost file manager, held in RAM only while the
//! file-selection scope is open. The app feeds a snapshot at scope entry and sends an empty list
//! when the scope closes or the panel hides.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use arc_swap::ArcSwap;
use flash_search::{FoldedQuery, Hit, KeySet, NO_KEY, Query, Sink, Tier, search_keys};

use crate::abi::{
    FILE_SELECTION_FLAG_CURRENT_FOLDER, FILE_SELECTION_FLAG_DIR, FILE_SELECTION_FLAG_PACKAGE,
    FILE_SELECTION_FLAGS_MASK, FILE_SELECTION_MAX_ITEMS, MAX_APP_STRING_BYTES, Pick, PluginId,
    RecordKind, Scope,
};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch, Speed};
use crate::plugins::files::buffer_plugin::{
    ADD_ALL_TO_BUFFER_ACTION, ADD_TO_BUFFER_ACTION, REMOVE_FROM_BUFFER_ACTION,
    toggle_outcome_action,
};
use crate::plugins::files::buffer_state::FileBufferState;
use crate::plugins::files::{
    FILE_ACTIONS, FILE_EXTENDED_ACTIONS, FILE_SHOW_INFO, file_actions_with_options,
};
use crate::row_actions::{
    ActionsOut, ENTER, RowAction, RowActionKind, RowPlace, Shortcut, shortcuts_of_actions,
};

/// Maximum characters of the summary row's comma-joined item names before truncating with `…`:
/// keeps the subtitle on one line at the launcher's width.
const SUMMARY_NAMES_MAX_CHARS: usize = 80;
/// Slot sentinel for the summary row; item slots are `0..items.len()` (at most 1000).
const SUMMARY_SLOT: u32 = u32::MAX;
/// Cancel-check stride while emitting browse rows.
const CHUNK_CHECK: usize = 128;

/// Line break joining copied paths on the summary row: Windows text clipboards and editors expect
/// CRLF while macOS expects LF.
#[cfg(not(target_os = "windows"))]
const PATH_LIST_LINE_BREAK: &str = "\n";
#[cfg(target_os = "windows")]
const PATH_LIST_LINE_BREAK: &str = "\r\n";

const COPY_PATH_SUMMARY: RowAction =
    RowAction::activate(Pick::Primary, ENTER, "Copy Path", "Copy Path");
const COPY_PATHS_SUMMARY: RowAction =
    RowAction::activate(Pick::Primary, ENTER, "Copy Paths", "Copy Paths");
const OPEN_IN_TERMINAL: RowAction =
    RowAction::other(RowActionKind::OpenInTerminal, None, "Open in Terminal");
#[cfg(not(target_os = "windows"))]
const MOVE_TO_TRASH: RowAction =
    RowAction::other(RowActionKind::MoveToTrash, None, "Move to Trash");
#[cfg(target_os = "windows")]
const MOVE_TO_TRASH: RowAction =
    RowAction::other(RowActionKind::MoveToTrash, None, "Move to Recycle Bin");

/// One file-selection item fed by the app in file-manager order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileSelectionRecord {
    /// Absolute path in the OS spelling.
    pub path: String,
    /// Bitmask of `FILE_SELECTION_FLAG_*` bits.
    pub flags: u32,
}

impl FileSelectionRecord {
    fn is_dir(&self) -> bool {
        self.flags & FILE_SELECTION_FLAG_DIR != 0
    }

    fn is_package(&self) -> bool {
        self.flags & FILE_SELECTION_FLAG_PACKAGE != 0
    }

    fn is_current_folder(&self) -> bool {
        self.flags & FILE_SELECTION_FLAG_CURRENT_FOLDER != 0
    }
}

struct SelectionItem {
    path: String,
    name: String,
    subtitle: String,
    stable_id: String,
    is_dir: bool,
    is_package: bool,
}

struct FileSelectionView {
    generation: u64,
    is_current_folder: bool,
    summary_stable_id: String,
    summary_title: String,
    summary_subtitle: String,
    items: Vec<SelectionItem>,
    keys: KeySet,
}

impl Default for FileSelectionView {
    fn default() -> Self {
        FileSelectionView {
            generation: 0,
            is_current_folder: false,
            summary_stable_id: String::new(),
            summary_title: String::new(),
            summary_subtitle: String::new(),
            items: Vec::new(),
            keys: KeySet::builder().build(),
        }
    }
}

impl FileSelectionView {
    fn build(generation: u64, records: Vec<FileSelectionRecord>, home: Option<&Path>) -> Self {
        let is_current_folder = records.len() == 1 && records[0].is_current_folder();
        let summary_stable_id = format!("{generation}.all");
        let summary_title = if is_current_folder {
            "Current Folder".to_owned()
        } else if records.len() == 1 {
            "1 Selected Item".to_owned()
        } else {
            format!("{} Selected Items", records.len())
        };

        let mut items = Vec::with_capacity(records.len());
        let mut builder = KeySet::builder();
        for (index, record) in records.into_iter().enumerate() {
            let is_dir = record.is_dir();
            let is_package = record.is_package();
            let name = file_name_of(&record.path);
            let subtitle = parent_display(&record.path, home);
            let stable_id = format!("{generation}.{index}");
            builder.push_item(&name, &[]);
            items.push(SelectionItem {
                path: record.path,
                name,
                subtitle,
                stable_id,
                is_dir,
                is_package,
            });
        }

        let summary_subtitle = if is_current_folder {
            abbreviate_home(Path::new(&items[0].path), home)
        } else {
            format_summary_names(&items)
        };

        FileSelectionView {
            generation,
            is_current_folder,
            summary_stable_id,
            summary_title,
            summary_subtitle,
            items,
            keys: builder.build(),
        }
    }
}

/// Checks that `path` is absolute in the host OS spelling.
fn is_os_absolute(path: &str) -> bool {
    #[cfg(not(target_os = "windows"))]
    {
        path.starts_with('/')
    }
    #[cfg(target_os = "windows")]
    {
        let bytes = path.as_bytes();
        let is_drive = bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && (bytes[2] == b'\\' || bytes[2] == b'/');
        let is_unc = bytes.len() >= 2 && bytes[0] == b'\\' && bytes[1] == b'\\';
        is_drive || is_unc
    }
}

fn validate_records(records: &[FileSelectionRecord]) -> Result<(), Error> {
    if records.len() > FILE_SELECTION_MAX_ITEMS {
        return Err(Error::InvalidArgument {
            what: "file_selection_count",
        });
    }
    let mut seen = HashSet::with_capacity(records.len());
    for record in records {
        if record.path.is_empty()
            || record.path.len() > MAX_APP_STRING_BYTES
            || record.path.as_bytes().contains(&0)
            || !is_os_absolute(&record.path)
        {
            return Err(Error::InvalidArgument {
                what: "file_selection_path",
            });
        }
        if record.flags & !FILE_SELECTION_FLAGS_MASK != 0 {
            return Err(Error::InvalidArgument {
                what: "file_selection_flags",
            });
        }
        if record.is_current_folder() && (records.len() != 1 || !record.is_dir()) {
            return Err(Error::InvalidArgument {
                what: "file_selection_current_folder",
            });
        }
        if !seen.insert(record.path.as_str()) {
            return Err(Error::InvalidArgument {
                what: "file_selection_duplicate",
            });
        }
    }
    Ok(())
}

fn file_name_of(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map_or_else(|| path.to_owned(), |n| n.to_string_lossy().into_owned())
}

fn parent_display(path: &str, home: Option<&Path>) -> String {
    let parent = Path::new(path).parent().unwrap_or_else(|| Path::new(path));
    abbreviate_home(parent, home)
}

fn abbreviate_home(path: &Path, home: Option<&Path>) -> String {
    if let Some(home_dir) = home
        && let Ok(rel) = path.strip_prefix(home_dir)
    {
        let rel_str = rel.to_string_lossy();
        if rel_str.is_empty() {
            return "~".to_owned();
        }
        let sep = std::path::MAIN_SEPARATOR;
        return format!("~{sep}{rel_str}");
    }
    path.to_string_lossy().into_owned()
}

fn format_summary_names(items: &[SelectionItem]) -> String {
    let mut joined = String::new();
    for (idx, item) in items.iter().enumerate() {
        if idx > 0 {
            joined.push_str(", ");
        }
        joined.push_str(&item.name);
        // Stop collecting once we have exceeded the display limit so 1,000 items never build a huge string.
        if joined.chars().count() > SUMMARY_NAMES_MAX_CHARS {
            break;
        }
    }
    let char_count = joined.chars().count();
    if char_count <= SUMMARY_NAMES_MAX_CHARS {
        return joined;
    }
    let keep = SUMMARY_NAMES_MAX_CHARS.saturating_sub(1);
    let mut truncated: String = joined.chars().take(keep).collect();
    truncated.push('\u{2026}');
    truncated
}

enum ParsedStableId {
    Summary(u64),
    Item(u64, usize),
}

fn parse_stable_id(stable_id: &str) -> Option<ParsedStableId> {
    let (gen_str, rest) = stable_id.split_once('.')?;
    let generation: u64 = gen_str.parse().ok()?;
    if rest == "all" {
        return Some(ParsedStableId::Summary(generation));
    }
    let index: usize = rest.parse().ok()?;
    Some(ParsedStableId::Item(generation, index))
}

/// Plugin serving the file-selection scope from a RAM-only snapshot.
pub struct FileSelectionPlugin {
    current: ArcSwap<FileSelectionView>,
    write: Mutex<u64>,
    home: Option<PathBuf>,
    file_actions: bool,
    file_selection: bool,
    buffer: std::sync::OnceLock<Arc<FileBufferState>>,
}

impl FileSelectionPlugin {
    /// Creates an empty file-selection plugin.
    #[must_use]
    pub fn new(
        home: Option<PathBuf>,
        file_actions: bool,
        file_selection: bool,
    ) -> FileSelectionPlugin {
        FileSelectionPlugin {
            current: ArcSwap::from_pointee(FileSelectionView::default()),
            write: Mutex::new(0),
            home: home.or_else(std::env::home_dir),
            file_actions,
            file_selection,
            buffer: std::sync::OnceLock::new(),
        }
    }

    pub(crate) fn attach_buffer(&self, buffer: Arc<FileBufferState>) {
        let _ = self.buffer.set(buffer);
    }

    pub(crate) fn selected_paths(&self) -> Vec<String> {
        let view = self.current.load();
        view.items
            .iter()
            .filter(|item| !item.is_dir)
            .map(|item| item.path.clone())
            .collect()
    }

    /// Replaces the held selection; returns `true` when the list changed (including emptying a
    /// non-empty list) and `false` when already empty and given an empty feed.
    ///
    /// # Errors
    /// Returns [`Error::InvalidArgument`] on invalid paths, flags, duplicates, or count > 1000,
    /// leaving the previously held selection unchanged.
    pub fn set(&self, records: Vec<FileSelectionRecord>) -> Result<bool, Error> {
        validate_records(&records)?;
        let mut generation = crate::sync::lock(&self.write);
        let cur = self.current.load();
        if records.is_empty() && cur.items.is_empty() {
            return Ok(false);
        }
        *generation = generation.saturating_add(1);
        let view = if records.is_empty() {
            FileSelectionView {
                generation: *generation,
                ..FileSelectionView::default()
            }
        } else {
            FileSelectionView::build(*generation, records, self.home.as_deref())
        };
        self.current.store(Arc::new(view));
        Ok(true)
    }

    fn summary_actions(view: &FileSelectionView, out: &mut ActionsOut) {
        if view.items.len() == 1 {
            out.push(COPY_PATH_SUMMARY);
        } else {
            out.push(COPY_PATHS_SUMMARY);
        }
        out.push(FILE_SHOW_INFO);
        let one_plain_folder =
            view.items.len() == 1 && view.items[0].is_dir && !view.items[0].is_package;
        if one_plain_folder {
            out.push(OPEN_IN_TERMINAL);
        }
        if !view.is_current_folder && !view.items.is_empty() {
            out.push(MOVE_TO_TRASH);
        }
    }
}

impl Plugin for FileSelectionPlugin {
    fn id(&self) -> u16 {
        PluginId::FILE_SELECTION
    }

    fn name(&self) -> &'static str {
        "file_selection"
    }

    fn speed(&self) -> Speed {
        Speed::Fast
    }

    fn learns(&self) -> bool {
        false
    }

    fn answers_in(&self, scope: Scope) -> bool {
        scope == Scope::FileSelection
    }

    fn runs_for(&self, scope: Scope, _folded: &FoldedQuery) -> bool {
        scope == Scope::FileSelection
    }

    fn view(&self) -> Arc<dyn PluginView> {
        self.current.load_full()
    }

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        let view = self.current.load();
        let Some(parsed) = parse_stable_id(stable_id) else {
            return Err(Error::NotFound {
                what: "file_selection_item",
            });
        };
        match parsed {
            ParsedStableId::Summary(generation) => {
                if generation != view.generation || view.items.is_empty() {
                    return Err(Error::NotFound {
                        what: "file_selection_item",
                    });
                }
                if pick == Pick::Action4
                    && let Some(buf) = self.buffer.get()
                {
                    let paths: Vec<PathBuf> =
                        view.items.iter().map(|i| PathBuf::from(&i.path)).collect();
                    let summary = buf.add_many(&paths);
                    return Ok(Action::ShowMessage(format!(
                        "Added {} to File Buffer ({} total)",
                        summary.added, summary.total
                    )));
                }
                if pick != Pick::Primary {
                    return Err(Error::InvalidArgument { what: "pick" });
                }
                let joined = view
                    .items
                    .iter()
                    .map(|item| item.path.as_str())
                    .collect::<Vec<_>>()
                    .join(PATH_LIST_LINE_BREAK);
                Ok(Action::CopyText(joined))
            }
            ParsedStableId::Item(generation, index) => {
                if generation != view.generation {
                    return Err(Error::NotFound {
                        what: "file_selection_item",
                    });
                }
                let Some(item) = view.items.get(index) else {
                    return Err(Error::NotFound {
                        what: "file_selection_item",
                    });
                };
                if pick == Pick::Action4
                    && let Some(buf) = self.buffer.get()
                {
                    return Ok(toggle_outcome_action(
                        buf.toggle_path(Path::new(&item.path)),
                    ));
                }
                if !matches!(pick, Pick::Primary | Pick::Alternate) {
                    return Err(Error::InvalidArgument { what: "pick" });
                }
                Ok(if pick == Pick::Alternate {
                    Action::RevealFile(item.path.clone())
                } else {
                    Action::OpenFile(item.path.clone())
                })
            }
        }
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        let view = self.current.load();
        let Some(parsed) = parse_stable_id(stable_id) else {
            return;
        };
        match parsed {
            ParsedStableId::Summary(generation) => {
                if generation != view.generation || view.items.is_empty() {
                    return;
                }
                Self::summary_actions(&view, out);
                if self.buffer.get().is_some() {
                    out.push(ADD_ALL_TO_BUFFER_ACTION);
                }
            }
            ParsedStableId::Item(generation, index) => {
                if generation != view.generation {
                    return;
                }
                let Some(item) = view.items.get(index) else {
                    return;
                };
                let table = if self.file_actions {
                    FILE_EXTENDED_ACTIONS
                } else {
                    FILE_ACTIONS
                };
                file_actions_with_options(
                    table,
                    item.is_dir,
                    item.is_package,
                    Some(&FILE_SHOW_INFO),
                    false,
                    out,
                );
                if let Some(buf) = self.buffer.get() {
                    out.push(if buf.contains(Path::new(&item.path)) {
                        REMOVE_FROM_BUFFER_ACTION
                    } else {
                        ADD_TO_BUFFER_ACTION
                    });
                }
            }
        }
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        if !self.file_selection {
            return;
        }
        let table = if self.file_actions {
            FILE_EXTENDED_ACTIONS
        } else {
            FILE_ACTIONS
        };
        shortcuts_of_actions(table, out);
        if let Some(shortcut) = FILE_SHOW_INFO.shortcut {
            out.push(shortcut);
        }
    }
}

impl PluginView for FileSelectionView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        if self.items.is_empty() {
            return;
        }
        if q.folded.is_empty() {
            let cap = out.capacity();
            if cap == 0 {
                return;
            }
            out.push(Hit {
                plugin: PluginId::FILE_SELECTION,
                slot: SUMMARY_SLOT,
                key_index: NO_KEY,
                key: "",
                tier: Tier::Exact,
                score: u16::MAX,
                title_len: 0,
                pick: f64::NEG_INFINITY,
                frecency: f64::NEG_INFINITY,
                exactness: 0,
            });
            for (slot, _item) in (0_u32..).zip(&self.items).take(cap.saturating_sub(1)) {
                if (slot as usize).is_multiple_of(CHUNK_CHECK) && out.cancelled() {
                    return;
                }
                out.push(Hit {
                    plugin: PluginId::FILE_SELECTION,
                    slot,
                    key_index: NO_KEY,
                    key: "",
                    tier: Tier::Exact,
                    score: u16::MAX
                        .saturating_sub(1)
                        .saturating_sub(u16::try_from(slot).unwrap_or(u16::MAX)),
                    title_len: 0,
                    pick: f64::NEG_INFINITY,
                    frecency: f64::NEG_INFINITY,
                    exactness: 0,
                });
            }
            return;
        }
        search_keys(&self.keys, PluginId::FILE_SELECTION, q, out);
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        _input: &RowInput<'a>,
        _scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        if hit.slot == SUMMARY_SLOT {
            if self.items.is_empty() {
                return None;
            }
            return Some(Row {
                kind: RecordKind::FileSelection,
                title: &self.summary_title,
                subtitle: &self.summary_subtitle,
                icon_key: "",
                accessory: "",
                stable_id: &self.summary_stable_id,
                title_is_key: false,
                arg: "",
            });
        }
        let item = self.items.get(hit.slot as usize)?;
        Some(Row {
            kind: if item.is_dir {
                RecordKind::Dir
            } else {
                RecordKind::File
            },
            title: &item.name,
            subtitle: &item.subtitle,
            icon_key: &item.path,
            accessory: "",
            stable_id: &item.stable_id,
            title_is_key: true,
            arg: "",
        })
    }

    fn slot_of(&self, stable_id: &str) -> Option<u32> {
        match parse_stable_id(stable_id)? {
            ParsedStableId::Summary(generation)
                if generation == self.generation && !self.items.is_empty() =>
            {
                Some(SUMMARY_SLOT)
            }
            ParsedStableId::Item(generation, index)
                if generation == self.generation && index < self.items.len() =>
            {
                u32::try_from(index).ok()
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use flash_search::{Boosts, DefaultMatcher, FoldedQuery, Matcher, Query, Sink};

    use super::{
        FileSelectionPlugin, FileSelectionRecord, PATH_LIST_LINE_BREAK, SUMMARY_NAMES_MAX_CHARS,
    };
    use crate::abi::{
        FILE_SELECTION_FLAG_CURRENT_FOLDER, FILE_SELECTION_FLAG_DIR, FILE_SELECTION_FLAG_PACKAGE,
        FILE_SELECTION_MAX_ITEMS, Pick, RecordKind,
    };
    use crate::action::Action;
    use crate::error::Error;
    use crate::plugin::{Plugin, RowInput, RowScratch};
    use crate::row_actions::{ActionsOut, RowActionKind, RowPlace};

    fn os_path(parts: &[&str]) -> String {
        #[cfg(not(target_os = "windows"))]
        {
            format!("/{}", parts.join("/"))
        }
        #[cfg(target_os = "windows")]
        {
            format!("C:\\{}", parts.join("\\"))
        }
    }

    fn run_query(
        plugin: &FileSelectionPlugin,
        raw: &str,
    ) -> Vec<(RecordKind, String, String, String)> {
        let view = plugin.view();
        let mut folded = FoldedQuery::new();
        folded.set(raw);
        let mut matcher = DefaultMatcher::default();
        matcher.prepare(&folded);
        let mut candidates = Vec::new();
        let boosts = Boosts::default();
        let mut q = Query {
            raw,
            folded: &folded,
            matcher: &mut matcher,
            candidates: &mut candidates,
            chunk: 64,
            boosts: &boosts,
        };
        let mut sink = Sink::new(50);
        view.search(&mut q, &mut sink);
        let hits = sink.finish();
        let input = RowInput {
            raw,
            folded: &folded,
            query_no: 1,
        };
        let mut out = Vec::new();
        for hit in hits {
            let mut scratch = RowScratch::default();
            if let Some(row) = view.row(hit, &input, &mut scratch) {
                out.push((
                    row.kind,
                    row.title.to_owned(),
                    row.subtitle.to_owned(),
                    row.stable_id.to_owned(),
                ));
            }
        }
        out
    }

    fn row_action_kinds(plugin: &FileSelectionPlugin, stable_id: &str) -> Vec<RowActionKind> {
        let mut out = ActionsOut::new(RowPlace::Search, false);
        plugin.row_actions(stable_id, RowPlace::Search, &mut out);
        out.finish().into_iter().map(|a| a.kind).collect()
    }

    #[test]
    fn rows_are_the_summary_then_the_items() {
        let plugin = FileSelectionPlugin::new(None, true, true);
        let p1 = os_path(&["work", "budget.xlsx"]);
        let p2 = os_path(&["work", "notes.md"]);
        assert!(
            plugin
                .set(vec![
                    FileSelectionRecord { path: p1, flags: 0 },
                    FileSelectionRecord { path: p2, flags: 0 },
                ])
                .unwrap()
        );
        let rows = run_query(&plugin, "");
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].0, RecordKind::FileSelection);
        assert_eq!(rows[0].1, "2 Selected Items");
        assert_eq!(rows[0].2, "budget.xlsx, notes.md");
        assert_eq!(rows[1].0, RecordKind::File);
        assert_eq!(rows[1].1, "budget.xlsx");
        assert_eq!(rows[2].0, RecordKind::File);
        assert_eq!(rows[2].1, "notes.md");
    }

    #[test]
    fn the_summary_titles_count_items() {
        let plugin =
            FileSelectionPlugin::new(Some(PathBuf::from(os_path(&["Users", "me"]))), true, true);
        plugin
            .set(vec![FileSelectionRecord {
                path: os_path(&["Users", "me", "one.txt"]),
                flags: 0,
            }])
            .unwrap();
        assert_eq!(run_query(&plugin, "")[0].1, "1 Selected Item");

        plugin
            .set(vec![FileSelectionRecord {
                path: os_path(&["Users", "me", "Desktop"]),
                flags: FILE_SELECTION_FLAG_DIR | FILE_SELECTION_FLAG_CURRENT_FOLDER,
            }])
            .unwrap();
        let rows = run_query(&plugin, "");
        assert_eq!(rows[0].1, "Current Folder");
        let expected_sub = if cfg!(windows) {
            "~\\Desktop"
        } else {
            "~/Desktop"
        };
        assert_eq!(rows[0].2, expected_sub);
    }

    #[test]
    fn the_summary_subtitle_is_cut_at_eighty_chars() {
        let plugin = FileSelectionPlugin::new(None, true, true);
        let records: Vec<_> = (0..10)
            .map(|i| FileSelectionRecord {
                path: os_path(&["dir", &format!("long_file_name_{i:02}.txt")]),
                flags: 0,
            })
            .collect();
        plugin.set(records).unwrap();
        let subtitle = &run_query(&plugin, "")[0].2;
        assert_eq!(subtitle.chars().count(), SUMMARY_NAMES_MAX_CHARS);
        assert!(subtitle.ends_with('\u{2026}'));
    }

    #[test]
    fn a_filter_hides_the_summary() {
        let plugin = FileSelectionPlugin::new(None, true, true);
        plugin
            .set(vec![
                FileSelectionRecord {
                    path: os_path(&["work", "budget.xlsx"]),
                    flags: 0,
                },
                FileSelectionRecord {
                    path: os_path(&["work", "notes.md"]),
                    flags: 0,
                },
            ])
            .unwrap();
        let rows = run_query(&plugin, "budget");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].0, RecordKind::File);
        assert_eq!(rows[0].1, "budget.xlsx");
    }

    #[test]
    fn copy_paths_joins_with_the_os_line_break() {
        let plugin = FileSelectionPlugin::new(None, true, true);
        let p1 = os_path(&["work", "a.txt"]);
        let p2 = os_path(&["work", "b.txt"]);
        plugin
            .set(vec![
                FileSelectionRecord {
                    path: p1.clone(),
                    flags: 0,
                },
                FileSelectionRecord {
                    path: p2.clone(),
                    flags: 0,
                },
            ])
            .unwrap();
        let summary_id = run_query(&plugin, "")[0].3.clone();
        let action = plugin.activate(&summary_id, "", Pick::Primary).unwrap();
        assert_eq!(
            action,
            Action::CopyText(format!("{p1}{PATH_LIST_LINE_BREAK}{p2}"))
        );
    }

    #[test]
    fn item_rows_list_the_file_table_without_exclude() {
        let plugin = FileSelectionPlugin::new(None, true, true);
        plugin
            .set(vec![FileSelectionRecord {
                path: os_path(&["work", "a.txt"]),
                flags: 0,
            }])
            .unwrap();
        let item_id = run_query(&plugin, "")[1].3.clone();
        let kinds = row_action_kinds(&plugin, &item_id);
        assert!(kinds.contains(&RowActionKind::ShowInfo));
        assert!(!kinds.contains(&RowActionKind::ExcludeFromIndex));
    }

    #[test]
    fn open_in_terminal_needs_one_plain_folder() {
        let plugin = FileSelectionPlugin::new(None, true, true);
        // Single plain folder -> includes OpenInTerminal.
        plugin
            .set(vec![FileSelectionRecord {
                path: os_path(&["work", "docs"]),
                flags: FILE_SELECTION_FLAG_DIR,
            }])
            .unwrap();
        let summary_id = run_query(&plugin, "")[0].3.clone();
        assert!(row_action_kinds(&plugin, &summary_id).contains(&RowActionKind::OpenInTerminal));

        // Package folder -> no OpenInTerminal.
        plugin
            .set(vec![FileSelectionRecord {
                path: os_path(&["Applications", "Notes.app"]),
                flags: FILE_SELECTION_FLAG_DIR | FILE_SELECTION_FLAG_PACKAGE,
            }])
            .unwrap();
        let summary_id = run_query(&plugin, "")[0].3.clone();
        assert!(!row_action_kinds(&plugin, &summary_id).contains(&RowActionKind::OpenInTerminal));

        // Two folders -> no OpenInTerminal.
        plugin
            .set(vec![
                FileSelectionRecord {
                    path: os_path(&["work", "d1"]),
                    flags: FILE_SELECTION_FLAG_DIR,
                },
                FileSelectionRecord {
                    path: os_path(&["work", "d2"]),
                    flags: FILE_SELECTION_FLAG_DIR,
                },
            ])
            .unwrap();
        let summary_id = run_query(&plugin, "")[0].3.clone();
        assert!(!row_action_kinds(&plugin, &summary_id).contains(&RowActionKind::OpenInTerminal));
    }

    #[test]
    fn move_to_trash_is_not_offered_on_the_current_folder() {
        let plugin = FileSelectionPlugin::new(None, true, true);
        plugin
            .set(vec![FileSelectionRecord {
                path: os_path(&["work", "docs"]),
                flags: FILE_SELECTION_FLAG_DIR | FILE_SELECTION_FLAG_CURRENT_FOLDER,
            }])
            .unwrap();
        let summary_id = run_query(&plugin, "")[0].3.clone();
        let kinds = row_action_kinds(&plugin, &summary_id);
        assert!(kinds.contains(&RowActionKind::OpenInTerminal));
        assert!(!kinds.contains(&RowActionKind::MoveToTrash));
    }

    #[test]
    fn an_older_generation_is_not_found() {
        let plugin = FileSelectionPlugin::new(None, true, true);
        plugin
            .set(vec![FileSelectionRecord {
                path: os_path(&["work", "a.txt"]),
                flags: 0,
            }])
            .unwrap();
        let old_id = run_query(&plugin, "")[1].3.clone();
        plugin
            .set(vec![FileSelectionRecord {
                path: os_path(&["work", "b.txt"]),
                flags: 0,
            }])
            .unwrap();
        assert!(matches!(
            plugin.activate(&old_id, "", Pick::Primary),
            Err(Error::NotFound { .. })
        ));
        assert_eq!(row_action_kinds(&plugin, &old_id), Vec::new());
    }

    #[test]
    fn the_feed_refuses_invalid_inputs() {
        let plugin = FileSelectionPlugin::new(None, true, true);
        // 1001 records
        let too_many: Vec<_> = (0..=FILE_SELECTION_MAX_ITEMS)
            .map(|i| FileSelectionRecord {
                path: os_path(&["dir", &format!("f{i}")]),
                flags: 0,
            })
            .collect();
        assert!(matches!(
            plugin.set(too_many),
            Err(Error::InvalidArgument { .. })
        ));
        // Relative path
        assert!(matches!(
            plugin.set(vec![FileSelectionRecord {
                path: "relative/file.txt".into(),
                flags: 0,
            }]),
            Err(Error::InvalidArgument { .. })
        ));
        // Duplicate
        let dup = os_path(&["dir", "same.txt"]);
        assert!(matches!(
            plugin.set(vec![
                FileSelectionRecord {
                    path: dup.clone(),
                    flags: 0,
                },
                FileSelectionRecord {
                    path: dup,
                    flags: 0,
                },
            ]),
            Err(Error::InvalidArgument { .. })
        ));
        // Unknown flag
        assert!(matches!(
            plugin.set(vec![FileSelectionRecord {
                path: os_path(&["dir", "a.txt"]),
                flags: 8,
            }]),
            Err(Error::InvalidArgument { .. })
        ));
        // CURRENT_FOLDER with second record
        assert!(matches!(
            plugin.set(vec![
                FileSelectionRecord {
                    path: os_path(&["dir", "a"]),
                    flags: FILE_SELECTION_FLAG_DIR | FILE_SELECTION_FLAG_CURRENT_FOLDER,
                },
                FileSelectionRecord {
                    path: os_path(&["dir", "b"]),
                    flags: FILE_SELECTION_FLAG_DIR,
                },
            ]),
            Err(Error::InvalidArgument { .. })
        ));
    }

    #[test]
    fn an_empty_feed_follows_the_shipped_stale_rule() {
        let plugin = FileSelectionPlugin::new(None, true, true);
        assert!(!plugin.set(Vec::new()).unwrap());
        assert!(
            plugin
                .set(vec![FileSelectionRecord {
                    path: os_path(&["dir", "a.txt"]),
                    flags: 0,
                }])
                .unwrap()
        );
        assert!(plugin.set(Vec::new()).unwrap());
        assert!(!plugin.set(Vec::new()).unwrap());
    }
}
