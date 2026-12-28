//! Local Git Repositories + Branch plugin (`Scope::GitRepos`, `PluginId::GIT_REPOS`,
//! `RecordKind::GitRepo`).
//!
//! Discovers Git repositories from the in-RAM `flash-index` (finding directories marked
//! `GIT_REPO` or `.git` child entries, with ZERO recursive disk walk and ZERO idle CPU/RAM cost)
//! and reads only `.git/HEAD` lazily (bounded <= 512 bytes, with dataless materialization disabled)
//! when `Scope::GitRepos` is open.

use std::collections::HashSet;
use std::fs::File;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use flash_index::qos::with_materialization_off;
use flash_search::{Hit, KeySet, NO_KEY, Query, Sink, Tier, search_source};

use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::action::{Action, is_line_field};
use crate::error::Error;
use crate::plugin::{Plugin, PluginEvent, PluginView, Reply, Row, RowInput, RowScratch, Speed};
use crate::plugins::apps::AppRecord;
use crate::plugins::files::FilesPlugin;
use crate::plugins::files::browse::shorten_home;
use crate::plugins::projects::{
    PresentSource, update_present_from_delta, update_present_from_sync,
};
use crate::plugins::terminals::TerminalResolver;
use crate::row_actions::{ActionsOut, ENTER, PRIMARY_ENTER, RowAction, RowActionKind, RowPlace};
use crate::sync::lock;

const MAX_HEAD_BYTES: usize = 512;
const MAX_REPOS: usize = 512;

#[cfg(target_os = "macos")]
const REVEAL_TITLE: &str = "Reveal in Finder";
#[cfg(target_os = "windows")]
const REVEAL_TITLE: &str = "Reveal in File Explorer";
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
const REVEAL_TITLE: &str = "Show in File Manager";

const COPY_PATH: RowAction = RowAction::other(RowActionKind::CopyPath, None, "Copy Path");
const GIT_ACTIONS: [RowAction; 5] = [
    RowAction::activate(Pick::Primary, ENTER, "Open Repository", "Open Repository"),
    RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Open in Terminal",
        "Open in Terminal",
    ),
    RowAction::activate_unkeyed(Pick::Action3, REVEAL_TITLE, REVEAL_TITLE),
    COPY_PATH,
    RowAction::activate_unkeyed(Pick::Action4, "Copy Branch Name", "Copy Branch Name"),
];

#[derive(Clone)]
struct GitRepoItem {
    name: String,
    path: String,
    subtitle: String,
    branch: String,
}

/// Searchable local Git repositories plugin backed by `flash-index`.
pub struct GitReposPlugin {
    enabled: bool,
    files: Arc<FilesPlugin>,
    terminals: Arc<TerminalResolver>,
    present_editors: Mutex<Vec<PresentSource>>,
    cache: Mutex<Option<Arc<GitReposView>>>,
}

impl std::fmt::Debug for GitReposPlugin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GitReposPlugin")
            .field("enabled", &self.enabled)
            .finish_non_exhaustive()
    }
}

impl GitReposPlugin {
    /// Creates the Git repository finder plugin.
    pub fn new(enabled: bool, files: Arc<FilesPlugin>, terminals: Arc<TerminalResolver>) -> Self {
        Self {
            enabled,
            files,
            terminals,
            present_editors: Mutex::new(Vec::new()),
            cache: Mutex::new(None),
        }
    }

    /// Drops the lazy branch cache on scope exit so branch switches show up on next open.
    pub fn leave_scope(&self) {
        *lock(&self.cache) = None;
    }

    /// Returns a plugin-safe snapshot of discovered Git repositories filtered by `query`,
    /// capped at `limit`, skipping blocked paths and never materializing cloud files.
    #[must_use]
    pub(crate) fn snapshot_for_plugin(
        &self,
        query: &str,
        limit: usize,
    ) -> Vec<flash_plugin_protocol::data_caps::GitRepoInfo> {
        if !self.enabled || limit == 0 {
            return Vec::new();
        }
        let view = {
            let cached = lock(&self.cache).clone();
            cached.unwrap_or_else(|| self.discover_view())
        };
        let blocked = self.files.shared().blocked.load();
        let needle = flash_search::fold(query.trim());
        view.items
            .iter()
            .filter(|item| !blocked.covers(&item.path))
            .filter(|item| {
                needle.is_empty()
                    || flash_search::fold(&item.name).contains(&needle)
                    || flash_search::fold(&item.branch).contains(&needle)
                    || flash_search::fold(&item.subtitle).contains(&needle)
            })
            .take(limit)
            .map(|item| flash_plugin_protocol::data_caps::GitRepoInfo {
                name: item.name.clone(),
                path: item.path.clone(),
                branch: item.branch.clone(),
            })
            .collect()
    }

    fn discover_view(&self) -> Arc<GitReposView> {
        if !self.enabled {
            return Arc::new(GitReposView::empty());
        }
        let shared = self.files.shared();
        let files_view = shared.view.load_full();
        let index = &files_view.index;
        if index.is_empty() {
            return Arc::new(GitReposView::empty());
        }
        let home = shared.home.as_deref();
        let mut seen = HashSet::new();
        let mut repo_paths = Vec::new();
        let mut scratch = String::new();

        for id in 0..index.len() {
            if repo_paths.len() >= MAX_REPOS {
                break;
            }
            if !index.is_alive(id) {
                continue;
            }
            if files_view.hidden_roots != 0
                && files_view.hidden.as_ref().is_some_and(|h| h.contains(id))
            {
                continue;
            }
            let repo_id = if index.is_git_repo(id) {
                Some(id)
            } else if index.name(id) == ".git" && !index.is_root(id) {
                Some(index.parent(id))
            } else {
                None
            };
            let Some(rid) = repo_id else {
                continue;
            };
            if !index.is_alive(rid) {
                continue;
            }
            if !index.path_into(rid, &mut scratch) {
                continue;
            }
            if seen.insert(scratch.clone()) {
                repo_paths.push(scratch.clone());
            }
        }

        let items = with_materialization_off(|| {
            let mut built = Vec::with_capacity(repo_paths.len());
            for path in repo_paths {
                let Some(branch) = read_git_branch(Path::new(&path)) else {
                    continue;
                };
                let name = Path::new(&path)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&path)
                    .to_owned();
                let subtitle = shorten_home(&path, home);
                built.push(GitRepoItem {
                    name,
                    path,
                    subtitle,
                    branch,
                });
            }
            built
        });

        let view = Arc::new(GitReposView::build(items));
        *lock(&self.cache) = Some(Arc::clone(&view));
        view
    }

    fn preferred_editor(&self) -> Option<(crate::plugins::projects::sources::OpenMode, String)> {
        let editors = lock(&self.present_editors);
        let first = editors.first()?;
        let path = first.app_path()?.to_owned();
        Some((first.spec.family.open_mode(), path))
    }
}

struct GitReposView {
    items: Vec<GitRepoItem>,
    keys: KeySet,
}

impl GitReposView {
    fn empty() -> Self {
        Self {
            items: Vec::new(),
            keys: KeySet::builder().build(),
        }
    }

    fn build(mut items: Vec<GitRepoItem>) -> Self {
        items.sort_unstable_by(|a, b| {
            a.name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
                .then_with(|| a.path.cmp(&b.path))
        });
        let mut builder = KeySet::builder();
        for item in &items {
            if item.branch.is_empty() {
                builder.push_item(&item.name, &[item.subtitle.as_str()]);
            } else {
                builder.push_item(&item.name, &[item.subtitle.as_str(), item.branch.as_str()]);
            }
        }
        Self {
            items,
            keys: builder.build(),
        }
    }
}

impl PluginView for GitReposView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        if self.items.is_empty() {
            return;
        }
        if q.folded.is_empty() {
            for (idx, item) in self.items.iter().enumerate() {
                let slot = u32::try_from(idx).unwrap_or(u32::MAX);
                let idx_u16 = u16::try_from(idx).unwrap_or(u16::MAX);
                out.push(Hit {
                    plugin: PluginId::GIT_REPOS,
                    slot,
                    key_index: NO_KEY,
                    key: "",
                    tier: Tier::Exact,
                    score: u16::MAX.saturating_sub(idx_u16),
                    title_len: u16::try_from(item.name.len()).unwrap_or(u16::MAX),
                    pick: f64::NEG_INFINITY,
                    frecency: f64::NEG_INFINITY,
                    exactness: 0,
                });
            }
            return;
        }
        let keys = &self.keys;
        let end = u32::try_from(keys.len_keys()).unwrap_or(u32::MAX);
        search_source(&keys, PluginId::GIT_REPOS, 0..end, q, out);
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        _input: &RowInput<'a>,
        scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        let item = self.items.get(hit.slot as usize)?;
        scratch.subtitle.clone_from(&item.subtitle);
        scratch.accessory.clone_from(&item.branch);
        scratch.stable_id.clone_from(&item.path);
        scratch.icon_key.clone_from(&item.path);
        Some(Row {
            kind: RecordKind::GitRepo,
            title: &item.name,
            subtitle: &scratch.subtitle,
            icon_key: &scratch.icon_key,
            accessory: &scratch.accessory,
            stable_id: &scratch.stable_id,
            title_is_key: hit.key_index == self.keys.title_key(hit.slot),
            arg: &scratch.accessory,
        })
    }

    fn slot_of(&self, stable_id: &str) -> Option<u32> {
        self.items
            .iter()
            .position(|i| i.path == stable_id)
            .and_then(|i| u32::try_from(i).ok())
    }
}

impl Plugin for GitReposPlugin {
    fn id(&self) -> u16 {
        PluginId::GIT_REPOS
    }

    fn name(&self) -> &'static str {
        "git_repos"
    }

    fn speed(&self) -> Speed {
        Speed::Fast
    }

    fn answers_in(&self, scope: Scope) -> bool {
        scope == Scope::GitRepos
    }

    fn runs_for(&self, scope: Scope, _folded: &flash_search::FoldedQuery) -> bool {
        self.enabled && scope == Scope::GitRepos
    }

    fn view(&self) -> Arc<dyn PluginView> {
        if !self.enabled {
            return Arc::new(GitReposView::empty());
        }
        let cached = lock(&self.cache).clone();
        cached.unwrap_or_else(|| self.discover_view())
    }

    fn on_event(&self, event: &PluginEvent<'_>) -> Result<Reply, Error> {
        match event {
            PluginEvent::AppsSync(records) => {
                *lock(&self.present_editors) = update_present_from_sync(records);
            }
            PluginEvent::AppsChanged { added, removed } => {
                let added: Vec<AppRecord> = added.to_vec();
                update_present_from_delta(&mut lock(&self.present_editors), &added, removed);
            }
            _ => {}
        }
        Ok(Reply::None)
    }

    fn row_actions(&self, _stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        for action in GIT_ACTIONS {
            out.push(action);
        }
    }

    fn activate(&self, stable_id: &str, arg: &str, pick: Pick) -> Result<Action, Error> {
        if !self.enabled {
            return Err(Error::NotFound { what: "git_repo" });
        }
        let cached = lock(&self.cache).clone();
        let view = cached.unwrap_or_else(|| self.discover_view());
        let item = view
            .items
            .iter()
            .find(|i| i.path == stable_id)
            .ok_or(Error::NotFound { what: "git_repo" })?;
        match pick {
            Pick::Primary => {
                // The editor payload lists paths one per line, so a path with a line break would
                // open extra paths; such a repo takes the same fallback as having no editor.
                if let Some((mode, editor_app)) = self.preferred_editor()
                    && is_line_field(&editor_app)
                    && is_line_field(&item.path)
                {
                    Ok(Action::OpenInApp(format!(
                        "{}\n{editor_app}\n{}",
                        mode.as_str(),
                        item.path
                    )))
                } else if let Some(action) = self.terminals.open_terminal_at_folder(&item.path) {
                    Ok(action)
                } else {
                    Ok(Action::OpenFile(item.path.clone()))
                }
            }
            Pick::Alternate => Ok(self
                .terminals
                .open_terminal_at_folder(&item.path)
                .unwrap_or_else(|| Action::OpenFile(item.path.clone()))),
            Pick::Action3 => Ok(Action::RevealFile(item.path.clone())),
            Pick::Action4 => {
                let branch = if item.branch.is_empty() {
                    arg
                } else {
                    &item.branch
                };
                Ok(Action::CopyText(branch.to_owned()))
            }
            _ => Err(Error::InvalidArgument { what: "pick" }),
        }
    }
}

/// Reads `<repo>/.git/HEAD` bounded to <= 512 bytes and extracts branch name or 7-char SHA.
pub(crate) fn read_git_branch(repo_root: &Path) -> Option<String> {
    let dot_git = repo_root.join(".git");
    let meta = std::fs::symlink_metadata(&dot_git).ok()?;
    let head_path = if meta.is_dir() {
        dot_git.join("HEAD")
    } else if meta.is_file() {
        let raw_gitdir = read_bounded_head(&dot_git)?;
        let first_line = raw_gitdir.lines().next()?.trim();
        let target = first_line.strip_prefix("gitdir:")?.trim();
        if target.is_empty() {
            return None;
        }
        let resolved = if Path::new(target).is_absolute() {
            PathBuf::from(target)
        } else {
            repo_root.join(target)
        };
        resolved.join("HEAD")
    } else {
        return None;
    };
    let head = read_bounded_head(&head_path)?;
    Some(parse_head_branch(&head))
}

fn read_bounded_head(path: &Path) -> Option<String> {
    let canonical = std::fs::canonicalize(path).ok()?;
    if !std::fs::metadata(&canonical).is_ok_and(|m| m.is_file()) {
        return None;
    }
    let file = File::open(&canonical).ok()?;
    let limit = u64::try_from(MAX_HEAD_BYTES).unwrap_or(u64::MAX);
    let mut buf = Vec::new();
    file.take(limit.saturating_add(1))
        .read_to_end(&mut buf)
        .ok()?;
    if buf.len() > MAX_HEAD_BYTES {
        return None;
    }
    String::from_utf8(buf).ok()
}

/// Parses `.git/HEAD` contents (`ref: refs/heads/<branch>` or 7-char detached SHA).
#[must_use]
pub(crate) fn parse_head_branch(raw: &str) -> String {
    let line = raw.lines().next().unwrap_or("").trim();
    if let Some(rest) = line.strip_prefix("ref:") {
        let r = rest.trim();
        if let Some(branch) = r.strip_prefix("refs/heads/") {
            return branch.to_owned();
        }
        return r.strip_prefix("refs/").unwrap_or(r).to_owned();
    }
    if line.len() >= 7 && line.bytes().take(7).all(|b| b.is_ascii_hexdigit()) {
        return line[..7].to_owned();
    }
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn head_parsing_handles_branches_and_detached_sha() {
        assert_eq!(parse_head_branch("ref: refs/heads/main\n"), "main");
        assert_eq!(
            parse_head_branch("ref: refs/heads/feat/auth\n"),
            "feat/auth"
        );
        assert_eq!(
            parse_head_branch("a1b2c3d4e5f6789012345678901234567890abcd\n"),
            "a1b2c3d"
        );
    }

    #[test]
    fn gitdir_rejects_empty_target_and_uses_first_line_and_regular_files_only() {
        let dir = flash_testkit::Scratch::new("git-repos", "gitdir-edge");
        let empty = dir.path().join("empty");
        std::fs::create_dir_all(&empty).unwrap();
        std::fs::write(empty.join(".git"), "gitdir:   \n").unwrap();
        assert_eq!(read_git_branch(&empty), None);

        let multi = dir.path().join("multi");
        let real_git = dir.path().join("real-git");
        std::fs::create_dir_all(&multi).unwrap();
        std::fs::create_dir_all(&real_git).unwrap();
        std::fs::write(real_git.join("HEAD"), "ref: refs/heads/topic\n").unwrap();
        std::fs::write(
            multi.join(".git"),
            format!("gitdir: {}\nextra: ignored\n", real_git.display()),
        )
        .unwrap();
        assert_eq!(read_git_branch(&multi).as_deref(), Some("topic"));

        let dir_head = dir.path().join("dir-head");
        std::fs::create_dir_all(dir_head.join(".git/HEAD")).unwrap();
        assert_eq!(read_git_branch(&dir_head), None);
    }

    fn plugin_with_repo(path: &str) -> GitReposPlugin {
        let plugin = GitReposPlugin::new(
            true,
            Arc::new(FilesPlugin::new(None, None)),
            Arc::new(TerminalResolver::with_default_installed()),
        );
        *lock(&plugin.cache) = Some(Arc::new(GitReposView::build(vec![GitRepoItem {
            name: "alpha".to_owned(),
            path: path.to_owned(),
            subtitle: "~/alpha".to_owned(),
            branch: "main".to_owned(),
        }])));
        plugin
    }

    fn repo_path(tail: &str) -> String {
        if cfg!(windows) {
            format!(r"C:\src\alpha{tail}")
        } else {
            format!("/src/alpha{tail}")
        }
    }

    #[test]
    fn open_in_terminal_opens_a_plain_repo_folder_in_a_terminal() {
        let path = repo_path("");
        let plugin = plugin_with_repo(&path);
        for pick in [Pick::Primary, Pick::Alternate] {
            let action = plugin.activate(&path, "", pick).unwrap();
            assert!(
                matches!(&action, Action::OpenTerminal(payload) if payload.contains(&path)),
                "{pick:?}: {action:?}"
            );
        }
    }

    #[test]
    fn a_repo_path_with_a_line_break_never_reaches_a_terminal() {
        let path = repo_path("\nrm -rf ~");
        let plugin = plugin_with_repo(&path);
        for pick in [Pick::Primary, Pick::Alternate] {
            assert_eq!(
                plugin.activate(&path, "", pick).unwrap(),
                Action::OpenFile(path.clone()),
                "{pick:?}"
            );
        }
    }

    fn with_editor(plugin: &GitReposPlugin, app: &str) {
        lock(&plugin.present_editors).push(crate::plugins::projects::PresentSource {
            spec: crate::plugins::projects::sources::MACOS_SOURCES[0],
            launch: app.to_owned(),
            reveal_path: app.to_owned(),
            name: "Editor".to_owned(),
        });
    }

    fn editor_app(tail: &str) -> String {
        if cfg!(windows) {
            format!(r"C:\Apps\Editor{tail}.exe")
        } else {
            format!("/Applications/Editor{tail}.app")
        }
    }

    #[test]
    fn primary_opens_a_plain_repo_in_the_editor() {
        let path = repo_path("");
        let plugin = plugin_with_repo(&path);
        with_editor(&plugin, &editor_app(""));
        let action = plugin.activate(&path, "", Pick::Primary).unwrap();
        assert!(
            matches!(&action, Action::OpenInApp(payload) if payload.ends_with(&format!("\n{path}"))),
            "{action:?}"
        );
    }

    #[test]
    fn a_repo_path_with_a_control_character_never_reaches_the_editor() {
        for tail in ["\n/etc", "\r", "\0"] {
            let path = repo_path(tail);
            let plugin = plugin_with_repo(&path);
            with_editor(&plugin, &editor_app(""));
            assert_eq!(
                plugin.activate(&path, "", Pick::Primary).unwrap(),
                Action::OpenFile(path.clone()),
                "{tail:?}"
            );
        }
    }

    #[test]
    fn an_editor_path_with_a_line_break_falls_back_to_the_terminal() {
        let path = repo_path("");
        let plugin = plugin_with_repo(&path);
        with_editor(&plugin, &editor_app("\n/x"));
        let action = plugin.activate(&path, "", Pick::Primary).unwrap();
        assert!(matches!(action, Action::OpenTerminal(_)), "{action:?}");
    }

    #[test]
    fn row_sets_title_is_key_only_on_repo_name_match() {
        use flash_search::{Boosts, CHUNK, DefaultMatcher, FoldedQuery, Matcher};

        let view = GitReposView::build(vec![GitRepoItem {
            name: "alpha".to_owned(),
            path: "/tmp/alpha".to_owned(),
            subtitle: "~/alpha".to_owned(),
            branch: "feat-xyz".to_owned(),
        }]);

        for (raw, expect_title_is_key) in [("feat-xyz", false), ("alpha", true)] {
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
            let mut sink = Sink::new(8);
            view.search(&mut q, &mut sink);
            let hits = sink.finish();
            assert_eq!(hits.len(), 1);
            let input = RowInput {
                raw,
                folded: &folded,
                query_no: 1,
            };
            let mut scratch = RowScratch::default();
            let row = view.row(&hits[0], &input, &mut scratch).unwrap();
            assert_eq!(row.title_is_key, expect_title_is_key, "query={raw}");
        }
    }
}
