//! `Scope::FolderTemplates` plugin implementation.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use flash_search::{FoldedQuery, Hit, NO_KEY, Query, Sink, Tier};

use super::engine::{
    FolderTemplate, ScaffoldPlan, apply_scaffold, default_target_root, format_structure_preview,
    load_all_templates, plan_scaffold, today_utc_date,
};
use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch, Speed};
use crate::row_actions::{ActionsOut, ENTER, PRIMARY_ENTER, RowAction, RowPlace, Shortcut};
use crate::sync::lock;

const CREATE_ID: &str = "tpl:create";
const PREVIEW_PREFIX: &str = "tpl:item:";
const TEMPLATE_PREFIX: &str = "tpl:select:";

const TEMPLATE_ACTIONS: [RowAction; 4] = [
    RowAction::activate(Pick::Primary, ENTER, "Create Project Folder", "Create"),
    RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Copy Structure Preview",
        "Copy Preview",
    ),
    RowAction::activate_unkeyed(Pick::Action3, "Reveal Target Root", "Reveal"),
    RowAction::activate_unkeyed(Pick::Action4, "Copy Path", "Copy Path"),
];

/// Shared state for `FolderTemplatesPlugin` with injectable target root for deterministic tests.
pub struct FolderTemplatesState {
    data_dir: PathBuf,
    target_root_override: Mutex<Option<PathBuf>>,
    last_plan: Mutex<Option<ScaffoldPlan>>,
}

impl std::fmt::Debug for FolderTemplatesState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FolderTemplatesState")
            .finish_non_exhaustive()
    }
}

impl FolderTemplatesState {
    /// Creates state reading custom templates from `data_dir`.
    #[must_use]
    pub fn new(data_dir: PathBuf) -> Self {
        Self {
            data_dir,
            target_root_override: Mutex::new(None),
            last_plan: Mutex::new(None),
        }
    }

    /// Overrides the destination root folder (used by tests).
    pub fn set_target_root_override(&self, root: PathBuf) {
        *lock(&self.target_root_override) = Some(root);
    }

    /// Returns the active destination root directory.
    #[must_use]
    pub fn target_root(&self) -> PathBuf {
        lock(&self.target_root_override)
            .clone()
            .unwrap_or_else(default_target_root)
    }

    /// Loads built-in + custom templates.
    #[must_use]
    pub fn templates(&self) -> Vec<FolderTemplate> {
        load_all_templates(&self.data_dir)
    }

    fn set_last_plan(&self, plan: ScaffoldPlan) {
        *lock(&self.last_plan) = Some(plan);
    }

    fn last_plan(&self) -> Option<ScaffoldPlan> {
        lock(&self.last_plan).clone()
    }
}

/// Built-in plugin exposing Pack-30 #22 Project Folder Template Scaffolder.
pub struct FolderTemplatesPlugin {
    enabled: bool,
    state: Arc<FolderTemplatesState>,
}

impl FolderTemplatesPlugin {
    /// Creates the plugin backed by `state`.
    #[must_use]
    pub fn new(enabled: bool, state: Arc<FolderTemplatesState>) -> Self {
        Self { enabled, state }
    }
}

impl Plugin for FolderTemplatesPlugin {
    fn id(&self) -> u16 {
        PluginId::FOLDER_TEMPLATES
    }

    fn name(&self) -> &'static str {
        "folder_templates"
    }

    fn speed(&self) -> Speed {
        Speed::Fast
    }

    fn learns(&self) -> bool {
        false
    }

    fn answers_in(&self, scope: Scope) -> bool {
        scope == Scope::FolderTemplates
    }

    fn runs_for(&self, scope: Scope, _folded: &FoldedQuery) -> bool {
        self.enabled && scope == Scope::FolderTemplates
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        if stable_id == CREATE_ID
            || stable_id.starts_with(PREVIEW_PREFIX)
            || stable_id.starts_with(TEMPLATE_PREFIX)
        {
            for action in &TEMPLATE_ACTIONS {
                out.push(action.clone());
            }
        }
    }

    fn shortcuts(&self, _out: &mut Vec<Shortcut>) {}

    fn view(&self) -> Arc<dyn PluginView> {
        Arc::new(FolderTemplatesView {
            state: Arc::clone(&self.state),
            cached: Mutex::new(None),
        })
    }

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        if !self.enabled {
            return Err(Error::InvalidArgument {
                what: "folder_templates",
            });
        }
        let target_root = self.state.target_root();
        if pick == Pick::Action3 {
            return Ok(Action::RevealFile(target_root.display().to_string()));
        }
        if pick == Pick::Action4 {
            let path = self
                .state
                .last_plan()
                .map_or(target_root, |p| p.project_dir);
            return Ok(Action::CopyText(path.display().to_string()));
        }

        let plan = if let Some(tpl_id) = stable_id.strip_prefix(TEMPLATE_PREFIX) {
            let templates = self.state.templates();
            let tpl = templates
                .into_iter()
                .find(|t| t.id == tpl_id)
                .ok_or(Error::NotFound {
                    what: "folder_template",
                })?;
            let date = today_utc_date();
            let default_name = format!("{}-{date}", tpl.id);
            plan_scaffold(&tpl, &target_root, &default_name, &date).map_err(|_| {
                Error::InvalidArgument {
                    what: "project_name",
                }
            })?
        } else {
            self.state.last_plan().ok_or(Error::NotFound {
                what: "scaffold_plan",
            })?
        };

        match pick {
            Pick::Primary => {
                if plan.target_exists {
                    return Ok(Action::ShowMessage(format!(
                        "Refused to overwrite existing folder: {}",
                        plan.project_dir.display(),
                    )));
                }
                let created = apply_scaffold(&plan)?;
                Ok(Action::ShowMessage(format!(
                    "Created {} ({} folders, {} files)",
                    created.project_dir.display(),
                    created.folders_created,
                    created.files_created,
                )))
            }
            Pick::Alternate => Ok(Action::CopyText(format_structure_preview(&plan))),
            _ => Err(Error::InvalidArgument { what: "pick" }),
        }
    }
}

#[derive(Clone)]
struct PreparedTemplateRow {
    stable_id: String,
    title: String,
    subtitle: String,
    accessory: String,
}

struct FolderTemplatesView {
    state: Arc<FolderTemplatesState>,
    cached: Mutex<Option<(String, Vec<PreparedTemplateRow>)>>,
}

impl FolderTemplatesView {
    fn rows_for_query(&self, raw: &str) -> Vec<PreparedTemplateRow> {
        {
            let guard = lock(&self.cached);
            if let Some((prev_q, rows)) = guard.as_ref()
                && prev_q == raw
            {
                return rows.clone();
            }
        }
        let rows = self.build_rows(raw.trim());
        *lock(&self.cached) = Some((raw.to_owned(), rows.clone()));
        rows
    }

    fn build_rows(&self, trimmed: &str) -> Vec<PreparedTemplateRow> {
        let templates = self.state.templates();
        let target_root = self.state.target_root();
        let date = today_utc_date();

        if trimmed.is_empty() {
            return templates
                .iter()
                .map(|tpl| PreparedTemplateRow {
                    stable_id: format!("{TEMPLATE_PREFIX}{}", tpl.id),
                    title: tpl.name.clone(),
                    subtitle: format!(
                        "{} · {} folders, {} files (type '<template> <project-name>' to preview)",
                        tpl.description,
                        tpl.folders.len(),
                        tpl.files.len(),
                    ),
                    accessory: "Template".to_owned(),
                })
                .collect();
        }

        // Parse "<template-id-or-keyword> <project-name>" or default to first matching template.
        let (tpl, project_name) = match_template_and_name(&templates, trimmed);
        match plan_scaffold(tpl, &target_root, project_name, &date) {
            Ok(plan) => {
                self.state.set_last_plan(plan.clone());
                let mut rows = Vec::with_capacity(plan.folders.len() + plan.files.len() + 1);
                let header_title = if plan.target_exists {
                    format!("Target Exists (Will Not Overwrite): {}", plan.project_name)
                } else {
                    format!(
                        "Create Project Folder: {} ({})",
                        plan.project_name, plan.template_name
                    )
                };
                rows.push(PreparedTemplateRow {
                    stable_id: CREATE_ID.to_owned(),
                    title: header_title,
                    subtitle: plan.project_dir.display().to_string(),
                    accessory: if plan.target_exists {
                        "Exists".to_owned()
                    } else {
                        "Dry Run".to_owned()
                    },
                });
                for (idx, folder) in plan.folders.iter().enumerate() {
                    rows.push(PreparedTemplateRow {
                        stable_id: format!("{PREVIEW_PREFIX}dir:{idx}"),
                        title: format!("{}/", folder.display()),
                        subtitle: "Subfolder to create".to_owned(),
                        accessory: "DIR".to_owned(),
                    });
                }
                for (idx, (file, _)) in plan.files.iter().enumerate() {
                    rows.push(PreparedTemplateRow {
                        stable_id: format!("{PREVIEW_PREFIX}file:{idx}"),
                        title: file.display().to_string(),
                        subtitle: "Starter file to create".to_owned(),
                        accessory: "FILE".to_owned(),
                    });
                }
                rows
            }
            Err(err) => vec![PreparedTemplateRow {
                stable_id: CREATE_ID.to_owned(),
                title: "Invalid project name".to_owned(),
                subtitle: err,
                accessory: "Blocked".to_owned(),
            }],
        }
    }
}

impl PluginView for FolderTemplatesView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        let rows = self.rows_for_query(q.raw);
        let cap = out.capacity();
        for (idx, row) in rows.iter().take(cap).enumerate() {
            out.push(Hit {
                plugin: PluginId::FOLDER_TEMPLATES,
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
        let rows = self.rows_for_query(input.raw);
        let item = rows.get(hit.slot as usize)?;
        scratch.title.clone_from(&item.title);
        scratch.subtitle.clone_from(&item.subtitle);
        scratch.accessory.clone_from(&item.accessory);
        "files.folder_templates".clone_into(&mut scratch.icon_key);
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

fn match_template_and_name<'a>(
    templates: &'a [FolderTemplate],
    trimmed: &'a str,
) -> (&'a FolderTemplate, &'a str) {
    if let Some((first, rest)) = trimmed.split_once(' ') {
        let needle = first.to_ascii_lowercase();
        let rest_trimmed = rest.trim();
        if !rest_trimmed.is_empty()
            && let Some(found) = templates.iter().find(|t| {
                t.id.to_ascii_lowercase().contains(&needle)
                    || t.name.to_ascii_lowercase().contains(&needle)
            })
        {
            return (found, rest_trimmed);
        }
    }
    (&templates[0], trimmed)
}
