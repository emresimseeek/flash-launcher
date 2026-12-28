//! `Scope::Downloads` and `Scope::RecentFiles` backed strictly by the in-RAM file index.
//!
//! Reads only [`FilesShared::view`] and companion mmap timestamps (`flash_index::mtime`): never
//! probes folders directly, never materializes dataless iCloud files, and costs zero idle CPU/RAM.

use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::path::Path;
use std::sync::Arc;

use flash_index::{DIR, IndexView, MAX_DEPTH, NO_PARENT, view::is_dir};
use flash_search::{
    CHUNK, FoldedQuery, Hit, NO_KEY, Pass, Query, Sink, Tier, fold_into, tier_and_exactness,
    word_starts_of,
};

use super::{FilesPlugin, FilesView};
use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch};
use crate::row_actions::{ActionsOut, RowPlace, Shortcut};

/// Maximum rows emitted on an empty browse query in `Scope::Downloads` or `Scope::RecentFiles`.
pub const RECENT_BROWSE_CAP: usize = 200;

const CHECK_CANCEL_EVERY: u32 = 4096;

pub(super) const STATE_UNKNOWN: u8 = 0;
pub(super) const STATE_OUT: u8 = 1;
pub(super) const STATE_IN: u8 = 2;

/// Scoped file plugin for `Scope::Downloads` and `Scope::RecentFiles`.
pub struct RecentFilesPlugin {
    enabled: bool,
    files: Arc<FilesPlugin>,
}

impl RecentFilesPlugin {
    /// Creates a `RecentFilesPlugin` backed by the shared `FilesPlugin` snapshot.
    #[must_use]
    pub fn new(enabled: bool, files: Arc<FilesPlugin>) -> Self {
        Self { enabled, files }
    }
}

impl Plugin for RecentFilesPlugin {
    fn id(&self) -> u16 {
        PluginId::RECENT_FILES
    }

    fn name(&self) -> &'static str {
        "recent_files"
    }

    fn learns(&self) -> bool {
        false
    }

    fn scope(&self) -> Scope {
        Scope::RecentFiles
    }

    fn answers_in(&self, scope: Scope) -> bool {
        matches!(scope, Scope::Downloads | Scope::RecentFiles)
    }

    fn runs_for(&self, scope: Scope, _folded: &FoldedQuery) -> bool {
        self.enabled && self.answers_in(scope) && self.files.entries() > 0
    }

    fn view(&self) -> Arc<dyn PluginView> {
        self.build_view(Scope::RecentFiles)
    }

    fn view_in(
        &self,
        scope: Scope,
        _plugin: &str,
        _clip_kinds: u32,
        _tag: &str,
        _query_no: u64,
    ) -> Arc<dyn PluginView> {
        self.build_view(scope)
    }

    fn row_actions(&self, stable_id: &str, place: RowPlace, out: &mut ActionsOut) {
        self.files.row_actions(stable_id, place, out);
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        self.files.shortcuts(out);
    }

    fn activate(&self, stable_id: &str, arg: &str, pick: Pick) -> Result<Action, Error> {
        self.files.activate(stable_id, arg, pick)
    }
}

impl RecentFilesPlugin {
    fn build_view(&self, scope: Scope) -> Arc<dyn PluginView> {
        let shared = self.files.shared();
        let files_view = shared.view.load_full();
        let home = shared.home.clone();
        Arc::new(RecentFilesView {
            scope,
            files_view,
            home,
        })
    }
}

struct RecentFilesView {
    scope: Scope,
    files_view: Arc<FilesView>,
    home: Option<std::path::PathBuf>,
}

impl RecentFilesView {
    fn downloads_folder_id(&self, index: &IndexView) -> Option<u32> {
        let home = self.home.as_deref()?;
        resolve_dir_case_tolerant(index, &home.join("Downloads"))
    }

    fn build_inclusion_mask(&self, index: &IndexView) -> Option<Vec<u8>> {
        let len = index.len() as usize;
        let roots = index.roots();
        match self.scope {
            Scope::Downloads => {
                let dl_id = self.downloads_folder_id(index)?;
                let mut state = vec![STATE_UNKNOWN; len];
                let max_u32 = u32::try_from(len).unwrap_or(u32::MAX);
                if dl_id < max_u32 {
                    state[dl_id as usize] = STATE_IN;
                }
                for root in 0..roots {
                    if root != dl_id {
                        state[root as usize] = STATE_OUT;
                    }
                }
                for id in roots..index.len() {
                    if id == dl_id {
                        continue;
                    }
                    let _ = resolve_target_membership(index, id, dl_id, &mut state);
                }
                // Never list the Downloads directory itself as a file item inside Downloads.
                if (dl_id as usize) < state.len() {
                    state[dl_id as usize] = STATE_OUT;
                }
                Some(state)
            }
            Scope::RecentFiles => Some(build_non_system_mask(
                index,
                self.files_view.app_dirs,
                self.home.as_deref(),
            )),
            _ => None,
        }
    }

    fn is_eligible(&self, index: &IndexView, mask: &[u8], id: u32) -> bool {
        if mask.get(id as usize).copied() != Some(STATE_IN) {
            return false;
        }
        if self.files_view.hidden_roots != 0
            && self
                .files_view
                .hidden
                .as_ref()
                .is_some_and(|h| h.contains(id))
        {
            return false;
        }
        if !index.is_alive(id) {
            return false;
        }
        let flags = index.flags(id);
        flags & DIR == 0 && !is_dir(flags)
    }
}

pub(super) fn build_non_system_mask(
    index: &IndexView,
    app_dirs: [u32; 2],
    home: Option<&Path>,
) -> Vec<u8> {
    let mut sys_ids = Vec::new();
    for app_dir in app_dirs {
        if app_dir != NO_PARENT {
            sys_ids.push(app_dir);
        }
    }
    let mut push_path = |path: &Path| {
        if let Some(id) = resolve_dir_case_tolerant(index, path)
            && !sys_ids.contains(&id)
        {
            sys_ids.push(id);
        }
    };
    if let Some(home) = home {
        push_path(&home.join("Library"));
        push_path(&home.join("Applications"));
    }
    for sys in [
        "/Applications",
        "/System",
        "/Library",
        "/usr",
        "/bin",
        "/sbin",
        "/private",
        "/opt",
        "C:\\Windows",
        "C:\\Program Files",
        "C:\\Program Files (x86)",
        "C:\\ProgramData",
    ] {
        push_path(Path::new(sys));
    }
    #[cfg(target_os = "linux")]
    for sys in [
        "/lib", "/lib64", "/etc", "/boot", "/efi", "/proc", "/sys", "/run", "/dev", "/var", "/tmp",
        "/root", "/srv",
    ] {
        push_path(Path::new(sys));
    }
    let len = index.len() as usize;
    let roots = index.roots();
    let mut state = vec![STATE_UNKNOWN; len];
    for root in 0..roots {
        state[root as usize] = if sys_ids.contains(&root) {
            STATE_OUT
        } else {
            STATE_IN
        };
    }
    for &sys_id in &sys_ids {
        if let Some(slot) = state.get_mut(sys_id as usize) {
            *slot = STATE_OUT;
        }
    }
    for id in roots..index.len() {
        let _ = resolve_non_system_membership(index, id, &mut state);
    }
    state
}

pub(super) fn resolve_dir_case_tolerant(index: &IndexView, path: &Path) -> Option<u32> {
    let s = path.to_str()?;
    if let Some(id) = index.resolve(s) {
        return Some(id);
    }
    let s_trimmed = s.trim_end_matches(['/', '\\']);
    let mut best: Option<(u32, &str, usize)> = None;
    for r in 0..index.roots() {
        if !index.is_alive(r) {
            continue;
        }
        if let Some((rest, len)) = root_suffix(index.name(r), s_trimmed)
            && best.is_none_or(|(_, _, best_len)| len > best_len)
        {
            best = Some((r, rest, len));
        }
    }
    let (mut at, rest, _) = best?;
    for component in rest.split(['/', '\\']).filter(|c| !c.is_empty()) {
        at = child_case_tolerant(index, at, component)?;
    }
    index.is_alive(at).then_some(at)
}

fn root_suffix<'a>(root_raw: &str, s_trimmed: &'a str) -> Option<(&'a str, usize)> {
    if root_raw.is_empty() {
        return None;
    }
    let root_trimmed = root_raw.trim_end_matches(['/', '\\']);
    if paths_eq_case_tolerant(root_trimmed, s_trimmed) {
        return Some(("", root_trimmed.len()));
    }
    if root_trimmed.is_empty() {
        return s_trimmed.strip_prefix(['/', '\\']).map(|rest| (rest, 0));
    }
    if s_trimmed.len() <= root_trimmed.len() || !s_trimmed.is_char_boundary(root_trimmed.len()) {
        return None;
    }
    let (head, tail) = s_trimmed.split_at(root_trimmed.len());
    if !tail.starts_with(['/', '\\']) || !paths_eq_case_tolerant(head, root_trimmed) {
        return None;
    }
    Some((tail, root_trimmed.len()))
}

fn paths_eq_case_tolerant(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes().zip(b.bytes()).all(|(x, y)| {
            x.eq_ignore_ascii_case(&y) || ((x == b'/' || x == b'\\') && (y == b'/' || y == b'\\'))
        })
}

fn child_case_tolerant(index: &IndexView, parent: u32, component: &str) -> Option<u32> {
    if let Some(id) = index.child(parent, component)
        && index.is_alive(id)
    {
        return Some(id);
    }
    (index.roots()..index.len()).find(|&id| {
        index.parent(id) == parent
            && index.name(id).eq_ignore_ascii_case(component)
            && index.is_alive(id)
    })
}

fn resolve_target_membership(index: &IndexView, id: u32, target_id: u32, state: &mut [u8]) -> u8 {
    let mut chain = [0_u32; MAX_DEPTH + 1];
    let mut depth = 0usize;
    let mut cur = id;
    let decided = loop {
        if let Some(&s) = state.get(cur as usize)
            && s != STATE_UNKNOWN
        {
            break s;
        }
        if cur == target_id {
            break STATE_IN;
        }
        if index.is_root(cur) || depth >= MAX_DEPTH {
            break STATE_OUT;
        }
        chain[depth] = cur;
        depth += 1;
        cur = index.parent(cur);
    };
    for &node in &chain[..depth] {
        if let Some(slot) = state.get_mut(node as usize) {
            *slot = decided;
        }
    }
    decided
}

fn resolve_non_system_membership(index: &IndexView, id: u32, state: &mut [u8]) -> u8 {
    let mut chain = [0_u32; MAX_DEPTH + 1];
    let mut depth = 0usize;
    let mut cur = id;
    let decided = loop {
        if let Some(&s) = state.get(cur as usize)
            && s != STATE_UNKNOWN
        {
            break s;
        }
        if index.is_root(cur) {
            break STATE_IN;
        }
        if depth >= MAX_DEPTH {
            break STATE_OUT;
        }
        chain[depth] = cur;
        depth += 1;
        cur = index.parent(cur);
    };
    for &node in &chain[..depth] {
        if let Some(slot) = state.get_mut(node as usize) {
            *slot = decided;
        }
    }
    decided
}

fn mtime_as_frecency(mtime_ns: i64) -> f64 {
    #[expect(
        clippy::cast_precision_loss,
        reason = "epoch milliseconds stay exact in IEEE 754 f64 for millennia"
    )]
    {
        (mtime_ns / 1_000_000) as f64
    }
}

fn flush_search_batch<'v>(
    index: &'v IndexView,
    ids: &[u32],
    ranges: &[(usize, usize, bool)],
    arena: &str,
    q: &mut Query<'_>,
    out: &mut Sink<'v>,
) {
    let keys: Vec<&str> = ids
        .iter()
        .zip(ranges.iter())
        .map(|(&id, &(start, end, is_index_folded))| {
            if is_index_folded {
                index.folded(id).unwrap_or("")
            } else {
                &arena[start..end]
            }
        })
        .collect();
    q.candidates.clear();
    q.matcher.match_batch(&keys, 0, Pass::Exact, q.candidates);
    for cand in q.candidates.drain(..) {
        if out.cancelled() {
            return;
        }
        let pos = cand.index as usize;
        let Some(&id) = ids.get(pos) else {
            continue;
        };
        let folded_name = keys[pos];
        let (tier, exactness) =
            tier_and_exactness(q.folded, folded_name, word_starts_of(folded_name));
        let name = index.name(id);
        let title_len = u16::try_from(name.len()).unwrap_or(u16::MAX);
        out.push(Hit {
            plugin: PluginId::RECENT_FILES,
            slot: id,
            key_index: NO_KEY,
            key: name,
            tier,
            score: cand.score,
            title_len,
            pick: f64::NEG_INFINITY,
            frecency: mtime_as_frecency(index.mtime(id)),
            exactness,
        });
    }
}

impl PluginView for RecentFilesView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        let index = &self.files_view.index;
        if index.is_empty() {
            return;
        }
        let Some(mask) = self.build_inclusion_mask(index) else {
            return;
        };
        let roots = index.roots();
        let len = index.len();

        if q.folded.is_empty() {
            let mut heap: BinaryHeap<Reverse<(i64, u32)>> =
                BinaryHeap::with_capacity(RECENT_BROWSE_CAP + 1);
            for id in roots..len {
                if id % CHECK_CANCEL_EVERY == 0 && out.cancelled() {
                    return;
                }
                if !self.is_eligible(index, &mask, id) {
                    continue;
                }
                let mtime_ns = index.mtime(id);
                if self.scope == Scope::RecentFiles && mtime_ns <= 0 {
                    continue;
                }
                let key = Reverse((mtime_ns, id));
                if heap.len() < RECENT_BROWSE_CAP {
                    heap.push(key);
                } else if let Some(&min_entry) = heap.peek()
                    && (mtime_ns, id) > min_entry.0
                {
                    heap.pop();
                    heap.push(key);
                }
            }
            let mut items: Vec<(i64, u32)> = heap.into_iter().map(|r| r.0).collect();
            items.sort_unstable_by(|a, b| b.cmp(a));
            let total = items.len();
            for (pos, (_, id)) in items.into_iter().enumerate() {
                if out.cancelled() {
                    return;
                }
                #[expect(
                    clippy::cast_precision_loss,
                    reason = "RECENT_BROWSE_CAP is 200, exact in f64"
                )]
                let frecency = (total - pos) as f64;
                let name = index.name(id);
                let title_len = u16::try_from(name.len()).unwrap_or(u16::MAX);
                out.push(Hit {
                    plugin: PluginId::RECENT_FILES,
                    slot: id,
                    key_index: NO_KEY,
                    key: name,
                    tier: Tier::Exact,
                    score: u16::MAX,
                    title_len,
                    pick: f64::NEG_INFINITY,
                    frecency,
                    exactness: 0,
                });
            }
            return;
        }

        let mut chunk_ids: Vec<u32> = Vec::with_capacity(CHUNK);
        let mut ranges: Vec<(usize, usize, bool)> = Vec::with_capacity(CHUNK);
        let mut arena = String::new();
        for id in roots..len {
            if id % CHECK_CANCEL_EVERY == 0 && out.cancelled() {
                return;
            }
            if !self.is_eligible(index, &mask, id) {
                continue;
            }
            let name = index.name(id);
            if let Some(f) = index.folded(id) {
                if !f.is_empty() {
                    chunk_ids.push(id);
                    ranges.push((0, 0, true));
                }
            } else {
                let start = arena.len();
                let mut tmp = String::new();
                fold_into(name, &mut tmp);
                if !tmp.is_empty() {
                    arena.push_str(&tmp);
                    chunk_ids.push(id);
                    ranges.push((start, arena.len(), false));
                }
            }
            if chunk_ids.len() >= CHUNK {
                flush_search_batch(index, &chunk_ids, &ranges, &arena, q, out);
                chunk_ids.clear();
                ranges.clear();
                arena.clear();
            }
        }
        if !chunk_ids.is_empty() {
            flush_search_batch(index, &chunk_ids, &ranges, &arena, q, out);
        }
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        _input: &RowInput<'a>,
        scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        let id = hit.slot;
        let index = &self.files_view.index;
        if !index.path_into(id, &mut scratch.stable_id) {
            return None;
        }
        let parent = index.parent(id);
        if !index.path_into(parent, &mut scratch.subtitle) {
            return None;
        }
        scratch.icon_key.push_str(&scratch.stable_id);
        let flags = index.flags(id);
        let kind = if is_dir(flags) {
            RecordKind::Dir
        } else {
            RecordKind::File
        };
        Some(Row {
            kind,
            title: index.name(id),
            subtitle: &scratch.subtitle,
            icon_key: &scratch.icon_key,
            accessory: "",
            stable_id: &scratch.stable_id,
            title_is_key: true,
            arg: "",
        })
    }

    fn slot_of(&self, stable_id: &str) -> Option<u32> {
        self.files_view.index.resolve(stable_id)
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::Arc;
    use std::sync::atomic::Ordering;

    use flash_index::{Base, Builder, IndexView, Overlay, base_path};
    use flash_search::{Boosts, CHUNK, FoldedQuery, Matcher, Query, Sink, fold};

    use super::{RECENT_BROWSE_CAP, RecentFilesPlugin, resolve_dir_case_tolerant};
    use crate::abi::{Pick, PluginId, RecordKind, Scope};
    use crate::action::Action;
    use crate::plugin::{Plugin, RowInput, RowScratch};
    use crate::plugins::files::FilesPlugin;
    use crate::row_actions::{ActionsOut, RowActionKind, RowPlace};

    fn build_files_plugin(home: &Path, entries: &[(&str, i64)]) -> Arc<FilesPlugin> {
        let out = flash_testkit::held("flash-recent-files", "idx");
        let home_str = home.to_str().unwrap().to_owned();
        let mut builder = Builder::new(&[home_str, "/System".to_owned()]);
        let home_id = 0_u32;
        let sys_id = 1_u32;
        let _ = builder.add_with_mtime(sys_id, "kernel.plist", 0, 9_999_000_000_000);
        let mut dirs: std::collections::HashMap<String, u32> = std::collections::HashMap::new();
        for (rel, mtime_ns) in entries {
            let mut parent = home_id;
            let parts: Vec<&str> = rel.split('/').collect();
            for dir in &parts[..parts.len() - 1] {
                let key = format!("{parent}/{dir}");
                parent = *dirs
                    .entry(key)
                    .or_insert_with(|| builder.add(parent, dir, flash_index::DIR).unwrap());
            }
            let name = parts[parts.len() - 1];
            builder.add_with_mtime(parent, name, 0, *mtime_ns).unwrap();
        }
        builder.finish(1, 0, 1).write_atomic(&out).unwrap();
        let base = Arc::new(Base::open(&base_path(&out)).unwrap());
        let len = base.len();
        let index = IndexView::new(base, Arc::new(Overlay::new(len)));
        let files = Arc::new(FilesPlugin::new(None, Some(home.to_path_buf())));
        let view = Arc::new(crate::plugins::files::FilesView {
            index,
            search: Arc::clone(&files.shared().search),
            app_dirs: [flash_index::NO_PARENT; 2],
            hidden_roots: 0,
            hidden: None,
        });
        files.shared().view.store(view);
        files
            .shared()
            .entries
            .store(u64::from(len), Ordering::Release);
        files
    }

    fn search_scope(
        plugin: &RecentFilesPlugin,
        scope: Scope,
        raw: &str,
    ) -> Vec<(String, String, RecordKind)> {
        let view = plugin.view_in(scope, "", 0, "", 1);
        let mut folded = FoldedQuery::new();
        folded.set(&fold(raw));
        assert!(plugin.runs_for(scope, &folded));
        let mut matcher = flash_search::DefaultMatcher::default();
        if !folded.is_empty() {
            matcher.prepare(&folded);
        }
        let mut candidates = Vec::new();
        let mut query = Query {
            raw,
            folded: &folded,
            matcher: &mut matcher,
            candidates: &mut candidates,
            chunk: CHUNK,
            boosts: Boosts::EMPTY,
        };
        let mut sink = Sink::new(300);
        view.search(&mut query, &mut sink);
        let hits = sink.finish().to_vec();
        let input = RowInput {
            raw,
            folded: &folded,
            query_no: 1,
        };
        let mut scratch = RowScratch::default();
        hits.into_iter()
            .filter_map(|hit| {
                scratch.clear();
                view.row(&hit, &input, &mut scratch)
                    .map(|r| (r.title.to_owned(), r.stable_id.to_owned(), r.kind))
            })
            .collect()
    }

    #[test]
    fn downloads_sorts_newest_first_caps_at_200_and_excludes_other_folders() {
        let home = flash_testkit::held("flash-recent-dl", "home");
        let mut entries: Vec<(String, i64)> = Vec::new();
        for i in 0..210 {
            entries.push((
                format!("Downloads/item_{i:03}.pdf"),
                (i + 1) * 1_000_000_000,
            ));
        }
        entries.push(("Documents/other.txt".to_owned(), 999_000_000_000));
        let refs: Vec<(&str, i64)> = entries.iter().map(|(s, m)| (s.as_str(), *m)).collect();
        let files = build_files_plugin(&home, &refs);
        let plugin = RecentFilesPlugin::new(true, files);

        assert_eq!(plugin.id(), PluginId::RECENT_FILES);
        let browse = search_scope(&plugin, Scope::Downloads, "");
        assert_eq!(browse.len(), RECENT_BROWSE_CAP);
        assert_eq!(browse[0].0, "item_209.pdf");
        assert_eq!(browse[1].0, "item_208.pdf");
        assert!(!browse.iter().any(|(t, _, _)| t == "other.txt"));

        // Fuzzy query inside Downloads finds oldest item outside the 200 browse slice!
        let filtered = search_scope(&plugin, Scope::Downloads, "item_000");
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].0, "item_000.pdf");
        assert_eq!(filtered[0].2, RecordKind::File);

        // Full file actions & open/reveal parity.
        assert_eq!(
            plugin.activate(&filtered[0].1, "", Pick::Primary).unwrap(),
            Action::OpenFile(filtered[0].1.clone())
        );
        assert_eq!(
            plugin
                .activate(&filtered[0].1, "", Pick::Alternate)
                .unwrap(),
            Action::RevealFile(filtered[0].1.clone())
        );
        let mut actions = ActionsOut::new(RowPlace::Search, false);
        plugin.row_actions(&filtered[0].1, RowPlace::Search, &mut actions);
        assert!(
            actions
                .finish()
                .iter()
                .any(|a| a.kind == RowActionKind::CopyPath)
        );
    }

    #[test]
    fn recent_files_spans_user_folders_excludes_system_and_respects_flag() {
        let home = flash_testkit::held("flash-recent-all", "home");
        let entries = [
            ("Downloads/a.zip", 1_000_000_000_i64),
            ("Documents/b.md", 5_000_000_000_i64),
            ("Library/Caches/cache.db", 9_000_000_000_i64),
            ("Desktop/c.png", 3_000_000_000_i64),
        ];
        let files = build_files_plugin(&home, &entries);

        let off = RecentFilesPlugin::new(false, Arc::clone(&files));
        let empty = FoldedQuery::new();
        assert!(!off.runs_for(Scope::RecentFiles, &empty));
        assert!(!off.runs_for(Scope::Downloads, &empty));

        let on = RecentFilesPlugin::new(true, files);
        let rows = search_scope(&on, Scope::RecentFiles, "");
        let titles: Vec<&str> = rows.iter().map(|(t, _, _)| t.as_str()).collect();
        assert_eq!(titles, vec!["b.md", "c.png", "a.zip"]);
    }

    fn plugin_with_roots(
        home: &Path,
        roots: &[String],
        build_entries: impl FnOnce(&mut Builder),
    ) -> (IndexView, Arc<FilesPlugin>) {
        let out = flash_testkit::held("flash-recent-roots", "idx");
        let mut builder = Builder::new(roots);
        build_entries(&mut builder);
        builder.finish(1, 0, 1).write_atomic(&out).unwrap();
        let base = Arc::new(Base::open(&base_path(&out)).unwrap());
        let len = base.len();
        let index = IndexView::new(base, Arc::new(Overlay::new(len)));
        let files = Arc::new(FilesPlugin::new(None, Some(home.to_path_buf())));
        let view = Arc::new(crate::plugins::files::FilesView {
            index: index.clone(),
            search: Arc::clone(&files.shared().search),
            app_dirs: [flash_index::NO_PARENT; 2],
            hidden_roots: 0,
            hidden: None,
        });
        files.shared().view.store(view);
        files
            .shared()
            .entries
            .store(u64::from(len), Ordering::Release);
        (index, files)
    }

    #[test]
    fn downloads_and_recent_resolve_case_mismatched_roots() {
        let home = flash_testkit::held("flash-recent-case", "home");
        let dl_root = home.join("downloads").to_str().unwrap().to_owned();
        let lib_root = home.join("library").to_str().unwrap().to_owned();
        let docs_root = home.join("Documents").to_str().unwrap().to_owned();
        let (_index, files) = plugin_with_roots(&home, &[dl_root, lib_root, docs_root], |b| {
            b.add_with_mtime(0, "latest.pdf", 0, 5_000_000_000).unwrap();
            b.add_with_mtime(1, "cache.db", 0, 99_000_000_000).unwrap();
            b.add_with_mtime(2, "notes.md", 0, 10_000_000_000).unwrap();
        });
        let plugin = RecentFilesPlugin::new(true, files);

        let dl_rows = search_scope(&plugin, Scope::Downloads, "");
        let dl_titles: Vec<&str> = dl_rows.iter().map(|(t, _, _)| t.as_str()).collect();
        assert_eq!(dl_titles, vec!["latest.pdf"]);

        let recent_rows = search_scope(&plugin, Scope::RecentFiles, "");
        let recent_titles: Vec<&str> = recent_rows.iter().map(|(t, _, _)| t.as_str()).collect();
        assert_eq!(recent_titles, vec!["notes.md", "latest.pdf"]);
    }

    fn chain_names(index: &IndexView, mut id: u32) -> Vec<&str> {
        let mut names = Vec::new();
        loop {
            names.push(index.name(id));
            if index.is_root(id) {
                break;
            }
            id = index.parent(id);
        }
        names.reverse();
        names
    }

    #[test]
    fn resolve_dir_case_tolerant_handles_case_mismatched_root_and_child_paths() {
        let home = flash_testkit::held("flash-recent-win-case", "home");
        let (index, _) = plugin_with_roots(
            &home,
            &[
                "C:\\Users\\Alice".to_owned(),
                "c:\\windows".to_owned(),
                "D:\\Downloads".to_owned(),
            ],
            |b| {
                let _ = b.add(0, "downloads", flash_index::DIR).unwrap();
                let lib_id = b.add(0, "library", flash_index::DIR).unwrap();
                let _ = b.add(lib_id, "caches", flash_index::DIR).unwrap();
                let _ = b.add(1, "System32", flash_index::DIR).unwrap();
            },
        );

        assert_eq!(
            resolve_dir_case_tolerant(&index, Path::new("C:\\Windows")),
            Some(1)
        );
        let sys32 = resolve_dir_case_tolerant(&index, Path::new("c:\\windows\\system32")).unwrap();
        assert_eq!(chain_names(&index, sys32), ["c:\\windows", "System32"]);

        let dl =
            resolve_dir_case_tolerant(&index, Path::new("c:\\users\\alice\\Downloads")).unwrap();
        assert_eq!(chain_names(&index, dl), ["C:\\Users\\Alice", "downloads"]);

        let caches =
            resolve_dir_case_tolerant(&index, Path::new("C:\\USERS\\ALICE\\Library\\Caches"))
                .unwrap();
        assert_eq!(
            chain_names(&index, caches),
            ["C:\\Users\\Alice", "library", "caches"]
        );

        assert_eq!(
            resolve_dir_case_tolerant(&index, Path::new("d:\\downloads\\")),
            Some(2)
        );
        assert_eq!(
            resolve_dir_case_tolerant(&index, Path::new("C:\\Users\\Alice_Other\\Downloads")),
            None
        );
    }
}
