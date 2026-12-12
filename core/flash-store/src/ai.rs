//! Local SQLite persistence for Flash AI (custom commands, chats, messages, memories, Quick AI history).

use rusqlite::{Connection, params};

use crate::error::StoreError;
use crate::open::{ReaderConn, WriterConn};

/// Maximum Quick AI history entries kept on disk.
pub const MAX_AI_QUICK_HISTORY: usize = 200;

/// Maximum AI memories kept on disk.
pub const MAX_AI_MEMORIES: usize = 200;

/// One persisted user/custom AI command row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiCommandRow {
    /// Stable command identifier.
    pub id: String,
    /// Display title.
    pub title: String,
    /// Prompt template supporting `{selection}`, `{clipboard}`, `{argument}`.
    pub prompt: String,
    /// Optional icon key.
    pub icon: String,
    /// Optional provider override (empty = default provider).
    pub provider: String,
    /// Optional model override (empty = default model).
    pub model: String,
    /// Temperature stored as tenths or string (empty = default).
    pub temperature: String,
    /// Updated timestamp (Unix ms).
    pub updated_at: i64,
}

/// One persisted AI chat thread header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiChatRow {
    /// Stable chat identifier.
    pub id: String,
    /// Chat title.
    pub title: String,
    /// Provider id (empty = default).
    pub provider: String,
    /// Model id (empty = default).
    pub model: String,
    /// Whether pinned to the top of the sidebar.
    pub pinned: bool,
    /// Whether archived.
    pub archived: bool,
    /// Created timestamp (Unix ms).
    pub created_at: i64,
    /// Updated timestamp (Unix ms).
    pub updated_at: i64,
}

/// One persisted turn inside an AI chat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiMessageRow {
    /// Stable message identifier.
    pub id: String,
    /// Owning chat identifier.
    pub chat_id: String,
    /// Turn role (`"user"` or `"assistant"`).
    pub role: String,
    /// Markdown text content.
    pub content: String,
    /// Model used for assistant messages.
    pub model: String,
    /// Comma-separated `@context` tags attached to this turn.
    pub context_tags: String,
    /// Created timestamp (Unix ms).
    pub created_at: i64,
}

/// One persisted opt-in local AI memory entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiMemoryRow {
    /// Stable memory identifier.
    pub id: String,
    /// Short factual memory line.
    pub content: String,
    /// Created timestamp (Unix ms).
    pub created_at: i64,
}

/// One persisted Quick AI prompt/response history entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiQuickHistoryRow {
    /// Stable history entry identifier.
    pub id: String,
    /// User prompt.
    pub prompt: String,
    /// Model response.
    pub response: String,
    /// Provider id used.
    pub provider: String,
    /// Model id used.
    pub model: String,
    /// Created timestamp (Unix ms).
    pub created_at: i64,
}

impl WriterConn {
    /// Loads all custom AI commands.
    pub fn load_ai_commands(&self) -> Result<Vec<AiCommandRow>, StoreError> {
        load_ai_commands_conn(&self.conn)
    }

    /// Loads all AI chat headers.
    pub fn load_ai_chats(&self) -> Result<Vec<AiChatRow>, StoreError> {
        load_ai_chats_conn(&self.conn)
    }

    /// Loads messages for one AI chat.
    pub fn load_ai_messages(&self, chat_id: &str) -> Result<Vec<AiMessageRow>, StoreError> {
        load_ai_messages_conn(&self.conn, chat_id)
    }

    /// Loads all local AI memories.
    pub fn load_ai_memories(&self) -> Result<Vec<AiMemoryRow>, StoreError> {
        load_ai_memories_conn(&self.conn)
    }

    /// Loads Quick AI history entries.
    pub fn load_ai_quick_history(&self) -> Result<Vec<AiQuickHistoryRow>, StoreError> {
        load_ai_quick_history_conn(&self.conn)
    }
}

impl ReaderConn {
    /// Loads all custom AI commands.
    pub fn load_ai_commands(&self) -> Result<Vec<AiCommandRow>, StoreError> {
        load_ai_commands_conn(self.db())
    }

    /// Loads all AI chat headers.
    pub fn load_ai_chats(&self) -> Result<Vec<AiChatRow>, StoreError> {
        load_ai_chats_conn(self.db())
    }

    /// Loads messages for one AI chat.
    pub fn load_ai_messages(&self, chat_id: &str) -> Result<Vec<AiMessageRow>, StoreError> {
        load_ai_messages_conn(self.db(), chat_id)
    }

    /// Loads all local AI memories.
    pub fn load_ai_memories(&self) -> Result<Vec<AiMemoryRow>, StoreError> {
        load_ai_memories_conn(self.db())
    }

    /// Loads Quick AI history entries.
    pub fn load_ai_quick_history(&self) -> Result<Vec<AiQuickHistoryRow>, StoreError> {
        load_ai_quick_history_conn(self.db())
    }
}

fn load_ai_commands_conn(conn: &Connection) -> Result<Vec<AiCommandRow>, StoreError> {
    let mut stmt = conn
        .prepare(
            "SELECT id, title, prompt, icon, provider, model, temperature, updated_at
             FROM ai_commands ORDER BY title COLLATE NOCASE ASC",
        )
        .map_err(|e| StoreError::sqlite("preparing ai_commands query", e))?;
    let rows = stmt
        .query_map([], |row| {
            Ok(AiCommandRow {
                id: row.get(0)?,
                title: row.get(1)?,
                prompt: row.get(2)?,
                icon: row.get(3)?,
                provider: row.get(4)?,
                model: row.get(5)?,
                temperature: row.get(6)?,
                updated_at: row.get(7)?,
            })
        })
        .map_err(|e| StoreError::sqlite("reading ai_commands", e))?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r.map_err(|e| StoreError::sqlite("decoding ai_commands row", e))?);
    }
    Ok(out)
}

fn load_ai_chats_conn(conn: &Connection) -> Result<Vec<AiChatRow>, StoreError> {
    let mut stmt = conn
        .prepare(
            "SELECT id, title, provider, model, pinned, archived, created_at, updated_at
             FROM ai_chats ORDER BY pinned DESC, updated_at DESC",
        )
        .map_err(|e| StoreError::sqlite("preparing ai_chats query", e))?;
    let rows = stmt
        .query_map([], |row| {
            Ok(AiChatRow {
                id: row.get(0)?,
                title: row.get(1)?,
                provider: row.get(2)?,
                model: row.get(3)?,
                pinned: row.get::<_, i64>(4)? != 0,
                archived: row.get::<_, i64>(5)? != 0,
                created_at: row.get(6)?,
                updated_at: row.get(7)?,
            })
        })
        .map_err(|e| StoreError::sqlite("reading ai_chats", e))?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r.map_err(|e| StoreError::sqlite("decoding ai_chats row", e))?);
    }
    Ok(out)
}

fn load_ai_messages_conn(
    conn: &Connection,
    chat_id: &str,
) -> Result<Vec<AiMessageRow>, StoreError> {
    let mut stmt = conn
        .prepare(
            "SELECT id, chat_id, role, content, model, context_tags, created_at
             FROM ai_messages WHERE chat_id = ?1 ORDER BY created_at ASC, id ASC",
        )
        .map_err(|e| StoreError::sqlite("preparing ai_messages query", e))?;
    let rows = stmt
        .query_map(params![chat_id], |row| {
            Ok(AiMessageRow {
                id: row.get(0)?,
                chat_id: row.get(1)?,
                role: row.get(2)?,
                content: row.get(3)?,
                model: row.get(4)?,
                context_tags: row.get(5)?,
                created_at: row.get(6)?,
            })
        })
        .map_err(|e| StoreError::sqlite("reading ai_messages", e))?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r.map_err(|e| StoreError::sqlite("decoding ai_messages row", e))?);
    }
    Ok(out)
}

fn load_ai_memories_conn(conn: &Connection) -> Result<Vec<AiMemoryRow>, StoreError> {
    let mut stmt = conn
        .prepare(
            "SELECT id, content, created_at FROM ai_memories ORDER BY created_at DESC LIMIT ?1",
        )
        .map_err(|e| StoreError::sqlite("preparing ai_memories query", e))?;
    let limit = i64::try_from(MAX_AI_MEMORIES).unwrap_or(200);
    let rows = stmt
        .query_map(params![limit], |row| {
            Ok(AiMemoryRow {
                id: row.get(0)?,
                content: row.get(1)?,
                created_at: row.get(2)?,
            })
        })
        .map_err(|e| StoreError::sqlite("reading ai_memories", e))?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r.map_err(|e| StoreError::sqlite("decoding ai_memories row", e))?);
    }
    Ok(out)
}

fn load_ai_quick_history_conn(conn: &Connection) -> Result<Vec<AiQuickHistoryRow>, StoreError> {
    let mut stmt = conn
        .prepare(
            "SELECT id, prompt, response, provider, model, created_at
             FROM ai_quick_history ORDER BY created_at DESC LIMIT ?1",
        )
        .map_err(|e| StoreError::sqlite("preparing ai_quick_history query", e))?;
    let limit = i64::try_from(MAX_AI_QUICK_HISTORY).unwrap_or(200);
    let rows = stmt
        .query_map(params![limit], |row| {
            Ok(AiQuickHistoryRow {
                id: row.get(0)?,
                prompt: row.get(1)?,
                response: row.get(2)?,
                provider: row.get(3)?,
                model: row.get(4)?,
                created_at: row.get(5)?,
            })
        })
        .map_err(|e| StoreError::sqlite("reading ai_quick_history", e))?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r.map_err(|e| StoreError::sqlite("decoding ai_quick_history row", e))?);
    }
    Ok(out)
}

pub(crate) fn put_ai_command(
    tx: &rusqlite::Transaction<'_>,
    row: &AiCommandRow,
) -> rusqlite::Result<()> {
    tx.execute(
        "INSERT OR REPLACE INTO ai_commands
         (id, title, prompt, icon, provider, model, temperature, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            row.id,
            row.title,
            row.prompt,
            row.icon,
            row.provider,
            row.model,
            row.temperature,
            row.updated_at,
        ],
    )?;
    Ok(())
}

pub(crate) fn delete_ai_command(tx: &rusqlite::Transaction<'_>, id: &str) -> rusqlite::Result<()> {
    tx.execute("DELETE FROM ai_commands WHERE id = ?1", params![id])?;
    Ok(())
}

pub(crate) fn put_ai_chat(tx: &rusqlite::Transaction<'_>, row: &AiChatRow) -> rusqlite::Result<()> {
    tx.execute(
        "INSERT OR REPLACE INTO ai_chats
         (id, title, provider, model, pinned, archived, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            row.id,
            row.title,
            row.provider,
            row.model,
            i64::from(row.pinned),
            i64::from(row.archived),
            row.created_at,
            row.updated_at,
        ],
    )?;
    Ok(())
}

pub(crate) fn delete_ai_chat(tx: &rusqlite::Transaction<'_>, id: &str) -> rusqlite::Result<()> {
    tx.execute("DELETE FROM ai_messages WHERE chat_id = ?1", params![id])?;
    tx.execute("DELETE FROM ai_chats WHERE id = ?1", params![id])?;
    Ok(())
}

pub(crate) fn put_ai_message(
    tx: &rusqlite::Transaction<'_>,
    row: &AiMessageRow,
) -> rusqlite::Result<()> {
    tx.execute(
        "INSERT OR REPLACE INTO ai_messages
         (id, chat_id, role, content, model, context_tags, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            row.id,
            row.chat_id,
            row.role,
            row.content,
            row.model,
            row.context_tags,
            row.created_at,
        ],
    )?;
    Ok(())
}

pub(crate) fn put_ai_memory(
    tx: &rusqlite::Transaction<'_>,
    row: &AiMemoryRow,
) -> rusqlite::Result<()> {
    tx.execute(
        "INSERT OR REPLACE INTO ai_memories (id, content, created_at) VALUES (?1, ?2, ?3)",
        params![row.id, row.content, row.created_at],
    )?;
    let limit = i64::try_from(MAX_AI_MEMORIES).unwrap_or(200);
    tx.execute(
        "DELETE FROM ai_memories WHERE id NOT IN (
            SELECT id FROM ai_memories ORDER BY created_at DESC LIMIT ?1
         )",
        params![limit],
    )?;
    Ok(())
}

pub(crate) fn delete_ai_memory(tx: &rusqlite::Transaction<'_>, id: &str) -> rusqlite::Result<()> {
    tx.execute("DELETE FROM ai_memories WHERE id = ?1", params![id])?;
    Ok(())
}

pub(crate) fn clear_ai_memories(tx: &rusqlite::Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute("DELETE FROM ai_memories", [])?;
    Ok(())
}

pub(crate) fn put_ai_quick_history(
    tx: &rusqlite::Transaction<'_>,
    row: &AiQuickHistoryRow,
) -> rusqlite::Result<()> {
    tx.execute(
        "INSERT OR REPLACE INTO ai_quick_history
         (id, prompt, response, provider, model, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            row.id,
            row.prompt,
            row.response,
            row.provider,
            row.model,
            row.created_at,
        ],
    )?;
    let limit = i64::try_from(MAX_AI_QUICK_HISTORY).unwrap_or(200);
    tx.execute(
        "DELETE FROM ai_quick_history WHERE id NOT IN (
            SELECT id FROM ai_quick_history ORDER BY created_at DESC LIMIT ?1
         )",
        params![limit],
    )?;
    Ok(())
}

pub(crate) fn clear_ai_quick_history(tx: &rusqlite::Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute("DELETE FROM ai_quick_history", [])?;
    Ok(())
}
