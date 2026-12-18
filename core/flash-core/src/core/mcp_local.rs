//! Built-in Flash Local MCP Server (`flash`) exposing Notes, Tasks, Calendar, Clipboard
//! (non-concealed only), Snippets, File Search (metadata/paths only), and Window Layouts.
//!
//! Read tools require `[mcp].local_server_enabled = true`; mutating write tools (`[W]`) also
//! require `[mcp].local_server_write_enabled = true`.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use flash_mcp::McpError;
use flash_mcp::acl::McpToolDescriptor;
use flash_mcp::upstream::LocalMcpHandler;
use serde_json::{Value, json};

use crate::calendar::CalendarService;
use crate::clock::CoreClock;
use crate::notes::{NoteSaveInput, NotesService, TaskPriority, TaskSaveInput};
use crate::plugins::clipboard::ClipboardPlugin;
use crate::plugins::files::FilesPlugin;
use crate::plugins::snippets::SnippetsPlugin;
use crate::plugins::windows::WindowsPlugin;

const MAX_CLIP_TEXT_CHARS: usize = 2000;
const MAX_LIST_LIMIT: usize = 50;

/// Handles to Core's in-process services exposed by the built-in `"flash"` MCP server.
pub(crate) struct LocalMcpDeps {
    pub(crate) clock: Arc<CoreClock>,
    pub(crate) notes: Option<Arc<NotesService>>,
    pub(crate) calendar: Arc<CalendarService>,
    pub(crate) clipboard: Option<Arc<ClipboardPlugin>>,
    pub(crate) snippets: Option<Arc<SnippetsPlugin>>,
    pub(crate) files: Option<Arc<FilesPlugin>>,
    pub(crate) windows: Option<Arc<WindowsPlugin>>,
    pub(crate) agents: Option<Arc<crate::agents::AgentsService>>,
}

/// Built-in `"flash"` MCP server implementation backed directly by `Core` services.
pub(crate) struct FlashLocalMcpServer {
    enabled: AtomicBool,
    write_enabled: AtomicBool,
    deps: LocalMcpDeps,
}

impl FlashLocalMcpServer {
    /// Creates a new local MCP server handle with initial read/write switches.
    #[must_use]
    pub(crate) fn new(enabled: bool, write_enabled: bool, deps: LocalMcpDeps) -> Self {
        Self {
            enabled: AtomicBool::new(enabled),
            write_enabled: AtomicBool::new(write_enabled),
            deps,
        }
    }

    /// Updates read/write switches live when `[mcp]` settings change.
    pub(crate) fn set_flags(&self, enabled: bool, write_enabled: bool) {
        self.enabled.store(enabled, Ordering::Release);
        self.write_enabled.store(write_enabled, Ordering::Release);
    }

    /// True when mutating write tools are allowed.
    #[must_use]
    pub(crate) fn write_enabled(&self) -> bool {
        self.write_enabled.load(Ordering::Acquire)
    }

    fn require_write(&self, tool: &str) -> Result<(), McpError> {
        if !self.write_enabled() {
            return Err(McpError::Security(format!(
                "tool '{tool}' requires mcp.local_server_write_enabled = true"
            )));
        }
        Ok(())
    }

    fn notes(&self) -> Result<&Arc<NotesService>, McpError> {
        self.deps
            .notes
            .as_ref()
            .ok_or_else(|| McpError::Disabled("Flash Notes service is unavailable".into()))
    }

    fn call_notes_tool(&self, name: &str, args: &Value) -> Result<Value, McpError> {
        let notes = self.notes()?;
        match name {
            "flash_notes_list" => {
                let limit = read_limit(args, 20);
                let mut items = notes.list_notes().map_err(|e| core_err(&e))?;
                items.truncate(limit);
                let out: Vec<Value> = items
                    .into_iter()
                    .map(|n| {
                        json!({
                            "id": n.id,
                            "title": n.title,
                            "pinned": n.pinned,
                            "updated_at": n.updated_at,
                            "excerpt": truncate_chars(&n.body, 200),
                        })
                    })
                    .collect();
                ok_json(&json!({ "notes": out }))
            }
            "flash_notes_search" => {
                let query = args.get("query").and_then(Value::as_str).unwrap_or("");
                let limit = read_limit(args, 15);
                let items = notes.search_notes(query, limit).map_err(|e| core_err(&e))?;
                let out: Vec<Value> = items
                    .into_iter()
                    .map(|n| {
                        json!({
                            "id": n.id,
                            "title": n.title,
                            "pinned": n.pinned,
                            "updated_at": n.updated_at,
                            "excerpt": truncate_chars(&n.body, 300),
                        })
                    })
                    .collect();
                ok_json(&json!({ "notes": out }))
            }
            "flash_notes_get" => {
                let id = require_str(args, "id")?;
                let found = notes
                    .list_notes()
                    .map_err(|e| core_err(&e))?
                    .into_iter()
                    .find(|n| n.id == id)
                    .ok_or_else(|| McpError::NotFound(format!("note '{id}'")))?;
                ok_json(&json!({
                    "id": found.id,
                    "title": found.title,
                    "body": truncate_chars(&found.body, 6000),
                    "pinned": found.pinned,
                    "updated_at": found.updated_at,
                }))
            }
            "flash_notes_create" => {
                self.require_write(name)?;
                let title = require_str(args, "title")?;
                let body = args.get("body").and_then(Value::as_str).unwrap_or("");
                let pinned = args.get("pinned").and_then(Value::as_bool).unwrap_or(false);
                let saved = notes
                    .save_note(NoteSaveInput {
                        id: "",
                        title,
                        body,
                        pinned,
                    })
                    .map_err(|e| core_err(&e))?;
                ok_json(&json!({
                    "id": saved.id,
                    "title": saved.title,
                    "pinned": saved.pinned,
                    "updated_at": saved.updated_at,
                }))
            }
            "flash_notes_update" => {
                self.require_write(name)?;
                let id = require_str(args, "id")?;
                let title = require_str(args, "title")?;
                let body = args.get("body").and_then(Value::as_str).unwrap_or("");
                let pinned = args.get("pinned").and_then(Value::as_bool).unwrap_or(false);
                let saved = notes
                    .save_note(NoteSaveInput {
                        id,
                        title,
                        body,
                        pinned,
                    })
                    .map_err(|e| core_err(&e))?;
                ok_json(&json!({
                    "id": saved.id,
                    "title": saved.title,
                    "pinned": saved.pinned,
                    "updated_at": saved.updated_at,
                }))
            }
            _ => Err(McpError::NotFound(name.to_owned())),
        }
    }

    fn call_tasks_tool(&self, name: &str, args: &Value) -> Result<Value, McpError> {
        let notes = self.notes()?;
        match name {
            "flash_tasks_list" => {
                let include_completed = args
                    .get("include_completed")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let limit = read_limit(args, 30);
                let mut tasks = notes
                    .list_tasks(include_completed)
                    .map_err(|e| core_err(&e))?;
                tasks.truncate(limit);
                let out: Vec<Value> = tasks
                    .into_iter()
                    .map(|t| {
                        json!({
                            "id": t.id,
                            "title": t.title,
                            "notes": truncate_chars(&t.notes, 200),
                            "due_date": t.due_date,
                            "priority": t.priority as u32,
                            "completed": t.completed,
                        })
                    })
                    .collect();
                ok_json(&json!({ "tasks": out }))
            }
            "flash_tasks_create" => {
                self.require_write(name)?;
                let title = require_str(args, "title")?;
                let task_notes = args.get("notes").and_then(Value::as_str).unwrap_or("");
                let due_date = args.get("due_date").and_then(Value::as_str).unwrap_or("");
                let prio_num = args
                    .get("priority")
                    .and_then(Value::as_u64)
                    .and_then(|n| u32::try_from(n).ok())
                    .unwrap_or(0);
                let priority = TaskPriority::from_u32(prio_num).unwrap_or_default();
                let saved = notes
                    .save_task(TaskSaveInput {
                        id: "",
                        title,
                        notes: task_notes,
                        priority,
                        due_date,
                        completed: false,
                    })
                    .map_err(|e| core_err(&e))?;
                ok_json(&json!({
                    "id": saved.id,
                    "title": saved.title,
                    "due_date": saved.due_date,
                    "completed": saved.completed,
                }))
            }
            "flash_tasks_toggle" => {
                self.require_write(name)?;
                let id = require_str(args, "id")?;
                let completed = notes.toggle_task(id).map_err(|e| core_err(&e))?;
                ok_json(&json!({ "id": id, "completed": completed }))
            }
            _ => Err(McpError::NotFound(name.to_owned())),
        }
    }

    fn call_calendar_tool(&self, name: &str, args: &Value) -> Result<Value, McpError> {
        match name {
            "flash_calendar_list" => {
                let accounts = self.deps.calendar.accounts();
                let mut out = Vec::new();
                for acc in accounts.iter() {
                    for cal in self.deps.calendar.calendars(acc.account_id) {
                        out.push(json!({
                            "account_id": cal.account_id,
                            "calendar_id": cal.calendar_id,
                            "name": cal.name,
                            "color_hex": cal.color_hex,
                        }));
                    }
                }
                ok_json(&json!({ "calendars": out }))
            }
            "flash_calendar_events" => {
                let limit = read_limit(args, 20);
                let now_s = self.deps.clock.now_ms() / 1000;
                let from_s = args
                    .get("from_unix_s")
                    .and_then(Value::as_i64)
                    .unwrap_or(now_s);
                let to_s = args
                    .get("to_unix_s")
                    .and_then(Value::as_i64)
                    .unwrap_or(now_s + 7 * 86_400);
                let snap = self.deps.calendar.snapshot();
                let events: Vec<Value> = snap
                    .events
                    .iter()
                    .filter(|e| e.all_day || (e.end_s >= from_s && e.start_s <= to_s))
                    .take(limit)
                    .map(|e| {
                        json!({
                            "title": e.title,
                            "calendar": e.calendar_name,
                            "all_day": e.all_day,
                            "start_date": e.start_date,
                            "start_s": e.start_s,
                            "end_s": e.end_s,
                            "location": e.location,
                        })
                    })
                    .collect();
                ok_json(&json!({ "events": events }))
            }
            _ => Err(McpError::NotFound(name.to_owned())),
        }
    }

    fn call_clipboard_tool(&self, name: &str, args: &Value) -> Result<Value, McpError> {
        let clip = self
            .deps
            .clipboard
            .as_ref()
            .ok_or_else(|| McpError::Disabled("Clipboard service is unavailable".into()))?;
        // Always uses `snapshot_for_plugin`, which strictly excludes concealed/password clips!
        match name {
            "flash_clipboard_latest" => {
                let latest = clip
                    .snapshot_for_plugin("", 1)
                    .into_iter()
                    .find(|c| c.kind == "text");
                match latest {
                    Some(c) => ok_json(&json!({
                        "id": c.id,
                        "kind": c.kind,
                        "pinned": c.pinned,
                        "last_used_ms": c.last_used_ms,
                        "text": truncate_chars(c.text.as_deref().unwrap_or(""), MAX_CLIP_TEXT_CHARS),
                    })),
                    None => ok_json(&json!({ "text": null })),
                }
            }
            "flash_clipboard_search" => {
                let query = args.get("query").and_then(Value::as_str).unwrap_or("");
                let limit = read_limit(args, 15);
                let items: Vec<Value> = clip
                    .snapshot_for_plugin(query, limit)
                    .into_iter()
                    .map(|c| {
                        json!({
                            "id": c.id,
                            "kind": c.kind,
                            "pinned": c.pinned,
                            "last_used_ms": c.last_used_ms,
                            "preview": truncate_chars(&c.title, 300),
                        })
                    })
                    .collect();
                ok_json(&json!({ "clips": items }))
            }
            _ => Err(McpError::NotFound(name.to_owned())),
        }
    }

    fn call_snippets_tool(&self, name: &str, args: &Value) -> Result<Value, McpError> {
        let snippets = self
            .deps
            .snippets
            .as_ref()
            .ok_or_else(|| McpError::Disabled("Snippets service is unavailable".into()))?;
        match name {
            "flash_snippets_list" => {
                let limit = read_limit(args, 30);
                let items: Vec<Value> = snippets
                    .list()
                    .into_iter()
                    .take(limit)
                    .map(|s| {
                        json!({
                            "id": s.id,
                            "name": s.name,
                            "keyword": s.keyword,
                            "tags": s.tags,
                            "preview": truncate_chars(&s.text, 200),
                        })
                    })
                    .collect();
                ok_json(&json!({ "snippets": items }))
            }
            "flash_snippets_search" => {
                let query = args
                    .get("query")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_ascii_lowercase();
                let limit = read_limit(args, 20);
                let items: Vec<Value> = snippets
                    .list()
                    .into_iter()
                    .filter(|s| {
                        query.is_empty()
                            || s.name.to_ascii_lowercase().contains(&query)
                            || s.keyword.to_ascii_lowercase().contains(&query)
                            || s.text.to_ascii_lowercase().contains(&query)
                    })
                    .take(limit)
                    .map(|s| {
                        json!({
                            "id": s.id,
                            "name": s.name,
                            "keyword": s.keyword,
                            "preview": truncate_chars(&s.text, 300),
                        })
                    })
                    .collect();
                ok_json(&json!({ "snippets": items }))
            }
            "flash_snippets_get" => {
                let id = args.get("id").and_then(Value::as_i64);
                let name_q = args.get("name").and_then(Value::as_str);
                let found = snippets
                    .list()
                    .into_iter()
                    .find(|s| {
                        id.is_some_and(|want| s.id == want)
                            || name_q.is_some_and(|n| s.name.eq_ignore_ascii_case(n))
                    })
                    .ok_or_else(|| McpError::NotFound("snippet".into()))?;
                ok_json(&json!({
                    "id": found.id,
                    "name": found.name,
                    "keyword": found.keyword,
                    "tags": found.tags,
                    "text": truncate_chars(&found.text, 4000),
                }))
            }
            _ => Err(McpError::NotFound(name.to_owned())),
        }
    }

    fn call_files_or_windows(&self, name: &str, args: &Value) -> Result<Value, McpError> {
        match name {
            "flash_files_search" => {
                let files =
                    self.deps.files.as_ref().ok_or_else(|| {
                        McpError::Disabled("File Search index is unavailable".into())
                    })?;
                let query = args.get("query").and_then(Value::as_str).unwrap_or("");
                let limit = read_limit(args, 20);
                // Metadata/paths only — never arbitrary file contents!
                let items: Vec<Value> = files
                    .search_metadata(query, limit)
                    .into_iter()
                    .map(|f| {
                        json!({
                            "name": f.name,
                            "path": f.path,
                            "kind": f.kind,
                            "size_bytes": f.size_bytes,
                            "modified_ms": f.modified_ms,
                        })
                    })
                    .collect();
                ok_json(&json!({ "files": items }))
            }
            "flash_window_layouts_list" => {
                let windows =
                    self.deps.windows.as_ref().ok_or_else(|| {
                        McpError::Disabled("Window Management is unavailable".into())
                    })?;
                let layouts: Vec<Value> = windows
                    .layouts()
                    .into_iter()
                    .map(|l| {
                        json!({
                            "id": l.id,
                            "item_key": l.item_key,
                            "name": l.name,
                            "entries_count": l.entries.len(),
                        })
                    })
                    .collect();
                ok_json(&json!({ "layouts": layouts }))
            }
            "flash_window_commands_list" => {
                let windows =
                    self.deps.windows.as_ref().ok_or_else(|| {
                        McpError::Disabled("Window Management is unavailable".into())
                    })?;
                let cmds: Vec<Value> = windows
                    .commands()
                    .into_iter()
                    .map(|c| {
                        json!({
                            "item_key": c.item_key,
                            "title": c.title,
                            "icon_key": c.icon_key,
                        })
                    })
                    .collect();
                ok_json(&json!({ "commands": cmds }))
            }
            _ => Err(McpError::NotFound(name.to_owned())),
        }
    }

    fn call_agents_tool(&self, name: &str, args: &Value) -> Result<Value, McpError> {
        let agents = self
            .deps
            .agents
            .as_ref()
            .ok_or_else(|| McpError::Disabled("Flash Agents service is unavailable".into()))?;
        match name {
            "flash_agents_projects_list" => {
                let limit = read_limit(args, 20);
                ok_json(&json!({ "projects": agents.mcp_projects_summary(limit) }))
            }
            "flash_agents_threads_list" => {
                let limit = read_limit(args, 20);
                let project_id = args
                    .get("project_id")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                ok_json(&json!({ "threads": agents.mcp_threads_summary(project_id, limit) }))
            }
            "flash_agents_inbox_status" => {
                let presence = agents.presence_summary();
                ok_json(&json!({ "presence": presence }))
            }
            "flash_agents_thread_summary" => {
                let thread_id = require_str(args, "thread_id")?;
                let summary = agents
                    .mcp_thread_summary(thread_id)
                    .map_err(|e| core_err(&e))?;
                ok_json(&summary)
            }
            "flash_agents_thread_start" => {
                self.require_write(name)?;
                let project_id = require_str(args, "project_id")?;
                let prompt = require_str(args, "prompt")?;
                let started = agents
                    .mcp_start_thread(project_id, prompt)
                    .map_err(|e| core_err(&e))?;
                ok_json(&started)
            }
            "flash_agents_delegate_task" => {
                self.require_write(name)?;
                let res = agents.mcp_delegate_task(args).map_err(|e| core_err(&e))?;
                ok_json(&res)
            }
            "flash_agents_child_list" => {
                let parent_thread_id = require_str(args, "parent_thread_id")?;
                let res = agents
                    .mcp_child_list(parent_thread_id)
                    .map_err(|e| core_err(&e))?;
                ok_json(&res)
            }
            "flash_agents_child_cancel" => {
                self.require_write(name)?;
                let child_thread_id = require_str(args, "child_thread_id")?;
                let res = agents
                    .mcp_child_cancel(child_thread_id)
                    .map_err(|e| core_err(&e))?;
                ok_json(&res)
            }
            "flash_agents_environments_list" => {
                ok_json(&json!({ "environments": agents.mcp_environments_list() }))
            }
            "flash_agents_env_capabilities" => {
                let env_id = require_str(args, "environment_id")?;
                let res = agents
                    .mcp_env_capabilities(env_id)
                    .map_err(|e| core_err(&e))?;
                ok_json(&res)
            }
            "flash_agents_env_projects" => {
                let env_id = require_str(args, "environment_id")?;
                let res = agents.mcp_env_projects(env_id).map_err(|e| core_err(&e))?;
                ok_json(&res)
            }
            "flash_agents_thread_handoff" => {
                self.require_write(name)?;
                let res = agents.mcp_thread_handoff(args).map_err(|e| core_err(&e))?;
                ok_json(&res)
            }
            _ => Err(McpError::NotFound(name.to_owned())),
        }
    }
}

impl LocalMcpHandler for FlashLocalMcpServer {
    fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::Acquire)
    }

    #[expect(
        clippy::too_many_lines,
        reason = "declarative catalog of the 18 built-in Flash Local MCP Server tools"
    )]
    fn list_tools(&self) -> Vec<McpToolDescriptor> {
        if !self.is_enabled() {
            return Vec::new();
        }
        let allow_write = self.write_enabled();
        let mut tools = vec![
            tool_def(
                "flash_notes_list",
                "List Flash notes (titles, ids, pinned status, and short excerpts).",
                json!({
                    "type": "object",
                    "properties": { "limit": { "type": "integer", "minimum": 1, "maximum": 50 } }
                }),
                false,
            ),
            tool_def(
                "flash_notes_search",
                "Search Flash notes by full-text query.",
                json!({
                    "type": "object",
                    "properties": {
                        "query": { "type": "string" },
                        "limit": { "type": "integer", "minimum": 1, "maximum": 50 }
                    },
                    "required": ["query"]
                }),
                false,
            ),
            tool_def(
                "flash_notes_get",
                "Read the Markdown body of one Flash note by id.",
                json!({
                    "type": "object",
                    "properties": { "id": { "type": "string" } },
                    "required": ["id"]
                }),
                false,
            ),
            tool_def(
                "flash_tasks_list",
                "List Flash tasks (active or including completed).",
                json!({
                    "type": "object",
                    "properties": {
                        "include_completed": { "type": "boolean" },
                        "limit": { "type": "integer", "minimum": 1, "maximum": 50 }
                    }
                }),
                false,
            ),
            tool_def(
                "flash_calendar_list",
                "List connected Flash calendars.",
                json!({ "type": "object", "properties": {} }),
                false,
            ),
            tool_def(
                "flash_calendar_events",
                "List upcoming Flash calendar events within a Unix timestamp window.",
                json!({
                    "type": "object",
                    "properties": {
                        "from_unix_s": { "type": "integer" },
                        "to_unix_s": { "type": "integer" },
                        "limit": { "type": "integer", "minimum": 1, "maximum": 50 }
                    }
                }),
                false,
            ),
            tool_def(
                "flash_clipboard_latest",
                "Read the latest non-concealed text clipboard item (passwords/concealed clips are never exposed).",
                json!({ "type": "object", "properties": {} }),
                false,
            ),
            tool_def(
                "flash_clipboard_search",
                "Search non-concealed clipboard history metadata and previews.",
                json!({
                    "type": "object",
                    "properties": {
                        "query": { "type": "string" },
                        "limit": { "type": "integer", "minimum": 1, "maximum": 50 }
                    }
                }),
                false,
            ),
            tool_def(
                "flash_snippets_list",
                "List saved Flash text snippets.",
                json!({
                    "type": "object",
                    "properties": { "limit": { "type": "integer", "minimum": 1, "maximum": 50 } }
                }),
                false,
            ),
            tool_def(
                "flash_snippets_search",
                "Search saved Flash snippets by name, keyword, or body.",
                json!({
                    "type": "object",
                    "properties": {
                        "query": { "type": "string" },
                        "limit": { "type": "integer", "minimum": 1, "maximum": 50 }
                    }
                }),
                false,
            ),
            tool_def(
                "flash_snippets_get",
                "Read one Flash snippet by numeric id or name.",
                json!({
                    "type": "object",
                    "properties": {
                        "id": { "type": "integer" },
                        "name": { "type": "string" }
                    }
                }),
                false,
            ),
            tool_def(
                "flash_files_search",
                "Search Flash's local file index (returns metadata and paths only, never file contents).",
                json!({
                    "type": "object",
                    "properties": {
                        "query": { "type": "string" },
                        "limit": { "type": "integer", "minimum": 1, "maximum": 50 }
                    },
                    "required": ["query"]
                }),
                false,
            ),
            tool_def(
                "flash_window_layouts_list",
                "List saved Flash window layouts.",
                json!({ "type": "object", "properties": {} }),
                false,
            ),
            tool_def(
                "flash_window_commands_list",
                "List available Flash window tiling commands.",
                json!({ "type": "object", "properties": {} }),
                false,
            ),
            tool_def(
                "flash_agents_projects_list",
                "List registered Flash Agents project workspaces (metadata only).",
                json!({
                    "type": "object",
                    "properties": { "limit": { "type": "integer", "minimum": 1, "maximum": 50 } }
                }),
                false,
            ),
            tool_def(
                "flash_agents_threads_list",
                "List active Flash Agents threads, optionally filtered by project_id.",
                json!({
                    "type": "object",
                    "properties": {
                        "project_id": { "type": "string" },
                        "limit": { "type": "integer", "minimum": 1, "maximum": 50 }
                    }
                }),
                false,
            ),
            tool_def(
                "flash_agents_inbox_status",
                "Read Flash Agents live inbox and ambient presence counts (active runs, pending approvals, unread threads).",
                json!({ "type": "object", "properties": {} }),
                false,
            ),
            tool_def(
                "flash_agents_thread_summary",
                "Read the status and latest reply excerpt of one Flash Agents thread by thread_id.",
                json!({
                    "type": "object",
                    "properties": { "thread_id": { "type": "string" } },
                    "required": ["thread_id"]
                }),
                false,
            ),
            tool_def(
                "flash_agents_child_list",
                "List direct delegated child threads under a parent Flash Sparks thread.",
                json!({
                    "type": "object",
                    "properties": { "parent_thread_id": { "type": "string" } },
                    "required": ["parent_thread_id"]
                }),
                false,
            ),
            tool_def(
                "flash_agents_environments_list",
                "List paired Flash Sparks remote environments (metadata, OS, transport, online status, and policy ceiling).",
                json!({ "type": "object", "properties": {} }),
                false,
            ),
            tool_def(
                "flash_agents_env_capabilities",
                "Inspect available drivers, models, and Host policy ceiling on a paired remote environment.",
                json!({
                    "type": "object",
                    "properties": { "environment_id": { "type": "string" } },
                    "required": ["environment_id"]
                }),
                false,
            ),
            tool_def(
                "flash_agents_env_projects",
                "List remotely exposed projects on a paired environment (no host filesystem paths).",
                json!({
                    "type": "object",
                    "properties": { "environment_id": { "type": "string" } },
                    "required": ["environment_id"]
                }),
                false,
            ),
        ];

        if allow_write {
            tools.push(tool_def(
                "flash_notes_create",
                "Create a new Flash note.",
                json!({
                    "type": "object",
                    "properties": {
                        "title": { "type": "string" },
                        "body": { "type": "string" },
                        "pinned": { "type": "boolean" }
                    },
                    "required": ["title"]
                }),
                true,
            ));
            tools.push(tool_def(
                "flash_notes_update",
                "Update an existing Flash note by id.",
                json!({
                    "type": "object",
                    "properties": {
                        "id": { "type": "string" },
                        "title": { "type": "string" },
                        "body": { "type": "string" },
                        "pinned": { "type": "boolean" }
                    },
                    "required": ["id", "title"]
                }),
                true,
            ));
            tools.push(tool_def(
                "flash_tasks_create",
                "Create a new Flash task.",
                json!({
                    "type": "object",
                    "properties": {
                        "title": { "type": "string" },
                        "notes": { "type": "string" },
                        "due_date": { "type": "string" },
                        "priority": { "type": "integer", "minimum": 0, "maximum": 3 }
                    },
                    "required": ["title"]
                }),
                true,
            ));
            tools.push(tool_def(
                "flash_tasks_toggle",
                "Toggle completion status of a Flash task by id.",
                json!({
                    "type": "object",
                    "properties": { "id": { "type": "string" } },
                    "required": ["id"]
                }),
                true,
            ));
            tools.push(tool_def(
                "flash_agents_thread_start",
                "Create a new Flash Agents thread in a registered project and start a run.",
                json!({
                    "type": "object",
                    "properties": {
                        "project_id": { "type": "string" },
                        "prompt": { "type": "string" }
                    },
                    "required": ["project_id", "prompt"]
                }),
                true,
            ));
            tools.push(tool_def(
                "flash_agents_delegate_task",
                "Spawn a delegated child subagent thread locally or on a paired remote environment.",
                json!({
                    "type": "object",
                    "properties": {
                        "parent_thread_id": { "type": "string" },
                        "prompt": { "type": "string" },
                        "role": { "type": "string" },
                        "environment_id": { "type": "string" },
                        "remote_project_id": { "type": "string" },
                        "wake_parent": { "type": "boolean" },
                        "driver": { "type": "string" },
                        "model": { "type": "string" },
                        "isolation": { "type": "string", "enum": ["shared", "worktree"] },
                        "interaction_mode": { "type": "string", "enum": ["default", "plan"] },
                        "reasoning_effort": { "type": "string", "enum": ["low", "medium", "high", "xhigh"] }
                    },
                    "required": ["parent_thread_id", "prompt"]
                }),
                true,
            ));
            tools.push(tool_def(
                "flash_agents_thread_handoff",
                "Hand off an active thread to a paired remote environment with summary context and optional uncommitted diff.",
                json!({
                    "type": "object",
                    "properties": {
                        "thread_id": { "type": "string" },
                        "target_environment_id": { "type": "string" },
                        "remote_project_id": { "type": "string" },
                        "include_patch": { "type": "boolean" },
                        "prompt": { "type": "string" }
                    },
                    "required": ["thread_id", "target_environment_id"]
                }),
                true,
            ));
            tools.push(tool_def(
                "flash_agents_child_cancel",
                "Cancel a delegated child thread and its active descendants.",
                json!({
                    "type": "object",
                    "properties": { "child_thread_id": { "type": "string" } },
                    "required": ["child_thread_id"]
                }),
                true,
            ));
        }

        tools
    }

    fn call_tool(&self, name: &str, arguments: &Value) -> Result<Value, McpError> {
        if !self.is_enabled() {
            return Err(McpError::Disabled(
                "Flash Local MCP Server is disabled".into(),
            ));
        }
        if name.starts_with("flash_notes_") {
            self.call_notes_tool(name, arguments)
        } else if name.starts_with("flash_tasks_") {
            self.call_tasks_tool(name, arguments)
        } else if name.starts_with("flash_calendar_") {
            self.call_calendar_tool(name, arguments)
        } else if name.starts_with("flash_clipboard_") {
            self.call_clipboard_tool(name, arguments)
        } else if name.starts_with("flash_snippets_") {
            self.call_snippets_tool(name, arguments)
        } else if name.starts_with("flash_agents_") {
            self.call_agents_tool(name, arguments)
        } else {
            self.call_files_or_windows(name, arguments)
        }
    }
}

fn tool_def(
    name: &str,
    description: &str,
    input_schema: Value,
    is_mutating: bool,
) -> McpToolDescriptor {
    McpToolDescriptor {
        name: name.to_owned(),
        description: description.to_owned(),
        input_schema,
        is_mutating,
    }
}

fn ok_json(payload: &Value) -> Result<Value, McpError> {
    let text = serde_json::to_string_pretty(payload)
        .map_err(|e| McpError::Internal(format!("serialize local tool result: {e}")))?;
    Ok(json!({
        "content": [{ "type": "text", "text": text }],
        "isError": false
    }))
}

fn require_str<'a>(v: &'a Value, key: &str) -> Result<&'a str, McpError> {
    v.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| McpError::InvalidConfig(format!("missing required argument '{key}'")))
}

fn read_limit(v: &Value, default: usize) -> usize {
    v.get("limit")
        .and_then(Value::as_u64)
        .and_then(|n| usize::try_from(n).ok())
        .map_or(default, |n| n.clamp(1, MAX_LIST_LIMIT))
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut out: String = text.chars().take(max_chars).collect();
    if text.chars().count() > max_chars {
        out.push('…');
    }
    out
}

fn core_err(err: &crate::error::Error) -> McpError {
    McpError::Internal(err.to_string())
}
