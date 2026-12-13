//! Core entry point for the 30-Second Full Migrator JSON command channel.
//!
//! Privacy invariant: never logs file paths, passphrases, snippet text, URLs, alias names, or
//! hotkey strings — counts and outcomes only.

use serde::Deserialize;
use serde_json::json;
use tracing::info;

use super::{Core, db_dir, named_item_keys};
use crate::backup::write_safety_backup;
use crate::error::Error;
use crate::export::export_backup;
use crate::migrator::apply::{LiveState, MigrationPlan, build_plan};
use crate::migrator::formats::parse_migration_bytes;
use crate::migrator::{
    CategoryInclude, ConflictPolicy, MAX_MIGRATOR_FILE_BYTES, MigratorFormatId, read_bounded_input,
    supported_formats,
};
use crate::plugins::quicklinks::QuicklinkInput;
use crate::plugins::snippets::SnippetInput;

#[derive(Deserialize)]
struct MigratorCommand {
    op: String,
    #[serde(default)]
    format: Option<String>,
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    content: Option<String>,
    #[serde(default)]
    content_base64: Option<String>,
    #[serde(default)]
    passphrase: Option<String>,
    #[serde(default)]
    conflict_policy: Option<String>,
    #[serde(default)]
    include: Option<CategoryInclude>,
}

impl Core {
    /// Executes one JSON-encoded 30-Second Full Migrator command (`formats`, `preview`, or
    /// `apply`) and returns its UTF-8 JSON response.
    pub fn migrator_command_json(&self, cmd_json: &str) -> Result<String, Error> {
        self.refuse_when_closing()?;
        let cmd: MigratorCommand =
            serde_json::from_str(cmd_json).map_err(|_| Error::InvalidArgument {
                what: "migrator command json",
            })?;

        match cmd.op.as_str() {
            "formats" => serialize_json(&json!({
                "ok": true,
                "max_file_bytes": MAX_MIGRATOR_FILE_BYTES,
                "conflict_policies": ["skip", "overwrite", "keep_both"],
                "categories": [
                    "snippets",
                    "quicklinks",
                    "aliases",
                    "hotkeys",
                    "window_layouts"
                ],
                "formats": supported_formats(),
            })),
            "preview" => {
                let plan = self.build_migrator_plan(&cmd)?;
                let report = plan.into_preview_report();
                info!(
                    target: "flash::core",
                    core_id = self.id,
                    op = "preview",
                    format = report.detected_format,
                    snippets = report.counts.snippets,
                    quicklinks = report.counts.quicklinks,
                    aliases = report.counts.aliases,
                    hotkeys = report.counts.hotkeys,
                    window_layouts = report.counts.window_layouts,
                    conflicts = report.conflicts.len(),
                    "migrator preview computed"
                );
                serialize_json(&report)
            }
            "apply" => {
                let plan = self.build_migrator_plan(&cmd)?;
                if plan.needs_passphrase {
                    return Err(Error::InvalidArgument {
                        what: "archive is encrypted; passphrase required",
                    });
                }
                self.execute_migrator_plan(&plan)?;
                let report = plan.into_apply_report();
                info!(
                    target: "flash::core",
                    core_id = self.id,
                    op = "apply",
                    format = report.detected_format,
                    imported_total = report.imported.total(),
                    overwritten_total = report.overwritten.total(),
                    skipped_total = report.skipped.total(),
                    "migrator apply completed"
                );
                serialize_json(&report)
            }
            _ => Err(Error::InvalidArgument {
                what: "migrator op",
            }),
        }
    }

    fn build_migrator_plan(&self, cmd: &MigratorCommand) -> Result<MigrationPlan, Error> {
        let format = MigratorFormatId::parse_opt(cmd.format.as_deref())?;
        let policy = ConflictPolicy::parse_opt(cmd.conflict_policy.as_deref())?;
        let include = cmd.include.unwrap_or_default();
        let (bytes, ext_hint) = read_bounded_input(
            cmd.path.as_deref(),
            cmd.content.as_deref(),
            cmd.content_base64.as_deref(),
        )?;

        let apps_view = self.apps.as_ref().map(|a| a.snapshot());
        let parsed = parse_migration_bytes(
            &bytes,
            format,
            ext_hint.as_deref(),
            cmd.passphrase.as_deref(),
            apps_view.as_deref(),
        )?;

        let snippets_plugin = self.snippets_plugin()?;
        let quicklinks_plugin = self.quicklinks_plugin()?;
        let existing_snippets = snippets_plugin.list();
        let existing_quicklinks = quicklinks_plugin.list();
        let shortcuts_snap = self.shortcuts.snapshot();
        let existing_layouts = self
            .windows_plugin()
            .map_or_default(crate::plugins::windows::WindowsPlugin::layouts);

        let live = LiveState {
            snippets: &existing_snippets,
            expansion_mode: snippets_plugin.current_expansion_mode(),
            quicklinks: &existing_quicklinks,
            shortcuts: &shortcuts_snap,
            window_layouts: &existing_layouts,
        };
        Ok(build_plan(parsed, &live, policy, include, |item_key| {
            self.check_target(item_key).is_ok()
        }))
    }

    fn execute_migrator_plan(&self, plan: &MigrationPlan) -> Result<(), Error> {
        if !plan.has_mutations() {
            return Ok(());
        }

        // Write an automatic pre-migration safety copy before overwriting items or editing config.toml.
        if plan.needs_safety_backup() {
            self.write_pre_migration_safety_backup()?;
        }

        // 1. Snippets: overwrites first (so freed/updated keywords settle before batch adds).
        for upd in &plan.snippet_updates {
            let input = SnippetInput {
                id: upd.id,
                name: &upd.name,
                keyword: &upd.keyword,
                text: &upd.text,
                tags: &upd.tags,
            };
            self.snippet_put(&input)?;
        }
        if !plan.snippet_adds.is_empty() {
            let shortcuts = self.shortcuts.snapshot();
            let settings = self.settings.snapshot();
            let named = named_item_keys(&shortcuts, &settings);
            self.snippets_plugin()?
                .add_batch(plan.snippet_adds.clone(), named, |ops| self.commit(ops))?;
        }

        // 2. Quicklinks: overwrites + adds (preserving `opens_in` and `prefer_existing_tab`).
        for upd in &plan.quicklink_updates {
            let input = QuicklinkInput {
                id: upd.id,
                name: &upd.name,
                link: &upd.link,
                open_with: &upd.open_with,
                tags: &upd.tags,
                opens_in: upd.opens_in,
                prefer_existing_tab: upd.prefer_existing_tab,
            };
            self.quicklink_put(&input)?;
        }
        let has_extended_quicklinks = plan
            .quicklink_adds
            .iter()
            .any(|q| q.opens_in != 0 || q.prefer_existing_tab);
        if !plan.quicklink_adds.is_empty() {
            if has_extended_quicklinks {
                for add in &plan.quicklink_adds {
                    let input = QuicklinkInput {
                        id: 0,
                        name: &add.name,
                        link: &add.link,
                        open_with: &add.open_with,
                        tags: &add.tags,
                        opens_in: add.opens_in,
                        prefer_existing_tab: add.prefer_existing_tab,
                    };
                    self.quicklink_put(&input)?;
                }
            } else {
                let batch: Vec<(String, String, String, String)> = plan
                    .quicklink_adds
                    .iter()
                    .map(|q| {
                        (
                            q.name.clone(),
                            q.link.clone(),
                            q.open_with.clone(),
                            q.tags.clone(),
                        )
                    })
                    .collect();
                let shortcuts = self.shortcuts.snapshot();
                let settings = self.settings.snapshot();
                let named = named_item_keys(&shortcuts, &settings);
                self.quicklinks_plugin()?
                    .add_batch(batch, named, |ops| self.commit(ops))?;
            }
        }

        // 3. Saved window layouts.
        if !plan.layout_saves.is_empty() {
            let windows_plugin = self.windows_plugin()?;
            let shortcuts = self.shortcuts.snapshot();
            let settings = self.settings.snapshot();
            for draft in &plan.layout_saves {
                let named = named_item_keys(&shortcuts, &settings);
                windows_plugin.save_layout(draft, named, |ops| self.commit(ops))?;
            }
        }

        // 4. Atomic batched aliases & hotkeys write to `config.toml` (emits SettingsChanged).
        if !plan.shortcuts.is_empty() {
            self.settings.apply_shortcuts_batch(&plan.shortcuts)?;
        }

        self.search.mark_stale();
        self.dangling.recount();
        Ok(())
    }

    fn write_pre_migration_safety_backup(&self) -> Result<(), Error> {
        let snippets = self.snippets_plugin()?.list();
        let quicklinks = self.quicklinks_plugin()?.list();
        let config_toml = self.settings.read_raw()?;
        let seeds = flash_store::open_reader(&db_dir(&self.data_dir))
            .and_then(|r| r.load_quicklink_seeds())
            .unwrap_or_default();
        let safety = export_backup(
            self.clock.now_ms(),
            config_toml,
            &snippets,
            &quicklinks,
            seeds,
        )?;
        write_safety_backup(&self.data_dir, self.clock.now_ms(), &safety.bytes)
    }
}

fn serialize_json<T: serde::Serialize>(value: &T) -> Result<String, Error> {
    serde_json::to_string(value).map_err(|_| Error::Internal {
        message: "migrator response serialization failed".to_owned(),
    })
}
