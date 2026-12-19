//! SQLite for flash: the one `flash.db`, its numbered migrations and the
//! tables the core's services and plugins own.
//!
//! This crate opens connections and runs SQL, nothing else: no threads, no clock, no config. The
//! core decides when to write (one writer thread) and hands in the date it needs. Nothing here
//! logs learned data; log lines carry counts only.
#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod agents;
mod agents_mcp;
mod agents_remote;
#[cfg(test)]
mod agents_tests;
mod agents_write;
mod ai;
mod calc_history;
mod calendar;
mod clips;
mod clips_crypto;
mod dictation;
mod downgrade;
#[cfg(test)]
mod downgrade_tests;
mod error;
mod focus;
pub mod foreign;
pub mod migrations;
mod notes;
mod open;
mod plugin_meta;
mod quicklinks;
mod ranking;
mod screenshot_text;
mod shell_history;
mod snippets;
mod sync;
mod timers;
#[cfg(test)]
mod unreadable_tests;
mod web_history;
mod windows;
mod write;

pub use crate::agents::{
    AgentApprovalRow, AgentAutomationRow, AgentEventRow, AgentProjectRow, AgentRunRow,
    AgentThreadRow,
};
pub use crate::agents_mcp::{AgentProjectMcpOverrideRow, AgentProjectMcpTrustRow};
pub use crate::agents_remote::{
    AgentEnvironmentRow, AgentProjectLinkRow, AgentRemoteOutboxRow, AgentRemotePendingOpRow,
    AgentRemoteWriteOp,
};
pub use crate::ai::{
    AiChatRow, AiCommandRow, AiMemoryRow, AiMessageRow, AiModelCacheRow, AiQuickHistoryRow,
    MAX_AI_MEMORIES, MAX_AI_QUICK_HISTORY,
};
pub use crate::calc_history::{CalcHistoryPut, CalcHistoryRow};
pub use crate::calendar::{
    CalendarAccountRow, CalendarAttendeeRow, CalendarEventRow, CalendarSourceRow,
};
pub use crate::clips::{
    CLIP_HEAD_CHARS, ClipClear, ClipFull, ClipImageTextSaved, ClipPut, ClipRow,
    IMAGE_TEXT_NOT_READ, IMAGE_TEXT_NOT_WANTED, IMAGE_TEXT_READ, IMAGE_TEXT_WANTED, RemovedClip,
    START_CLIPS, SetClipPinned,
};
pub use crate::clips_crypto::{ClipRewrittenRow, ClipStoredRow};
pub use crate::dictation::{DictationHistoryRow, MAX_DICTATION_HISTORY};
pub use crate::downgrade::{SchemaInfo, prepare_downgrade, schema_info};
pub use crate::error::StoreError;
pub use crate::focus::{FocusCategoryRow, FocusSessionRow};
pub use crate::foreign::{
    ForeignDbError, PrivateCopyRead, ZedWorkspaceRow, read_private_copy, read_vscode_recent_json,
    read_zed_workspaces, sweep_private_copies,
};
pub use crate::migrations::{STEPS, Step};
pub use crate::notes::{FlashNoteRow, FlashTaskRow};
pub use crate::open::{
    CivilDate, DB_FILE, LazyReader, Opened, ReaderConn, SkippedRows, Started, WriterConn, open,
    open_reader, reads_on_this_thread, start,
};
pub use crate::plugin_meta::PluginCommandMetaRow;
pub use crate::quicklinks::QuicklinkRow;
pub use crate::ranking::RankRows;
pub use crate::screenshot_text::ScreenshotTextMeta;
pub use crate::shell_history::{MAX_SHELL_HISTORY, ShellHistoryRow};
pub use crate::snippets::SnippetRow;
pub use crate::sync::{SyncDeclinedRow, SyncHeldRow, SyncKnownRow, SyncPendingRow, SyncStateRow};
pub use crate::timers::TimerRow;
pub use crate::web_history::{WebHistoryRow, WebHistoryVisit};
pub use crate::windows::{WindowCommandRow, WindowLayoutEntryRow, WindowLayoutRow};
pub use crate::write::WriteOp;
// `StoreError::Sqlite` carries a `rusqlite::Error`; callers name that type through this crate.
pub use rusqlite;

#[cfg(test)]
pub(crate) mod test_support {
    use std::ops::Range;
    use std::path::{Path, PathBuf};

    use crate::clips::ClipPut;
    use crate::open::{CivilDate, DB_FILE};

    /// The calendar day the tests open the store on.
    pub(crate) const DAY: CivilDate = CivilDate {
        year: 2026,
        month: 11,
        day: 25,
    };

    /// A fresh folder under core/target/test-tmp, unique per test and process.
    pub(crate) fn temp_dir(name: &str) -> PathBuf {
        flash_testkit::held("flash-store", name)
    }

    /// A text clip whose FTS body is the text lowercased, which is what the core's fold does to
    /// these ASCII samples.
    pub(crate) fn text_clip(n: u8, body: &str, at_ms: i64) -> ClipPut {
        ClipPut {
            hash: [n; 32],
            kind: 1,
            text: body.to_owned(),
            fts_body: Some(body.to_lowercase()),
            formats: 0,
            source_app: "com.example.editor".to_owned(),
            at_ms,
            width: 0,
            height: 0,
            image_text_wanted: false,
            tags: String::new(),
        }
    }

    /// Fills `pages` of the closed database in `dir` with junk, the damage a bad disk leaves.
    pub(crate) fn damage_pages(dir: &Path, pages: Range<usize>) {
        let path = dir.join(DB_FILE);
        assert!(!dir.join(format!("{DB_FILE}-wal")).exists());
        // SQLite picks the page size by platform and filesystem, so it is read, not assumed.
        let page: u32 = rusqlite::Connection::open(&path)
            .unwrap()
            .pragma_query_value(None, "page_size", |row| row.get(0))
            .unwrap();
        let page = usize::try_from(page).unwrap();
        let mut bytes = std::fs::read(&path).unwrap();
        assert!(bytes.len() > pages.end * page, "{} bytes", bytes.len());
        bytes[pages.start * page..pages.end * page].fill(0xa5);
        std::fs::write(&path, &bytes).unwrap();
    }
}

#[cfg(test)]
mod tests {
    // Clipboard search runs on FTS5, so the bundled build must carry it.
    #[test]
    fn bundled_sqlite_is_new_enough_and_has_fts5() {
        assert!(
            rusqlite::version_number() >= 3_054_000,
            "{}",
            rusqlite::version()
        );
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        let mut stmt = conn.prepare("PRAGMA compile_options").unwrap();
        let options: Vec<String> = stmt
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert!(options.iter().any(|o| o == "ENABLE_FTS5"), "{options:?}");
    }
}
