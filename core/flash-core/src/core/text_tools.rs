//! Text tools 2 and import/export/backup entry points on `Core`.

use std::sync::atomic::Ordering;

use tracing::info;

use super::{Core, db_dir, named_item_keys};
use crate::action::Action;
use crate::backup::{parse_and_validate_backup, write_safety_backup};
use crate::error::Error;
use crate::export::{
    ExportKind, ExportedFile, export_backup, export_quicklinks_json, export_snippets_json,
};
use crate::import::sources::parsed_from_backup;
use crate::import::{
    ImportCounts, ImportFile, ImportPreview, ImportSource, plan_from_parsed, plan_import,
};
use crate::plugins::clipboard::{ClipRecentWindow, RECENT_WINDOWS};
use crate::plugins::quicklinks::{LinkTarget, QuicklinkInput, RenderedQuicklink, link_target};
use crate::plugins::snippets::{ArgumentSpec, SnippetInput, SnippetRenderRequest, template};
use crate::sync::lock;
use crate::writer::WriterHandle;

impl Core {
    /// Adds (`input.id == 0`) or updates (`input.id > 0`) a snippet with optional keyword and tags.
    pub fn snippet_put(&self, input: &SnippetInput<'_>) -> Result<i64, Error> {
        let shortcuts = self.shortcuts.snapshot();
        let settings = self.settings.snapshot();
        let named = named_item_keys(&shortcuts, &settings);
        let fallback = (input.id > 0)
            .then(|| {
                self.snippets_plugin()
                    .ok()
                    .and_then(|p| p.sync_id_of(input.id))
            })
            .flatten();
        let id = self
            .snippets_plugin()?
            .put(*input, named, |ops| self.commit_snippet_ops(ops, fallback))?;
        self.search.mark_stale();
        if input.id == 0 {
            self.dangling.recount();
        }
        Ok(id)
    }

    /// Adds (`input.id == 0`) or updates (`input.id > 0`) a quicklink with URL or path link,
    /// optional Open With app id, and tags.
    pub fn quicklink_put(&self, input: &QuicklinkInput<'_>) -> Result<i64, Error> {
        let shortcuts = self.shortcuts.snapshot();
        let settings = self.settings.snapshot();
        let named = named_item_keys(&shortcuts, &settings);
        let fallback = (input.id > 0)
            .then(|| {
                self.quicklinks_plugin()
                    .ok()
                    .and_then(|p| p.sync_id_of(input.id))
            })
            .flatten();
        let id = self.quicklinks_plugin()?.put(*input, named, |ops| {
            self.commit_quicklink_ops(ops, fallback)
        })?;
        self.search.mark_stale();
        if input.id == 0 {
            self.dangling.recount();
        }
        Ok(id)
    }

    /// Classifies a quicklink template (URL vs path) and returns a sample target for Open With
    /// probing. RAM only; allowed inside the event callback.
    pub fn link_target(&self, template: &str) -> Result<LinkTarget, Error> {
        self.refuse_when_closing_lock_free()?;
        let home = self
            .quicklinks
            .as_ref()
            .and_then(|q| q.home_dir().map(std::path::Path::to_path_buf))
            .unwrap_or_default();
        let (kind, target) = link_target(template, self.text_records_enabled, &home)?;
        Ok(LinkTarget { kind, target })
    }

    /// Returns the `{argument}` declarations of `item_key` (snippet, quicklink, or built-in
    /// command). Empty when the item has no arguments or `arguments` is off. RAM only; allowed
    /// inside the event callback.
    pub fn item_arguments(&self, item_key: &str) -> Result<Vec<ArgumentSpec>, Error> {
        self.refuse_when_closing_lock_free()?;
        let Some((plugin_name, stable_id)) = item_key.split_once(':') else {
            return Err(Error::InvalidArgument { what: "item_key" });
        };
        if !(self.arguments_enabled || (plugin_name == "plugins" && self.plugin_commands_enabled)) {
            return Ok(Vec::new());
        }
        match plugin_name {
            "snippets" => {
                let id = stable_id
                    .parse::<i64>()
                    .map_err(|_| Error::InvalidArgument { what: "item_key" })?;
                self.snippets_plugin()?.item_arguments(id)
            }
            "quicklinks" => {
                let id = stable_id
                    .parse::<i64>()
                    .map_err(|_| Error::InvalidArgument { what: "item_key" })?;
                self.quicklinks_plugin()?.item_arguments(id)
            }
            "commands" => self
                .commands
                .as_ref()
                .ok_or(Error::NotFound { what: "commands" })?
                .item_arguments(stable_id),
            "plugins" if self.plugin_commands_enabled => Ok(self
                .external
                .as_ref()
                .map_or_else(Vec::new, |ext| ext.command_arguments(stable_id))),
            _ => Ok(Vec::new()),
        }
    }

    /// Renders quicklink `id` with `request` (including `argument_values`) into its final URL or
    /// path and optional Open With app id.
    pub fn quicklink_render(
        &self,
        id: i64,
        request: &SnippetRenderRequest<'_>,
    ) -> Result<RenderedQuicklink, Error> {
        self.refuse_when_closing()?;
        let quicklinks = self.quicklinks_plugin()?;
        let snippets = self.snippets_plugin()?;
        let clipboard = self.clipboard_plugin()?;
        let random = self
            .random
            .as_deref()
            .ok_or(Error::InvalidArgument { what: "random_key" })?;
        let read_clip = |offset: usize| clipboard.text_at_offset(offset);
        let lookup_snippet = |name: &str| snippets.snippet_text_by_name(name);
        let read_browser_tab =
            |field: template::BrowserTabField| Ok(self.read_browser_tab_field(field));
        let deps = template::RenderDeps {
            now_ms: self.clock.now_ms(),
            paste_threshold: snippets.paste_threshold(),
            random,
            read_clip: &read_clip,
            lookup_snippet: &lookup_snippet,
            read_browser_tab: &read_browser_tab,
        };
        quicklinks.render(id, request, &deps)
    }

    /// Sets or clears (`""`) the custom title of clipboard entry `id`.
    pub fn clip_set_title(&self, id: &str, title: &str) -> Result<(), Error> {
        self.clipboard_plugin()?.set_title(id, title)
    }

    /// Returns the fixed recent-delete windows for Delete Entries…. RAM only; allowed inside the
    /// event callback.
    pub fn clip_recent_windows(&self) -> Result<&'static [ClipRecentWindow], Error> {
        self.refuse_when_closing_lock_free()?;
        Ok(RECENT_WINDOWS)
    }

    /// Deletes every unpinned clipboard entry last used within the last `within_ms` milliseconds
    /// on the core clock, returning the number of deleted rows.
    pub fn clip_delete_recent(&self, within_ms: i64) -> Result<u64, Error> {
        self.clipboard_plugin()?.delete_recent(within_ms)
    }

    /// Parses and plans an import without writing anything to disk or mutating RAM.
    pub fn import_preview(
        &self,
        source: ImportSource,
        files: &[ImportFile<'_>],
    ) -> Result<ImportPreview, Error> {
        self.refuse_when_closing()?;
        let snippets_plugin = self.snippets_plugin()?;
        let quicklinks_plugin = self.quicklinks_plugin()?;
        let existing_snippets = snippets_plugin.list();
        let existing_quicklinks = quicklinks_plugin.list();
        let apps_view = self.apps.as_ref().map(|a| a.snapshot());
        let plan = plan_import(
            source,
            files,
            &existing_snippets,
            &existing_quicklinks,
            apps_view.as_deref(),
            snippets_plugin.current_expansion_mode(),
        )?;
        Ok(ImportPreview {
            counts: plan.counts,
            items: plan.preview,
        })
    }

    /// Parses, plans, and commits an import in one database transaction per store.
    pub fn import_apply(
        &self,
        source: ImportSource,
        files: &[ImportFile<'_>],
    ) -> Result<ImportPreview, Error> {
        self.refuse_when_closing()?;
        let snippets_plugin = self.snippets_plugin()?;
        let quicklinks_plugin = self.quicklinks_plugin()?;
        let existing_snippets = snippets_plugin.list();
        let existing_quicklinks = quicklinks_plugin.list();
        let apps_view = self.apps.as_ref().map(|a| a.snapshot());
        let plan = plan_import(
            source,
            files,
            &existing_snippets,
            &existing_quicklinks,
            apps_view.as_deref(),
            snippets_plugin.current_expansion_mode(),
        )?;
        self.commit_import_plan(&plan.new_snippets, &plan.new_quicklinks)?;
        info!(
            target: "flash::core",
            core_id = self.id,
            added = plan.counts.added,
            duplicates = plan.counts.duplicates,
            without_keyword = plan.counts.without_keyword,
            invalid = plan.counts.invalid,
            over_cap = plan.counts.over_cap,
            "import applied"
        );
        Ok(ImportPreview {
            counts: plan.counts,
            items: plan.preview,
        })
    }

    /// Exports snippets JSON, quicklinks JSON, or a full Flash backup JSON.
    pub fn export(&self, kind: ExportKind) -> Result<ExportedFile, Error> {
        self.refuse_when_closing()?;
        let snippets = self.snippets_plugin()?.list();
        let quicklinks = self.quicklinks_plugin()?.list();
        match kind {
            ExportKind::SnippetsJson => export_snippets_json(&snippets),
            ExportKind::QuicklinksJson => export_quicklinks_json(&quicklinks),
            ExportKind::Backup => {
                let config_toml = self.settings.read_raw()?;
                let reader = flash_store::open_reader(&db_dir(&self.data_dir))?;
                let seeds = reader.load_quicklink_seeds()?;
                export_backup(
                    self.clock.now_ms(),
                    config_toml,
                    &snippets,
                    &quicklinks,
                    seeds,
                )
            }
        }
    }

    /// Restores a Flash backup JSON. Same-OS backups replace `config.toml`, snippets, quicklinks,
    /// and seed marks after writing a safety copy; cross-OS backups merge snippets and quicklinks
    /// and skip `config.toml` (`config_skipped == 1`).
    pub fn backup_restore(&self, json_bytes: &[u8]) -> Result<ImportCounts, Error> {
        self.refuse_when_closing()?;
        let validated = parse_and_validate_backup(json_bytes)?;
        if !validated.is_same_os {
            return self.restore_cross_os(validated.doc);
        }
        // Validate config.toml before touching disk or the database.
        self.settings.validate_toml(&validated.doc.config_toml)?;

        let snippets_plugin = self.snippets_plugin()?;
        let quicklinks_plugin = self.quicklinks_plugin()?;
        let pre_snippets = snippets_plugin.list();
        let pre_quicklinks = quicklinks_plugin.list();
        let pre_config = self.settings.read_raw()?;
        let reader = flash_store::open_reader(&db_dir(&self.data_dir))?;
        let (pre_snippet_rows, _, _) = reader.load_snippets()?;
        let (pre_quicklink_rows, _, _) = reader.load_quicklinks()?;
        let pre_seeds = reader.load_quicklink_seeds()?;

        let safety = export_backup(
            self.clock.now_ms(),
            pre_config,
            &pre_snippets,
            &pre_quicklinks,
            pre_seeds.clone(),
        )?;
        write_safety_backup(&self.data_dir, self.clock.now_ms(), &safety.bytes)?;

        let writer = self.writer_handle()?;
        let new_snippets = validated.snippets;
        let new_quicklinks = validated.quicklinks;
        let new_seeds = validated.doc.quicklink_seeds;
        let added = u32::try_from(new_snippets.len().saturating_add(new_quicklinks.len()))
            .unwrap_or(u32::MAX);

        writer.restore_backup(new_snippets.clone(), new_quicklinks.clone(), new_seeds)?;
        if let Err(err) = self.settings.replace_raw(&validated.doc.config_toml) {
            // Best-effort rollback of the database rows if replacing config.toml failed,
            // preserving cloud `sync_id` values read directly from SQLite before the restore.
            let _ = writer.restore_backup(pre_snippet_rows, pre_quicklink_rows, pre_seeds);
            return Err(err);
        }

        let next_s_id = new_snippets
            .iter()
            .map(|r| r.id)
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        let next_quicklink_id = new_quicklinks
            .iter()
            .map(|r| r.id)
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        snippets_plugin.load(new_snippets, next_s_id);
        quicklinks_plugin.load(new_quicklinks, next_quicklink_id);
        self.search.mark_stale();
        self.dangling.recount();
        info!(
            target: "flash::core",
            core_id = self.id,
            added,
            config_skipped = 0_u32,
            "backup restored"
        );
        Ok(ImportCounts {
            added,
            ..ImportCounts::default()
        })
    }

    fn restore_cross_os(&self, doc: crate::export::BackupDocument) -> Result<ImportCounts, Error> {
        let snippets_plugin = self.snippets_plugin()?;
        let quicklinks_plugin = self.quicklinks_plugin()?;
        let existing_snippets = snippets_plugin.list();
        let existing_quicklinks = quicklinks_plugin.list();
        let parsed = parsed_from_backup(doc);
        let mut plan = plan_from_parsed(
            parsed,
            &existing_snippets,
            &existing_quicklinks,
            snippets_plugin.current_expansion_mode(),
        )?;
        self.commit_import_plan(&plan.new_snippets, &plan.new_quicklinks)?;
        plan.counts.config_skipped = 1;
        info!(
            target: "flash::core",
            core_id = self.id,
            added = plan.counts.added,
            config_skipped = 1_u32,
            "cross-os backup merged"
        );
        Ok(plan.counts)
    }

    fn commit_import_plan(
        &self,
        new_snippets: &[(String, String, String, String)],
        new_quicklinks: &[(String, String, String, String)],
    ) -> Result<(), Error> {
        if new_snippets.is_empty() && new_quicklinks.is_empty() {
            return Ok(());
        }
        let shortcuts = self.shortcuts.snapshot();
        let settings = self.settings.snapshot();
        if !new_snippets.is_empty() {
            let named = named_item_keys(&shortcuts, &settings);
            self.snippets_plugin()?
                .add_batch(new_snippets.to_vec(), named, |ops| self.commit(ops))?;
        }
        if !new_quicklinks.is_empty() {
            let named = named_item_keys(&shortcuts, &settings);
            self.quicklinks_plugin()?
                .add_batch(new_quicklinks.to_vec(), named, |ops| self.commit(ops))?;
        }
        self.search.mark_stale();
        self.dangling.recount();
        Ok(())
    }

    pub(crate) fn writer_handle(&self) -> Result<WriterHandle, Error> {
        lock(&self.writer)
            .as_ref()
            .map(|(w, _)| w.clone())
            .ok_or(Error::ShuttingDown)
    }

    /// Formats a picked sRGB colour (`0xRRGGBBAA`) into the hex `CopyText` action.
    ///
    /// Thread-safe and allowed inside the event callback; never logs the colour value.
    pub fn color_picked(&self, rgba: u32) -> Result<Action, Error> {
        if self.is_closing.load(Ordering::Acquire) {
            return Err(Error::ShuttingDown);
        }
        if !self.color_picker_enabled {
            return Err(Error::InvalidArgument {
                what: "color_picker",
            });
        }
        let mut hex = String::with_capacity(9);
        crate::devtools::color::format_hex(crate::devtools::color::Rgba8::from_u32(rgba), &mut hex);
        info!(target: "flash::core", core_id = self.id, tool = "color_pick", outcome = "ok", "color picked");
        Ok(Action::CopyText(hex))
    }
}
