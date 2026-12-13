//! Encrypted backup payload assembly/restore and BYO-Folder sync dataset assembly/apply on [`Core`].

use std::collections::{BTreeMap, HashSet};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use flash_plugin_host::SecretString;
use flash_store::{FlashNoteRow, FlashTaskRow, QuicklinkRow, SnippetRow};
use ring::rand::{SecureRandom, SystemRandom};
use serde_json::{Value as JsonValue, json};

use crate::ai::commands::AiCommandItem;
use crate::backup::write_safety_backup;
use crate::byo_sync::{
    ByoDataset, ByoQuicklinkItem, ByoSnippetItem, list_conflicts, resolve_conflict,
    sync_folder_once, validate_sync_folder,
};
use crate::encrypted_backup::{
    BackupAiCommand, BackupMetaCounts, BackupNote, BackupPreviewSummary, BackupTask,
    EncryptedBackupPayload, MAX_ENCRYPTED_BACKUP_BYTES, list_backups, load_saved_passphrase,
    open_backup_json, seal_backup_json, write_backup_atomic,
};
use crate::error::Error;
use crate::export::{BackupQuicklink, BackupSnippet, current_os_tag, export_backup};
use crate::plugins::quicklinks::QuicklinkInput;
use crate::plugins::snippets::SnippetInput;
use crate::settings::{BackupSettings, ByoSyncSettings, SyncRule, fragment, is_default_value};
use crate::sync_engine::ids::{next_record_id, seed_quicklink_id};

use super::studio::{require_str, to_json};
use super::{Core, db_dir, named_item_keys};

impl Core {
    pub(super) fn op_backup_now(&self, val: &JsonValue) -> Result<String, Error> {
        let cfg = BackupSettings::from_snapshot(&self.settings.snapshot());
        let pass = if let Some(raw) = val.get("passphrase").and_then(JsonValue::as_str)
            && !raw.is_empty()
        {
            SecretString::from_text(raw)
        } else {
            let host = self.host_services.as_ref().ok_or(Error::InvalidArgument {
                what: "backup passphrase required",
            })?;
            load_saved_passphrase(host)?.ok_or(Error::InvalidArgument {
                what: "backup passphrase required",
            })?
        };
        let dir = val
            .get("directory")
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map_or_else(
                || self.studio.backup_scheduler.backup_dir(&cfg),
                PathBuf::from,
            );
        let (file_name, path, counts) =
            self.perform_encrypted_backup(&pass, &dir, cfg.keep_last_n)?;
        let created_ms = self.clock.now_ms();
        self.studio.emit_changed();
        to_json(&json!({
            "ok": true,
            "file_name": file_name,
            "path": path.to_string_lossy(),
            "created_ms": created_ms,
            "counts": counts,
        }))
    }

    pub(super) fn perform_encrypted_backup(
        &self,
        passphrase: &SecretString,
        dir: &Path,
        keep_last_n: usize,
    ) -> Result<(String, PathBuf, BackupMetaCounts), Error> {
        let payload = self.collect_encrypted_backup_payload()?;
        let counts = payload.counts();
        let now_ms = self.clock.now_ms();
        let json = seal_backup_json(&payload, passphrase, now_ms, env!("CARGO_PKG_VERSION"))?;
        let path = write_backup_atomic(dir, now_ms, &json, keep_last_n)?;
        self.studio
            .backup_scheduler
            .record_completed(now_ms, &path)?;
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_owned();
        Ok((file_name, path, counts))
    }

    pub(super) fn op_backup_list(&self, val: &JsonValue) -> Result<String, Error> {
        let cfg = BackupSettings::from_snapshot(&self.settings.snapshot());
        let dir = val
            .get("directory")
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map_or_else(
                || self.studio.backup_scheduler.backup_dir(&cfg),
                PathBuf::from,
            );
        let backups = list_backups(&dir)?;
        to_json(&json!({
            "directory": dir.to_string_lossy(),
            "backups": backups,
        }))
    }

    pub(super) fn op_backup_preview(val: &JsonValue) -> Result<String, Error> {
        let raw_bytes = read_archive_input(val)?;
        let pass = SecretString::from_text(require_str(val, "passphrase")?);
        let (env, payload) = open_backup_json(&raw_bytes, &pass)?;
        let preview = BackupPreviewSummary {
            created_ms: env.created_ms,
            is_same_os: env.os == current_os_tag(),
            os: env.os,
            app_version: env.app_version,
            counts: payload.counts(),
        };
        to_json(&json!({ "preview": preview }))
    }

    #[expect(
        clippy::too_many_lines,
        reason = "atomic multi-subsystem encrypted backup restore flow"
    )]
    pub(super) fn op_backup_restore(&self, val: &JsonValue) -> Result<String, Error> {
        let raw_bytes = read_archive_input(val)?;
        let pass = SecretString::from_text(require_str(val, "passphrase")?);
        let (env, payload) = open_backup_json(&raw_bytes, &pass)?;
        let is_same_os = env.os == current_os_tag();
        if is_same_os {
            self.settings.validate_toml(&payload.config_toml)?;
        }

        // Always write a pre-restore safety backup first.
        let snippets_plugin = self.snippets_plugin()?;
        let quicklinks_plugin = self.quicklinks_plugin()?;
        let pre_config = self.settings.read_raw()?;
        let reader = flash_store::open_reader(&db_dir(&self.data_dir))?;
        let pre_seeds = reader.load_quicklink_seeds()?;
        let safety = export_backup(
            self.clock.now_ms(),
            pre_config,
            &snippets_plugin.list(),
            &quicklinks_plugin.list(),
            pre_seeds,
        )?;
        write_safety_backup(&self.data_dir, self.clock.now_ms(), &safety.bytes)?;

        // Restore snippets and quicklinks atomically.
        let snippet_rows: Vec<SnippetRow> = payload
            .snippets
            .iter()
            .map(|s| SnippetRow {
                id: s.id,
                name: s.name.clone(),
                keyword: s.keyword.clone(),
                text: s.text.clone(),
                tags: s.tags.join("\n"),
                sync_id: None,
            })
            .collect();
        let quicklink_rows: Vec<QuicklinkRow> = payload
            .quicklinks
            .iter()
            .map(|q| QuicklinkRow {
                id: q.id,
                name: q.name.clone(),
                url_template: q.link.clone(),
                open_with: q.open_with.clone(),
                tags: q.tags.join("\n"),
                sync_id: None,
                opens_in: q.opens_in,
                prefer_existing_tab: q.prefer_existing_tab,
            })
            .collect();

        let writer = self.writer_handle()?;
        writer.restore_backup(
            snippet_rows.clone(),
            quicklink_rows.clone(),
            payload.quicklink_seeds.clone(),
        )?;
        if is_same_os {
            self.settings.replace_raw(&payload.config_toml)?;
        }
        let next_s = snippet_rows
            .iter()
            .map(|r| r.id)
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        let next_q = quicklink_rows
            .iter()
            .map(|r| r.id)
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        snippets_plugin.load(snippet_rows, next_s);
        quicklinks_plugin.load(quicklink_rows, next_q);

        // Restore notes & tasks.
        if let Some(notes_svc) = &self.personal.notes {
            for note in &payload.notes {
                let row = FlashNoteRow {
                    id: note.id.clone(),
                    title: note.title.clone(),
                    body: note.body.clone(),
                    pinned: note.pinned,
                    created_at: note.updated_ms,
                    updated_at: note.updated_ms,
                    deleted_at: None,
                };
                let _ = notes_svc.sync_apply_note(row, |ops| self.commit(ops));
            }
            for task in &payload.tasks {
                let row = FlashTaskRow {
                    id: task.id.clone(),
                    title: task.title.clone(),
                    notes: task.notes.clone(),
                    priority: task.priority,
                    due_date: task.due_date.clone(),
                    completed: task.completed,
                    completed_at: task.completed.then_some(task.updated_ms),
                    created_at: task.updated_ms,
                    updated_at: task.updated_ms,
                    deleted_at: None,
                };
                let _ = notes_svc.sync_apply_task(row, |ops| self.commit(ops));
            }
        }

        // Restore custom themes.
        for theme in &payload.custom_themes {
            let _ = self.studio.themes.save(theme);
        }

        // Restore custom AI commands.
        if !payload.ai_commands.is_empty() {
            let cmds: Vec<AiCommandItem> = payload
                .ai_commands
                .iter()
                .map(|c| AiCommandItem {
                    id: c.id.clone(),
                    title: c.title.clone(),
                    prompt: c.prompt.clone(),
                    icon: c.icon.clone(),
                    provider: c.provider.clone(),
                    model: c.model.clone(),
                    temperature: c.temperature.clone(),
                    is_builtin: false,
                    updated_at: c.updated_at,
                })
                .collect();
            let _ = self.ai.replace_custom_commands(cmds);
        }

        // Restore Focus categories.
        if !payload.focus_categories.is_empty() {
            self.focus
                .replace_categories(payload.focus_categories.clone());
        }

        self.search.mark_stale();
        self.dangling.recount();
        self.studio.emit_changed();

        let restored = BackupPreviewSummary {
            created_ms: env.created_ms,
            is_same_os,
            os: env.os,
            app_version: env.app_version,
            counts: payload.counts(),
        };
        to_json(&json!({ "ok": true, "restored": restored }))
    }

    pub(super) fn op_byo_sync_set_folder(&self, val: &JsonValue) -> Result<String, Error> {
        let folder = val
            .get("folder")
            .and_then(JsonValue::as_str)
            .unwrap_or_default()
            .trim();
        if !folder.is_empty() {
            validate_sync_folder(Path::new(folder), &self.data_dir)?;
        }
        let frag = serde_json::to_string(folder).map_err(|_| Error::InvalidArgument {
            what: "byo_sync folder",
        })?;
        self.settings.set("byo_sync.folder", &frag)?;
        if let Some(enabled) = val.get("enabled").and_then(JsonValue::as_bool) {
            self.settings
                .set("byo_sync.enabled", if enabled { "true" } else { "false" })?;
        }
        let cfg = ByoSyncSettings::from_snapshot(&self.settings.snapshot());
        self.studio.emit_changed();
        to_json(&json!({
            "ok": true,
            "folder": cfg.folder,
            "enabled": cfg.enabled,
        }))
    }

    pub(super) fn op_byo_sync_now(&self) -> Result<String, Error> {
        let cfg = ByoSyncSettings::from_snapshot(&self.settings.snapshot());
        let local = self.collect_byo_dataset(&cfg);
        self.studio.mark_byo_local_write();
        let outcome = sync_folder_once(&self.data_dir, &cfg, &local, self.clock.now_ms())?;
        if outcome.pulled > 0 {
            self.apply_byo_dataset(&cfg, &outcome.merged);
        }
        self.studio.emit_changed();
        to_json(&json!({
            "ok": true,
            "pushed": outcome.pushed,
            "pulled": outcome.pulled,
            "conflicts_created": outcome.conflicts_created,
            "conflicts_total": outcome.conflicts_total,
            "synced_at_ms": outcome.synced_at_ms,
        }))
    }

    pub(super) fn op_byo_sync_conflicts(&self) -> Result<String, Error> {
        let cfg = ByoSyncSettings::from_snapshot(&self.settings.snapshot());
        let conflicts = if cfg.folder.trim().is_empty() {
            Vec::new()
        } else {
            list_conflicts(Path::new(cfg.folder.trim()))?
        };
        to_json(&json!({ "conflicts": conflicts }))
    }

    pub(super) fn op_byo_sync_resolve_conflict(&self, val: &JsonValue) -> Result<String, Error> {
        let cfg = ByoSyncSettings::from_snapshot(&self.settings.snapshot());
        if cfg.folder.trim().is_empty() {
            return Err(Error::InvalidArgument {
                what: "byo_sync folder is not configured",
            });
        }
        let folder = Path::new(cfg.folder.trim());
        let conflict_id = require_str(val, "conflict_id")?;
        let action = require_str(val, "action")?;
        let restored = resolve_conflict(folder, conflict_id, action)?;
        if let Some(record) = restored {
            self.apply_byo_conflict_restore(&record);
        }
        let remaining = list_conflicts(folder)?.len();
        self.studio.emit_changed();
        to_json(&json!({
            "ok": true,
            "conflicts_remaining": remaining,
        }))
    }

    fn collect_encrypted_backup_payload(&self) -> Result<EncryptedBackupPayload, Error> {
        let config_toml = self.settings.read_raw()?;
        let snippets: Vec<BackupSnippet> = self.snippets.as_ref().map_or_default(|p| {
            p.list()
                .into_iter()
                .map(|s| BackupSnippet {
                    id: s.id,
                    name: s.name,
                    keyword: s.keyword,
                    text: s.text,
                    tags: split_tags(&s.tags),
                })
                .collect()
        });
        let quicklinks: Vec<BackupQuicklink> = self.quicklinks.as_ref().map_or_default(|p| {
            p.list()
                .into_iter()
                .map(|q| BackupQuicklink {
                    id: q.id,
                    name: q.name,
                    link: q.url_template,
                    open_with: q.open_with,
                    tags: split_tags(&q.tags),
                    opens_in: q.opens_in,
                    prefer_existing_tab: q.prefer_existing_tab,
                })
                .collect()
        });
        let reader = flash_store::open_reader(&db_dir(&self.data_dir))?;
        let quicklink_seeds = reader.load_quicklink_seeds()?;
        let notes: Vec<BackupNote> = self
            .personal
            .notes
            .as_ref()
            .and_then(|n| n.sync_note_rows().ok())
            .map_or_default(|rows| {
                rows.into_iter()
                    .map(|r| BackupNote {
                        id: r.id,
                        title: r.title,
                        body: r.body,
                        pinned: r.pinned,
                        updated_ms: r.updated_at,
                    })
                    .collect()
            });
        let tasks: Vec<BackupTask> = self
            .personal
            .notes
            .as_ref()
            .and_then(|n| n.sync_task_rows().ok())
            .map_or_default(|rows| {
                rows.into_iter()
                    .map(|r| BackupTask {
                        id: r.id,
                        title: r.title,
                        notes: r.notes,
                        priority: r.priority,
                        due_date: r.due_date,
                        completed: r.completed,
                        updated_ms: r.updated_at,
                    })
                    .collect()
            });
        let custom_themes = self.studio.themes.load_all_documents().unwrap_or_default();
        let ai_commands: Vec<BackupAiCommand> = self
            .ai
            .custom_commands_snapshot()
            .into_iter()
            .map(|c| BackupAiCommand {
                id: c.id,
                title: c.title,
                prompt: c.prompt,
                icon: c.icon,
                provider: c.provider,
                model: c.model,
                temperature: c.temperature,
                updated_at: c.updated_at,
            })
            .collect();
        let focus_categories = self.focus.categories_snapshot();

        Ok(EncryptedBackupPayload {
            config_toml,
            snippets,
            quicklinks,
            quicklink_seeds,
            notes,
            tasks,
            custom_themes,
            ai_commands,
            focus_categories,
        })
    }

    #[expect(
        clippy::too_many_lines,
        reason = "collects all BYO-Folder syncable collections from Core"
    )]
    fn collect_byo_dataset(&self, cfg: &ByoSyncSettings) -> ByoDataset {
        let mut ds = ByoDataset::default();
        if cfg.settings {
            let snap = self.settings.snapshot();
            for schema in self.settings.schemas() {
                let Some(table) = snap.section(schema.section) else {
                    continue;
                };
                for desc in schema.settings {
                    if matches!(desc.sync, SyncRule::Never) {
                        continue;
                    }
                    if let Some(val) = table.get(desc.key)
                        && !is_default_value(desc, val)
                    {
                        ds.settings
                            .insert(format!("{}.{}", schema.section, desc.key), fragment(val));
                    }
                }
            }
        }
        if cfg.snippets
            && let Some(p) = &self.snippets
        {
            let _ = p.assign_missing_sync_ids(
                || next_byo_record_id(self.random.as_deref()),
                |ops| self.commit(ops),
            );
            for r in p.sync_rows() {
                let id = r.sync_id.unwrap_or_else(|| format!("local-s-{}", r.id));
                ds.snippets.insert(
                    id,
                    ByoSnippetItem {
                        name: r.name,
                        keyword: r.keyword,
                        text: r.text,
                        tags: split_tags(&r.tags),
                    },
                );
            }
        }
        if cfg.quicklinks
            && let Some(p) = &self.quicklinks
        {
            let mut used_ids: HashSet<String> = p
                .sync_rows()
                .into_iter()
                .filter_map(|r| r.sync_id)
                .collect();
            let _ = p.assign_missing_sync_ids(
                |name| {
                    if name == "Google" || name == "DuckDuckGo" {
                        let seeded = seed_quicklink_id(name);
                        if used_ids.insert(seeded.clone()) {
                            return seeded;
                        }
                    }
                    let id = next_byo_record_id(self.random.as_deref());
                    used_ids.insert(id.clone());
                    id
                },
                |ops| self.commit(ops),
            );
            for r in p.sync_rows() {
                let id = r.sync_id.unwrap_or_else(|| format!("local-q-{}", r.id));
                ds.quicklinks.insert(
                    id,
                    ByoQuicklinkItem {
                        name: r.name,
                        link: r.url_template,
                        open_with: r.open_with,
                        tags: split_tags(&r.tags),
                        opens_in: r.opens_in,
                        prefer_existing_tab: r.prefer_existing_tab,
                    },
                );
            }
        }
        if cfg.notes
            && let Some(n) = &self.personal.notes
        {
            for r in n.sync_note_rows().unwrap_or_default() {
                ds.notes.insert(
                    r.id.clone(),
                    BackupNote {
                        id: r.id,
                        title: r.title,
                        body: r.body,
                        pinned: r.pinned,
                        updated_ms: r.updated_at,
                    },
                );
            }
            for r in n.sync_task_rows().unwrap_or_default() {
                ds.tasks.insert(
                    r.id.clone(),
                    BackupTask {
                        id: r.id,
                        title: r.title,
                        notes: r.notes,
                        priority: r.priority,
                        due_date: r.due_date,
                        completed: r.completed,
                        updated_ms: r.updated_at,
                    },
                );
            }
        }
        if cfg.themes {
            for doc in self.studio.themes.load_all_documents().unwrap_or_default() {
                ds.themes.insert(doc.id.clone(), doc);
            }
        }
        if cfg.ai_commands {
            for c in self.ai.custom_commands_snapshot() {
                ds.ai_commands.insert(
                    c.id.clone(),
                    BackupAiCommand {
                        id: c.id,
                        title: c.title,
                        prompt: c.prompt,
                        icon: c.icon,
                        provider: c.provider,
                        model: c.model,
                        temperature: c.temperature,
                        updated_at: c.updated_at,
                    },
                );
            }
        }
        ds
    }

    #[expect(
        clippy::too_many_lines,
        reason = "applies all BYO-Folder syncable collections back to Core"
    )]
    fn apply_byo_dataset(&self, cfg: &ByoSyncSettings, merged: &ByoDataset) {
        if cfg.settings {
            for (k, v) in &merged.settings {
                let _ = self.settings.set_from_sync(k, v);
            }
        }
        if cfg.snippets
            && let Some(p) = &self.snippets
        {
            let shortcuts = self.shortcuts.snapshot();
            let settings = self.settings.snapshot();
            let named: Vec<String> = named_item_keys(&shortcuts, &settings)
                .map(str::to_owned)
                .collect();
            let existing: BTreeMap<String, SnippetRow> = p
                .sync_rows()
                .into_iter()
                .filter_map(|r| r.sync_id.clone().map(|sid| (sid, r)))
                .collect();
            for (sync_id, item) in &merged.snippets {
                if let Some(cur) = existing.get(sync_id)
                    && cur.name == item.name
                    && cur.keyword == item.keyword
                    && cur.text == item.text
                    && split_tags(&cur.tags) == item.tags
                {
                    continue;
                }
                let tags_lf = item.tags.join("\n");
                let _ = p.sync_upsert(
                    sync_id,
                    SnippetInput {
                        id: 0,
                        name: &item.name,
                        keyword: &item.keyword,
                        text: &item.text,
                        tags: &tags_lf,
                    },
                    named.iter().map(String::as_str),
                    |ops| self.commit(ops),
                );
            }
        }
        if cfg.quicklinks
            && let Some(p) = &self.quicklinks
        {
            let shortcuts = self.shortcuts.snapshot();
            let settings = self.settings.snapshot();
            let named: Vec<String> = named_item_keys(&shortcuts, &settings)
                .map(str::to_owned)
                .collect();
            let existing: BTreeMap<String, QuicklinkRow> = p
                .sync_rows()
                .into_iter()
                .filter_map(|r| r.sync_id.clone().map(|sid| (sid, r)))
                .collect();
            for (sync_id, item) in &merged.quicklinks {
                if let Some(cur) = existing.get(sync_id)
                    && cur.name == item.name
                    && cur.url_template == item.link
                    && cur.open_with == item.open_with
                    && split_tags(&cur.tags) == item.tags
                    && cur.opens_in == item.opens_in
                    && cur.prefer_existing_tab == item.prefer_existing_tab
                {
                    continue;
                }
                let tags_lf = item.tags.join("\n");
                let _ = p.sync_upsert(
                    sync_id,
                    QuicklinkInput {
                        id: 0,
                        name: &item.name,
                        link: &item.link,
                        open_with: &item.open_with,
                        tags: &tags_lf,
                        opens_in: item.opens_in,
                        prefer_existing_tab: item.prefer_existing_tab,
                    },
                    named.iter().map(String::as_str),
                    |ops| self.commit(ops),
                );
            }
        }
        if cfg.notes
            && let Some(n) = &self.personal.notes
        {
            for note in merged.notes.values() {
                let row = FlashNoteRow {
                    id: note.id.clone(),
                    title: note.title.clone(),
                    body: note.body.clone(),
                    pinned: note.pinned,
                    created_at: note.updated_ms,
                    updated_at: note.updated_ms,
                    deleted_at: None,
                };
                let _ = n.sync_apply_note(row, |ops| self.commit(ops));
            }
            for task in merged.tasks.values() {
                let row = FlashTaskRow {
                    id: task.id.clone(),
                    title: task.title.clone(),
                    notes: task.notes.clone(),
                    priority: task.priority,
                    due_date: task.due_date.clone(),
                    completed: task.completed,
                    completed_at: task.completed.then_some(task.updated_ms),
                    created_at: task.updated_ms,
                    updated_at: task.updated_ms,
                    deleted_at: None,
                };
                let _ = n.sync_apply_task(row, |ops| self.commit(ops));
            }
        }
        if cfg.themes {
            let existing: BTreeMap<String, _> = self
                .studio
                .themes
                .load_all_documents()
                .unwrap_or_default()
                .into_iter()
                .map(|t| (t.id.clone(), t))
                .collect();
            for (id, doc) in &merged.themes {
                if existing.get(id) != Some(doc) {
                    let _ = self.studio.themes.save(doc);
                }
            }
        }
        if cfg.ai_commands {
            let cmds: Vec<AiCommandItem> = merged
                .ai_commands
                .values()
                .map(|c| AiCommandItem {
                    id: c.id.clone(),
                    title: c.title.clone(),
                    prompt: c.prompt.clone(),
                    icon: c.icon.clone(),
                    provider: c.provider.clone(),
                    model: c.model.clone(),
                    temperature: c.temperature.clone(),
                    is_builtin: false,
                    updated_at: c.updated_at,
                })
                .collect();
            let _ = self.ai.replace_custom_commands(cmds);
        }
        self.search.mark_stale();
        self.dangling.recount();
    }

    #[expect(
        clippy::too_many_lines,
        reason = "restores any BYO-Folder conflict kind back into Core"
    )]
    fn apply_byo_conflict_restore(&self, record: &crate::byo_sync::ByoConflictRecord) {
        match record.kind.as_str() {
            "settings" => {
                if let Some(frag) = record.losing_payload.as_str() {
                    let _ = self.settings.set(&record.item_id, frag);
                }
            }
            "snippets" => {
                if let Ok(item) =
                    serde_json::from_value::<ByoSnippetItem>(record.losing_payload.clone())
                    && let Some(p) = &self.snippets
                {
                    let shortcuts = self.shortcuts.snapshot();
                    let settings = self.settings.snapshot();
                    let named: Vec<String> = named_item_keys(&shortcuts, &settings)
                        .map(str::to_owned)
                        .collect();
                    let tags_lf = item.tags.join("\n");
                    let _ = p.sync_upsert(
                        &record.item_id,
                        SnippetInput {
                            id: 0,
                            name: &item.name,
                            keyword: &item.keyword,
                            text: &item.text,
                            tags: &tags_lf,
                        },
                        named.iter().map(String::as_str),
                        |ops| self.commit(ops),
                    );
                }
            }
            "quicklinks" => {
                if let Ok(item) =
                    serde_json::from_value::<ByoQuicklinkItem>(record.losing_payload.clone())
                    && let Some(p) = &self.quicklinks
                {
                    let shortcuts = self.shortcuts.snapshot();
                    let settings = self.settings.snapshot();
                    let named: Vec<String> = named_item_keys(&shortcuts, &settings)
                        .map(str::to_owned)
                        .collect();
                    let tags_lf = item.tags.join("\n");
                    let _ = p.sync_upsert(
                        &record.item_id,
                        QuicklinkInput {
                            id: 0,
                            name: &item.name,
                            link: &item.link,
                            open_with: &item.open_with,
                            tags: &tags_lf,
                            opens_in: item.opens_in,
                            prefer_existing_tab: item.prefer_existing_tab,
                        },
                        named.iter().map(String::as_str),
                        |ops| self.commit(ops),
                    );
                }
            }
            "notes" => {
                if let Ok(note) =
                    serde_json::from_value::<BackupNote>(record.losing_payload.clone())
                    && let Some(n) = &self.personal.notes
                {
                    let row = FlashNoteRow {
                        id: note.id,
                        title: note.title,
                        body: note.body,
                        pinned: note.pinned,
                        created_at: note.updated_ms,
                        updated_at: self.clock.now_ms(),
                        deleted_at: None,
                    };
                    let _ = n.sync_apply_note(row, |ops| self.commit(ops));
                }
            }
            "tasks" => {
                if let Ok(task) =
                    serde_json::from_value::<BackupTask>(record.losing_payload.clone())
                    && let Some(n) = &self.personal.notes
                {
                    let now = self.clock.now_ms();
                    let row = FlashTaskRow {
                        id: task.id,
                        title: task.title,
                        notes: task.notes,
                        priority: task.priority,
                        due_date: task.due_date,
                        completed: task.completed,
                        completed_at: task.completed.then_some(now),
                        created_at: task.updated_ms,
                        updated_at: now,
                        deleted_at: None,
                    };
                    let _ = n.sync_apply_task(row, |ops| self.commit(ops));
                }
            }
            "themes" => {
                if let Ok(doc) = serde_json::from_value::<crate::themes::ThemeDocument>(
                    record.losing_payload.clone(),
                ) {
                    let _ = self.studio.themes.save(&doc);
                }
            }
            "ai_commands" => {
                if let Ok(cmd) =
                    serde_json::from_value::<BackupAiCommand>(record.losing_payload.clone())
                {
                    let restored = AiCommandItem {
                        id: cmd.id.clone(),
                        title: cmd.title,
                        prompt: cmd.prompt,
                        icon: cmd.icon,
                        provider: cmd.provider,
                        model: cmd.model,
                        temperature: cmd.temperature,
                        is_builtin: false,
                        updated_at: self.clock.now_ms(),
                    };
                    let mut cmds = self.ai.custom_commands_snapshot();
                    if let Some(existing) = cmds.iter_mut().find(|c| c.id == restored.id) {
                        *existing = restored;
                    } else {
                        cmds.push(restored);
                    }
                    let _ = self.ai.replace_custom_commands(cmds);
                }
            }
            _ => {}
        }
        self.search.mark_stale();
        self.dangling.recount();
    }
}

fn next_byo_record_id(random: Option<&crate::devtools::random::RandomStream>) -> String {
    if let Some(r) = random {
        return next_record_id(r);
    }
    let mut bytes = [0u8; 16];
    let _ = SystemRandom::new().fill(&mut bytes);
    let mut out = String::with_capacity(32);
    for b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn split_tags(raw: &str) -> Vec<String> {
    raw.split('\n')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

fn read_archive_input(val: &JsonValue) -> Result<Vec<u8>, Error> {
    if let Some(raw) = val.get("archive_json").and_then(JsonValue::as_str) {
        if raw.len() > MAX_ENCRYPTED_BACKUP_BYTES {
            return Err(Error::InvalidArgument {
                what: "encrypted backup exceeds maximum size",
            });
        }
        return Ok(raw.as_bytes().to_vec());
    }
    let path_str = require_str(val, "path")?;
    let path = Path::new(path_str);
    let meta = fs::symlink_metadata(path).map_err(|source| Error::Io {
        context: "reading encrypted backup metadata",
        source,
    })?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(Error::InvalidArgument {
            what: "backup file cannot be a symlink",
        });
    }
    if meta.len() > u64::try_from(MAX_ENCRYPTED_BACKUP_BYTES).unwrap_or(u64::MAX) {
        return Err(Error::InvalidArgument {
            what: "encrypted backup exceeds maximum size",
        });
    }
    fs::read(path).map_err(|source| Error::Io {
        context: "reading encrypted backup file",
        source,
    })
}
