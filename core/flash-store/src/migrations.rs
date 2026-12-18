//! Numbered schema steps.
//!
//! SQLite has one `user_version`, so the plugins cannot keep counters of their own: every
//! plugin's steps sit in one global list in the order they were added, each tagged with the plugin
//! that owns its tables. Steps are append-only; a golden test fails when an existing step changes.

use rusqlite_migration::{M, Migrations};

/// One schema step and the plugin that owns it.
#[derive(Debug, Clone, Copy)]
pub struct Step {
    /// The owning plugin or core service, for example `"ranking"`.
    pub owner: &'static str,
    /// The SQL applied once, inside the migration transaction.
    pub sql: &'static str,
}

/// Every step, oldest first. Step n (1-based) is done when `user_version >= n`.
pub static STEPS: &[Step] = &[
    Step {
        owner: "ranking",
        sql: "CREATE TABLE frecency (
    item_key TEXT PRIMARY KEY NOT NULL,
    stamp    REAL NOT NULL
) STRICT, WITHOUT ROWID;
CREATE TABLE query_picks (
    query    TEXT NOT NULL,
    item_key TEXT NOT NULL,
    stamp    REAL NOT NULL,
    PRIMARY KEY (query, item_key)
) STRICT, WITHOUT ROWID;",
    },
    // AUTOINCREMENT, so sqlite_sequence remembers the highest id ever used: a removed quicklink's
    // id is never handed out again, and an alias naming `quicklinks:7` cannot retarget.
    Step {
        owner: "quicklinks",
        sql: "CREATE TABLE quicklink (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    name         TEXT NOT NULL,
    url_template TEXT NOT NULL
) STRICT;",
    },
    // Text stored once in `clip`; `clip_fts` is contentless and fed the folded text, because
    // unicode61 alone does not fold Turkish. Ids are never reused, so FTS rowids stay
    // unambiguous after deletes.
    Step {
        owner: "clipboard",
        sql: "CREATE TABLE clip (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    kind         INTEGER NOT NULL,
    text         TEXT    NOT NULL,
    hash         BLOB    NOT NULL UNIQUE,
    formats      INTEGER NOT NULL,
    source_app   TEXT    NOT NULL,
    copied_at    INTEGER NOT NULL,
    last_used_at INTEGER NOT NULL
) STRICT;
CREATE INDEX clip_recent ON clip (last_used_at DESC, id DESC);
CREATE VIRTUAL TABLE clip_fts USING fts5(
    body, content = '', contentless_delete = 1, tokenize = 'unicode61', prefix = '2 3'
);",
    },
    // No UNIQUE on keyword: the conflict rule is wider than equality and lives in
    // flash-search's keyword module only, and conflicting rows loaded from disk are disabled, not
    // refused, which a UNIQUE index would contradict for older or hand-edited databases.
    // AUTOINCREMENT keeps a removed snippet's id from ever being handed out again.
    Step {
        owner: "snippets",
        sql: "CREATE TABLE snippet (
    id      INTEGER PRIMARY KEY AUTOINCREMENT,
    name    TEXT NOT NULL,
    keyword TEXT NOT NULL,
    text    TEXT NOT NULL
) STRICT;",
    },
    // One row per seed set the core has added once ("web_searches"), so a seeded quicklink the user
    // deleted is never added again, across restarts.
    Step {
        owner: "quicklinks",
        sql: "CREATE TABLE quicklink_seed (name TEXT PRIMARY KEY) STRICT;",
    },
    // An image clip's pixel size, read from its PNG header at capture; 0 for older rows and text.
    Step {
        owner: "clipboard",
        sql: "ALTER TABLE clip ADD COLUMN width INTEGER NOT NULL DEFAULT 0;
ALTER TABLE clip ADD COLUMN height INTEGER NOT NULL DEFAULT 0;",
    },
    // Whether the clip is pinned to the top of clipboard history; 0 for unpinned, 1 for pinned.
    Step {
        owner: "clipboard",
        sql: "ALTER TABLE clip ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0;",
    },
    // Active timers and the pomodoro survive a restart; keep awake stays in RAM only.
    Step {
        owner: "timers",
        sql: "CREATE TABLE timer (
    id              INTEGER PRIMARY KEY,
    kind            INTEGER NOT NULL,
    label           TEXT    NOT NULL,
    started_at      INTEGER NOT NULL,
    duration_ms     INTEGER NOT NULL,
    paused_at       INTEGER NOT NULL DEFAULT 0,
    paused_total_ms INTEGER NOT NULL DEFAULT 0,
    focus_ms        INTEGER NOT NULL DEFAULT 0,
    short_ms        INTEGER NOT NULL DEFAULT 0,
    long_ms         INTEGER NOT NULL DEFAULT 0,
    rounds          INTEGER NOT NULL DEFAULT 0
) STRICT;",
    },
    // User-defined window commands; AUTOINCREMENT keeps a removed command's id from retargeting
    // a saved alias or hotkey.
    Step {
        owner: "windows",
        sql: "CREATE TABLE window_command (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    name          TEXT NOT NULL,
    anchor        INTEGER NOT NULL,
    width         REAL NOT NULL,
    width_unit    INTEGER NOT NULL,
    height        REAL NOT NULL,
    height_unit   INTEGER NOT NULL,
    offset_x      REAL NOT NULL,
    offset_x_unit INTEGER NOT NULL,
    offset_y      REAL NOT NULL,
    offset_y_unit INTEGER NOT NULL
) STRICT;",
    },
    // Named window layouts and their ordered entries; AUTOINCREMENT keeps removed layout ids from
    // retargeting saved shortcuts.
    Step {
        owner: "windows",
        sql: "CREATE TABLE window_layout (
    id     INTEGER PRIMARY KEY AUTOINCREMENT,
    name   TEXT NOT NULL,
    others INTEGER NOT NULL
) STRICT;
CREATE TABLE window_layout_entry (
    layout_id INTEGER NOT NULL REFERENCES window_layout(id) ON DELETE CASCADE,
    position  INTEGER NOT NULL,
    app       TEXT NOT NULL,
    display   INTEGER NOT NULL,
    x         REAL NOT NULL,
    y         REAL NOT NULL,
    width     REAL NOT NULL,
    height    REAL NOT NULL,
    opens_app INTEGER NOT NULL,
    PRIMARY KEY (layout_id, position)
) STRICT;",
    },
    // Calculator history entries keyed by blake3 hash of the trimmed expression.
    Step {
        owner: "calculator",
        sql: "CREATE TABLE calc_history (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    hash       BLOB    NOT NULL UNIQUE,
    expression TEXT    NOT NULL,
    answer     TEXT    NOT NULL,
    used_at    INTEGER NOT NULL
) STRICT;",
    },
    // Recent shell commands run from Flash, capped at 100 newest rows.
    Step {
        owner: "shell",
        sql: "CREATE TABLE shell_history (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    command     TEXT    NOT NULL UNIQUE,
    last_run_at INTEGER NOT NULL
) STRICT;",
    },
    // LF-joined tags on snippets.
    Step {
        owner: "snippets",
        sql: "ALTER TABLE snippet ADD COLUMN tags TEXT NOT NULL DEFAULT '';",
    },
    // LF-joined tags and optional Open With app stable id on quicklinks.
    Step {
        owner: "quicklinks",
        sql: "ALTER TABLE quicklink ADD COLUMN tags TEXT NOT NULL DEFAULT '';
ALTER TABLE quicklink ADD COLUMN open_with TEXT NOT NULL DEFAULT '';",
    },
    // Optional user-assigned title on clipboard entries.
    Step {
        owner: "clipboard",
        sql: "ALTER TABLE clip ADD COLUMN title TEXT NOT NULL DEFAULT '';",
    },
    // Portable 128-bit sync record id on snippets; unique when assigned.
    Step {
        owner: "snippets",
        sql: "ALTER TABLE snippet ADD COLUMN sync_id TEXT;
CREATE UNIQUE INDEX snippet_sync_id ON snippet (sync_id) WHERE sync_id IS NOT NULL;",
    },
    // Portable 128-bit sync record id on quicklinks; unique when assigned.
    Step {
        owner: "quicklinks",
        sql: "ALTER TABLE quicklink ADD COLUMN sync_id TEXT;
CREATE UNIQUE INDEX quicklink_sync_id ON quicklink (sync_id) WHERE sync_id IS NOT NULL;",
    },
    // Local sync engine state, agreed item digests, pending marks, held items, and declined offers.
    Step {
        owner: "sync",
        sql: "CREATE TABLE sync_state (
    id             INTEGER PRIMARY KEY CHECK (id = 1),
    api_origin     TEXT NOT NULL,
    account_ref    TEXT NOT NULL,
    generation     INTEGER NOT NULL,
    cursor         INTEGER NOT NULL,
    format         INTEGER NOT NULL,
    is_merged      INTEGER NOT NULL,
    last_pull_at   INTEGER NOT NULL,
    last_synced_at INTEGER NOT NULL
) STRICT;
CREATE TABLE sync_known (
    item_key   TEXT PRIMARY KEY,
    revision   INTEGER NOT NULL,
    digest     BLOB NOT NULL,
    size_bytes INTEGER NOT NULL,
    extra      TEXT NOT NULL
) STRICT, WITHOUT ROWID;
CREATE TABLE sync_pending (
    item_key   TEXT PRIMARY KEY,
    changed_at INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
CREATE TABLE sync_held (
    item_key   TEXT PRIMARY KEY,
    revision   INTEGER NOT NULL,
    changed_at INTEGER NOT NULL,
    deleted    INTEGER NOT NULL,
    value      TEXT NOT NULL,
    reason     INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
CREATE TABLE sync_declined (
    item_key   TEXT PRIMARY KEY,
    revision   INTEGER NOT NULL
) STRICT, WITHOUT ROWID;",
    },
    // Where a web quicklink opens (0 = default browser, 1 = Flash web panel).
    Step {
        owner: "quicklinks",
        sql: "ALTER TABLE quicklink ADD COLUMN opens_in INTEGER NOT NULL DEFAULT 0;",
    },
    // Web panel browsing history; AUTOINCREMENT ids are never reused after delete.
    Step {
        owner: "webhistory",
        sql: "CREATE TABLE web_history (
    id       INTEGER PRIMARY KEY AUTOINCREMENT,
    url      TEXT NOT NULL UNIQUE,
    title    TEXT NOT NULL DEFAULT '',
    first_ms INTEGER NOT NULL,
    last_ms  INTEGER NOT NULL,
    visits   INTEGER NOT NULL
);
CREATE INDEX web_history_last_ms ON web_history (last_ms);",
    },
    // Background OCR state and recognized text on image clips (0 not wanted, 1 wanted, 2 read,
    // 3 not readable).
    Step {
        owner: "clipboard",
        sql: "ALTER TABLE clip ADD COLUMN image_text_state INTEGER NOT NULL DEFAULT 0;
ALTER TABLE clip ADD COLUMN image_text TEXT NOT NULL DEFAULT '';",
    },
    // Recognized text for screenshot files and its contentless FTS5 index.
    Step {
        owner: "screenshots",
        sql: "CREATE TABLE screenshot_text (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    path       TEXT NOT NULL UNIQUE,
    size_bytes INTEGER NOT NULL,
    created_ms INTEGER NOT NULL,
    state      INTEGER NOT NULL,
    text       TEXT NOT NULL
) STRICT;
CREATE VIRTUAL TABLE screenshot_fts USING fts5(
    body, content = '', contentless_delete = 1, tokenize = 'unicode61', prefix = '2 3'
);",
    },
    // Native calendar accounts, per-calendar visibility/sync state, 14-day event cache, and attendees.
    Step {
        owner: "calendar",
        sql: "CREATE TABLE calendar_account (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    provider    INTEGER NOT NULL,
    address     TEXT    NOT NULL,
    grant_id    TEXT    NOT NULL DEFAULT '',
    principal   TEXT    NOT NULL DEFAULT '',
    home_url    TEXT    NOT NULL DEFAULT '',
    state       INTEGER NOT NULL,
    reason      INTEGER NOT NULL,
    host_status INTEGER NOT NULL DEFAULT 0,
    synced_at   INTEGER NOT NULL DEFAULT 0,
    created_at  INTEGER NOT NULL,
    removing    INTEGER NOT NULL DEFAULT 0
) STRICT;
CREATE TABLE calendar_source (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id   INTEGER NOT NULL REFERENCES calendar_account(id) ON DELETE CASCADE,
    remote_id    TEXT    NOT NULL,
    name         TEXT    NOT NULL,
    color_hex    TEXT    NOT NULL DEFAULT '',
    writable     INTEGER NOT NULL DEFAULT 0,
    is_primary   INTEGER NOT NULL DEFAULT 0,
    shown        INTEGER NOT NULL DEFAULT 1,
    is_default   INTEGER NOT NULL DEFAULT 0,
    ctag         TEXT    NOT NULL DEFAULT '',
    sync_token   TEXT    NOT NULL DEFAULT '',
    synced_at    INTEGER NOT NULL DEFAULT 0,
    window_start TEXT    NOT NULL DEFAULT '',
    UNIQUE(account_id, remote_id)
) STRICT;
CREATE TABLE calendar_event (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    source_id   INTEGER NOT NULL REFERENCES calendar_source(id) ON DELETE CASCADE,
    item_key    TEXT    NOT NULL,
    instance_id TEXT    NOT NULL,
    series_id   TEXT    NOT NULL DEFAULT '',
    start_s     INTEGER NOT NULL DEFAULT 0,
    end_s       INTEGER NOT NULL DEFAULT 0,
    start_date  TEXT    NOT NULL DEFAULT '',
    end_date    TEXT    NOT NULL DEFAULT '',
    all_day     INTEGER NOT NULL DEFAULT 0,
    title       TEXT    NOT NULL,
    location    TEXT    NOT NULL DEFAULT '',
    notes       TEXT    NOT NULL DEFAULT '',
    join_url    TEXT    NOT NULL DEFAULT '',
    web_url     TEXT    NOT NULL DEFAULT '',
    flags       INTEGER NOT NULL DEFAULT 0,
    response    INTEGER NOT NULL DEFAULT 0,
    href        TEXT    NOT NULL DEFAULT '',
    etag        TEXT    NOT NULL DEFAULT ''
) STRICT;
CREATE INDEX calendar_event_source ON calendar_event (source_id);
CREATE INDEX calendar_event_start ON calendar_event (all_day, start_s, start_date);
CREATE TABLE calendar_attendee (
    event_id INTEGER NOT NULL REFERENCES calendar_event(id) ON DELETE CASCADE,
    address  TEXT    NOT NULL,
    name     TEXT    NOT NULL DEFAULT '',
    response INTEGER NOT NULL DEFAULT 0
) STRICT;
CREATE INDEX calendar_attendee_event ON calendar_attendee (event_id);",
    },
    // First-party floating Markdown notes (with FTS5 external-content index and triggers) and
    // local tasks with soft-delete tombstones for encrypted account sync.
    Step {
        owner: "notes",
        sql: "CREATE TABLE flash_notes (
    id         TEXT    PRIMARY KEY,
    title      TEXT    NOT NULL,
    body       TEXT    NOT NULL,
    pinned     INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER
) STRICT;
CREATE INDEX flash_notes_order ON flash_notes (pinned DESC, updated_at DESC) WHERE deleted_at IS NULL;
CREATE VIRTUAL TABLE flash_notes_fts USING fts5(
    title, body, content='flash_notes', tokenize='unicode61 remove_diacritics 2'
);
CREATE TRIGGER flash_notes_ai AFTER INSERT ON flash_notes WHEN new.deleted_at IS NULL BEGIN
    INSERT INTO flash_notes_fts(rowid, title, body) VALUES (new.rowid, new.title, new.body);
END;
CREATE TRIGGER flash_notes_ad AFTER DELETE ON flash_notes WHEN old.deleted_at IS NULL BEGIN
    INSERT INTO flash_notes_fts(flash_notes_fts, rowid, title, body) VALUES ('delete', old.rowid, old.title, old.body);
END;
CREATE TRIGGER flash_notes_au_live AFTER UPDATE ON flash_notes WHEN old.deleted_at IS NULL AND new.deleted_at IS NULL BEGIN
    INSERT INTO flash_notes_fts(flash_notes_fts, rowid, title, body) VALUES ('delete', old.rowid, old.title, old.body);
    INSERT INTO flash_notes_fts(rowid, title, body) VALUES (new.rowid, new.title, new.body);
END;
CREATE TRIGGER flash_notes_au_soft_del AFTER UPDATE ON flash_notes WHEN old.deleted_at IS NULL AND new.deleted_at IS NOT NULL BEGIN
    INSERT INTO flash_notes_fts(flash_notes_fts, rowid, title, body) VALUES ('delete', old.rowid, old.title, old.body);
END;
CREATE TRIGGER flash_notes_au_restore AFTER UPDATE ON flash_notes WHEN old.deleted_at IS NOT NULL AND new.deleted_at IS NULL BEGIN
    INSERT INTO flash_notes_fts(rowid, title, body) VALUES (new.rowid, new.title, new.body);
END;
CREATE TABLE flash_tasks (
    id           TEXT    PRIMARY KEY,
    title        TEXT    NOT NULL,
    notes        TEXT    NOT NULL DEFAULT '',
    priority     INTEGER NOT NULL DEFAULT 0,
    due_date     TEXT    NOT NULL DEFAULT '',
    completed    INTEGER NOT NULL DEFAULT 0,
    completed_at INTEGER,
    created_at   INTEGER NOT NULL,
    updated_at   INTEGER NOT NULL,
    deleted_at   INTEGER
) STRICT, WITHOUT ROWID;
CREATE INDEX flash_tasks_active ON flash_tasks (completed, due_date, priority DESC, updated_at DESC) WHERE deleted_at IS NULL;",
    },
    // Persisted live subtitle overrides for plugin commands (`ctx.updateCommandMetadata`, api 1.11).
    Step {
        owner: "plugins",
        sql: "CREATE TABLE plugin_command_meta (
    plugin_id  TEXT    NOT NULL,
    command_id TEXT    NOT NULL,
    subtitle   TEXT    NOT NULL,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (plugin_id, command_id)
) STRICT, WITHOUT ROWID;",
    },
    // LF-joined automatic/user tags on clipboard entries (encrypted when at-rest encryption is on).
    Step {
        owner: "clipboard",
        sql: "ALTER TABLE clip ADD COLUMN tags TEXT NOT NULL DEFAULT '';",
    },
    // Flash Focus categories/session state and offline Dictation history.
    Step {
        owner: "focus_dictation",
        sql: "CREATE TABLE focus_categories (
    id            TEXT    PRIMARY KEY,
    name          TEXT    NOT NULL,
    mode          INTEGER NOT NULL,
    apps_json     TEXT    NOT NULL,
    urls_json     TEXT    NOT NULL,
    pair_dimmer   INTEGER NOT NULL DEFAULT 0,
    pair_ambient  INTEGER NOT NULL DEFAULT 0,
    pair_pomodoro INTEGER NOT NULL DEFAULT 0,
    updated_at    INTEGER NOT NULL
) STRICT, WITHOUT ROWID;

CREATE TABLE focus_session (
    singleton         INTEGER PRIMARY KEY CHECK (singleton = 1),
    state             INTEGER NOT NULL,
    category_id       TEXT    NOT NULL,
    category_name     TEXT    NOT NULL,
    mode              INTEGER NOT NULL,
    started_at        INTEGER NOT NULL,
    ends_at           INTEGER NOT NULL,
    paused_at         INTEGER NOT NULL,
    snooze_until      INTEGER NOT NULL,
    snooze_policy     INTEGER NOT NULL,
    apps_json         TEXT    NOT NULL,
    urls_json         TEXT    NOT NULL,
    restore_apps_json TEXT    NOT NULL,
    pair_dimmer       INTEGER NOT NULL DEFAULT 0,
    pair_ambient      INTEGER NOT NULL DEFAULT 0,
    pair_pomodoro     INTEGER NOT NULL DEFAULT 0
) STRICT;

CREATE TABLE dictation_history (
    id          TEXT    PRIMARY KEY,
    text        TEXT    NOT NULL,
    app_id      TEXT    NOT NULL,
    style       TEXT    NOT NULL,
    duration_ms INTEGER NOT NULL,
    created_at  INTEGER NOT NULL
) STRICT, WITHOUT ROWID;

CREATE INDEX idx_dictation_history_created ON dictation_history(created_at DESC);",
    },
    // Flash AI workspace tables (custom commands, chats, messages, memories, Quick AI history).
    Step {
        owner: "ai",
        sql: "CREATE TABLE ai_commands (
    id          TEXT    PRIMARY KEY,
    title       TEXT    NOT NULL,
    prompt      TEXT    NOT NULL,
    icon        TEXT    NOT NULL,
    provider    TEXT    NOT NULL DEFAULT '',
    model       TEXT    NOT NULL DEFAULT '',
    temperature TEXT    NOT NULL DEFAULT '',
    updated_at  INTEGER NOT NULL
) STRICT, WITHOUT ROWID;

CREATE TABLE ai_chats (
    id         TEXT    PRIMARY KEY,
    title      TEXT    NOT NULL,
    provider   TEXT    NOT NULL DEFAULT '',
    model      TEXT    NOT NULL DEFAULT '',
    pinned     INTEGER NOT NULL DEFAULT 0,
    archived   INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
) STRICT, WITHOUT ROWID;

CREATE TABLE ai_messages (
    id           TEXT    PRIMARY KEY,
    chat_id      TEXT    NOT NULL,
    role         TEXT    NOT NULL,
    content      TEXT    NOT NULL,
    model        TEXT    NOT NULL DEFAULT '',
    context_tags TEXT    NOT NULL DEFAULT '',
    created_at   INTEGER NOT NULL
) STRICT, WITHOUT ROWID;

CREATE INDEX idx_ai_messages_chat ON ai_messages(chat_id, created_at ASC);

CREATE TABLE ai_memories (
    id         TEXT    PRIMARY KEY,
    content    TEXT    NOT NULL,
    created_at INTEGER NOT NULL
) STRICT, WITHOUT ROWID;

CREATE TABLE ai_quick_history (
    id         TEXT    PRIMARY KEY,
    prompt     TEXT    NOT NULL,
    response   TEXT    NOT NULL,
    provider   TEXT    NOT NULL DEFAULT '',
    model      TEXT    NOT NULL DEFAULT '',
    created_at INTEGER NOT NULL
) STRICT, WITHOUT ROWID;

CREATE INDEX idx_ai_quick_history_created ON ai_quick_history(created_at DESC);",
    },
    // Step 29: browser extension quicklink prefer_existing_tab flag (default 0 = false).
    Step {
        owner: "quicklinks",
        sql: "ALTER TABLE quicklink ADD COLUMN prefer_existing_tab INTEGER NOT NULL DEFAULT 0;",
    },
    // Step 30: AI model discovery cache, command slug/output_mode, and message tool_events/attachments.
    Step {
        owner: "ai",
        sql: "CREATE TABLE ai_model_cache (
    provider        TEXT    NOT NULL,
    model_id        TEXT    NOT NULL,
    display_name    TEXT    NOT NULL,
    supports_vision INTEGER NOT NULL DEFAULT 0,
    supports_tools  INTEGER NOT NULL DEFAULT 1,
    fetched_at      INTEGER NOT NULL,
    PRIMARY KEY (provider, model_id)
) STRICT, WITHOUT ROWID;

ALTER TABLE ai_commands ADD COLUMN slug TEXT NOT NULL DEFAULT '';
ALTER TABLE ai_commands ADD COLUMN output_mode TEXT NOT NULL DEFAULT 'inline';
ALTER TABLE ai_messages ADD COLUMN tool_events_json TEXT NOT NULL DEFAULT '';
ALTER TABLE ai_messages ADD COLUMN attachments_json TEXT NOT NULL DEFAULT '';
",
    },
    // Step 31: Flash Agents projects, threads, runs, event log, approvals, and automations.
    Step {
        owner: "agents",
        sql: "CREATE TABLE agent_projects (
    id                TEXT    PRIMARY KEY,
    name              TEXT    NOT NULL,
    root_path         TEXT    NOT NULL,
    default_branch    TEXT    NOT NULL DEFAULT 'main',
    worktree_mode     TEXT    NOT NULL DEFAULT 'isolated',
    approval_policy   TEXT    NOT NULL DEFAULT 'workspace_auto',
    default_driver    TEXT    NOT NULL DEFAULT 'native',
    default_model     TEXT    NOT NULL DEFAULT '',
    mcp_write_enabled INTEGER NOT NULL DEFAULT 0,
    created_at        INTEGER NOT NULL,
    updated_at        INTEGER NOT NULL
) STRICT, WITHOUT ROWID;

CREATE TABLE agent_threads (
    id                   TEXT    PRIMARY KEY,
    project_id           TEXT    NOT NULL REFERENCES agent_projects(id) ON DELETE CASCADE,
    title                TEXT    NOT NULL,
    status               TEXT    NOT NULL DEFAULT 'idle',
    driver               TEXT    NOT NULL DEFAULT 'native',
    model                TEXT    NOT NULL DEFAULT '',
    worktree_mode        TEXT    NOT NULL DEFAULT 'isolated',
    approval_policy      TEXT    NOT NULL DEFAULT 'workspace_auto',
    worktree_path        TEXT    NOT NULL DEFAULT '',
    branch_name          TEXT    NOT NULL DEFAULT '',
    base_commit          TEXT    NOT NULL DEFAULT '',
    driver_sessions_json TEXT    NOT NULL DEFAULT '{}',
    unread               INTEGER NOT NULL DEFAULT 0,
    pinned               INTEGER NOT NULL DEFAULT 0,
    archived             INTEGER NOT NULL DEFAULT 0,
    created_at           INTEGER NOT NULL,
    updated_at           INTEGER NOT NULL
) STRICT, WITHOUT ROWID;

CREATE INDEX idx_agent_threads_project ON agent_threads(project_id, updated_at DESC);
CREATE INDEX idx_agent_threads_inbox ON agent_threads(archived, pinned DESC, unread DESC, updated_at DESC);

CREATE TABLE agent_runs (
    id            TEXT    PRIMARY KEY,
    thread_id     TEXT    NOT NULL REFERENCES agent_threads(id) ON DELETE CASCADE,
    driver        TEXT    NOT NULL,
    model         TEXT    NOT NULL DEFAULT '',
    status        TEXT    NOT NULL DEFAULT 'queued',
    prompt        TEXT    NOT NULL DEFAULT '',
    error_message TEXT    NOT NULL DEFAULT '',
    input_tokens  INTEGER NOT NULL DEFAULT 0,
    output_tokens INTEGER NOT NULL DEFAULT 0,
    started_at    INTEGER NOT NULL,
    finished_at   INTEGER
) STRICT, WITHOUT ROWID;

CREATE INDEX idx_agent_runs_thread ON agent_runs(thread_id, started_at DESC);

CREATE TABLE agent_events (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    run_id       TEXT    NOT NULL REFERENCES agent_runs(id) ON DELETE CASCADE,
    thread_id    TEXT    NOT NULL REFERENCES agent_threads(id) ON DELETE CASCADE,
    seq          INTEGER NOT NULL,
    kind         TEXT    NOT NULL,
    payload_json TEXT    NOT NULL,
    created_at   INTEGER NOT NULL
) STRICT;

CREATE INDEX idx_agent_events_run ON agent_events(run_id, seq ASC);
CREATE INDEX idx_agent_events_thread ON agent_events(thread_id, created_at);

CREATE TABLE agent_approvals (
    id               TEXT    PRIMARY KEY,
    run_id           TEXT    NOT NULL REFERENCES agent_runs(id) ON DELETE CASCADE,
    thread_id        TEXT    NOT NULL REFERENCES agent_threads(id) ON DELETE CASCADE,
    call_id          TEXT    NOT NULL,
    tool_name        TEXT    NOT NULL,
    source           TEXT    NOT NULL DEFAULT 'builtin',
    risk             TEXT    NOT NULL,
    summary          TEXT    NOT NULL DEFAULT '',
    arguments_json   TEXT    NOT NULL DEFAULT '{}',
    can_allow_thread INTEGER NOT NULL DEFAULT 0,
    decision         TEXT    NOT NULL DEFAULT 'pending',
    created_at       INTEGER NOT NULL,
    resolved_at      INTEGER
) STRICT, WITHOUT ROWID;

CREATE INDEX idx_agent_approvals_pending ON agent_approvals(decision, created_at ASC);
CREATE INDEX idx_agent_approvals_thread ON agent_approvals(thread_id, created_at);
CREATE INDEX idx_agent_approvals_run ON agent_approvals(run_id);

CREATE TABLE agent_automations (
    id              TEXT    PRIMARY KEY,
    project_id      TEXT    NOT NULL REFERENCES agent_projects(id) ON DELETE CASCADE,
    name            TEXT    NOT NULL,
    prompt          TEXT    NOT NULL,
    driver          TEXT    NOT NULL DEFAULT 'native',
    model           TEXT    NOT NULL DEFAULT '',
    approval_policy TEXT    NOT NULL DEFAULT 'workspace_auto',
    schedule_kind   TEXT    NOT NULL,
    schedule_json   TEXT    NOT NULL,
    miss_policy     TEXT    NOT NULL DEFAULT 'skip',
    enabled         INTEGER NOT NULL DEFAULT 1,
    next_run_at     INTEGER,
    last_run_at     INTEGER,
    last_thread_id  TEXT    NOT NULL DEFAULT '',
    created_at      INTEGER NOT NULL,
    updated_at      INTEGER NOT NULL
) STRICT, WITHOUT ROWID;

CREATE INDEX idx_agent_automations_due ON agent_automations(enabled, next_run_at ASC);",
    },
    Step {
        owner: "agents",
        sql: "\
ALTER TABLE agent_projects ADD COLUMN environment_id TEXT NOT NULL DEFAULT 'local';

ALTER TABLE agent_threads ADD COLUMN parent_thread_id TEXT REFERENCES agent_threads(id) ON DELETE SET NULL;
ALTER TABLE agent_threads ADD COLUMN environment_id TEXT NOT NULL DEFAULT 'local';
ALTER TABLE agent_threads ADD COLUMN role TEXT NOT NULL DEFAULT '';
ALTER TABLE agent_threads ADD COLUMN interaction_mode TEXT NOT NULL DEFAULT 'default';
ALTER TABLE agent_threads ADD COLUMN reasoning_effort TEXT NOT NULL DEFAULT 'medium';
ALTER TABLE agent_threads ADD COLUMN linked_pr_url TEXT;
ALTER TABLE agent_threads ADD COLUMN pr_watch_enabled INTEGER NOT NULL DEFAULT 0;
ALTER TABLE agent_threads ADD COLUMN pr_last_state_json TEXT;

ALTER TABLE agent_runs ADD COLUMN interaction_mode TEXT NOT NULL DEFAULT 'default';
ALTER TABLE agent_runs ADD COLUMN reasoning_effort TEXT NOT NULL DEFAULT 'medium';

CREATE INDEX idx_agent_threads_parent ON agent_threads(parent_thread_id, updated_at DESC);
CREATE INDEX idx_agent_threads_pr_watch ON agent_threads(pr_watch_enabled, updated_at DESC);

CREATE TABLE agent_project_mcp_overrides (
    project_id  TEXT    NOT NULL REFERENCES agent_projects(id) ON DELETE CASCADE,
    server_name TEXT    NOT NULL,
    enabled     INTEGER NOT NULL DEFAULT 1,
    updated_at  INTEGER NOT NULL,
    PRIMARY KEY (project_id, server_name)
) STRICT, WITHOUT ROWID;

CREATE TABLE agent_project_mcp_trust (
    project_id      TEXT    NOT NULL REFERENCES agent_projects(id) ON DELETE CASCADE,
    config_rel_path TEXT    NOT NULL,
    sha256_hex      TEXT    NOT NULL,
    approved_at     INTEGER NOT NULL,
    PRIMARY KEY (project_id, config_rel_path)
) STRICT, WITHOUT ROWID;",
    },
    Step {
        owner: "agents",
        sql: "\
ALTER TABLE agent_projects ADD COLUMN git_remote_norm TEXT NOT NULL DEFAULT '';
ALTER TABLE agent_projects ADD COLUMN remote_exposed INTEGER NOT NULL DEFAULT 1;

ALTER TABLE agent_threads ADD COLUMN remote_thread_id TEXT;
ALTER TABLE agent_threads ADD COLUMN remote_run_id TEXT;
ALTER TABLE agent_threads ADD COLUMN wake_parent INTEGER NOT NULL DEFAULT 0;

CREATE TABLE agent_environments (
    id                TEXT    PRIMARY KEY,
    label             TEXT    NOT NULL,
    os                TEXT    NOT NULL DEFAULT '',
    transport         TEXT    NOT NULL DEFAULT 'tailscale_serve',
    endpoint_url      TEXT    NOT NULL,
    fingerprint_hex   TEXT    NOT NULL,
    status            TEXT    NOT NULL DEFAULT 'offline',
    last_seen_at      INTEGER,
    last_event_seq    INTEGER NOT NULL DEFAULT 0,
    remote_max_policy TEXT    NOT NULL DEFAULT 'workspace_auto',
    auto_connect      INTEGER NOT NULL DEFAULT 1,
    created_at        INTEGER NOT NULL,
    updated_at        INTEGER NOT NULL
) STRICT, WITHOUT ROWID;

CREATE TABLE agent_project_links (
    local_project_id  TEXT    NOT NULL REFERENCES agent_projects(id) ON DELETE CASCADE,
    environment_id    TEXT    NOT NULL REFERENCES agent_environments(id) ON DELETE CASCADE,
    remote_project_id TEXT    NOT NULL,
    updated_at        INTEGER NOT NULL,
    PRIMARY KEY (local_project_id, environment_id)
) STRICT, WITHOUT ROWID;

CREATE TABLE agent_remote_outbox (
    seq            INTEGER PRIMARY KEY AUTOINCREMENT,
    target_peer_id TEXT    NOT NULL,
    kind           TEXT    NOT NULL,
    payload_json   TEXT    NOT NULL,
    created_at     INTEGER NOT NULL
) STRICT;
CREATE INDEX idx_agent_remote_outbox_peer ON agent_remote_outbox(target_peer_id, seq ASC);

CREATE TABLE agent_remote_pending_ops (
    id             TEXT    PRIMARY KEY,
    environment_id TEXT    NOT NULL REFERENCES agent_environments(id) ON DELETE CASCADE,
    op_kind        TEXT    NOT NULL,
    payload_json   TEXT    NOT NULL,
    created_at     INTEGER NOT NULL
) STRICT, WITHOUT ROWID;",
    },
    Step {
        owner: "agents",
        sql: "ALTER TABLE agent_environments\n    ADD COLUMN share_local_sessions INTEGER NOT NULL DEFAULT 0;",
    },
];

/// Steps this build knows, which is the newest `user_version` it can open.
#[must_use]
pub fn known() -> u32 {
    u32::try_from(STEPS.len()).unwrap_or(u32::MAX)
}

/// The steps as `rusqlite_migration` runs them.
#[must_use]
pub fn migrations() -> Migrations<'static> {
    Migrations::new(STEPS.iter().map(|s| M::up(s.sql)).collect())
}

#[cfg(test)]
mod tests {
    use super::{STEPS, migrations};

    // FNV-1a 64: tiny, stable, and enough to notice an edited step; no crate needed for it.
    fn fnv1a(text: &str) -> u64 {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in text.bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        hash
    }

    /// (step number, FNV-1a 64 of its SQL). Appending a step means appending a line here; an
    /// existing line never changes.
    const GOLDEN: &[(usize, u64)] = &[
        (1, 0x7196_0c61_0de5_1d94),
        (2, 0x26ef_2292_5d63_f5ae),
        (3, 0x2a45_5861_7289_62df),
        (4, 0x9707_ceb4_001a_614f),
        (5, 0x918d_baec_167b_86f2),
        (6, 0xb449_2af5_3af7_4244),
        (7, 0xc20d_41bb_eeaf_8d56),
        (8, 0xf409_f9ef_c2b4_fc88),
        (9, 0x5c48_8887_e2e8_e223),
        (10, 0x5ad5_8141_cfca_5adb),
        (11, 0x23a7_0f35_5fe2_3f7f),
        (12, 0x70a6_7697_24bd_1e46),
        (13, 0x7b7c_b911_4b73_fe67),
        (14, 0xbe73_a9ec_af9d_00bf),
        (15, 0xd2b9_0f20_5925_cdad),
        (16, 0xcdb5_6715_4b39_f6ef),
        (17, 0x89de_f14d_711e_2711),
        (18, 0x04ef_5145_9e17_5b5c),
        (19, 0xdf3e_5b6c_52dc_5c7e),
        (20, 0x941b_7a7f_b495_1aef),
        (21, 0x055c_849d_d8a9_7aac),
        (22, 0x8097_7387_60cb_8623),
        (23, 0xf1a7_defc_c5a1_b1d9),
        (24, 0xecf0_288b_e8bf_54c9),
        (25, 0x4311_e30c_61e0_813c),
        (26, 0x8a10_441b_175c_d2f2),
        (27, 0x2bda_6b04_c8fd_262a),
        (28, 0x78ba_56de_88f4_4cb1),
        (29, 0xfd70_77e1_44ba_a423),
        (30, 0x5285_002c_91cb_a7b7),
        (31, 0x3392_f3fa_8329_1f83),
        (32, 0xaa2c_b205_9097_7dbf),
        (33, 0x4a8c_fc90_be43_fbd8),
        (34, 0x2c17_4188_b245_2695),
    ];

    #[test]
    fn steps_are_append_only() {
        assert!(
            STEPS.len() >= GOLDEN.len(),
            "a step was removed: {} steps, {} committed",
            STEPS.len(),
            GOLDEN.len()
        );
        for &(number, hash) in GOLDEN {
            let step = &STEPS[number - 1];
            let got = fnv1a(step.sql);
            assert_eq!(
                got, hash,
                "step {number} (owner {:?}) changed: hash {got:#018x}; steps are append-only, add a new step instead",
                step.owner
            );
        }
        assert_eq!(
            STEPS.len(),
            GOLDEN.len(),
            "a new step needs its line in GOLDEN"
        );
    }

    #[test]
    fn fnv_matches_the_reference_vectors() {
        assert_eq!(fnv1a(""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a("a"), 0xaf63_dc4c_8601_ec8c);
    }

    #[test]
    fn migrations_validate() {
        migrations().validate().unwrap();
    }

    #[test]
    fn every_step_names_its_owner() {
        assert!(STEPS.iter().all(|s| !s.owner.is_empty()));
        assert_eq!(STEPS[0].owner, "ranking");
        assert_eq!(STEPS[1].owner, "quicklinks");
        assert_eq!(STEPS[2].owner, "clipboard");
        assert_eq!(STEPS[3].owner, "snippets");
        assert_eq!(STEPS[4].owner, "quicklinks");
        assert_eq!(STEPS[5].owner, "clipboard");
        assert_eq!(STEPS[6].owner, "clipboard");
        assert_eq!(STEPS[7].owner, "timers");
        assert_eq!(STEPS[8].owner, "windows");
        assert_eq!(STEPS[9].owner, "windows");
        assert_eq!(STEPS[10].owner, "calculator");
        assert_eq!(STEPS[11].owner, "shell");
        assert_eq!(STEPS[12].owner, "snippets");
        assert_eq!(STEPS[13].owner, "quicklinks");
        assert_eq!(STEPS[14].owner, "clipboard");
        assert_eq!(STEPS[15].owner, "snippets");
        assert_eq!(STEPS[16].owner, "quicklinks");
        assert_eq!(STEPS[17].owner, "sync");
        assert_eq!(STEPS[18].owner, "quicklinks");
        assert_eq!(STEPS[19].owner, "webhistory");
        assert_eq!(STEPS[20].owner, "clipboard");
        assert_eq!(STEPS[21].owner, "screenshots");
        assert_eq!(STEPS[22].owner, "calendar");
        assert_eq!(STEPS[23].owner, "notes");
        assert_eq!(STEPS[24].owner, "plugins");
        assert_eq!(STEPS[25].owner, "clipboard");
        assert_eq!(STEPS[30].owner, "agents");
        assert_eq!(STEPS[31].owner, "agents");
        assert_eq!(STEPS[32].owner, "agents");
        assert_eq!(STEPS[33].owner, "agents");
    }

    #[test]
    fn every_step_is_known() {
        assert_eq!(super::known(), 34);
    }
}
