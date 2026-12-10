//! Built-in Create Plugin templates scope (`Scope::PluginTemplates`).
//!
//! The typed query is the new plugin's display name rather than a filter. No disk I/O runs during
//! search; folder checks and scaffolding run off the UI thread in `flash_plugin_create`.

use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use flash_plugin_scaffold::{TEMPLATES, find_template, slug};
use flash_search::{FoldedQuery, Hit, NO_KEY, Query, Sink, Tier};

use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginEvent, PluginView, Reply, Row, RowInput, RowScratch};
use crate::plugins::external::config::{PLUGINS_SCHEMA, PluginsConfig};
use crate::sync::lock;

const DEFAULT_SUBDIR_1: &str = "Developer";
const DEFAULT_SUBDIR_2: &str = "Flash Plugins";

#[derive(Clone)]
struct TemplateConfig {
    author: String,
    create_folder: String,
    home_dir: Option<PathBuf>,
}

impl TemplateConfig {
    fn effective_author(&self) -> &str {
        if self.author.is_empty() {
            "local"
        } else {
            &self.author
        }
    }

    fn effective_parent_display(&self) -> String {
        if !self.create_folder.is_empty() {
            return self.create_folder.clone();
        }
        if let Some(home) = &self.home_dir {
            return home
                .join(DEFAULT_SUBDIR_1)
                .join(DEFAULT_SUBDIR_2)
                .to_string_lossy()
                .into_owned();
        }
        format!("~/{DEFAULT_SUBDIR_1}/{DEFAULT_SUBDIR_2}")
    }
}

/// Plugin serving the Create Plugin template list in `Scope::PluginTemplates`.
pub struct PluginTemplatesPlugin {
    enabled: bool,
    config: Mutex<TemplateConfig>,
}

impl PluginTemplatesPlugin {
    /// Creates the templates plugin; active only when `create_plugin` opt-in bit is set.
    #[must_use]
    pub fn new(enabled: bool, home_dir: Option<PathBuf>) -> Self {
        Self {
            enabled,
            config: Mutex::new(TemplateConfig {
                author: String::new(),
                create_folder: String::new(),
                home_dir,
            }),
        }
    }
}

impl Plugin for PluginTemplatesPlugin {
    fn id(&self) -> u16 {
        PluginId::PLUGIN_TEMPLATES
    }

    fn name(&self) -> &'static str {
        "plugin-templates"
    }

    fn scope(&self) -> Scope {
        Scope::PluginTemplates
    }

    fn answers_in(&self, scope: Scope) -> bool {
        self.enabled && scope == Scope::PluginTemplates
    }

    fn runs_for(&self, scope: Scope, _folded: &FoldedQuery) -> bool {
        self.enabled && scope == Scope::PluginTemplates
    }

    fn learns(&self) -> bool {
        false
    }

    fn on_event(&self, event: &PluginEvent<'_>) -> Result<Reply, Error> {
        if let PluginEvent::SettingsChanged { section, values } = event
            && *section == PLUGINS_SCHEMA.section
        {
            let cfg = PluginsConfig::from_table(values);
            let mut guard = lock(&self.config);
            guard.author = cfg.author;
            guard.create_folder = cfg.create_folder;
        }
        Ok(Reply::None)
    }

    fn view(&self) -> Arc<dyn PluginView> {
        let cfg = lock(&self.config).clone();
        Arc::new(TemplatesView { config: cfg })
    }

    fn activate(&self, stable_id: &str, arg: &str, _pick: Pick) -> Result<Action, Error> {
        let spec = find_template(stable_id).ok_or(Error::NotFound {
            what: "plugin template",
        })?;
        let trimmed = arg.trim();
        if trimmed.is_empty() {
            return Err(Error::InvalidArgument {
                what: "Type a name for the plugin first.",
            });
        }
        if slug(trimmed).is_empty() {
            return Err(Error::InvalidArgument {
                what: "Use letters or digits in the name.",
            });
        }
        Ok(Action::CreatePlugin(format!("{}\n{trimmed}", spec.id)))
    }
}

struct TemplatesView {
    config: TemplateConfig,
}

impl PluginView for TemplatesView {
    fn search<'v>(&'v self, _q: &mut Query<'_>, out: &mut Sink<'v>) {
        let cap = out.capacity();
        for (slot, _) in (0_u32..).zip(TEMPLATES.iter()).take(cap) {
            if out.cancelled() {
                return;
            }
            out.push(Hit {
                plugin: PluginId::PLUGIN_TEMPLATES,
                slot,
                key_index: NO_KEY,
                key: "",
                tier: Tier::Exact,
                score: u16::MAX.saturating_sub(u16::try_from(slot).unwrap_or(u16::MAX)),
                title_len: 0,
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
        let spec = TEMPLATES.get(hit.slot as usize)?;
        let trimmed = input.raw.trim();
        if trimmed.is_empty() {
            return Some(Row {
                kind: RecordKind::PluginTemplate,
                title: spec.name,
                subtitle: spec.description,
                icon_key: spec.id,
                accessory: "",
                stable_id: spec.id,
                title_is_key: false,
                arg: "",
            });
        }
        let _ = write!(
            scratch.title,
            "Create \u{201C}{trimmed}\u{201D} from {}",
            spec.name
        );
        let slug_str = slug(trimmed);
        if slug_str.is_empty() {
            scratch.subtitle.push_str(spec.description);
        } else {
            let author = self.config.effective_author();
            let parent = self.config.effective_parent_display();
            let sep = std::path::MAIN_SEPARATOR;
            let _ = write!(
                scratch.subtitle,
                "{author}/{slug_str} \u{00B7} {parent}{sep}{slug_str}"
            );
        }
        Some(Row {
            kind: RecordKind::PluginTemplate,
            title: &scratch.title,
            subtitle: &scratch.subtitle,
            icon_key: spec.id,
            accessory: "",
            stable_id: spec.id,
            title_is_key: false,
            arg: trimmed,
        })
    }

    fn slot_of(&self, stable_id: &str) -> Option<u32> {
        let idx = TEMPLATES.iter().position(|t| t.id == stable_id)?;
        u32::try_from(idx).ok()
    }

    fn item_row<'a>(&'a self, slot: u32, _scratch: &'a mut RowScratch) -> Option<Row<'a>> {
        let spec = TEMPLATES.get(slot as usize)?;
        Some(Row {
            kind: RecordKind::PluginTemplate,
            title: spec.name,
            subtitle: spec.description,
            icon_key: spec.id,
            accessory: "",
            stable_id: spec.id,
            title_is_key: false,
            arg: "",
        })
    }
}
