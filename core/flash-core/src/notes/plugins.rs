//! Search plugins for `Scope::FlashNotes` (`PluginId::FLASH_NOTES = 61`) and
//! `Scope::FlashTasks` (`PluginId::FLASH_TASKS = 62`).
//!
//! `FlashNotesPlugin` also surfaces pinned notes in `Scope::Root` when `notes.show_pinned_in_root`
//! is enabled, lazily reading the mirror only on non-empty root queries so cold-start and empty
//! root queries pay zero DB I/O.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use flash_search::{FoldedQuery, Hit, NO_KEY, Query, Sink, Tier, fold};

use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginEvent, PluginView, Reply, Row, RowInput, RowScratch};
use crate::plugins::PREVIEW_CHARS;
use crate::row_actions::{
    ActionSpec, ActionsOut, ENTER, PRIMARY_ENTER, ROW_ACTION_FLAG_DESTRUCTIVE, RowAction, RowPlace,
    Shortcut, shortcuts_of,
};
use crate::settings::{NOTES_SCHEMA, Schema, Value};

use super::parser::{civil_date_from_unix_ms, format_civil_date, parse_quick_task};
use super::{FlashNote, FlashTask, NoteSaveInput, NotesService, TaskPriority};

const MAX_SEARCH_ROWS: usize = 64;
const SLOT_NEW_NOTE: u32 = u32::MAX - 1;
const SLOT_OPEN_NOTES_WINDOW: u32 = u32::MAX - 2;
const SLOT_CREATE_NOTE_QUERY: u32 = u32::MAX - 3;

const SLOT_OPEN_TASKS_WINDOW: u32 = u32::MAX - 1;
const SLOT_QUICK_ADD_TASK: u32 = u32::MAX - 2;

const STABLE_NEW_NOTE: &str = "new";
const STABLE_OPEN_NOTES_WINDOW: &str = "window";
const STABLE_CREATE_NOTE_QUERY: &str = "create";

const STABLE_OPEN_TASKS_WINDOW: &str = "window";
const STABLE_QUICK_ADD_TASK: &str = "quick_add";

const UNTITLED_NOTE: &str = "Untitled Note";

const NOTE_ACTION_OPEN: RowAction =
    RowAction::activate(Pick::Primary, ENTER, "Open Note", "Open Note");
const NOTE_ACTION_COPY_MD: RowAction = RowAction::activate(
    Pick::Alternate,
    PRIMARY_ENTER,
    "Copy Markdown",
    "Copy Markdown",
);
const NOTE_ACTION_PIN: RowAction = RowAction::activate_unkeyed(Pick::Action3, "Pin Note", "");
const NOTE_ACTION_UNPIN: RowAction = RowAction::activate_unkeyed(Pick::Action3, "Unpin Note", "");
const NOTE_ACTION_DELETE: RowAction = RowAction::activate_unkeyed(Pick::Action4, "Delete Note", "")
    .with_flags(ROW_ACTION_FLAG_DESTRUCTIVE);
const NOTE_ACTION_CREATE: RowAction =
    RowAction::activate(Pick::Primary, ENTER, "Create Note", "Create Note");
const NOTE_ACTION_OPEN_WINDOW: RowAction = RowAction::activate(
    Pick::Primary,
    ENTER,
    "Open Floating Notes",
    "Open Floating Notes",
);

const NOTE_SHORTCUT_SPECS: [ActionSpec; 2] = [
    ActionSpec::Fixed(NOTE_ACTION_OPEN),
    ActionSpec::Fixed(NOTE_ACTION_COPY_MD),
];

const TASK_ACTION_COMPLETE: RowAction =
    RowAction::activate(Pick::Primary, ENTER, "Complete Task", "Complete Task");
const TASK_ACTION_REOPEN: RowAction =
    RowAction::activate(Pick::Primary, ENTER, "Reopen Task", "Reopen Task");
const TASK_ACTION_OPEN_WINDOW: RowAction = RowAction::activate(
    Pick::Alternate,
    PRIMARY_ENTER,
    "Open in Tasks Window",
    "Open Window",
);
const TASK_ACTION_PRIO_HIGH: RowAction =
    RowAction::activate_unkeyed(Pick::Action3, "Set Priority: High", "");
const TASK_ACTION_PRIO_MED: RowAction =
    RowAction::activate_unkeyed(Pick::Action4, "Set Priority: Medium", "");
const TASK_ACTION_PRIO_LOW: RowAction =
    RowAction::activate_unkeyed(Pick::Action5, "Set Priority: Low", "");
const TASK_ACTION_PRIO_NONE: RowAction =
    RowAction::activate_unkeyed(Pick::Action6, "Set Priority: None", "");
const TASK_ACTION_COPY: RowAction = RowAction::activate_unkeyed(Pick::Action7, "Copy Title", "");
const TASK_ACTION_DELETE: RowAction = RowAction::activate_unkeyed(Pick::Action8, "Delete Task", "")
    .with_flags(ROW_ACTION_FLAG_DESTRUCTIVE);
const TASK_ACTION_QUICK_ADD: RowAction =
    RowAction::activate(Pick::Primary, ENTER, "Add Task", "Add Task");
const TASK_ACTION_SHOW_WINDOW: RowAction = RowAction::activate(
    Pick::Primary,
    ENTER,
    "Open Tasks Window",
    "Open Tasks Window",
);

const TASK_SHORTCUT_SPECS: [ActionSpec; 2] = [
    ActionSpec::Fixed(TASK_ACTION_COMPLETE),
    ActionSpec::Fixed(TASK_ACTION_OPEN_WINDOW),
];

fn make_hit(plugin: u16, slot: u32, tier: Tier, score: u16) -> Hit<'static> {
    Hit {
        tier,
        score,
        title_len: 0,
        key: "",
        plugin,
        slot,
        key_index: NO_KEY,
        pick: f64::NEG_INFINITY,
        frecency: f64::NEG_INFINITY,
        exactness: 0,
    }
}

fn first_preview_line(text: &str) -> String {
    let line = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("");
    let mut out = String::new();
    for ch in line.chars().take(PREVIEW_CHARS) {
        out.push(ch);
    }
    out
}

/// Built-in search plugin for `Scope::FlashNotes` (and pinned notes in `Scope::Root`).
pub struct FlashNotesPlugin {
    enabled: bool,
    show_pinned_in_root: AtomicBool,
    service: Option<Arc<NotesService>>,
}

impl FlashNotesPlugin {
    /// Creates the Flash Notes plugin. When `service` is `None`, the plugin stays inactive.
    #[must_use]
    pub fn new(service: Option<Arc<NotesService>>) -> Self {
        Self {
            enabled: service.is_some(),
            show_pinned_in_root: AtomicBool::new(true),
            service,
        }
    }
}

struct FlashNotesView {
    service: Option<Arc<NotesService>>,
    notes: Vec<FlashNote>,
    pinned_root_notes: OnceLock<Vec<FlashNote>>,
    by_id: HashMap<String, u32>,
    root_only: bool,
}

impl FlashNotesView {
    fn empty() -> Self {
        Self {
            service: None,
            notes: Vec::new(),
            pinned_root_notes: OnceLock::new(),
            by_id: HashMap::new(),
            root_only: false,
        }
    }

    fn lazy_root_pinned(service: Arc<NotesService>) -> Self {
        Self {
            service: Some(service),
            notes: Vec::new(),
            pinned_root_notes: OnceLock::new(),
            by_id: HashMap::new(),
            root_only: true,
        }
    }

    fn from_service(service: Arc<NotesService>) -> Self {
        let notes = service.list_notes().unwrap_or_default();
        let mut by_id = HashMap::with_capacity(notes.len());
        for (idx, note) in notes.iter().enumerate() {
            if let Ok(slot) = u32::try_from(idx) {
                by_id.insert(note.id.clone(), slot);
            }
        }
        Self {
            service: Some(service),
            notes,
            pinned_root_notes: OnceLock::new(),
            by_id,
            root_only: false,
        }
    }
}

impl Plugin for FlashNotesPlugin {
    fn id(&self) -> u16 {
        PluginId::FLASH_NOTES
    }

    fn name(&self) -> &'static str {
        "flash_notes"
    }

    fn scope(&self) -> Scope {
        Scope::FlashNotes
    }

    fn answers_in(&self, scope: Scope) -> bool {
        self.enabled && matches!(scope, Scope::FlashNotes | Scope::Root)
    }

    fn runs_for(&self, scope: Scope, folded: &FoldedQuery) -> bool {
        if !self.enabled {
            return false;
        }
        match scope {
            Scope::FlashNotes => true,
            Scope::Root => self.show_pinned_in_root.load(Ordering::Relaxed) && !folded.is_empty(),
            _ => false,
        }
    }

    fn settings(&self) -> Option<&'static Schema> {
        Some(&NOTES_SCHEMA)
    }

    fn on_event(&self, event: &PluginEvent<'_>) -> Result<Reply, Error> {
        if let PluginEvent::SettingsChanged { section, values } = event
            && *section == NOTES_SCHEMA.section
        {
            let next = values
                .get("show_pinned_in_root")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            let prev = self.show_pinned_in_root.swap(next, Ordering::Relaxed);
            if prev != next {
                return Ok(Reply::Changed);
            }
        }
        Ok(Reply::None)
    }

    fn learns(&self) -> bool {
        false
    }

    fn view(&self) -> Arc<dyn PluginView> {
        Arc::new(FlashNotesView::empty())
    }

    fn view_in(
        &self,
        scope: Scope,
        _plugin: &str,
        _clip_kinds: u32,
        _tag: &str,
        _query_no: u64,
    ) -> Arc<dyn PluginView> {
        if !self.enabled {
            return Arc::new(FlashNotesView::empty());
        }
        match (scope, &self.service) {
            (Scope::FlashNotes, Some(svc)) => {
                Arc::new(FlashNotesView::from_service(Arc::clone(svc)))
            }
            (Scope::Root, Some(svc)) if self.show_pinned_in_root.load(Ordering::Relaxed) => {
                Arc::new(FlashNotesView::lazy_root_pinned(Arc::clone(svc)))
            }
            _ => Arc::new(FlashNotesView::empty()),
        }
    }

    fn activate(&self, stable_id: &str, arg: &str, pick: Pick) -> Result<Action, Error> {
        let Some(svc) = &self.service else {
            return Err(Error::NotFound { what: "note" });
        };
        if stable_id == STABLE_NEW_NOTE {
            return Ok(Action::OpenFlashNotesWindow("new".to_owned()));
        }
        if stable_id == STABLE_OPEN_NOTES_WINDOW {
            return Ok(Action::OpenFlashNotesWindow(String::new()));
        }
        if stable_id == STABLE_CREATE_NOTE_QUERY {
            let title = arg.trim();
            if title.is_empty() {
                return Ok(Action::OpenFlashNotesWindow("new".to_owned()));
            }
            let created = svc.save_note(NoteSaveInput {
                id: "",
                title,
                body: "",
                pinned: false,
            })?;
            return Ok(Action::OpenFlashNotesWindow(created.id));
        }

        match pick {
            Pick::Primary => Ok(Action::OpenFlashNotesWindow(stable_id.to_owned())),
            Pick::Alternate => {
                let notes = svc.list_notes()?;
                let note = notes
                    .into_iter()
                    .find(|n| n.id == stable_id)
                    .ok_or(Error::NotFound { what: "note" })?;
                Ok(Action::CopyText(note.body))
            }
            Pick::Action3 => {
                svc.toggle_note_pin(stable_id)?;
                Ok(Action::None)
            }
            Pick::Action4 => {
                svc.delete_note(stable_id)?;
                Ok(Action::None)
            }
            _ => Err(Error::InvalidArgument { what: "pick" }),
        }
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        if stable_id == STABLE_NEW_NOTE || stable_id == STABLE_CREATE_NOTE_QUERY {
            out.push(NOTE_ACTION_CREATE);
            return;
        }
        if stable_id == STABLE_OPEN_NOTES_WINDOW {
            out.push(NOTE_ACTION_OPEN_WINDOW);
            return;
        }
        let is_pinned = self
            .service
            .as_ref()
            .and_then(|s| s.list_notes().ok())
            .is_some_and(|notes| notes.iter().any(|n| n.id == stable_id && n.pinned));
        out.push(NOTE_ACTION_OPEN);
        out.push(NOTE_ACTION_COPY_MD);
        out.push(if is_pinned {
            NOTE_ACTION_UNPIN
        } else {
            NOTE_ACTION_PIN
        });
        out.push(NOTE_ACTION_DELETE);
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        shortcuts_of(&NOTE_SHORTCUT_SPECS, out);
    }
}

impl PluginView for FlashNotesView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        let raw = q.raw.trim();
        if self.root_only {
            if raw.is_empty() {
                return;
            }
            let needle = fold(raw);
            if needle.is_empty() {
                return;
            }
            let pinned = self.pinned_root_notes.get_or_init(|| {
                self.service
                    .as_ref()
                    .and_then(|svc| svc.list_notes().ok())
                    .map_or_default(|all| all.into_iter().filter(|n| n.pinned).collect())
            });
            let mut pushed = 0usize;
            for (idx, note) in pinned.iter().enumerate() {
                if pushed >= MAX_SEARCH_ROWS || out.cancelled() {
                    break;
                }
                let title_folded = fold(&note.title);
                let tier = if title_folded.starts_with(&needle) {
                    Tier::Exact
                } else if title_folded.contains(&needle) {
                    Tier::Prefix
                } else if fold(&note.body).contains(&needle) {
                    Tier::Substring
                } else {
                    continue;
                };
                if let Ok(slot) = u32::try_from(idx) {
                    let score = u16::MAX.saturating_sub(u16::try_from(idx).unwrap_or(u16::MAX));
                    out.push(make_hit(PluginId::FLASH_NOTES, slot, tier, score));
                    pushed += 1;
                }
            }
            return;
        }
        if raw.is_empty() {
            out.push(make_hit(
                PluginId::FLASH_NOTES,
                SLOT_NEW_NOTE,
                Tier::Pinned,
                u16::MAX,
            ));
            out.push(make_hit(
                PluginId::FLASH_NOTES,
                SLOT_OPEN_NOTES_WINDOW,
                Tier::Pinned,
                u16::MAX - 1,
            ));
            for (idx, note) in self.notes.iter().take(MAX_SEARCH_ROWS).enumerate() {
                if let Ok(slot) = u32::try_from(idx) {
                    let tier = if note.pinned {
                        Tier::Exact
                    } else {
                        Tier::Prefix
                    };
                    let score = u16::MAX.saturating_sub(u16::try_from(idx).unwrap_or(u16::MAX));
                    out.push(make_hit(PluginId::FLASH_NOTES, slot, tier, score));
                }
            }
            return;
        }

        if let Some(svc) = &self.service
            && let Ok(matches) = svc.search_notes(raw, MAX_SEARCH_ROWS)
        {
            for (rank, note) in matches.iter().enumerate() {
                if let Some(&slot) = self.by_id.get(&note.id) {
                    let score = u16::MAX.saturating_sub(u16::try_from(rank).unwrap_or(u16::MAX));
                    out.push(make_hit(PluginId::FLASH_NOTES, slot, Tier::Exact, score));
                }
            }
        }
        out.push(make_hit(
            PluginId::FLASH_NOTES,
            SLOT_CREATE_NOTE_QUERY,
            Tier::Typo,
            1,
        ));
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        input: &RowInput<'a>,
        scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        scratch.clear();
        if hit.slot == SLOT_NEW_NOTE {
            return Some(Row {
                kind: RecordKind::FlashNote,
                title: "New Note…",
                subtitle: "Create a new Markdown note",
                icon_key: "notes.new",
                accessory: "",
                stable_id: STABLE_NEW_NOTE,
                title_is_key: false,
                arg: "",
            });
        }
        if hit.slot == SLOT_OPEN_NOTES_WINDOW {
            return Some(Row {
                kind: RecordKind::FlashNote,
                title: "Open Floating Notes",
                subtitle: "Open the always-on-top Markdown notes window",
                icon_key: "notes.window",
                accessory: "",
                stable_id: STABLE_OPEN_NOTES_WINDOW,
                title_is_key: false,
                arg: "",
            });
        }
        if hit.slot == SLOT_CREATE_NOTE_QUERY {
            let trimmed = input.raw.trim();
            scratch.title.push_str("New Note \u{201C}");
            scratch.title.push_str(trimmed);
            scratch.title.push('\u{201D}');
            scratch.arg.push_str(trimmed);
            return Some(Row {
                kind: RecordKind::FlashNote,
                title: &scratch.title,
                subtitle: "Create Markdown note and open in floating window",
                icon_key: "notes.new",
                accessory: "",
                stable_id: STABLE_CREATE_NOTE_QUERY,
                title_is_key: false,
                arg: &scratch.arg,
            });
        }

        let note = if self.root_only {
            self.pinned_root_notes.get()?.get(hit.slot as usize)?
        } else {
            self.notes.get(hit.slot as usize)?
        };
        let title = if note.title.is_empty() {
            UNTITLED_NOTE
        } else {
            &note.title
        };
        scratch.subtitle.push_str(&first_preview_line(&note.body));
        if note.pinned {
            scratch.accessory.push_str("Pinned");
        } else {
            let date = format_civil_date(civil_date_from_unix_ms(note.updated_at));
            scratch.accessory.push_str(&date);
        }
        Some(Row {
            kind: RecordKind::FlashNote,
            title,
            subtitle: &scratch.subtitle,
            icon_key: if note.pinned {
                "notes.pinned"
            } else {
                "notes.note"
            },
            accessory: &scratch.accessory,
            stable_id: &note.id,
            title_is_key: false,
            arg: "",
        })
    }
}

/// Built-in search plugin for `Scope::FlashTasks`.
pub struct FlashTasksPlugin {
    enabled: bool,
    service: Option<Arc<NotesService>>,
}

impl FlashTasksPlugin {
    /// Creates the Flash Tasks plugin. When `service` is `None`, the plugin stays inactive.
    #[must_use]
    pub fn new(service: Option<Arc<NotesService>>) -> Self {
        Self {
            enabled: service.is_some(),
            service,
        }
    }
}

struct FlashTasksView {
    tasks: Vec<FlashTask>,
    today: String,
    today_date: flash_store::CivilDate,
}

impl FlashTasksView {
    fn empty() -> Self {
        Self {
            tasks: Vec::new(),
            today: String::new(),
            today_date: flash_store::CivilDate {
                year: 1970,
                month: 1,
                day: 1,
            },
        }
    }

    fn from_service(service: &NotesService) -> Self {
        let tasks = service.list_tasks(true).unwrap_or_default();
        let today = service.today_str();
        let today_date = parse_date_or_epoch(&today);
        Self {
            tasks,
            today,
            today_date,
        }
    }
}

fn parse_date_or_epoch(s: &str) -> flash_store::CivilDate {
    if s.len() == 10
        && let (Ok(year), Ok(month), Ok(day)) = (
            s[0..4].parse::<i32>(),
            s[5..7].parse::<u32>(),
            s[8..10].parse::<u32>(),
        )
    {
        return flash_store::CivilDate { year, month, day };
    }
    flash_store::CivilDate {
        year: 1970,
        month: 1,
        day: 1,
    }
}

impl Plugin for FlashTasksPlugin {
    fn id(&self) -> u16 {
        PluginId::FLASH_TASKS
    }

    fn name(&self) -> &'static str {
        "flash_tasks"
    }

    fn scope(&self) -> Scope {
        Scope::FlashTasks
    }

    fn answers_in(&self, scope: Scope) -> bool {
        self.enabled && scope == Scope::FlashTasks
    }

    fn runs_for(&self, scope: Scope, _folded: &FoldedQuery) -> bool {
        self.enabled && scope == Scope::FlashTasks
    }

    fn learns(&self) -> bool {
        false
    }

    fn view(&self) -> Arc<dyn PluginView> {
        Arc::new(FlashTasksView::empty())
    }

    fn view_in(
        &self,
        scope: Scope,
        _plugin: &str,
        _clip_kinds: u32,
        _tag: &str,
        _query_no: u64,
    ) -> Arc<dyn PluginView> {
        if !self.enabled || scope != Scope::FlashTasks {
            return Arc::new(FlashTasksView::empty());
        }
        match &self.service {
            Some(svc) => Arc::new(FlashTasksView::from_service(svc)),
            None => Arc::new(FlashTasksView::empty()),
        }
    }

    fn activate(&self, stable_id: &str, arg: &str, pick: Pick) -> Result<Action, Error> {
        let Some(svc) = &self.service else {
            return Err(Error::NotFound { what: "task" });
        };
        if stable_id == STABLE_OPEN_TASKS_WINDOW {
            return Ok(Action::OpenFlashNotesWindow("tab:tasks".to_owned()));
        }
        if stable_id == STABLE_QUICK_ADD_TASK {
            let task = svc.quick_add_task(arg)?;
            return Ok(Action::QuickAddFlashTask(task.id));
        }

        match pick {
            Pick::Primary => {
                svc.toggle_task(stable_id)?;
                Ok(Action::None)
            }
            Pick::Alternate => Ok(Action::OpenFlashNotesWindow(format!("task:{stable_id}"))),
            Pick::Action3 => {
                svc.set_task_priority(stable_id, TaskPriority::High)?;
                Ok(Action::None)
            }
            Pick::Action4 => {
                svc.set_task_priority(stable_id, TaskPriority::Medium)?;
                Ok(Action::None)
            }
            Pick::Action5 => {
                svc.set_task_priority(stable_id, TaskPriority::Low)?;
                Ok(Action::None)
            }
            Pick::Action6 => {
                svc.set_task_priority(stable_id, TaskPriority::None)?;
                Ok(Action::None)
            }
            Pick::Action7 => {
                let tasks = svc.list_tasks(true)?;
                let task = tasks
                    .into_iter()
                    .find(|t| t.id == stable_id)
                    .ok_or(Error::NotFound { what: "task" })?;
                Ok(Action::CopyText(task.title))
            }
            Pick::Action8 => {
                svc.delete_task(stable_id)?;
                Ok(Action::None)
            }
            _ => Err(Error::InvalidArgument { what: "pick" }),
        }
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        if stable_id == STABLE_QUICK_ADD_TASK {
            out.push(TASK_ACTION_QUICK_ADD);
            return;
        }
        if stable_id == STABLE_OPEN_TASKS_WINDOW {
            out.push(TASK_ACTION_SHOW_WINDOW);
            return;
        }
        let is_completed = self
            .service
            .as_ref()
            .and_then(|s| s.list_tasks(true).ok())
            .is_some_and(|tasks| tasks.iter().any(|t| t.id == stable_id && t.completed));
        out.push(if is_completed {
            TASK_ACTION_REOPEN
        } else {
            TASK_ACTION_COMPLETE
        });
        out.push(TASK_ACTION_OPEN_WINDOW);
        out.push(TASK_ACTION_PRIO_HIGH);
        out.push(TASK_ACTION_PRIO_MED);
        out.push(TASK_ACTION_PRIO_LOW);
        out.push(TASK_ACTION_PRIO_NONE);
        out.push(TASK_ACTION_COPY);
        out.push(TASK_ACTION_DELETE);
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        shortcuts_of(&TASK_SHORTCUT_SPECS, out);
    }
}

impl PluginView for FlashTasksView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        let raw = q.raw.trim();
        if raw.is_empty() {
            let mut pushed = 0usize;
            for (idx, task) in self.tasks.iter().enumerate() {
                if task.completed {
                    continue;
                }
                if let Ok(slot) = u32::try_from(idx) {
                    let score = u16::MAX.saturating_sub(u16::try_from(pushed).unwrap_or(u16::MAX));
                    out.push(make_hit(PluginId::FLASH_TASKS, slot, Tier::Exact, score));
                    pushed += 1;
                    if pushed >= MAX_SEARCH_ROWS {
                        break;
                    }
                }
            }
            out.push(make_hit(
                PluginId::FLASH_TASKS,
                SLOT_OPEN_TASKS_WINDOW,
                Tier::Typo,
                1,
            ));
            return;
        }

        // Row 0 is always Quick Add Task for the typed text.
        out.push(make_hit(
            PluginId::FLASH_TASKS,
            SLOT_QUICK_ADD_TASK,
            Tier::Pinned,
            u16::MAX,
        ));

        let needle = fold(raw);
        let parsed_needle = fold(&parse_quick_task(raw, self.today_date).title);
        let mut pushed = 0usize;
        for (idx, task) in self.tasks.iter().enumerate() {
            let folded_title = fold(&task.title);
            let folded_notes = fold(&task.notes);
            let matched = (!needle.is_empty()
                && (folded_title.contains(&needle)
                    || folded_notes.contains(&needle)
                    || task.due_date.contains(raw)))
                || (!parsed_needle.is_empty() && folded_title.contains(&parsed_needle));
            if !matched {
                continue;
            }
            if let Ok(slot) = u32::try_from(idx) {
                let tier = if task.completed {
                    Tier::Prefix
                } else {
                    Tier::Exact
                };
                let score = u16::MAX.saturating_sub(u16::try_from(pushed).unwrap_or(u16::MAX));
                out.push(make_hit(PluginId::FLASH_TASKS, slot, tier, score));
                pushed += 1;
                if pushed >= MAX_SEARCH_ROWS {
                    break;
                }
            }
        }
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        input: &RowInput<'a>,
        scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        scratch.clear();
        if hit.slot == SLOT_OPEN_TASKS_WINDOW {
            return Some(Row {
                kind: RecordKind::FlashTask,
                title: "Open Tasks Window",
                subtitle: "Manage Today, Upcoming, All, and Completed tasks",
                icon_key: "tasks.window",
                accessory: "",
                stable_id: STABLE_OPEN_TASKS_WINDOW,
                title_is_key: false,
                arg: "",
            });
        }
        if hit.slot == SLOT_QUICK_ADD_TASK {
            let trimmed = input.raw.trim();
            let parsed = parse_quick_task(trimmed, self.today_date);
            scratch.title.push_str("Add Task \u{201C}");
            scratch.title.push_str(&parsed.title);
            scratch.title.push('\u{201D}');
            format_task_accessory(
                parsed.priority,
                &parsed.due_date,
                &self.today,
                &mut scratch.accessory,
            );
            if scratch.accessory.is_empty() {
                scratch.subtitle.push_str("Add to Flash Tasks");
            } else {
                scratch.subtitle.push_str("Quick-add · ");
                scratch.subtitle.push_str(&scratch.accessory);
            }
            scratch.arg.push_str(trimmed);
            return Some(Row {
                kind: RecordKind::FlashTask,
                title: &scratch.title,
                subtitle: &scratch.subtitle,
                icon_key: "tasks.add",
                accessory: &scratch.accessory,
                stable_id: STABLE_QUICK_ADD_TASK,
                title_is_key: false,
                arg: &scratch.arg,
            });
        }

        let task = self.tasks.get(hit.slot as usize)?;
        scratch
            .title
            .push_str(if task.completed { "✓ " } else { "○ " });
        scratch.title.push_str(&task.title);
        if !task.notes.is_empty() {
            scratch.subtitle.push_str(&first_preview_line(&task.notes));
        } else if task.completed {
            scratch.subtitle.push_str("Completed");
        } else if !task.due_date.is_empty() {
            match task.due_date.as_str().cmp(&self.today) {
                std::cmp::Ordering::Less => scratch.subtitle.push_str("Overdue"),
                std::cmp::Ordering::Equal => scratch.subtitle.push_str("Due Today"),
                std::cmp::Ordering::Greater => scratch.subtitle.push_str("Upcoming"),
            }
        }
        format_task_accessory(
            task.priority,
            &task.due_date,
            &self.today,
            &mut scratch.accessory,
        );
        Some(Row {
            kind: RecordKind::FlashTask,
            title: &scratch.title,
            subtitle: &scratch.subtitle,
            icon_key: if task.completed {
                "tasks.done"
            } else {
                "tasks.open"
            },
            accessory: &scratch.accessory,
            stable_id: &task.id,
            title_is_key: false,
            arg: "",
        })
    }
}

fn format_task_accessory(priority: TaskPriority, due_date: &str, today: &str, out: &mut String) {
    let prio = priority.label();
    if !prio.is_empty() {
        out.push_str(prio);
    }
    if !due_date.is_empty() {
        if !out.is_empty() {
            out.push_str(" · ");
        }
        if due_date == today {
            out.push_str("Today");
        } else {
            out.push_str(due_date);
        }
    }
}
