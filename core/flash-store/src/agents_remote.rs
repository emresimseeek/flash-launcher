//! SQLite persistence for Flash Sparks Phase 2 remote environments:
//! - `agent_environments` (paired machine metadata; zero secrets stored here)
//! - `agent_project_links` (cross-machine project ID mapping)
//! - `agent_remote_outbox` (durable monotonic event outbox for sleep/reboot-resilient SSE replay)
//! - `agent_remote_pending_ops` (offline cancel/command queue flushed on reconnect)

use std::fmt;

use rusqlite::{Connection, Row, Transaction, params};

use crate::error::StoreError;
use crate::open::{ReaderConn, WriterConn};

/// One paired remote machine metadata row (`agent_environments`; zero secrets).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentEnvironmentRow {
    /// Self-certifying remote peer environment ID (`env_*`).
    pub id: String,
    /// User-friendly machine name.
    pub label: String,
    /// OS tag (`"macos"`, `"windows"`, `"linux"`).
    pub os: String,
    /// Transport adapter (`"tailscale_serve"`, `"cloudflare_tunnel"`, `"custom_https"`, `"lan"`).
    pub transport: String,
    /// Base HTTPS/HTTP URL (never includes credentials).
    pub endpoint_url: String,
    /// Lowercase SHA-256 hex fingerprint of the peer's `Ed25519` public key.
    pub fingerprint_hex: String,
    /// Live status (`"online"`, `"offline"`, `"revoked"`, `"pairing"`).
    pub status: String,
    /// Last successful heartbeat/RPC timestamp (Unix ms).
    pub last_seen_at: Option<i64>,
    /// Highest processed durable outbox sequence from this peer.
    pub last_event_seq: i64,
    /// Local maximum approval policy ceiling for delegations to this peer.
    pub remote_max_policy: String,
    /// Whether the coordinator maintains an automatic SSE subscription.
    pub auto_connect: bool,
    /// Opt-in T3 Connect flag allowing this paired peer to see and continue Host-local sessions.
    pub share_local_sessions: bool,
    /// Creation timestamp (Unix ms).
    pub created_at: i64,
    /// Last update timestamp (Unix ms).
    pub updated_at: i64,
}

/// Explicit local-to-remote project mapping (`agent_project_links`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentProjectLinkRow {
    /// Local project identifier.
    pub local_project_id: String,
    /// Paired remote environment identifier.
    pub environment_id: String,
    /// Remote host project identifier.
    pub remote_project_id: String,
    /// Last update timestamp (Unix ms).
    pub updated_at: i64,
}

/// One durable remote event outbox row (`agent_remote_outbox`).
#[derive(Clone, PartialEq, Eq)]
pub struct AgentRemoteOutboxRow {
    /// Monotonic sequence number (`> 0`).
    pub seq: i64,
    /// Target paired peer environment ID.
    pub target_peer_id: String,
    /// Event kind (`"approval_requested"`, `"secret_requested"`, `"run_terminal"`, etc.).
    pub kind: String,
    /// JSON event payload (redacted in `Debug`).
    pub payload_json: String,
    /// Creation timestamp (Unix ms).
    pub created_at: i64,
}

impl fmt::Debug for AgentRemoteOutboxRow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AgentRemoteOutboxRow")
            .field("seq", &self.seq)
            .field("target_peer_id", &self.target_peer_id)
            .field("kind", &self.kind)
            .field("payload_json", &"***")
            .field("created_at", &self.created_at)
            .finish()
    }
}

/// One queued offline remote operation (`agent_remote_pending_ops`) flushed on reconnect.
#[derive(Clone, PartialEq, Eq)]
pub struct AgentRemotePendingOpRow {
    /// Stable pending op identifier.
    pub id: String,
    /// Target remote environment identifier.
    pub environment_id: String,
    /// Operation kind (e.g. `"run_cancel"`, `"child_cancel"`).
    pub op_kind: String,
    /// Serialized command JSON (redacted in `Debug`).
    pub payload_json: String,
    /// Creation timestamp (Unix ms).
    pub created_at: i64,
}

impl fmt::Debug for AgentRemotePendingOpRow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AgentRemotePendingOpRow")
            .field("id", &self.id)
            .field("environment_id", &self.environment_id)
            .field("op_kind", &self.op_kind)
            .field("payload_json", &"***")
            .field("created_at", &self.created_at)
            .finish()
    }
}

/// Write operations for Phase 2 Flash Sparks remote environment tables.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentRemoteWriteOp {
    /// Upserts one paired remote environment row (`ON CONFLICT DO UPDATE`, preserving children).
    EnvironmentPut(AgentEnvironmentRow),
    /// Deletes one paired remote environment row (cascades project links and pending ops).
    EnvironmentDelete {
        /// Environment identifier.
        id: String,
    },
    /// Advances `last_event_seq` monotonically for an environment.
    EnvironmentCursorAdvance {
        /// Environment identifier.
        id: String,
        /// New outbox sequence cursor.
        last_event_seq: i64,
        /// Timestamp (Unix ms).
        last_seen_at: i64,
    },
    /// Upserts one explicit local-to-remote project mapping.
    ProjectLinkPut(AgentProjectLinkRow),
    /// Deletes one explicit local-to-remote project mapping.
    ProjectLinkDelete {
        /// Local project identifier.
        local_project_id: String,
        /// Remote environment identifier.
        environment_id: String,
    },
    /// Inserts one durable remote outbox row with an explicit or auto-assigned `seq`.
    OutboxInsert(AgentRemoteOutboxRow),
    /// Prunes remote outbox rows older than `cutoff_ms` or targeting a revoked peer.
    OutboxPrune {
        /// Optional specific peer whose outbox should be purged completely.
        target_peer_id: Option<String>,
        /// Exclusive cutoff timestamp (Unix ms).
        cutoff_ms: i64,
    },
    /// Enqueues an offline remote operation for reconnect flush.
    PendingOpPut(AgentRemotePendingOpRow),
    /// Removes a flushed or obsolete pending remote operation.
    PendingOpDelete {
        /// Pending op identifier.
        id: String,
    },
}

pub(crate) fn apply_agent_remote_op(
    tx: &Transaction<'_>,
    op: &AgentRemoteWriteOp,
) -> Result<(), StoreError> {
    let err = |e| StoreError::sqlite("writing remote agent rows", e);
    match op {
        AgentRemoteWriteOp::EnvironmentPut(row) => put_environment(tx, row).map_err(err),
        AgentRemoteWriteOp::EnvironmentDelete { id } => tx
            .execute("DELETE FROM agent_environments WHERE id = ?1", params![id])
            .map(|_| ())
            .map_err(err),
        AgentRemoteWriteOp::EnvironmentCursorAdvance {
            id,
            last_event_seq,
            last_seen_at,
        } => tx
            .execute(
                "UPDATE agent_environments
                 SET last_event_seq = MAX(last_event_seq, ?2),
                     last_seen_at = ?3,
                     updated_at = ?3
                 WHERE id = ?1",
                params![id, last_event_seq, last_seen_at],
            )
            .map(|_| ())
            .map_err(err),
        AgentRemoteWriteOp::ProjectLinkPut(row) => tx
            .execute(
                "INSERT INTO agent_project_links
                 (local_project_id, environment_id, remote_project_id, updated_at)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(local_project_id, environment_id) DO UPDATE SET
                     remote_project_id = excluded.remote_project_id,
                     updated_at = excluded.updated_at",
                params![
                    row.local_project_id,
                    row.environment_id,
                    row.remote_project_id,
                    row.updated_at,
                ],
            )
            .map(|_| ())
            .map_err(err),
        AgentRemoteWriteOp::ProjectLinkDelete {
            local_project_id,
            environment_id,
        } => tx
            .execute(
                "DELETE FROM agent_project_links
                 WHERE local_project_id = ?1 AND environment_id = ?2",
                params![local_project_id, environment_id],
            )
            .map(|_| ())
            .map_err(err),
        AgentRemoteWriteOp::OutboxInsert(row) => insert_outbox(tx, row).map_err(err),
        AgentRemoteWriteOp::OutboxPrune {
            target_peer_id,
            cutoff_ms,
        } => {
            if let Some(peer_id) = target_peer_id {
                tx.execute(
                    "DELETE FROM agent_remote_outbox WHERE target_peer_id = ?1",
                    params![peer_id],
                )
                .map(|_| ())
                .map_err(err)
            } else {
                tx.execute(
                    "DELETE FROM agent_remote_outbox WHERE created_at < ?1",
                    params![cutoff_ms],
                )
                .map(|_| ())
                .map_err(err)
            }
        }
        AgentRemoteWriteOp::PendingOpPut(row) => tx
            .execute(
                "INSERT INTO agent_remote_pending_ops
                 (id, environment_id, op_kind, payload_json, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(id) DO UPDATE SET
                     op_kind = excluded.op_kind,
                     payload_json = excluded.payload_json,
                     created_at = excluded.created_at",
                params![
                    row.id,
                    row.environment_id,
                    row.op_kind,
                    row.payload_json,
                    row.created_at,
                ],
            )
            .map(|_| ())
            .map_err(err),
        AgentRemoteWriteOp::PendingOpDelete { id } => tx
            .execute(
                "DELETE FROM agent_remote_pending_ops WHERE id = ?1",
                params![id],
            )
            .map(|_| ())
            .map_err(err),
    }
}

fn put_environment(tx: &Transaction<'_>, row: &AgentEnvironmentRow) -> rusqlite::Result<()> {
    tx.execute(
        "INSERT INTO agent_environments
         (id, label, os, transport, endpoint_url, fingerprint_hex, status, last_seen_at,
          last_event_seq, remote_max_policy, auto_connect, share_local_sessions, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
         ON CONFLICT(id) DO UPDATE SET
             label = excluded.label,
             os = excluded.os,
             transport = excluded.transport,
             endpoint_url = excluded.endpoint_url,
             fingerprint_hex = excluded.fingerprint_hex,
             status = excluded.status,
             last_seen_at = excluded.last_seen_at,
             last_event_seq = MAX(agent_environments.last_event_seq, excluded.last_event_seq),
             remote_max_policy = excluded.remote_max_policy,
             auto_connect = excluded.auto_connect,
             share_local_sessions = excluded.share_local_sessions,
             updated_at = excluded.updated_at",
        params![
            row.id,
            row.label,
            row.os,
            row.transport,
            row.endpoint_url,
            row.fingerprint_hex,
            row.status,
            row.last_seen_at,
            row.last_event_seq,
            row.remote_max_policy,
            i64::from(row.auto_connect),
            i64::from(row.share_local_sessions),
            row.created_at,
            row.updated_at,
        ],
    )?;
    Ok(())
}

fn insert_outbox(tx: &Transaction<'_>, row: &AgentRemoteOutboxRow) -> rusqlite::Result<()> {
    if row.seq > 0 {
        tx.execute(
            "INSERT INTO agent_remote_outbox (seq, target_peer_id, kind, payload_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(seq) DO NOTHING",
            params![
                row.seq,
                row.target_peer_id,
                row.kind,
                row.payload_json,
                row.created_at,
            ],
        )?;
    } else {
        tx.execute(
            "INSERT INTO agent_remote_outbox (target_peer_id, kind, payload_json, created_at)
             VALUES (?1, ?2, ?3, ?4)",
            params![
                row.target_peer_id,
                row.kind,
                row.payload_json,
                row.created_at
            ],
        )?;
    }
    Ok(())
}

impl WriterConn {
    /// Loads all paired remote environment metadata rows.
    pub fn load_agent_environments(&self) -> Result<Vec<AgentEnvironmentRow>, StoreError> {
        load_environments_conn(&self.conn)
    }

    /// Loads all explicit local-to-remote project links.
    pub fn load_agent_project_links(&self) -> Result<Vec<AgentProjectLinkRow>, StoreError> {
        load_project_links_conn(&self.conn)
    }

    /// Returns the highest sequence number currently stored in `agent_remote_outbox` (`0` if empty).
    pub fn max_agent_remote_outbox_seq(&self) -> Result<i64, StoreError> {
        max_outbox_seq_conn(&self.conn)
    }

    /// Loads durable outbox rows for `target_peer_id` with `seq > since_seq` ordered ascending.
    pub fn load_agent_remote_outbox_after(
        &self,
        target_peer_id: &str,
        since_seq: i64,
        limit: usize,
    ) -> Result<Vec<AgentRemoteOutboxRow>, StoreError> {
        load_outbox_after_conn(&self.conn, target_peer_id, since_seq, limit)
    }

    /// Loads all queued offline remote operations ordered oldest first.
    pub fn load_agent_remote_pending_ops(
        &self,
    ) -> Result<Vec<AgentRemotePendingOpRow>, StoreError> {
        load_pending_ops_conn(&self.conn)
    }
}

impl ReaderConn {
    /// Loads all paired remote environment metadata rows.
    pub fn load_agent_environments(&self) -> Result<Vec<AgentEnvironmentRow>, StoreError> {
        load_environments_conn(self.db())
    }

    /// Loads all explicit local-to-remote project links.
    pub fn load_agent_project_links(&self) -> Result<Vec<AgentProjectLinkRow>, StoreError> {
        load_project_links_conn(self.db())
    }

    /// Returns the highest sequence number currently stored in `agent_remote_outbox` (`0` if empty).
    pub fn max_agent_remote_outbox_seq(&self) -> Result<i64, StoreError> {
        max_outbox_seq_conn(self.db())
    }

    /// Loads durable outbox rows for `target_peer_id` with `seq > since_seq` ordered ascending.
    pub fn load_agent_remote_outbox_after(
        &self,
        target_peer_id: &str,
        since_seq: i64,
        limit: usize,
    ) -> Result<Vec<AgentRemoteOutboxRow>, StoreError> {
        load_outbox_after_conn(self.db(), target_peer_id, since_seq, limit)
    }

    /// Loads all queued offline remote operations ordered oldest first.
    pub fn load_agent_remote_pending_ops(
        &self,
    ) -> Result<Vec<AgentRemotePendingOpRow>, StoreError> {
        load_pending_ops_conn(self.db())
    }
}

fn decode_environment(row: &Row<'_>) -> rusqlite::Result<AgentEnvironmentRow> {
    Ok(AgentEnvironmentRow {
        id: row.get(0)?,
        label: row.get(1)?,
        os: row.get(2)?,
        transport: row.get(3)?,
        endpoint_url: row.get(4)?,
        fingerprint_hex: row.get(5)?,
        status: row.get(6)?,
        last_seen_at: row.get(7)?,
        last_event_seq: row.get(8)?,
        remote_max_policy: row.get(9)?,
        auto_connect: row.get::<_, i64>(10)? != 0,
        share_local_sessions: row.get::<_, i64>(11)? != 0,
        created_at: row.get(12)?,
        updated_at: row.get(13)?,
    })
}

fn load_environments_conn(conn: &Connection) -> Result<Vec<AgentEnvironmentRow>, StoreError> {
    let mut stmt = conn
        .prepare(
            "SELECT id, label, os, transport, endpoint_url, fingerprint_hex, status,
                    last_seen_at, last_event_seq, remote_max_policy, auto_connect,
                    share_local_sessions, created_at, updated_at
             FROM agent_environments
             ORDER BY label ASC, id ASC",
        )
        .map_err(|e| StoreError::sqlite("preparing agent_environments query", e))?;
    let rows = stmt
        .query_map([], decode_environment)
        .map_err(|e| StoreError::sqlite("reading agent_environments", e))?;
    let mut out = Vec::new();
    for item in rows {
        out.push(item.map_err(|e| StoreError::sqlite("decoding agent_environments row", e))?);
    }
    Ok(out)
}

fn load_project_links_conn(conn: &Connection) -> Result<Vec<AgentProjectLinkRow>, StoreError> {
    let mut stmt = conn
        .prepare(
            "SELECT local_project_id, environment_id, remote_project_id, updated_at
             FROM agent_project_links
             ORDER BY updated_at DESC",
        )
        .map_err(|e| StoreError::sqlite("preparing agent_project_links query", e))?;
    let rows = stmt
        .query_map([], |row| {
            Ok(AgentProjectLinkRow {
                local_project_id: row.get(0)?,
                environment_id: row.get(1)?,
                remote_project_id: row.get(2)?,
                updated_at: row.get(3)?,
            })
        })
        .map_err(|e| StoreError::sqlite("reading agent_project_links", e))?;
    let mut out = Vec::new();
    for item in rows {
        out.push(item.map_err(|e| StoreError::sqlite("decoding agent_project_links row", e))?);
    }
    Ok(out)
}

fn max_outbox_seq_conn(conn: &Connection) -> Result<i64, StoreError> {
    let table_max: i64 = conn
        .query_row(
            "SELECT COALESCE(MAX(seq), 0) FROM agent_remote_outbox",
            [],
            |row| row.get(0),
        )
        .map_err(|e| StoreError::sqlite("reading max agent_remote_outbox seq", e))?;
    // `sqlite_sequence` persists the monotonic AUTOINCREMENT high-water mark even after
    // `OutboxPrune` deletes all rows, preventing sequence regression across Host restarts.
    let seq_max: i64 = conn
        .query_row(
            "SELECT COALESCE(seq, 0) FROM sqlite_sequence WHERE name = 'agent_remote_outbox'",
            [],
            |row| row.get(0),
        )
        .unwrap_or(0);
    Ok(table_max.max(seq_max))
}

fn load_outbox_after_conn(
    conn: &Connection,
    target_peer_id: &str,
    since_seq: i64,
    limit: usize,
) -> Result<Vec<AgentRemoteOutboxRow>, StoreError> {
    let lim = i64::try_from(limit.clamp(1, 5_000)).unwrap_or(5_000);
    let mut stmt = conn
        .prepare(
            "SELECT seq, target_peer_id, kind, payload_json, created_at
             FROM agent_remote_outbox
             WHERE target_peer_id = ?1 AND seq > ?2
             ORDER BY seq ASC
             LIMIT ?3",
        )
        .map_err(|e| StoreError::sqlite("preparing agent_remote_outbox query", e))?;
    let rows = stmt
        .query_map(params![target_peer_id, since_seq, lim], |row| {
            Ok(AgentRemoteOutboxRow {
                seq: row.get(0)?,
                target_peer_id: row.get(1)?,
                kind: row.get(2)?,
                payload_json: row.get(3)?,
                created_at: row.get(4)?,
            })
        })
        .map_err(|e| StoreError::sqlite("reading agent_remote_outbox", e))?;
    let mut out = Vec::new();
    for item in rows {
        out.push(item.map_err(|e| StoreError::sqlite("decoding agent_remote_outbox row", e))?);
    }
    Ok(out)
}

fn load_pending_ops_conn(conn: &Connection) -> Result<Vec<AgentRemotePendingOpRow>, StoreError> {
    let mut stmt = conn
        .prepare(
            "SELECT id, environment_id, op_kind, payload_json, created_at
             FROM agent_remote_pending_ops
             ORDER BY created_at ASC, id ASC",
        )
        .map_err(|e| StoreError::sqlite("preparing agent_remote_pending_ops query", e))?;
    let rows = stmt
        .query_map([], |row| {
            Ok(AgentRemotePendingOpRow {
                id: row.get(0)?,
                environment_id: row.get(1)?,
                op_kind: row.get(2)?,
                payload_json: row.get(3)?,
                created_at: row.get(4)?,
            })
        })
        .map_err(|e| StoreError::sqlite("reading agent_remote_pending_ops", e))?;
    let mut out = Vec::new();
    for item in rows {
        out.push(item.map_err(|e| StoreError::sqlite("decoding agent_remote_pending_ops row", e))?);
    }
    Ok(out)
}
