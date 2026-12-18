//! Batched write operations applied by the writer thread in one transaction.

use std::cell::Cell;
use std::time::{Duration, Instant};

use rusqlite::TransactionBehavior;

use crate::agents::{
    AgentApprovalRow, AgentAutomationRow, AgentEventRow, AgentProjectRow, AgentRunRow,
    AgentThreadRow,
};
use crate::agents_mcp::{AgentProjectMcpOverrideRow, AgentProjectMcpTrustRow};
use crate::agents_remote::AgentRemoteWriteOp;
use crate::agents_write::apply_agent_op;
use crate::ai::{
    AiChatRow, AiCommandRow, AiMemoryRow, AiMessageRow, AiModelCacheRow, AiQuickHistoryRow,
    clear_ai_memories, clear_ai_quick_history, delete_ai_chat, delete_ai_command, delete_ai_memory,
    delete_ai_message, delete_ai_messages_after, delete_ai_model_cache_provider, put_ai_chat,
    put_ai_command, put_ai_memory, put_ai_message, put_ai_model_cache, put_ai_quick_history,
    replace_ai_model_cache_provider,
};
use crate::calc_history::{CalcHistoryPut, put_calc_history};
use crate::calendar::{
    CalendarAccountRow, CalendarEventRow, CalendarSourceRow, clear_all_calendar_events,
    delete_calendar_account, delete_calendar_source, mark_calendar_account_removing,
    put_calendar_account, put_calendar_source, replace_calendar_source_events,
};
use crate::clips::{ClipPut, put_clip, touch_clip};
use crate::dictation::{
    DictationHistoryRow, clear_dictation_history, delete_dictation_history, put_dictation_history,
};
use crate::error::StoreError;
use crate::focus::{
    FocusCategoryRow, FocusSessionRow, clear_focus_session, delete_focus_category,
    put_focus_category, put_focus_session,
};
use crate::notes::{
    FlashNoteRow, FlashTaskRow, put_flash_note, put_flash_task, soft_delete_flash_note,
    soft_delete_flash_task,
};
use crate::open::WriterConn;
use crate::plugin_meta::{
    clear_plugin_command_meta_for_plugin, delete_plugin_command_meta, put_plugin_command_meta,
};
use crate::quicklinks::{
    delete_quicklink, mark_quicklink_seed, put_quicklink, set_quicklink_sync_id,
};
use crate::ranking::{DELETE_FRECENCY, DELETE_PICK, UPSERT_FRECENCY, UPSERT_PICK, clear_ranking};
use crate::shell_history::{clear_shell_history, upsert_shell_history};
use crate::snippets::{delete_snippet, put_snippet, set_snippet_sync_id};
use crate::sync::{
    SyncHeldRow, SyncKnownRow, SyncStateRow, clear_all_sync_tables, delete_sync_declined,
    delete_sync_held, delete_sync_known, delete_sync_pending, put_sync_declined, put_sync_held,
    put_sync_known, put_sync_pending, put_sync_state,
};
use crate::timers::{TimerRow, delete_timer, put_timer};
use crate::web_history::{WebHistoryVisit, put_web_visit};
use crate::windows::{
    WindowCommandRow, WindowLayoutRow, delete_window_command, delete_window_layout,
    put_window_command, put_window_layout, rename_window_layout,
};

/// One write the writer thread applies.
#[derive(Debug, Clone, PartialEq)]
pub enum WriteOp {
    /// Sets an item's frecency stamp.
    Frecency {
        /// `"<plugin>:<stable id>"`.
        item_key: String,
        /// Days since the Unix epoch.
        stamp: f64,
    },
    /// Sets the pick stamp of an item for one folded query.
    Pick {
        /// The final folded query.
        query: String,
        /// `"<plugin>:<stable id>"`.
        item_key: String,
        /// Days since the Unix epoch.
        stamp: f64,
    },
    /// Deletes an item's frecency row (a renamed file's old key).
    FrecencyDelete {
        /// `"<plugin>:<stable id>"`.
        item_key: String,
    },
    /// Deletes one query-pick row (a renamed file's old key).
    PickDelete {
        /// The final folded query.
        query: String,
        /// `"<plugin>:<stable id>"`.
        item_key: String,
    },
    /// Inserts or replaces one quicklink.
    QuicklinkPut {
        /// The id the core assigned.
        id: i64,
        /// Trimmed name.
        name: String,
        /// The URL or path template.
        url_template: String,
        /// Stable id of the app to open the link with; empty for default.
        open_with: String,
        /// LF-joined tags; empty when none.
        tags: String,
        /// Optional portable sync record id (`None` preserves an existing id on update).
        sync_id: Option<String>,
        /// Where a web quicklink opens (`0` = default browser, `1` = Flash web panel).
        opens_in: u32,
        /// Focus an existing matching browser tab before opening a new tab.
        prefer_existing_tab: bool,
    },
    /// Assigns or replaces the portable sync record id of one quicklink.
    QuicklinkSetSyncId {
        /// The quicklink's local id.
        id: i64,
        /// Portable 32-char lowercase hex record id.
        sync_id: String,
    },
    /// Deletes one quicklink; its id is never reused.
    QuicklinkDelete {
        /// The quicklink's id.
        id: i64,
    },
    /// Records that the seed set `name` was added once, so it is never added again.
    QuicklinkSeedMark {
        /// The seed set, for example `"web_searches"`.
        name: String,
    },
    /// Inserts or replaces one snippet.
    SnippetPut {
        /// The id the core assigned.
        id: i64,
        /// Trimmed name.
        name: String,
        /// The trigger; empty for a keyword-less snippet.
        keyword: String,
        /// The expansion text.
        text: String,
        /// LF-joined tags; empty when none.
        tags: String,
        /// Optional portable sync record id (`None` preserves an existing id on update).
        sync_id: Option<String>,
    },
    /// Assigns or replaces the portable sync record id of one snippet.
    SnippetSetSyncId {
        /// The snippet's local id.
        id: i64,
        /// Portable 32-char lowercase hex record id.
        sync_id: String,
    },
    /// Deletes one snippet; its id is never reused.
    SnippetDelete {
        /// The snippet's id.
        id: i64,
    },
    /// Stores one capture, or raises a repeat's `last_used_at`.
    ClipPut(ClipPut),
    /// Raises one clip's `last_used_at` (a repeat copy or a paste); a missing row is a no-op.
    ClipTouch {
        /// The clip's blake3 identity.
        hash: [u8; 32],
        /// When it was used, Unix ms.
        at_ms: i64,
    },
    /// Deletes every learned ranking row, frecency and picks. Ops queued before it
    /// in the same batch are written first, so a pick that was waiting is gone afterwards too.
    RankingClear,
    /// Inserts or replaces one stored timer or pomodoro row.
    TimerPut(TimerRow),
    /// Deletes one stored timer or pomodoro row.
    TimerDelete {
        /// The timer's id.
        id: i64,
    },
    /// Inserts or replaces one custom window command.
    WindowCommandPut(WindowCommandRow),
    /// Deletes one custom window command; its id is never reused.
    WindowCommandDelete {
        /// The command's id.
        id: i64,
    },
    /// Inserts or replaces one window layout and all its entries.
    WindowLayoutPut(WindowLayoutRow),
    /// Renames one window layout without touching its entries.
    WindowLayoutRename {
        /// The layout's id.
        id: i64,
        /// Trimmed new name.
        name: String,
    },
    /// Deletes one window layout and its entries; its id is never reused.
    WindowLayoutDelete {
        /// The layout's id.
        id: i64,
    },
    /// Upserts one calculator history entry and prunes older rows past `max_entries`.
    CalcHistoryPut(CalcHistoryPut),
    /// Inserts or updates one shell history entry and prunes past 100 rows.
    ShellHistoryUpsert {
        /// The command text as run.
        command: String,
        /// When it was run, Unix ms.
        last_run_at: i64,
    },
    /// Deletes every shell history row.
    ShellHistoryClear,
    /// Replaces the single `sync_state` row (`id = 1`).
    SyncStatePut(SyncStateRow),
    /// Upserts one `sync_known` row.
    SyncKnownPut(SyncKnownRow),
    /// Deletes one `sync_known` row.
    SyncKnownDelete {
        /// Portable item key.
        item_key: String,
    },
    /// Records or updates a `sync_pending` mark for `item_key`.
    SyncPendingMark {
        /// Portable item key.
        item_key: String,
        /// Edit time in Unix seconds (0 for a device-made default).
        changed_at: i64,
    },
    /// Clears a `sync_pending` mark (optionally only when `changed_at` still matches).
    SyncPendingClear {
        /// Portable item key.
        item_key: String,
        /// When `Some`, deletes only if the stored `changed_at` equals this value.
        expected_changed_at: Option<i64>,
    },
    /// Upserts one `sync_held` row.
    SyncHeldPut(SyncHeldRow),
    /// Deletes one `sync_held` row.
    SyncHeldDelete {
        /// Portable item key.
        item_key: String,
    },
    /// Upserts one `sync_declined` row.
    SyncDeclinedPut {
        /// Portable item key.
        item_key: String,
        /// Declined server revision.
        revision: i64,
    },
    /// Deletes one `sync_declined` row.
    SyncDeclinedDelete {
        /// Portable item key.
        item_key: String,
    },
    /// Deletes all rows from `sync_state`, `sync_known`, `sync_pending`, `sync_held`, and
    /// `sync_declined`.
    SyncResetAll,
    /// Records a web panel visit (or title-only update) and prunes past `max_entries`.
    WebHistoryVisit(WebHistoryVisit),
    /// Inserts or updates a calendar account row.
    CalendarAccountPut(CalendarAccountRow),
    /// Marks a calendar account removing and deletes its sources and cached events in one step.
    CalendarAccountMarkRemoving {
        /// Account id.
        id: i64,
    },
    /// Permanently deletes a calendar account row after its keychain/OAuth secret is removed.
    CalendarAccountDelete {
        /// Account id.
        id: i64,
    },
    /// Inserts or updates a calendar source row.
    CalendarSourcePut(CalendarSourceRow),
    /// Deletes a calendar source row and cascades its cached events.
    CalendarSourceDelete {
        /// Source id.
        id: i64,
    },
    /// Atomically replaces one calendar source's cached event window and sync metadata.
    CalendarSourceReplaceEvents {
        /// Source id.
        source_id: i64,
        /// Latest `CalDAV` ctag (empty if unused).
        ctag: String,
        /// Latest Google incremental sync token (empty if unused).
        sync_token: String,
        /// Sync completion timestamp in Unix seconds.
        synced_at: i64,
        /// Local `YYYY-MM-DD` start date of the synced 14-day window.
        window_start: String,
        /// Replacement events for the source.
        events: Vec<CalendarEventRow>,
    },
    /// Deletes all cached calendar events while keeping accounts and per-calendar choices.
    CalendarClearAllEvents,
    /// Inserts or updates a local Markdown note row.
    FlashNotePut(FlashNoteRow),
    /// Soft-deletes a local Markdown note row with a tombstone timestamp.
    FlashNoteSoftDelete {
        /// Note identifier.
        id: String,
        /// Deletion timestamp in Unix ms.
        deleted_at: i64,
        /// Updated timestamp in Unix ms.
        updated_at: i64,
    },
    /// Inserts or updates a local task row.
    FlashTaskPut(FlashTaskRow),
    /// Soft-deletes a local task row with a tombstone timestamp.
    FlashTaskSoftDelete {
        /// Task identifier.
        id: String,
        /// Deletion timestamp in Unix ms.
        deleted_at: i64,
        /// Updated timestamp in Unix ms.
        updated_at: i64,
    },
    /// Upserts a live command subtitle override (`ctx.updateCommandMetadata`).
    PluginCommandMetaPut {
        /// Plugin identifier (`author/name`).
        plugin_id: String,
        /// Command identifier (or empty for plugin root row).
        command_id: String,
        /// Dynamic subtitle text.
        subtitle: String,
        /// Last update timestamp in Unix ms.
        updated_at: i64,
    },
    /// Deletes one live command subtitle override (restores manifest default).
    PluginCommandMetaDelete {
        /// Plugin identifier (`author/name`).
        plugin_id: String,
        /// Command identifier (or empty for plugin root row).
        command_id: String,
    },
    /// Clears all command subtitle overrides for an uninstalled plugin.
    PluginCommandMetaClearPlugin {
        /// Plugin identifier (`author/name`).
        plugin_id: String,
    },
    /// Upserts one Flash Focus category.
    FocusCategoryPut(FocusCategoryRow),
    /// Deletes one Flash Focus category by id.
    FocusCategoryDelete {
        /// Category identifier.
        id: String,
    },
    /// Persists the active/paused/snoozed Flash Focus session singleton.
    FocusSessionPut(FocusSessionRow),
    /// Clears the Flash Focus session singleton (returning to idle).
    FocusSessionClear,
    /// Inserts one offline Dictation history entry (auto-pruning older rows beyond the cap).
    DictationHistoryPut(DictationHistoryRow),
    /// Deletes one Dictation history entry by id.
    DictationHistoryDelete {
        /// History entry identifier.
        id: String,
    },
    /// Deletes all Dictation history entries.
    DictationHistoryClear,
    /// Inserts or replaces one custom AI command.
    AiCommandPut(AiCommandRow),
    /// Deletes one custom AI command.
    AiCommandDelete {
        /// Command identifier.
        id: String,
    },
    /// Inserts or replaces one AI chat header.
    AiChatPut(AiChatRow),
    /// Deletes one AI chat and all its messages.
    AiChatDelete {
        /// Chat identifier.
        id: String,
    },
    /// Inserts or replaces one AI chat message.
    AiMessagePut(AiMessageRow),
    /// Deletes one AI chat message by id.
    AiMessageDelete {
        /// Message identifier.
        id: String,
    },
    /// Deletes all AI chat messages in `chat_id` strictly after `after_created_at`.
    AiMessagesDeleteAfter {
        /// Owning chat identifier.
        chat_id: String,
        /// Exclusive lower timestamp bound (Unix ms).
        after_created_at: i64,
    },
    /// Inserts or replaces one cached discovered AI model row.
    AiModelCachePut(AiModelCacheRow),
    /// Replaces all cached discovered AI models for one provider.
    AiModelCacheReplace {
        /// Provider identifier.
        provider: String,
        /// Replacement model cache rows.
        rows: Vec<AiModelCacheRow>,
    },
    /// Deletes all cached discovered AI models for one provider.
    AiModelCacheDeleteProvider {
        /// Provider identifier.
        provider: String,
    },
    /// Inserts or replaces one local AI memory entry.
    AiMemoryPut(AiMemoryRow),
    /// Deletes one local AI memory entry.
    AiMemoryDelete {
        /// Memory identifier.
        id: String,
    },
    /// Deletes all local AI memories.
    AiMemoryClear,
    /// Inserts or replaces one Quick AI history entry.
    AiQuickHistoryPut(AiQuickHistoryRow),
    /// Deletes all Quick AI history entries.
    AiQuickHistoryClear,
    /// Upserts one Flash Agents project workspace.
    AgentProjectPut(AgentProjectRow),
    /// Deletes one Flash Agents project and cascades its threads, runs, events, approvals, and automations.
    AgentProjectDelete {
        /// Project identifier.
        id: String,
    },
    /// Upserts one Flash Agents thread.
    AgentThreadPut(Box<AgentThreadRow>),
    /// Deletes one Flash Agents thread and cascades its runs, events, and approvals.
    AgentThreadDelete {
        /// Thread identifier.
        id: String,
    },
    /// Upserts one Flash Agents run.
    AgentRunPut(AgentRunRow),
    /// Deletes one Flash Agents run and cascades its events and approvals.
    AgentRunDelete {
        /// Run identifier.
        id: String,
    },
    /// Appends or updates one Flash Agents run event row.
    AgentEventPut(AgentEventRow),
    /// Prunes archived thread events created strictly before `cutoff_ms`.
    AgentEventsPruneArchived {
        /// Exclusive retention cutoff (Unix ms).
        cutoff_ms: i64,
    },
    /// Upserts one Flash Agents approval request.
    AgentApprovalPut(AgentApprovalRow),
    /// Records the user's decision on a pending approval request.
    AgentApprovalResolve {
        /// Approval identifier.
        id: String,
        /// Decision string (`"allow_once"`, `"allow_thread"`, `"deny"`, `"cancelled"`).
        decision: String,
        /// Resolution timestamp (Unix ms).
        resolved_at: i64,
    },
    /// Upserts one Flash Agents automation.
    AgentAutomationPut(AgentAutomationRow),
    /// Deletes one Flash Agents automation.
    AgentAutomationDelete {
        /// Automation identifier.
        id: String,
    },
    /// Upserts one per-project MCP server enable/disable override.
    AgentProjectMcpOverridePut(AgentProjectMcpOverrideRow),
    /// Deletes one per-project MCP server override.
    AgentProjectMcpOverrideDelete {
        /// Project identifier.
        project_id: String,
        /// MCP server name.
        server_name: String,
    },
    /// Records SHA-256 trust approval for a repository `.mcp.json` file.
    AgentProjectMcpTrustPut(AgentProjectMcpTrustRow),
    /// Revokes SHA-256 trust approval for a repository `.mcp.json` file.
    AgentProjectMcpTrustDelete {
        /// Project identifier.
        project_id: String,
        /// Project-relative config path (`".mcp.json"`).
        config_rel_path: String,
    },
    /// Applies one Phase 2 Flash Sparks remote environment write op.
    AgentRemote(AgentRemoteWriteOp),
}

impl WriteOp {
    /// True for the clipboard plugin's ops, so a failed batch can name what it was writing.
    #[must_use]
    pub fn is_clip(&self) -> bool {
        matches!(self, WriteOp::ClipPut(_) | WriteOp::ClipTouch { .. })
    }
}

thread_local! {
    static BUSY_DEADLINE: Cell<Option<Instant>> = const { Cell::new(None) };
}

fn wall_clock_busy_handler(attempts: i32) -> bool {
    let Some(deadline) = BUSY_DEADLINE.get() else {
        return false;
    };
    let now = Instant::now();
    let remaining = deadline.saturating_duration_since(now);
    if remaining.is_zero() {
        return false;
    }
    let step = match attempts {
        ..=0 => Duration::from_millis(1),
        1 => Duration::from_millis(2),
        2 => Duration::from_millis(5),
        3 => Duration::from_millis(10),
        _ => Duration::from_millis(25),
    };
    std::thread::sleep(step.min(remaining));
    true
}

impl WriterConn {
    /// Replaces the 2 s `busy_timeout`; a stopping writer shortens it to the time its
    /// shutdown cap has left.
    pub fn set_busy_timeout(&self, timeout: Duration) -> Result<(), StoreError> {
        self.conn
            .busy_timeout(timeout)
            .map_err(|e| StoreError::sqlite("setting busy_timeout", e))
    }

    /// Bounds SQLite lock waits on this writer thread by a real wall-clock `deadline`.
    ///
    /// Unlike `PRAGMA busy_timeout` (whose built-in handler sums requested sleep durations and can
    /// drift to ~2x wall time under virtualized timer coalescing), this handler checks
    /// `Instant::now()` directly before each retry.
    pub fn set_busy_deadline(&mut self, deadline: Instant) -> Result<(), StoreError> {
        BUSY_DEADLINE.set(Some(deadline));
        self.conn
            .busy_handler(Some(wall_clock_busy_handler))
            .map_err(|e| StoreError::sqlite("setting busy_handler", e))
    }

    /// Writes `batch` in one transaction. Each ranking op replaces the stored stamp with the
    /// absolute value the core computed, so after a commit the tables equal the core's RAM mirror;
    /// quicklink and snippet ops write the row the core is about to publish.
    pub fn apply(&mut self, batch: &[WriteOp]) -> Result<(), StoreError> {
        self.apply_returning_wanted_clips(batch).map(|_| ())
    }

    /// Writes `batch` in one transaction and returns hashes of image clips newly placed in
    /// `image_text_state = 1` (wanted) by this batch, in commit order.
    pub fn apply_returning_wanted_clips(
        &mut self,
        batch: &[WriteOp],
    ) -> Result<Vec<[u8; 32]>, StoreError> {
        let write = |e| StoreError::sqlite("writing ranking rows", e);
        let write_clips = |e| StoreError::sqlite("writing clipboard rows", e);
        // IMMEDIATE takes the write lock up front, so a busy database waits in busy_timeout here
        // instead of failing on a lock upgrade halfway through the batch.
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(write)?;
        let mut wanted = Vec::new();
        {
            let mut frecency = tx.prepare_cached(UPSERT_FRECENCY).map_err(write)?;
            let mut pick = tx.prepare_cached(UPSERT_PICK).map_err(write)?;
            for op in batch {
                match op {
                    WriteOp::Frecency { item_key, stamp } => {
                        frecency.execute((item_key, stamp)).map_err(write)?;
                    }
                    WriteOp::Pick {
                        query,
                        item_key,
                        stamp,
                    } => {
                        pick.execute((query, item_key, stamp)).map_err(write)?;
                    }
                    WriteOp::FrecencyDelete { item_key } => {
                        tx.prepare_cached(DELETE_FRECENCY)
                            .and_then(|mut s| s.execute([item_key]))
                            .map_err(write)?;
                    }
                    WriteOp::PickDelete { query, item_key } => {
                        tx.prepare_cached(DELETE_PICK)
                            .and_then(|mut s| s.execute((query, item_key)))
                            .map_err(write)?;
                    }
                    WriteOp::RankingClear => clear_ranking(&tx).map_err(write)?,
                    WriteOp::ClipPut(put) => {
                        if put_clip(&tx, put).map_err(write_clips)? {
                            wanted.push(put.hash);
                        }
                    }
                    other => apply_content_op(&tx, other)?,
                }
            }
        }
        tx.commit().map_err(write)?;
        Ok(wanted)
    }

    /// Replaces every snippet, quicklink and seed mark in one transaction, keeping the backup's
    /// ids, and drops learned ranking rows for `snippets:` and `quicklinks:` keys.
    pub fn restore_backup(
        &mut self,
        snippets: &[crate::snippets::SnippetRow],
        quicklinks: &[crate::quicklinks::QuicklinkRow],
        seeds: &[String],
    ) -> Result<(), StoreError> {
        let write = |e| StoreError::sqlite("restoring backup", e);
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(write)?;
        tx.execute("DELETE FROM snippet", []).map_err(write)?;
        tx.execute("DELETE FROM quicklink", []).map_err(write)?;
        tx.execute("DELETE FROM quicklink_seed", [])
            .map_err(write)?;
        tx.execute(
            "DELETE FROM frecency WHERE item_key LIKE 'snippets:%' OR item_key LIKE 'quicklinks:%'",
            [],
        )
        .map_err(write)?;
        tx.execute(
            "DELETE FROM query_picks WHERE item_key LIKE 'snippets:%' OR item_key LIKE 'quicklinks:%'",
            [],
        )
        .map_err(write)?;
        for row in snippets {
            put_snippet(
                &tx,
                row.id,
                &row.name,
                &row.keyword,
                &row.text,
                &row.tags,
                row.sync_id.as_deref(),
            )
            .map_err(write)?;
        }
        for row in quicklinks {
            put_quicklink(
                &tx,
                row.id,
                &row.name,
                &row.url_template,
                &row.open_with,
                &row.tags,
                row.sync_id.as_deref(),
                row.opens_in,
                row.prefer_existing_tab,
            )
            .map_err(write)?;
        }
        for name in seeds {
            mark_quicklink_seed(&tx, name).map_err(write)?;
        }
        tx.commit().map_err(write)
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "central WriteOp match dispatch across store tables"
)]
fn apply_content_op(tx: &rusqlite::Transaction<'_>, op: &WriteOp) -> Result<(), StoreError> {
    let write_quicklinks = |e| StoreError::sqlite("writing quicklinks", e);
    let write_clips = |e| StoreError::sqlite("writing clipboard rows", e);
    let write_snippets = |e| StoreError::sqlite("writing snippets", e);
    let write_timers = |e| StoreError::sqlite("writing timers", e);
    let write_windows = |e| StoreError::sqlite("writing window rows", e);
    let write_calc_history = |e| StoreError::sqlite("writing calculator history", e);
    let write_shell = |e| StoreError::sqlite("writing shell history", e);
    let write_sync = |e| StoreError::sqlite("writing sync rows", e);
    let write_web_history = |e| StoreError::sqlite("writing web history", e);
    match op {
        WriteOp::QuicklinkPut {
            id,
            name,
            url_template,
            open_with,
            tags,
            sync_id,
            opens_in,
            prefer_existing_tab,
        } => put_quicklink(
            tx,
            *id,
            name,
            url_template,
            open_with,
            tags,
            sync_id.as_deref(),
            *opens_in,
            *prefer_existing_tab,
        )
        .map_err(write_quicklinks),
        WriteOp::QuicklinkSetSyncId { id, sync_id } => {
            set_quicklink_sync_id(tx, *id, sync_id).map_err(write_quicklinks)
        }
        WriteOp::QuicklinkDelete { id } => delete_quicklink(tx, *id).map_err(write_quicklinks),
        WriteOp::QuicklinkSeedMark { name } => {
            mark_quicklink_seed(tx, name).map_err(write_quicklinks)
        }
        WriteOp::SnippetPut {
            id,
            name,
            keyword,
            text,
            tags,
            sync_id,
        } => put_snippet(tx, *id, name, keyword, text, tags, sync_id.as_deref())
            .map_err(write_snippets),
        WriteOp::SnippetSetSyncId { id, sync_id } => {
            set_snippet_sync_id(tx, *id, sync_id).map_err(write_snippets)
        }
        WriteOp::SnippetDelete { id } => delete_snippet(tx, *id).map_err(write_snippets),
        WriteOp::ClipPut(put) => put_clip(tx, put).map(|_| ()).map_err(write_clips),
        WriteOp::ClipTouch { hash, at_ms } => touch_clip(tx, hash, *at_ms).map_err(write_clips),
        WriteOp::TimerPut(row) => put_timer(tx, row).map_err(write_timers),
        WriteOp::TimerDelete { id } => delete_timer(tx, *id).map_err(write_timers),
        WriteOp::WindowCommandPut(row) => put_window_command(tx, row).map_err(write_windows),
        WriteOp::WindowCommandDelete { id } => {
            delete_window_command(tx, *id).map_err(write_windows)
        }
        WriteOp::WindowLayoutPut(row) => put_window_layout(tx, row).map_err(write_windows),
        WriteOp::WindowLayoutRename { id, name } => {
            rename_window_layout(tx, *id, name).map_err(write_windows)
        }
        WriteOp::WindowLayoutDelete { id } => delete_window_layout(tx, *id).map_err(write_windows),
        WriteOp::CalcHistoryPut(put) => put_calc_history(tx, put).map_err(write_calc_history),
        WriteOp::ShellHistoryUpsert {
            command,
            last_run_at,
        } => upsert_shell_history(tx, command, *last_run_at).map_err(write_shell),
        WriteOp::ShellHistoryClear => clear_shell_history(tx).map_err(write_shell),
        WriteOp::SyncStatePut(row) => put_sync_state(tx, row).map_err(write_sync),
        WriteOp::SyncKnownPut(_)
        | WriteOp::SyncKnownDelete { .. }
        | WriteOp::SyncPendingMark { .. }
        | WriteOp::SyncPendingClear { .. }
        | WriteOp::SyncHeldPut(_)
        | WriteOp::SyncHeldDelete { .. }
        | WriteOp::SyncDeclinedPut { .. }
        | WriteOp::SyncDeclinedDelete { .. }
        | WriteOp::SyncResetAll => apply_sync_op(tx, op),
        WriteOp::WebHistoryVisit(visit) => put_web_visit(tx, visit).map_err(write_web_history),
        WriteOp::CalendarAccountPut(_)
        | WriteOp::CalendarAccountMarkRemoving { .. }
        | WriteOp::CalendarAccountDelete { .. }
        | WriteOp::CalendarSourcePut(_)
        | WriteOp::CalendarSourceDelete { .. }
        | WriteOp::CalendarSourceReplaceEvents { .. }
        | WriteOp::CalendarClearAllEvents => apply_calendar_op(tx, op),
        WriteOp::FlashNotePut(_)
        | WriteOp::FlashNoteSoftDelete { .. }
        | WriteOp::FlashTaskPut(_)
        | WriteOp::FlashTaskSoftDelete { .. } => apply_notes_op(tx, op),
        WriteOp::PluginCommandMetaPut { .. }
        | WriteOp::PluginCommandMetaDelete { .. }
        | WriteOp::PluginCommandMetaClearPlugin { .. } => apply_plugin_meta_op(tx, op),
        WriteOp::FocusCategoryPut(_)
        | WriteOp::FocusCategoryDelete { .. }
        | WriteOp::FocusSessionPut(_)
        | WriteOp::FocusSessionClear
        | WriteOp::DictationHistoryPut(_)
        | WriteOp::DictationHistoryDelete { .. }
        | WriteOp::DictationHistoryClear => apply_focus_dictation_op(tx, op),
        WriteOp::AiCommandPut(_)
        | WriteOp::AiCommandDelete { .. }
        | WriteOp::AiChatPut(_)
        | WriteOp::AiChatDelete { .. }
        | WriteOp::AiMessagePut(_)
        | WriteOp::AiMessageDelete { .. }
        | WriteOp::AiMessagesDeleteAfter { .. }
        | WriteOp::AiModelCachePut(_)
        | WriteOp::AiModelCacheReplace { .. }
        | WriteOp::AiModelCacheDeleteProvider { .. }
        | WriteOp::AiMemoryPut(_)
        | WriteOp::AiMemoryDelete { .. }
        | WriteOp::AiMemoryClear
        | WriteOp::AiQuickHistoryPut(_)
        | WriteOp::AiQuickHistoryClear => apply_ai_op(tx, op),
        WriteOp::AgentProjectPut(_)
        | WriteOp::AgentProjectDelete { .. }
        | WriteOp::AgentThreadPut(_)
        | WriteOp::AgentThreadDelete { .. }
        | WriteOp::AgentRunPut(_)
        | WriteOp::AgentRunDelete { .. }
        | WriteOp::AgentEventPut(_)
        | WriteOp::AgentEventsPruneArchived { .. }
        | WriteOp::AgentApprovalPut(_)
        | WriteOp::AgentApprovalResolve { .. }
        | WriteOp::AgentAutomationPut(_)
        | WriteOp::AgentAutomationDelete { .. }
        | WriteOp::AgentProjectMcpOverridePut(_)
        | WriteOp::AgentProjectMcpOverrideDelete { .. }
        | WriteOp::AgentProjectMcpTrustPut(_)
        | WriteOp::AgentProjectMcpTrustDelete { .. }
        | WriteOp::AgentRemote(_) => apply_agent_op(tx, op),
        WriteOp::Frecency { .. }
        | WriteOp::Pick { .. }
        | WriteOp::FrecencyDelete { .. }
        | WriteOp::PickDelete { .. }
        | WriteOp::RankingClear => Ok(()),
    }
}

fn apply_sync_op(tx: &rusqlite::Transaction<'_>, op: &WriteOp) -> Result<(), StoreError> {
    let write_sync = |e| StoreError::sqlite("writing sync state", e);
    match op {
        WriteOp::SyncKnownPut(row) => put_sync_known(tx, row).map_err(write_sync),
        WriteOp::SyncKnownDelete { item_key } => {
            delete_sync_known(tx, item_key).map_err(write_sync)
        }
        WriteOp::SyncPendingMark {
            item_key,
            changed_at,
        } => put_sync_pending(tx, item_key, *changed_at).map_err(write_sync),
        WriteOp::SyncPendingClear {
            item_key,
            expected_changed_at,
        } => delete_sync_pending(tx, item_key, *expected_changed_at).map_err(write_sync),
        WriteOp::SyncHeldPut(row) => put_sync_held(tx, row).map_err(write_sync),
        WriteOp::SyncHeldDelete { item_key } => delete_sync_held(tx, item_key).map_err(write_sync),
        WriteOp::SyncDeclinedPut { item_key, revision } => {
            put_sync_declined(tx, item_key, *revision).map_err(write_sync)
        }
        WriteOp::SyncDeclinedDelete { item_key } => {
            delete_sync_declined(tx, item_key).map_err(write_sync)
        }
        WriteOp::SyncResetAll => clear_all_sync_tables(tx).map_err(write_sync),
        _ => Ok(()),
    }
}

fn apply_calendar_op(tx: &rusqlite::Transaction<'_>, op: &WriteOp) -> Result<(), StoreError> {
    let write_calendar = |e| StoreError::sqlite("writing calendar rows", e);
    match op {
        WriteOp::CalendarAccountPut(row) => put_calendar_account(tx, row).map_err(write_calendar),
        WriteOp::CalendarAccountMarkRemoving { id } => {
            mark_calendar_account_removing(tx, *id).map_err(write_calendar)
        }
        WriteOp::CalendarAccountDelete { id } => {
            delete_calendar_account(tx, *id).map_err(write_calendar)
        }
        WriteOp::CalendarSourcePut(row) => put_calendar_source(tx, row).map_err(write_calendar),
        WriteOp::CalendarSourceDelete { id } => {
            delete_calendar_source(tx, *id).map_err(write_calendar)
        }
        WriteOp::CalendarSourceReplaceEvents {
            source_id,
            ctag,
            sync_token,
            synced_at,
            window_start,
            events,
        } => replace_calendar_source_events(
            tx,
            *source_id,
            ctag,
            sync_token,
            *synced_at,
            window_start,
            events,
        )
        .map_err(write_calendar),
        WriteOp::CalendarClearAllEvents => clear_all_calendar_events(tx).map_err(write_calendar),
        _ => Ok(()),
    }
}

fn apply_notes_op(tx: &rusqlite::Transaction<'_>, op: &WriteOp) -> Result<(), StoreError> {
    let write_notes = |e| StoreError::sqlite("writing notes and tasks", e);
    match op {
        WriteOp::FlashNotePut(row) => put_flash_note(tx, row).map_err(write_notes),
        WriteOp::FlashNoteSoftDelete {
            id,
            deleted_at,
            updated_at,
        } => soft_delete_flash_note(tx, id, *deleted_at, *updated_at).map_err(write_notes),
        WriteOp::FlashTaskPut(row) => put_flash_task(tx, row).map_err(write_notes),
        WriteOp::FlashTaskSoftDelete {
            id,
            deleted_at,
            updated_at,
        } => soft_delete_flash_task(tx, id, *deleted_at, *updated_at).map_err(write_notes),
        _ => Ok(()),
    }
}

fn apply_plugin_meta_op(tx: &rusqlite::Transaction<'_>, op: &WriteOp) -> Result<(), StoreError> {
    match op {
        WriteOp::PluginCommandMetaPut {
            plugin_id,
            command_id,
            subtitle,
            updated_at,
        } => put_plugin_command_meta(tx, plugin_id, command_id, subtitle, *updated_at)
            .map_err(|e| StoreError::sqlite("writing plugin command metadata", e)),
        WriteOp::PluginCommandMetaDelete {
            plugin_id,
            command_id,
        } => delete_plugin_command_meta(tx, plugin_id, command_id)
            .map_err(|e| StoreError::sqlite("deleting plugin command metadata", e)),
        WriteOp::PluginCommandMetaClearPlugin { plugin_id } => {
            clear_plugin_command_meta_for_plugin(tx, plugin_id)
                .map_err(|e| StoreError::sqlite("clearing plugin command metadata", e))
        }
        _ => Ok(()),
    }
}

fn apply_focus_dictation_op(
    tx: &rusqlite::Transaction<'_>,
    op: &WriteOp,
) -> Result<(), StoreError> {
    let write_focus = |e| StoreError::sqlite("writing focus rows", e);
    let write_dictation = |e| StoreError::sqlite("writing dictation rows", e);
    match op {
        WriteOp::FocusCategoryPut(row) => put_focus_category(tx, row).map_err(write_focus),
        WriteOp::FocusCategoryDelete { id } => delete_focus_category(tx, id).map_err(write_focus),
        WriteOp::FocusSessionPut(row) => put_focus_session(tx, row).map_err(write_focus),
        WriteOp::FocusSessionClear => clear_focus_session(tx).map_err(write_focus),
        WriteOp::DictationHistoryPut(row) => {
            put_dictation_history(tx, row).map_err(write_dictation)
        }
        WriteOp::DictationHistoryDelete { id } => {
            delete_dictation_history(tx, id).map_err(write_dictation)
        }
        WriteOp::DictationHistoryClear => clear_dictation_history(tx).map_err(write_dictation),
        _ => Ok(()),
    }
}

fn apply_ai_op(tx: &rusqlite::Transaction<'_>, op: &WriteOp) -> Result<(), StoreError> {
    let write_ai = |e| StoreError::sqlite("writing ai rows", e);
    match op {
        WriteOp::AiCommandPut(row) => put_ai_command(tx, row).map_err(write_ai),
        WriteOp::AiCommandDelete { id } => delete_ai_command(tx, id).map_err(write_ai),
        WriteOp::AiChatPut(row) => put_ai_chat(tx, row).map_err(write_ai),
        WriteOp::AiChatDelete { id } => delete_ai_chat(tx, id).map_err(write_ai),
        WriteOp::AiMessagePut(row) => put_ai_message(tx, row).map_err(write_ai),
        WriteOp::AiMessageDelete { id } => delete_ai_message(tx, id).map_err(write_ai),
        WriteOp::AiMessagesDeleteAfter {
            chat_id,
            after_created_at,
        } => delete_ai_messages_after(tx, chat_id, *after_created_at).map_err(write_ai),
        WriteOp::AiModelCachePut(row) => put_ai_model_cache(tx, row).map_err(write_ai),
        WriteOp::AiModelCacheReplace { provider, rows } => {
            replace_ai_model_cache_provider(tx, provider, rows).map_err(write_ai)
        }
        WriteOp::AiModelCacheDeleteProvider { provider } => {
            delete_ai_model_cache_provider(tx, provider).map_err(write_ai)
        }
        WriteOp::AiMemoryPut(row) => put_ai_memory(tx, row).map_err(write_ai),
        WriteOp::AiMemoryDelete { id } => delete_ai_memory(tx, id).map_err(write_ai),
        WriteOp::AiMemoryClear => clear_ai_memories(tx).map_err(write_ai),
        WriteOp::AiQuickHistoryPut(row) => put_ai_quick_history(tx, row).map_err(write_ai),
        WriteOp::AiQuickHistoryClear => clear_ai_quick_history(tx).map_err(write_ai),
        _ => Ok(()),
    }
}
