//! In-RAM Folder Drill-Down plugin (`Scope::FolderBrowse`, `PluginId::FOLDER_BROWSE`).
//!
//! Navigates the published `flash-index` snapshot strictly in RAM with zero disk probes or cloud
//! materialization. Supports `~/` expansion, typing `<dir>/<filter>`, drilling into subfolders via
//! `Action::SetQuery`, and climbing via the synthetic `..` parent row.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use flash_index::format::PACKAGE;
use flash_index::view::is_dir;
use flash_index::{IndexView, NO_PARENT};
use flash_search::{
    Candidate, DefaultMatcher, FoldedQuery, Hit, Matcher, NO_KEY, Pass, Query, Sink, Tier,
    tier_and_exactness, word_starts_of,
};

use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch, Speed};
use crate::row_actions::{
    ActionsOut, ENTER, PRIMARY_ENTER, RowAction, RowActionKind, RowPlace, Shortcut,
};

use super::actions::{
    ACTIONS as FILE_ACTIONS, EXTENDED_ACTIONS as FILE_EXTENDED_ACTIONS,
    SAVE_AS_QUICKLINK as FILE_SAVE_AS_QUICKLINK, SHOW_INFO as FILE_SHOW_INFO,
    file_actions_with_options,
};
use super::recent::resolve_dir_case_tolerant;
use super::{FilesPlugin, FilesView};

const PARENT_ROW_PREFIX: &str = "..|";
const BROWSE_INSIDE_LABEL: &str = "Browse Inside";
const OPEN_FOLDER_LABEL: &str = "Open Folder";
const GO_UP_ACTIONS: [RowAction; 1] = [RowAction::activate(Pick::Primary, ENTER, "Go Up", "Go Up")];

/// Row action appended to directory rows in Files / `FolderBrowse` when Pack-16A is active.
pub(crate) const BROWSE_INSIDE_ACTION: RowAction =
    RowAction::activate_unkeyed(Pick::Action3, BROWSE_INSIDE_LABEL, BROWSE_INSIDE_LABEL);

/// In-RAM hierarchical folder navigator backed by [`FilesPlugin`].
pub struct FolderBrowsePlugin {
    enabled: bool,
    files: Arc<FilesPlugin>,
}

impl std::fmt::Debug for FolderBrowsePlugin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FolderBrowsePlugin")
            .field("enabled", &self.enabled)
            .finish_non_exhaustive()
    }
}

impl FolderBrowsePlugin {
    /// Creates the folder drill-down plugin sharing `files`'s published snapshots.
    pub fn new(enabled: bool, files: Arc<FilesPlugin>) -> Self {
        Self { enabled, files }
    }
}

impl Plugin for FolderBrowsePlugin {
    fn id(&self) -> u16 {
        PluginId::FOLDER_BROWSE
    }

    fn name(&self) -> &'static str {
        "folder_browse"
    }

    fn speed(&self) -> Speed {
        Speed::Fast
    }

    fn answers_in(&self, scope: Scope) -> bool {
        scope == Scope::FolderBrowse
    }

    fn runs_for(&self, scope: Scope, _folded: &FoldedQuery) -> bool {
        self.enabled && scope == Scope::FolderBrowse
    }

    fn view(&self) -> Arc<dyn PluginView> {
        let shared = self.files.shared();
        let files_view = shared.view.load_full();
        let home = shared.home.clone();
        Arc::new(FolderBrowseView { files_view, home })
    }

    fn learns(&self) -> bool {
        false
    }

    fn row_actions(&self, stable_id: &str, place: RowPlace, out: &mut ActionsOut) {
        if stable_id.starts_with(PARENT_ROW_PREFIX) {
            for a in GO_UP_ACTIONS {
                out.push(a);
            }
            return;
        }
        let view = self.files.shared().view.load();
        let (dir, package) = view.index.resolve(stable_id).map_or((false, false), |id| {
            let flags = view.index.flags(id);
            (is_dir(flags), flags & PACKAGE != 0)
        });
        if !dir || package {
            self.files.row_actions(stable_id, place, out);
            return;
        }
        // In FolderBrowse, Enter on a subfolder drills deeper; Action3 opens it in Finder/Explorer.
        let mut temp = ActionsOut::new(place, false);
        let table = if self.files.features.file_actions() {
            FILE_EXTENDED_ACTIONS
        } else {
            FILE_ACTIONS
        };
        file_actions_with_options(
            table,
            true,
            package,
            self.files
                .features
                .file_selection()
                .then_some(&FILE_SHOW_INFO),
            true,
            &mut temp,
        );
        for action in temp.finish() {
            if action.kind == RowActionKind::Activate && action.pick == Pick::Primary {
                out.push(RowAction::activate(
                    Pick::Primary,
                    ENTER,
                    BROWSE_INSIDE_LABEL,
                    BROWSE_INSIDE_LABEL,
                ));
                out.push(RowAction::activate_unkeyed(
                    Pick::Action3,
                    OPEN_FOLDER_LABEL,
                    OPEN_FOLDER_LABEL,
                ));
            } else if action.kind == RowActionKind::Activate && action.pick == Pick::Alternate {
                out.push(RowAction {
                    shortcut: Some(PRIMARY_ENTER),
                    ..action
                });
            } else {
                out.push(action);
            }
        }
        if let Some(action) = self.files.buffer_row_action(stable_id) {
            out.push(action);
        }
        if self.files.features.text_records() {
            out.push(FILE_SAVE_AS_QUICKLINK);
        }
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        self.files.shortcuts(out);
    }

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        if !self.enabled {
            return Err(Error::NotFound {
                what: "folder_browse",
            });
        }
        if let Some(up_query) = stable_id.strip_prefix(PARENT_ROW_PREFIX) {
            return match pick {
                Pick::Primary => Ok(Action::SetQuery(up_query.to_owned())),
                Pick::Alternate if !up_query.is_empty() => {
                    Ok(Action::RevealFile(trim_trailing_sep(up_query).to_owned()))
                }
                Pick::Alternate => Ok(Action::SetQuery(String::new())),
                _ => Err(Error::InvalidArgument { what: "pick" }),
            };
        }
        let view = self.files.shared().view.load();
        let id = view
            .index
            .resolve(stable_id)
            .filter(|&id| view.index.is_alive(id) && !is_hidden(&view, id))
            .ok_or(Error::NotFound { what: "file" })?;
        let flags = view.index.flags(id);
        let entry_is_dir = is_dir(flags) && flags & PACKAGE == 0;
        match (entry_is_dir, pick) {
            (true, Pick::Primary) => Ok(Action::SetQuery(trailing_slash_path(stable_id))),
            (_, Pick::Alternate) => Ok(Action::RevealFile(stable_id.to_owned())),
            (true, Pick::Action3) | (false, Pick::Primary) => {
                Ok(Action::OpenFile(stable_id.to_owned()))
            }
            (_, Pick::Action4) if self.files.features.pack16_b() => {
                self.files.toggle_buffer_path(stable_id)
            }
            _ => Err(Error::InvalidArgument { what: "pick" }),
        }
    }
}

pub(super) fn trailing_slash_path(path: &str) -> String {
    if path.ends_with('/') || (cfg!(windows) && path.ends_with('\\')) {
        path.to_owned()
    } else if cfg!(windows) && path.contains('\\') {
        format!("{path}\\")
    } else {
        format!("{path}/")
    }
}

fn is_hidden(view: &FilesView, id: u32) -> bool {
    view.hidden_roots != 0 && view.hidden.as_ref().is_some_and(|h| h.contains(id))
}

struct FolderBrowseView {
    files_view: Arc<FilesView>,
    home: Option<PathBuf>,
}

enum BrowseItem {
    Parent,
    Entry { id: u32 },
}

impl FolderBrowseView {
    fn resolve_items(&self, raw: &str, out: &Sink<'_>) -> Vec<BrowseItem> {
        let index = &self.files_view.index;
        if index.is_empty() {
            return Vec::new();
        }
        let trimmed = raw.trim_start();
        if let Some((dir_expr, filter)) = split_path_and_filter(trimmed, self.home.as_deref()) {
            return self.items_under_path(index, &dir_expr, filter, out);
        }
        self.items_at_top(index, trimmed, out)
    }

    fn items_at_top(&self, index: &IndexView, filter: &str, out: &Sink<'_>) -> Vec<BrowseItem> {
        let home_id = self
            .home
            .as_deref()
            .and_then(|h| resolve_dir_case_tolerant(index, h))
            .filter(|&id| {
                index.is_alive(id) && !is_hidden(&self.files_view, id) && is_dir(index.flags(id))
            });

        let mut candidate_ids: Vec<(u32, bool)> = Vec::new();
        if let Some(hid) = home_id {
            for id in index.roots()..index.len() {
                if id.trailing_zeros() >= 11 && out.cancelled() {
                    return Vec::new();
                }
                if index.parent(id) == hid && index.is_alive(id) && !is_hidden(&self.files_view, id)
                {
                    candidate_ids.push((id, is_dir(index.flags(id))));
                }
            }
            for r in 0..index.roots() {
                if r != hid && index.is_alive(r) && !is_hidden(&self.files_view, r) {
                    candidate_ids.push((r, true));
                }
            }
        } else {
            for r in 0..index.roots() {
                if index.is_alive(r) && !is_hidden(&self.files_view, r) {
                    candidate_ids.push((r, true));
                }
            }
        }
        filter_and_sort(index, &candidate_ids, filter)
    }

    fn items_under_path(
        &self,
        index: &IndexView,
        dir_expr: &str,
        filter: &str,
        out: &Sink<'_>,
    ) -> Vec<BrowseItem> {
        if let Some(dir_id) = resolve_dir_case_tolerant(index, Path::new(dir_expr)).filter(|&id| {
            index.is_alive(id) && !is_hidden(&self.files_view, id) && is_dir(index.flags(id))
        }) {
            let mut out_items = Vec::new();
            if filter.is_empty() || "..".contains(filter) {
                out_items.push(BrowseItem::Parent);
            }
            let mut children: Vec<(u32, bool)> = Vec::new();
            for id in index.roots()..index.len() {
                if id.trailing_zeros() >= 11 && out.cancelled() {
                    return Vec::new();
                }
                if index.parent(id) == dir_id
                    && index.is_alive(id)
                    && !is_hidden(&self.files_view, id)
                {
                    children.push((id, is_dir(index.flags(id))));
                }
            }
            out_items.extend(filter_and_sort(index, &children, filter));
            return out_items;
        }
        // Prefix is above any indexed root (e.g. `/`, `C:\`, or `/Users/`): list roots below it.
        let norm_prefix = trim_trailing_sep(dir_expr);
        let prefix_has_sep = norm_prefix.ends_with(['/', '\\']);
        let mut root_candidates: Vec<(u32, bool)> = Vec::new();
        for r in 0..index.roots() {
            if !index.is_alive(r) || is_hidden(&self.files_view, r) {
                continue;
            }
            let r_name = index.name(r);
            let matches_prefix = norm_prefix == "/"
                || r_name.get(..norm_prefix.len()).is_some_and(|head| {
                    head.eq_ignore_ascii_case(norm_prefix)
                        && (prefix_has_sep
                            || r_name
                                .as_bytes()
                                .get(norm_prefix.len())
                                .is_some_and(|&b| b == b'/' || b == b'\\'))
                });
            if matches_prefix {
                root_candidates.push((r, true));
            }
        }
        filter_and_sort(index, &root_candidates, filter)
    }
}

fn split_path_and_filter<'a>(raw: &'a str, home: Option<&Path>) -> Option<(String, &'a str)> {
    if raw == "~" {
        let h = home?;
        return Some((h.to_string_lossy().into_owned(), ""));
    }
    let sep = raw.rfind(['/', '\\'])?;
    let dir_part = &raw[..=sep];
    let filter = &raw[sep + 1..];
    let expanded = if dir_part == "~/" || (cfg!(windows) && dir_part == "~\\") {
        home?.to_string_lossy().into_owned()
    } else if let Some(rest) = dir_part.strip_prefix("~/").or_else(|| {
        if cfg!(windows) {
            dir_part.strip_prefix("~\\")
        } else {
            None
        }
    }) {
        let h = home?;
        let trimmed_rest = rest.trim_end_matches(['/', '\\']);
        if trimmed_rest.is_empty() {
            h.to_string_lossy().into_owned()
        } else {
            h.join(trimmed_rest).to_string_lossy().into_owned()
        }
    } else {
        trim_trailing_sep(dir_part).to_owned()
    };
    Some((expanded, filter))
}

fn trim_trailing_sep(path: &str) -> &str {
    let trimmed = path.trim_end_matches(['/', '\\']);
    if trimmed.is_empty() && path.starts_with('/') {
        return "/";
    }
    let bytes = path.as_bytes();
    if trimmed.len() == 2
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && bytes.get(2).is_some_and(|&b| b == b'/' || b == b'\\')
    {
        return &path[..3];
    }
    trimmed
}

fn filter_and_sort(index: &IndexView, candidates: &[(u32, bool)], filter: &str) -> Vec<BrowseItem> {
    if filter.is_empty() {
        let mut sorted: Vec<(u32, bool)> = candidates.to_vec();
        sorted.sort_unstable_by(|&(a, a_dir), &(b, b_dir)| {
            b_dir
                .cmp(&a_dir)
                .then_with(|| compare_names_az(index.name(a), index.name(b)))
        });
        return sorted
            .into_iter()
            .map(|(id, _)| BrowseItem::Entry { id })
            .collect();
    }

    let mut folded = FoldedQuery::new();
    folded.set(filter);
    let mut matcher = DefaultMatcher::new();
    matcher.prepare(&folded);

    let mut scored: Vec<(u32, bool, Tier, u16)> = Vec::new();
    let mut candidates_buf: Vec<Candidate> = Vec::with_capacity(1);
    for &(id, dir) in candidates {
        let target = index.folded(id).unwrap_or_else(|| index.name(id));
        candidates_buf.clear();
        matcher.match_batch(&[target], 0, Pass::Exact, &mut candidates_buf);
        if let Some(cand) = candidates_buf.first() {
            let (tier, _) = tier_and_exactness(&folded, target, word_starts_of(target));
            scored.push((id, dir, tier, cand.score));
        }
    }
    scored.sort_unstable_by(|a, b| {
        b.2.cmp(&a.2)
            .then_with(|| b.1.cmp(&a.1))
            .then_with(|| b.3.cmp(&a.3))
            .then_with(|| compare_names_az(index.name(a.0), index.name(b.0)))
    });
    scored
        .into_iter()
        .map(|(id, _, _, _)| BrowseItem::Entry { id })
        .collect()
}

fn compare_names_az(a: &str, b: &str) -> std::cmp::Ordering {
    for (ba, bb) in a.bytes().zip(b.bytes()) {
        let c = ba.to_ascii_lowercase().cmp(&bb.to_ascii_lowercase());
        if c != std::cmp::Ordering::Equal {
            return c;
        }
    }
    a.len().cmp(&b.len()).then_with(|| a.cmp(b))
}

pub(crate) fn shorten_home(path: &str, home: Option<&Path>) -> String {
    let Some(home) = home.and_then(Path::to_str) else {
        return path.to_owned();
    };
    let home_trimmed = home.trim_end_matches(['/', '\\']);
    if home_trimmed.is_empty() {
        return path.to_owned();
    }
    if path == home_trimmed {
        return "~".to_owned();
    }
    if let Some(rest) = path.strip_prefix(home_trimmed)
        && (rest.starts_with('/') || rest.starts_with('\\'))
    {
        return format!("~{rest}");
    }
    path.to_owned()
}

impl PluginView for FolderBrowseView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        let items = self.resolve_items(q.raw, out);
        for (idx, item) in items.iter().enumerate() {
            let (slot, title_len) = match item {
                BrowseItem::Parent => (u32::MAX, 2_u16),
                BrowseItem::Entry { id, .. } => (
                    *id,
                    u16::try_from(self.files_view.index.name(*id).len()).unwrap_or(u16::MAX),
                ),
            };
            let idx_u16 = u16::try_from(idx).unwrap_or(u16::MAX);
            out.push(Hit {
                plugin: PluginId::FOLDER_BROWSE,
                slot,
                key_index: NO_KEY,
                key: "",
                tier: Tier::Exact,
                score: u16::MAX.saturating_sub(idx_u16),
                title_len,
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
        let index = &self.files_view.index;
        if hit.slot == u32::MAX {
            let trimmed = input.raw.trim_start();
            let (dir_expr, _) = split_path_and_filter(trimmed, self.home.as_deref())?;
            let dir_id = resolve_dir_case_tolerant(index, Path::new(&dir_expr)).filter(|&id| {
                index.is_alive(id) && !is_hidden(&self.files_view, id) && is_dir(index.flags(id))
            })?;
            let parent_id = index.parent(dir_id);
            let (up_query, subtitle, icon_key) = if index.is_root(dir_id) || parent_id == NO_PARENT
            {
                let mut cur_path = String::new();
                index.path_into(dir_id, &mut cur_path);
                (String::new(), "Indexed Folders".to_owned(), cur_path)
            } else {
                let mut up_path = String::new();
                index.path_into(parent_id, &mut up_path);
                let q = trailing_slash_path(&up_path);
                let sub = shorten_home(&up_path, self.home.as_deref());
                (q, sub, up_path)
            };
            "..".clone_into(&mut scratch.title);
            scratch.subtitle = subtitle;
            "Parent Folder".clone_into(&mut scratch.accessory);
            scratch.stable_id = format!("{PARENT_ROW_PREFIX}{up_query}");
            scratch.icon_key = icon_key;
            return Some(Row {
                kind: RecordKind::Dir,
                title: &scratch.title,
                subtitle: &scratch.subtitle,
                icon_key: &scratch.icon_key,
                accessory: &scratch.accessory,
                stable_id: &scratch.stable_id,
                title_is_key: false,
                arg: "",
            });
        }
        let id = hit.slot;
        if !index.is_alive(id) || is_hidden(&self.files_view, id) {
            return None;
        }
        let dir = is_dir(index.flags(id));
        if !index.path_into(id, &mut scratch.stable_id) {
            return None;
        }
        scratch.icon_key.clone_from(&scratch.stable_id);
        if index.is_root(id) {
            "Indexed Folder".clone_into(&mut scratch.subtitle);
        } else {
            let mut parent_path = String::new();
            index.path_into(index.parent(id), &mut parent_path);
            scratch.subtitle = shorten_home(&parent_path, self.home.as_deref());
        }
        Some(Row {
            kind: if dir {
                RecordKind::Dir
            } else {
                RecordKind::File
            },
            title: index.name(id),
            subtitle: &scratch.subtitle,
            icon_key: &scratch.icon_key,
            accessory: "",
            stable_id: &scratch.stable_id,
            title_is_key: false,
            arg: "",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flash_index::{Base, Builder, Overlay, base_path};
    use flash_search::{Boosts, CHUNK, Matcher};

    fn test_view(
        name: &str,
        roots: &[String],
        build: impl FnOnce(&mut Builder),
    ) -> FolderBrowseView {
        let out = flash_testkit::held("flash-browse-test", name);
        let mut b = Builder::new(roots);
        build(&mut b);
        b.finish(1, 0, 1).write_atomic(&out).unwrap();
        let base = Arc::new(Base::open(&base_path(&out)).unwrap());
        let len = base.len();
        let index = IndexView::new(base, Arc::new(Overlay::new(len)));
        let files = Arc::new(FilesPlugin::new(None, None));
        let files_view = Arc::new(FilesView {
            index,
            search: Arc::clone(&files.shared().search),
            hidden: None,
            hidden_roots: 0,
            app_dirs: [NO_PARENT; 2],
        });
        FolderBrowseView {
            files_view,
            home: None,
        }
    }

    #[test]
    fn trim_trailing_sep_and_windows_drive_root_prefix_listing() {
        assert_eq!(trim_trailing_sep("/"), "/");
        assert_eq!(trim_trailing_sep("///"), "/");
        assert_eq!(trim_trailing_sep("C:\\"), "C:\\");
        assert_eq!(trim_trailing_sep("C:\\\\"), "C:\\");
        assert_eq!(trim_trailing_sep("C:/"), "C:/");
        assert_eq!(trim_trailing_sep("C:\\Users\\"), "C:\\Users");

        let view = test_view(
            "win-roots",
            &["C:\\Users\\Alice".to_owned(), "D:\\Projects".to_owned()],
            |_| {},
        );
        let sink = Sink::new(16);
        let items = view.items_under_path(&view.files_view.index, "C:\\", "", &sink);
        assert_eq!(items.len(), 1);
        match items[0] {
            BrowseItem::Entry { id } => {
                assert_eq!(view.files_view.index.name(id), "C:\\Users\\Alice");
            }
            BrowseItem::Parent => panic!("expected root entry"),
        }
    }

    #[test]
    fn parent_row_alternate_reveal_and_o1_row_lookup() {
        let view = test_view("o1-row", &["/tmp/root".to_owned()], |b| {
            let sub = b.add(0, "sub", flash_index::DIR).unwrap();
            let _file = b.add(sub, "hello.txt", 0).unwrap();
        });

        let raw = "/tmp/root/sub/";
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
            chunk: CHUNK,
            boosts: &boosts,
        };
        let mut sink = Sink::new(16);
        view.search(&mut q, &mut sink);
        let hits = sink.finish();
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].slot, u32::MAX);
        assert_ne!(hits[1].slot, u32::MAX);

        let input = RowInput {
            raw,
            folded: &folded,
            query_no: 1,
        };
        let mut scratch = RowScratch::default();
        let parent_row = view.row(&hits[0], &input, &mut scratch).unwrap();
        assert_eq!(parent_row.title, "..");
        assert_eq!(parent_row.stable_id, "..|/tmp/root/");
        scratch.clear();
        let file_row = view.row(&hits[1], &input, &mut scratch).unwrap();
        assert_eq!(file_row.title, "hello.txt");

        // Parent Alternate reveal preserves "/" and "C:\" roots.
        let files = Arc::new(FilesPlugin::new(None, None));
        let plugin = FolderBrowsePlugin::new(true, files);
        assert!(!plugin.learns());
        assert_eq!(
            plugin.activate("..|/", "", Pick::Alternate).unwrap(),
            Action::RevealFile("/".to_owned())
        );
        assert_eq!(
            plugin.activate("..|C:\\", "", Pick::Alternate).unwrap(),
            Action::RevealFile("C:\\".to_owned())
        );
    }
}
