//! Core-backed Flash personal-data and utility-engine capability bridge (`api >= 1.10`,
//! `permissions.data`).
//!
//! Enforces per-plugin rolling write budgets (`60 writes / 60s`), Cloud Sync commit marks on
//! mutations, explicit opt-in checks on `[calendar]`, `[reminders]`, and `[contacts]` (never
//! triggering silent OS permission prompts), and `Notice::TimersChanged` after timer writes.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, PoisonError};

use flash_plugin_capabilities::CapError;
use flash_plugin_capabilities::system::SystemCapContext;
use flash_plugin_protocol::capability::{CapMethod, ChannelKind};
use flash_plugin_protocol::data_caps::{
    CalendarCreateParams, CalendarEventInfo, CalendarEventsParams, CalendarEventsResult,
    CalendarListResult, CalendarSourceInfo, NoteInfo, NotesDeleteParams, NotesListResult,
    NotesSaveParams, NotesSaveResult, NotesSearchParams, QuicklinkInfo, QuicklinksAddParams,
    QuicklinksAddResult, QuicklinksListResult, QuicklinksRemoveParams, QuicklinksUpdateParams,
    SnippetInfo, SnippetsAddParams, SnippetsAddResult, SnippetsListResult, TaskInfo,
    TasksDeleteParams, TasksListParams, TasksListResult, TasksSaveParams, TasksSaveResult,
    TasksToggleParams, TasksToggleResult, TimerInfo, TimersEditParams, TimersListResult,
    TimersStartParams, TimersStartResult,
};
use serde_json::{Value, json};

use super::core_caps::{parse_optional_params, parse_required_params};
use super::data_caps_util::{
    handle_contacts_search, handle_git_repos_list, handle_projects_list, handle_reminders_create,
    handle_reminders_list, handle_util_calc, handle_util_define, handle_util_qr, handle_util_rates,
    handle_util_translate,
};
use super::host_rpc::PluginHostRpc;
use crate::calendar::CalendarService;
use crate::calendar::model::CALENDAR_FLAG_SHOWN;
use crate::calendar::write_types::{AlertChoice, EventDraft, EventTiming, RepeatChoice};
use crate::clock::CoreClock;
use crate::core::named_item_keys;
use crate::dangling::Dangling;
use crate::error::Error;
use crate::notes::{
    FlashNote, FlashTask, NoteSaveInput, NotesService, TaskPriority, TaskSaveInput,
};
use crate::notice::Notice;
use crate::plugins::calculator::CalculatorPlugin;
use crate::plugins::git_repos::GitReposPlugin;
use crate::plugins::projects::ProjectsPlugin;
use crate::plugins::quicklinks::QuicklinksPlugin;
use crate::plugins::snippets::SnippetsPlugin;
use crate::plugins::timers::state::{
    TIMER_EDIT_PAUSE, TIMER_EDIT_RESUME, TIMER_EDIT_SKIP, TIMER_EDIT_STOP, TIMER_KIND_KEEP_AWAKE,
    TIMER_KIND_POMODORO, TIMER_STATE_PAUSED, TimerListItem, TimerState,
};
use crate::rates::RatesService;
use crate::search::Shared;
use crate::settings::SettingsService;
use crate::shortcuts::Shortcuts;

/// Maximum mutating data capability calls allowed per plugin in a rolling 60-second window.
pub(crate) const DATA_WRITES_MAX_PER_MIN: usize = 60;
const DATA_WRITE_WINDOW_MS: i64 = 60_000;
pub(super) const MAX_QUERY_BYTES: usize = 256;
const MAX_CAL_TITLE_BYTES: usize = 512;
const MAX_CAL_TEXT_BYTES: usize = 8_192;
/// The only quicklink scheme a sandboxed plugin may set: the shell opens it in the browser.
const HTTPS_PREFIX: &[u8] = b"https://";

/// Sync-aware SQLite commit callback used by plugin `quicklinks.*` and `snippets.add` mutations.
pub(crate) type SyncCommitFn =
    Arc<dyn Fn(Vec<flash_store::WriteOp>, Option<String>) -> Result<(), Error> + Send + Sync>;

/// Per-plugin rolling 60-writes/minute rate limiter shared across all mutating M4 capabilities.
pub(crate) struct DataWriteBudget {
    clock: Arc<CoreClock>,
    windows: Mutex<HashMap<String, VecDeque<i64>>>,
}

impl DataWriteBudget {
    #[must_use]
    pub(crate) fn new(clock: Arc<CoreClock>) -> Self {
        Self {
            clock,
            windows: Mutex::new(HashMap::new()),
        }
    }

    pub(crate) fn check_and_record(&self, plugin_id: &str) -> Result<(), CapError> {
        let now = self.clock.now_ms();
        let cutoff = now.saturating_sub(DATA_WRITE_WINDOW_MS);
        let mut guard = self.windows.lock().unwrap_or_else(PoisonError::into_inner);
        let q = guard.entry(plugin_id.to_owned()).or_default();
        while q.front().is_some_and(|&ts| ts <= cutoff) {
            q.pop_front();
        }
        if q.len() >= DATA_WRITES_MAX_PER_MIN {
            return Err(CapError::quota("write rate limit exceeded (60/min)"));
        }
        q.push_back(now);
        Ok(())
    }
}

/// Core data & utility services attached during two-stage `Core::attach_core_caps`.
pub(crate) struct DataCapsRefs {
    pub(crate) clock: Arc<CoreClock>,
    pub(crate) search: Arc<Shared>,
    pub(crate) settings: Arc<SettingsService>,
    pub(crate) shortcuts: Arc<Shortcuts>,
    pub(crate) dangling: Arc<Dangling>,
    pub(crate) notes: Option<Arc<NotesService>>,
    pub(crate) quicklinks: Option<Arc<QuicklinksPlugin>>,
    pub(crate) snippets: Option<Arc<SnippetsPlugin>>,
    pub(crate) timers: Option<Arc<TimerState>>,
    pub(crate) calendar: Option<Arc<CalendarService>>,
    pub(crate) projects: Option<Arc<ProjectsPlugin>>,
    pub(crate) git_repos: Option<Arc<GitReposPlugin>>,
    pub(crate) rates: Option<Arc<RatesService>>,
    pub(crate) calculator: Option<Arc<CalculatorPlugin>>,
    pub(crate) commit_quicklink_ops: Option<SyncCommitFn>,
    pub(crate) commit_snippet_ops: Option<SyncCommitFn>,
    pub(crate) write_budget: DataWriteBudget,
}

/// Dispatches an M4 `permissions.data` capability after `HostGate` + feature-flag + interactive checks.
pub(crate) fn call_data_cap(
    refs: &DataCapsRefs,
    rpc: &PluginHostRpc,
    ctx: &SystemCapContext<'_>,
    method: CapMethod,
    params_json: Option<&str>,
) -> Result<Value, CapError> {
    let pid = ctx.plugin_id;
    match method {
        CapMethod::NotesList => handle_notes_list(refs),
        CapMethod::NotesSearch => handle_notes_search(refs, params_json),
        CapMethod::NotesSave => handle_notes_save(refs, pid, params_json),
        CapMethod::NotesDelete => handle_notes_delete(refs, pid, params_json),
        CapMethod::TasksList => handle_tasks_list(refs, params_json),
        CapMethod::TasksSave => handle_tasks_save(refs, pid, params_json),
        CapMethod::TasksToggle => handle_tasks_toggle(refs, pid, params_json),
        CapMethod::TasksDelete => handle_tasks_delete(refs, pid, params_json),
        CapMethod::QuicklinksList => handle_quicklinks_list(refs),
        CapMethod::QuicklinksAdd => handle_quicklinks_add(refs, ctx, params_json),
        CapMethod::QuicklinksUpdate => handle_quicklinks_update(refs, ctx, params_json),
        CapMethod::QuicklinksRemove => handle_quicklinks_remove(refs, pid, params_json),
        CapMethod::SnippetsList => handle_snippets_list(refs),
        CapMethod::SnippetsAdd => handle_snippets_add(refs, pid, params_json),
        CapMethod::TimersList => handle_timers_list(refs),
        CapMethod::TimersStart => handle_timers_start(refs, pid, params_json),
        CapMethod::TimersEdit => handle_timers_edit(refs, pid, params_json),
        CapMethod::CalendarList => handle_calendar_list(refs),
        CapMethod::CalendarEvents => handle_calendar_events(refs, params_json),
        CapMethod::CalendarCreate => handle_calendar_create(refs, pid, params_json),
        CapMethod::RemindersList => handle_reminders_list(refs, rpc, pid, params_json),
        CapMethod::RemindersCreate => handle_reminders_create(refs, rpc, pid, params_json),
        CapMethod::ContactsSearch => handle_contacts_search(refs, rpc, pid, params_json),
        CapMethod::ProjectsList => handle_projects_list(refs, params_json),
        CapMethod::GitReposList => handle_git_repos_list(refs, params_json),
        CapMethod::UtilQr => handle_util_qr(params_json),
        CapMethod::UtilRates => handle_util_rates(refs, params_json),
        CapMethod::UtilCalc => handle_util_calc(refs, params_json),
        CapMethod::UtilTranslate => handle_util_translate(rpc, pid, params_json),
        CapMethod::UtilDefine => handle_util_define(rpc, pid, params_json),
        _ => Err(CapError::denied("not a data capability")),
    }
}

pub(super) fn map_core_err(err: &Error) -> CapError {
    match err {
        Error::InvalidArgument { what } => CapError::invalid_params(what),
        Error::NotFound { what } => CapError::not_found(what),
        Error::ShuttingDown => CapError::busy("core is shutting down"),
        _ => CapError::internal("operation failed"),
    }
}

pub(super) fn to_json_val<T: serde::Serialize>(val: &T) -> Result<Value, CapError> {
    serde_json::to_value(val).map_err(|_| CapError::internal("failed to encode capability result"))
}

pub(super) fn section_enabled(settings: &SettingsService, section: &str) -> bool {
    settings
        .snapshot()
        .section(section)
        .and_then(|t| t.get("enabled"))
        .and_then(crate::settings::Value::as_bool)
        .unwrap_or(false)
}

// ── Notes & Tasks ───────────────────────────────────────────────────────────

fn note_to_info(n: FlashNote) -> NoteInfo {
    NoteInfo {
        id: n.id,
        title: n.title,
        body: n.body,
        pinned: n.pinned,
        created_ms: n.created_at,
        updated_ms: n.updated_at,
    }
}

fn priority_str(p: TaskPriority) -> &'static str {
    match p {
        TaskPriority::None => "none",
        TaskPriority::Low => "low",
        TaskPriority::Medium => "medium",
        TaskPriority::High => "high",
    }
}

fn parse_priority(raw: &str) -> Result<TaskPriority, CapError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "" | "none" => Ok(TaskPriority::None),
        "low" => Ok(TaskPriority::Low),
        "medium" | "med" => Ok(TaskPriority::Medium),
        "high" => Ok(TaskPriority::High),
        _ => Err(CapError::invalid_params(
            "priority must be none, low, medium, or high",
        )),
    }
}

fn task_to_info(t: FlashTask) -> TaskInfo {
    TaskInfo {
        id: t.id,
        title: t.title,
        notes: t.notes,
        priority: priority_str(t.priority).to_owned(),
        due_date: (!t.due_date.is_empty()).then_some(t.due_date),
        completed: t.completed,
        created_ms: t.created_at,
        updated_ms: t.updated_at,
    }
}

fn notes_service(refs: &DataCapsRefs) -> Result<&NotesService, CapError> {
    refs.notes
        .as_deref()
        .ok_or_else(|| CapError::not_found("notes service unavailable"))
}

fn handle_notes_list(refs: &DataCapsRefs) -> Result<Value, CapError> {
    let list = notes_service(refs)?
        .list_notes()
        .map_err(|e| map_core_err(&e))?;
    let notes = list.into_iter().map(note_to_info).collect();
    to_json_val(&NotesListResult { notes })
}

fn handle_notes_search(refs: &DataCapsRefs, params_json: Option<&str>) -> Result<Value, CapError> {
    let params: NotesSearchParams = parse_optional_params(params_json)?;
    if params.query.len() > MAX_QUERY_BYTES {
        return Err(CapError::invalid_params("query exceeds 256 bytes"));
    }
    let limit = usize::try_from(params.limit.unwrap_or(25).clamp(1, 100)).unwrap_or(25);
    let list = notes_service(refs)?
        .search_notes(&params.query, limit)
        .map_err(|e| map_core_err(&e))?;
    let notes = list.into_iter().map(note_to_info).collect();
    to_json_val(&NotesListResult { notes })
}

fn handle_notes_save(
    refs: &DataCapsRefs,
    plugin_id: &str,
    params_json: Option<&str>,
) -> Result<Value, CapError> {
    let params: NotesSaveParams = parse_required_params(params_json)?;
    refs.write_budget.check_and_record(plugin_id)?;
    let saved = notes_service(refs)?
        .save_note(NoteSaveInput {
            id: params.id.trim(),
            title: &params.title,
            body: &params.body,
            pinned: params.pinned,
        })
        .map_err(|e| map_core_err(&e))?;
    to_json_val(&NotesSaveResult {
        note: note_to_info(saved),
    })
}

fn handle_notes_delete(
    refs: &DataCapsRefs,
    plugin_id: &str,
    params_json: Option<&str>,
) -> Result<Value, CapError> {
    let params: NotesDeleteParams = parse_required_params(params_json)?;
    refs.write_budget.check_and_record(plugin_id)?;
    notes_service(refs)?
        .delete_note(params.id.trim())
        .map_err(|e| map_core_err(&e))?;
    Ok(json!({}))
}

fn handle_tasks_list(refs: &DataCapsRefs, params_json: Option<&str>) -> Result<Value, CapError> {
    let params: TasksListParams = parse_optional_params(params_json)?;
    let list = notes_service(refs)?
        .list_tasks(params.include_completed)
        .map_err(|e| map_core_err(&e))?;
    let tasks = list.into_iter().map(task_to_info).collect();
    to_json_val(&TasksListResult { tasks })
}

fn handle_tasks_save(
    refs: &DataCapsRefs,
    plugin_id: &str,
    params_json: Option<&str>,
) -> Result<Value, CapError> {
    let params: TasksSaveParams = parse_required_params(params_json)?;
    let priority = parse_priority(&params.priority)?;
    refs.write_budget.check_and_record(plugin_id)?;
    let due = params.due_date.as_deref().unwrap_or("");
    let saved = notes_service(refs)?
        .save_task(TaskSaveInput {
            id: params.id.trim(),
            title: &params.title,
            notes: &params.notes,
            priority,
            due_date: due,
            completed: params.completed,
        })
        .map_err(|e| map_core_err(&e))?;
    to_json_val(&TasksSaveResult {
        task: task_to_info(saved),
    })
}

fn handle_tasks_toggle(
    refs: &DataCapsRefs,
    plugin_id: &str,
    params_json: Option<&str>,
) -> Result<Value, CapError> {
    let params: TasksToggleParams = parse_required_params(params_json)?;
    refs.write_budget.check_and_record(plugin_id)?;
    let completed = notes_service(refs)?
        .toggle_task(params.id.trim())
        .map_err(|e| map_core_err(&e))?;
    to_json_val(&TasksToggleResult { completed })
}

fn handle_tasks_delete(
    refs: &DataCapsRefs,
    plugin_id: &str,
    params_json: Option<&str>,
) -> Result<Value, CapError> {
    let params: TasksDeleteParams = parse_required_params(params_json)?;
    refs.write_budget.check_and_record(plugin_id)?;
    notes_service(refs)?
        .delete_task(params.id.trim())
        .map_err(|e| map_core_err(&e))?;
    Ok(json!({}))
}

// ── Quicklinks & Snippets (Cloud Sync commit path) ──────────────────────────

fn handle_quicklinks_list(refs: &DataCapsRefs) -> Result<Value, CapError> {
    let plugin = refs
        .quicklinks
        .as_deref()
        .ok_or_else(|| CapError::not_found("quicklinks unavailable"))?;
    let quicklinks = plugin
        .list()
        .into_iter()
        .map(|q| QuicklinkInfo {
            id: q.id,
            name: q.name,
            url_template: q.url_template,
        })
        .collect();
    to_json_val(&QuicklinksListResult { quicklinks })
}

// The app hands a picked quicklink to the OS shell, so a file:, drive-letter or protocol-handler
// target set by a sandboxed plugin would start a program the plugin wrote itself, outside the box.
fn check_box_quicklink_template(channel: ChannelKind, url_template: &str) -> Result<(), CapError> {
    if channel != ChannelKind::Box {
        return Ok(());
    }
    let is_https = url_template.len() > HTTPS_PREFIX.len()
        && url_template
            .as_bytes()
            .get(..HTTPS_PREFIX.len())
            .is_some_and(|b| b.eq_ignore_ascii_case(HTTPS_PREFIX));
    if is_https {
        Ok(())
    } else {
        Err(CapError::denied(
            "sandboxed plugins may set only https quicklinks",
        ))
    }
}

fn handle_quicklinks_add(
    refs: &DataCapsRefs,
    ctx: &SystemCapContext<'_>,
    params_json: Option<&str>,
) -> Result<Value, CapError> {
    let params: QuicklinksAddParams = parse_required_params(params_json)?;
    check_box_quicklink_template(ctx.channel, &params.url_template)?;
    let plugin = refs
        .quicklinks
        .as_deref()
        .ok_or_else(|| CapError::not_found("quicklinks unavailable"))?;
    let commit = refs
        .commit_quicklink_ops
        .as_ref()
        .ok_or_else(|| CapError::busy("writer unavailable"))?;
    refs.write_budget.check_and_record(ctx.plugin_id)?;
    let shortcuts = refs.shortcuts.snapshot();
    let settings = refs.settings.snapshot();
    let named = named_item_keys(&shortcuts, &settings);
    let id = plugin
        .add(&params.name, &params.url_template, named, |ops| {
            commit(ops, None)
        })
        .map_err(|e| map_core_err(&e))?;
    refs.search.mark_stale();
    refs.dangling.recount();
    to_json_val(&QuicklinksAddResult { id })
}

fn handle_quicklinks_update(
    refs: &DataCapsRefs,
    ctx: &SystemCapContext<'_>,
    params_json: Option<&str>,
) -> Result<Value, CapError> {
    let params: QuicklinksUpdateParams = parse_required_params(params_json)?;
    check_box_quicklink_template(ctx.channel, &params.url_template)?;
    let plugin = refs
        .quicklinks
        .as_deref()
        .ok_or_else(|| CapError::not_found("quicklinks unavailable"))?;
    let commit = refs
        .commit_quicklink_ops
        .as_ref()
        .ok_or_else(|| CapError::busy("writer unavailable"))?;
    refs.write_budget.check_and_record(ctx.plugin_id)?;
    let sid = plugin.sync_id_of(params.id);
    let commit = |ops| commit(ops, sid.clone());
    // An update keeps the entry's app, so retargeting a link the user set to open with an app would
    // hand that app a target the sandboxed plugin chose.
    let updated = if ctx.channel == ChannelKind::Box {
        plugin.update_unless_opens_with_app(params.id, &params.name, &params.url_template, commit)
    } else {
        plugin
            .update(params.id, &params.name, &params.url_template, commit)
            .map(|()| true)
    }
    .map_err(|e| map_core_err(&e))?;
    if !updated {
        return Err(CapError::denied(
            "sandboxed plugins may not retarget a quicklink that opens with an app",
        ));
    }
    refs.search.mark_stale();
    Ok(json!({}))
}

fn handle_quicklinks_remove(
    refs: &DataCapsRefs,
    plugin_id: &str,
    params_json: Option<&str>,
) -> Result<Value, CapError> {
    let params: QuicklinksRemoveParams = parse_required_params(params_json)?;
    let plugin = refs
        .quicklinks
        .as_deref()
        .ok_or_else(|| CapError::not_found("quicklinks unavailable"))?;
    let commit = refs
        .commit_quicklink_ops
        .as_ref()
        .ok_or_else(|| CapError::busy("writer unavailable"))?;
    refs.write_budget.check_and_record(plugin_id)?;
    let sid = plugin.sync_id_of(params.id);
    plugin
        .remove(params.id, |ops| commit(ops, sid.clone()))
        .map_err(|e| map_core_err(&e))?;
    refs.search.mark_stale();
    let item_key = format!("quicklinks:{}", params.id);
    let _ = refs.settings.remove_item_shortcuts(&item_key);
    refs.dangling.recount();
    Ok(json!({}))
}

fn handle_snippets_list(refs: &DataCapsRefs) -> Result<Value, CapError> {
    let plugin = refs
        .snippets
        .as_deref()
        .ok_or_else(|| CapError::not_found("snippets unavailable"))?;
    let snippets = plugin
        .list()
        .into_iter()
        .map(|s| SnippetInfo {
            id: s.id,
            name: s.name,
            keyword: s.keyword,
            text: s.text,
        })
        .collect();
    to_json_val(&SnippetsListResult { snippets })
}

fn handle_snippets_add(
    refs: &DataCapsRefs,
    plugin_id: &str,
    params_json: Option<&str>,
) -> Result<Value, CapError> {
    let params: SnippetsAddParams = parse_required_params(params_json)?;
    let plugin = refs
        .snippets
        .as_deref()
        .ok_or_else(|| CapError::not_found("snippets unavailable"))?;
    let commit = refs
        .commit_snippet_ops
        .as_ref()
        .ok_or_else(|| CapError::busy("writer unavailable"))?;
    refs.write_budget.check_and_record(plugin_id)?;
    let shortcuts = refs.shortcuts.snapshot();
    let settings = refs.settings.snapshot();
    let named = named_item_keys(&shortcuts, &settings);
    let id = plugin
        .add(&params.name, &params.keyword, &params.text, named, |ops| {
            commit(ops, None)
        })
        .map_err(|e| map_core_err(&e))?;
    refs.search.mark_stale();
    refs.dangling.recount();
    to_json_val(&SnippetsAddResult { id })
}

// ── Timers (posts Notice::TimersChanged so host reconciles status/alerts) ───

fn timer_to_info(item: TimerListItem) -> TimerInfo {
    let kind = match item.kind {
        TIMER_KIND_POMODORO => "pomodoro",
        TIMER_KIND_KEEP_AWAKE => "keepAwake",
        _ => "timer",
    };
    let state = if item.state == TIMER_STATE_PAUSED {
        "paused"
    } else {
        "running"
    };
    TimerInfo {
        id: item.id.to_string(),
        kind: kind.to_owned(),
        state: state.to_owned(),
        title: item.title,
        short_text: item.short_text,
        remaining_ms: item.remaining_ms,
        ends_at_ms: item.ends_at_ms,
    }
}

fn handle_timers_list(refs: &DataCapsRefs) -> Result<Value, CapError> {
    let state = refs
        .timers
        .as_deref()
        .ok_or_else(|| CapError::not_found("timers unavailable"))?;
    let timers = state.list().into_iter().map(timer_to_info).collect();
    to_json_val(&TimersListResult { timers })
}

fn handle_timers_start(
    refs: &DataCapsRefs,
    plugin_id: &str,
    params_json: Option<&str>,
) -> Result<Value, CapError> {
    let params: TimersStartParams = parse_required_params(params_json)?;
    let state = refs
        .timers
        .as_deref()
        .ok_or_else(|| CapError::not_found("timers unavailable"))?;
    refs.write_budget.check_and_record(plugin_id)?;
    let id = state
        .start_timer(params.duration_ms, &params.label)
        .map_err(|e| map_core_err(&e))?;
    refs.search.mark_stale();
    refs.search.post(Notice::TimersChanged);
    to_json_val(&TimersStartResult { id: id.to_string() })
}

fn handle_timers_edit(
    refs: &DataCapsRefs,
    plugin_id: &str,
    params_json: Option<&str>,
) -> Result<Value, CapError> {
    let params: TimersEditParams = parse_required_params(params_json)?;
    let id = params
        .id
        .trim()
        .parse::<u64>()
        .map_err(|_| CapError::invalid_params("invalid timer id"))?;
    let edit_code = match params.action.trim() {
        "pause" => TIMER_EDIT_PAUSE,
        "resume" => TIMER_EDIT_RESUME,
        "stop" => TIMER_EDIT_STOP,
        "skip" => TIMER_EDIT_SKIP,
        _ => {
            return Err(CapError::invalid_params(
                "action must be pause, resume, stop, or skip",
            ));
        }
    };
    let state = refs
        .timers
        .as_deref()
        .ok_or_else(|| CapError::not_found("timers unavailable"))?;
    refs.write_budget.check_and_record(plugin_id)?;
    state.edit(id, edit_code).map_err(|e| map_core_err(&e))?;
    refs.search.mark_stale();
    refs.search.post(Notice::TimersChanged);
    Ok(json!({}))
}

// ── Calendar ────────────────────────────────────────────────────────────────

fn enabled_calendar(refs: &DataCapsRefs) -> Result<&Arc<CalendarService>, CapError> {
    let cal = refs
        .calendar
        .as_ref()
        .ok_or_else(|| CapError::denied("calendar integration is disabled"))?;
    if !cal.is_enabled() {
        return Err(CapError::denied("calendar integration is disabled"));
    }
    Ok(cal)
}

fn handle_calendar_list(refs: &DataCapsRefs) -> Result<Value, CapError> {
    let cal = enabled_calendar(refs)?;
    let calendars = cal
        .calendars(0)
        .into_iter()
        .map(|c| CalendarSourceInfo {
            id: c.calendar_id,
            account_id: c.account_id,
            name: c.name,
            color_hex: c.color_hex,
            shown: (c.flags & CALENDAR_FLAG_SHOWN) != 0,
            writable: c.writable,
        })
        .collect();
    to_json_val(&CalendarListResult { calendars })
}

fn handle_calendar_events(
    refs: &DataCapsRefs,
    params_json: Option<&str>,
) -> Result<Value, CapError> {
    let cal = enabled_calendar(refs)?;
    let params: CalendarEventsParams = parse_optional_params(params_json)?;
    let snap = cal.snapshot();
    let events = snap
        .events
        .iter()
        .filter_map(|e| {
            let start_ms = e.start_s.saturating_mul(1_000);
            let end_ms = e.end_s.saturating_mul(1_000);
            if let Some(from) = params.from_ms
                && !e.all_day
                && end_ms < from
            {
                return None;
            }
            if let Some(to) = params.to_ms
                && !e.all_day
                && start_ms > to
            {
                return None;
            }
            Some(CalendarEventInfo {
                id: e.item_key.clone(),
                calendar_id: e.calendar_id,
                title: e.title.clone(),
                start_ms,
                end_ms,
                all_day: e.all_day,
                location: (!e.location.is_empty()).then(|| e.location.clone()),
                join_url: (!e.join_url.is_empty()).then(|| e.join_url.clone()),
            })
        })
        .collect();
    to_json_val(&CalendarEventsResult { events })
}

fn handle_calendar_create(
    refs: &DataCapsRefs,
    plugin_id: &str,
    params_json: Option<&str>,
) -> Result<Value, CapError> {
    let cal = enabled_calendar(refs)?;
    let params: CalendarCreateParams = parse_required_params(params_json)?;
    let title = params.title.trim();
    if title.is_empty() || title.len() > MAX_CAL_TITLE_BYTES {
        return Err(CapError::invalid_params("invalid event title"));
    }
    if params.location.len() > MAX_CAL_TITLE_BYTES || params.notes.len() > MAX_CAL_TEXT_BYTES {
        return Err(CapError::invalid_params("event field too long"));
    }
    let timing = if params.all_day {
        let start_civil = crate::clock::civil_date(params.start_ms);
        let mut end_civil = crate::clock::civil_date(params.end_ms);
        if (end_civil.year, end_civil.month, end_civil.day)
            <= (start_civil.year, start_civil.month, start_civil.day)
        {
            end_civil = crate::clock::civil_date(params.start_ms.saturating_add(86_400_000));
        }
        EventTiming {
            all_day: true,
            start_s: 0,
            end_s: 0,
            start_date: format!(
                "{:04}-{:02}-{:02}",
                start_civil.year, start_civil.month, start_civil.day
            ),
            end_date: format!(
                "{:04}-{:02}-{:02}",
                end_civil.year, end_civil.month, end_civil.day
            ),
            local_tz_id: String::new(),
        }
    } else {
        let start_s = params.start_ms.div_euclid(1_000);
        let end_s = params.end_ms.div_euclid(1_000);
        if end_s <= start_s {
            return Err(CapError::invalid_params("endMs must be after startMs"));
        }
        EventTiming {
            all_day: false,
            start_s,
            end_s,
            start_date: String::new(),
            end_date: String::new(),
            local_tz_id: String::new(),
        }
    };
    refs.write_budget.check_and_record(plugin_id)?;
    let draft = EventDraft {
        calendar_id: params.calendar_id,
        title: title.to_owned(),
        timing,
        location: params.location.trim().to_owned(),
        notes: params.notes,
        repeat: RepeatChoice::Never,
        alert: AlertChoice::Default,
        add_video: false,
        attendees: Vec::new(),
    };
    cal.queue_plugin_create(draft)
        .map_err(|e| map_core_err(&e))?;
    Ok(json!({}))
}
