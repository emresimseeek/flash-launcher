//! Workspaces plugin (`Scope::Workspaces`, `PluginId::WORKSPACES`).

use std::sync::{Arc, Mutex};

use flash_search::{FoldedQuery, Hit, NO_KEY, Query, Sink, Tier};

use super::store::{WorkspaceScene, WorkspaceStore, parse_create_shorthand};
use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch, Speed};
use crate::row_actions::{
    ActionsOut, ENTER, PRIMARY_ENTER, RowAction, RowPlace, Shortcut, ShortcutKey,
};
use crate::sync::lock;

const SCENE_PREFIX: &str = "scene:";
const CREATE_PREFIX: &str = "create:";
const EMPTY_HINT_ID: &str = "hint:empty";

const SCENE_ACTIONS: [RowAction; 4] = [
    RowAction::activate(Pick::Primary, ENTER, "Run Workspace", "Run Workspace"),
    RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Export Workspace JSON",
        "Export JSON",
    ),
    RowAction::activate(
        Pick::Action3,
        Shortcut::primary(ShortcutKey::Letter(b'D'), 0),
        "Duplicate Workspace",
        "Duplicate Workspace",
    ),
    RowAction::activate(
        Pick::Action4,
        Shortcut::primary(ShortcutKey::Backspace, 0),
        "Delete Workspace",
        "Delete Workspace",
    ),
];

const CREATE_ACTION: [RowAction; 1] = [RowAction::activate(
    Pick::Primary,
    ENTER,
    "Create Workspace",
    "Create Workspace",
)];

/// Built-in Workspaces scene launcher plugin (`Scope::Workspaces`).
pub struct WorkspacesPlugin {
    enabled: bool,
    store: Arc<WorkspaceStore>,
}

impl std::fmt::Debug for WorkspacesPlugin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorkspacesPlugin")
            .field("enabled", &self.enabled)
            .field("count", &self.store.snapshot().len())
            .finish_non_exhaustive()
    }
}

impl WorkspacesPlugin {
    /// Creates the Workspaces plugin backed by `store`.
    #[must_use]
    pub fn new(enabled: bool, store: Arc<WorkspaceStore>) -> Self {
        Self { enabled, store }
    }

    /// Returns a handle to the underlying workspace store.
    #[must_use]
    pub fn store(&self) -> &Arc<WorkspaceStore> {
        &self.store
    }
}

impl Plugin for WorkspacesPlugin {
    fn id(&self) -> u16 {
        PluginId::WORKSPACES
    }

    fn name(&self) -> &'static str {
        "workspaces"
    }

    fn speed(&self) -> Speed {
        Speed::Fast
    }

    fn learns(&self) -> bool {
        false
    }

    fn answers_in(&self, scope: Scope) -> bool {
        scope == Scope::Workspaces
    }

    fn runs_for(&self, scope: Scope, _folded: &FoldedQuery) -> bool {
        self.enabled && scope == Scope::Workspaces
    }

    fn view(&self) -> Arc<dyn PluginView> {
        Arc::new(WorkspacesView {
            scenes: self.store.snapshot(),
            cached: Mutex::new(None),
        })
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        let slice: &[RowAction] = if stable_id.starts_with(SCENE_PREFIX) {
            &SCENE_ACTIONS
        } else if stable_id.starts_with(CREATE_PREFIX) {
            &CREATE_ACTION
        } else {
            return;
        };
        for action in slice {
            out.push(action.clone());
        }
    }

    fn shortcuts(&self, _out: &mut Vec<Shortcut>) {}

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        if !self.enabled {
            return Err(Error::NotFound { what: "workspaces" });
        }
        if stable_id == EMPTY_HINT_ID {
            return Ok(Action::SetQuery("new ".to_owned()));
        }
        if let Some(raw_spec) = stable_id.strip_prefix(CREATE_PREFIX) {
            if pick != Pick::Primary {
                return Err(Error::InvalidArgument { what: "pick" });
            }
            return Ok(self.execute_create(raw_spec));
        }
        if let Some(id) = stable_id.strip_prefix(SCENE_PREFIX) {
            return match pick {
                Pick::Primary => Ok(self.execute_run(id)),
                Pick::Alternate => Ok(self.execute_export(id)),
                Pick::Action3 => Ok(self.execute_duplicate(id)),
                Pick::Action4 => Ok(self.execute_delete(id)),
                _ => Err(Error::InvalidArgument { what: "pick" }),
            };
        }
        Err(Error::NotFound {
            what: "workspace_item",
        })
    }
}

impl WorkspacesPlugin {
    fn execute_create(&self, raw_spec: &str) -> Action {
        let Some(spec) = parse_create_shorthand(raw_spec) else {
            return Action::ShowMessage(
                "Type a name, e.g. new Deep Work | https://github.com | layout:Coding | awake"
                    .to_owned(),
            );
        };
        match self.store.create(
            &spec.name,
            spec.apps,
            spec.urls,
            spec.folders,
            spec.window_layout,
            spec.keep_awake,
        ) {
            Ok(scene) => Action::ShowMessage(format!(
                "Created workspace '{}' ({})",
                scene.name,
                scene.summary()
            )),
            Err(err) => Action::ShowMessage(format!("Could not create workspace: {err}")),
        }
    }

    fn execute_run(&self, id: &str) -> Action {
        let Some(scene) = self.store.get(id) else {
            return Action::ShowMessage("Workspace no longer exists".to_owned());
        };
        if scene.step_count() == 0 {
            return Action::ShowMessage(format!(
                "Workspace '{}' has no steps configured",
                scene.name
            ));
        }
        // Single-step scenes dispatch directly to the native action so the launcher executes them immediately.
        if scene.step_count() == 1 {
            if let Some(url) = scene.urls.first() {
                return Action::OpenUrl(url.clone());
            }
            if let Some(folder) = scene.folders.first() {
                return Action::OpenFile(folder.clone());
            }
            if let Some(app) = scene.apps.first() {
                return Action::OpenApp(app.clone());
            }
            if let Some(layout) = &scene.window_layout {
                return Action::WindowLayout(layout.clone());
            }
        }
        // Multi-step scene: summarize the ordered launch plan cleanly in-panel.
        Action::ShowMessage(format!(
            "Running workspace '{}': {}",
            scene.name,
            scene.summary()
        ))
    }

    fn execute_export(&self, id: &str) -> Action {
        match self.store.export_json(id) {
            Ok(json) => Action::CopyText(json),
            Err(err) => Action::ShowMessage(err),
        }
    }

    fn execute_duplicate(&self, id: &str) -> Action {
        match self.store.duplicate(id) {
            Ok(copy) => Action::ShowMessage(format!("Duplicated workspace as '{}'", copy.name)),
            Err(err) => Action::ShowMessage(format!("Could not duplicate workspace: {err}")),
        }
    }

    fn execute_delete(&self, id: &str) -> Action {
        match self.store.delete(id) {
            Ok(removed) => Action::ShowMessage(format!("Deleted workspace '{}'", removed.name)),
            Err(err) => Action::ShowMessage(format!("Could not delete workspace: {err}")),
        }
    }
}

#[derive(Debug, Clone)]
struct RenderedRow {
    stable_id: String,
    title: String,
    subtitle: String,
    accessory: String,
    icon_key: &'static str,
}

#[derive(Debug)]
struct CachedEval {
    raw_query: String,
    rows: Vec<RenderedRow>,
}

struct WorkspacesView {
    scenes: Vec<WorkspaceScene>,
    cached: Mutex<Option<CachedEval>>,
}

impl WorkspacesView {
    fn rows_for(&self, raw_query: &str) -> Vec<RenderedRow> {
        {
            let guard = lock(&self.cached);
            if let Some(cached) = &*guard
                && cached.raw_query == raw_query
            {
                return cached.rows.clone();
            }
        }

        let trimmed = raw_query.trim();
        let lower = trimmed.to_ascii_lowercase();
        let mut rows = Vec::new();

        let explicit_create =
            lower.starts_with("new ") || lower.starts_with("create ") || lower.starts_with("add ");

        if explicit_create && let Some(spec) = parse_create_shorthand(trimmed) {
            let preview = WorkspaceScene {
                id: String::new(),
                name: spec.name.clone(),
                apps: spec.apps,
                urls: spec.urls,
                folders: spec.folders,
                window_layout: spec.window_layout,
                keep_awake: spec.keep_awake,
                updated_at: 0,
            };
            rows.push(RenderedRow {
                stable_id: format!("{CREATE_PREFIX}{trimmed}"),
                title: format!("Create Workspace '{}'", preview.name),
                subtitle: preview.summary(),
                accessory: "New".to_owned(),
                icon_key: "workspaces.open",
            });
        }

        let mut exact_name = false;
        for scene in &self.scenes {
            if !trimmed.is_empty() {
                if scene.name.eq_ignore_ascii_case(trimmed) {
                    exact_name = true;
                }
                if !explicit_create && !scene.search_text().to_ascii_lowercase().contains(&lower) {
                    continue;
                }
                if explicit_create {
                    continue;
                }
            }
            rows.push(RenderedRow {
                stable_id: format!("{SCENE_PREFIX}{}", scene.id),
                title: scene.name.clone(),
                subtitle: scene.summary(),
                accessory: if scene.keep_awake {
                    "Awake".to_owned()
                } else {
                    format!("{} steps", scene.step_count())
                },
                icon_key: "workspaces.open",
            });
        }

        if !explicit_create && !trimmed.is_empty() && !exact_name {
            rows.push(RenderedRow {
                stable_id: format!("{CREATE_PREFIX}{trimmed}"),
                title: format!("Create Workspace '{trimmed}'"),
                subtitle:
                    "Save a new workspace scene (use | for URLs, folders, layout:<name>, awake)"
                        .to_owned(),
                accessory: "New".to_owned(),
                icon_key: "workspaces.open",
            });
        }

        if rows.is_empty() {
            rows.push(RenderedRow {
                stable_id: EMPTY_HINT_ID.to_owned(),
                title: "No workspaces saved yet".to_owned(),
                subtitle: "Type 'new Deep Work | https://github.com | layout:Coding | awake' to create one"
                    .to_owned(),
                accessory: "Create".to_owned(),
                icon_key: "workspaces.open",
            });
        }

        let mut guard = lock(&self.cached);
        *guard = Some(CachedEval {
            raw_query: raw_query.to_owned(),
            rows: rows.clone(),
        });
        rows
    }
}

impl PluginView for WorkspacesView {
    fn search<'v>(&'v self, query: &mut Query<'_>, sink: &mut Sink<'v>) {
        let rows = self.rows_for(query.raw);
        for (idx, row) in rows.iter().enumerate() {
            let Some(slot) = u32::try_from(idx).ok() else {
                break;
            };
            let score = 10_000u16.saturating_sub(u16::try_from(idx).unwrap_or(u16::MAX));
            sink.push(Hit {
                plugin: PluginId::WORKSPACES,
                slot,
                key_index: NO_KEY,
                key: "",
                tier: Tier::Exact,
                score,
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
        let rows = self.rows_for(input.raw);
        let row = rows.get(hit.slot as usize)?;
        scratch.title.clear();
        scratch.title.push_str(&row.title);
        scratch.subtitle.clear();
        scratch.subtitle.push_str(&row.subtitle);
        scratch.icon_key.clear();
        scratch.icon_key.push_str(row.icon_key);
        scratch.accessory.clear();
        scratch.accessory.push_str(&row.accessory);
        scratch.stable_id.clear();
        scratch.stable_id.push_str(&row.stable_id);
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
