//! Always-on-top floating Markdown Notes & Local Flash Tasks window.
//! Mirrors `apps/mac/Flash/Sources/FlashKit/Notes/`.

pub mod css;
pub mod glyphs;
mod keys;
pub mod model;
mod view_notes;
mod view_tasks;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use flash_core::Core;
use flash_core::notes::{FlashNote, FlashTask, NoteSaveInput, TaskPriority, TaskSaveInput};
use gtk4::gdk;
use gtk4::gio;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Application, Box as GtkBox, Entry, EventControllerKey, FileDialog, Label, Orientation,
    TextView, Window, WindowHandle,
};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

use self::model::{EditorMode, NotesTab, TaskFilter};
use crate::monitor;
use crate::theme;

const AUTOSAVE_DEBOUNCE: Duration = Duration::from_millis(300);

thread_local! {
    static OPEN_NOTES: RefCell<Option<Rc<NotesState>>> = const { RefCell::new(None) };
}

pub struct NotesState {
    pub core: Arc<Core>,
    pub window: Window,
    pub(super) body_slot: GtkBox,
    pub(super) toolbar_slot: GtkBox,
    pub(super) footer_slot: GtkBox,
    pub(super) banner_slot: GtkBox,
    pub active_tab: Cell<NotesTab>,
    pub is_sidebar_visible: Cell<bool>,
    pub is_always_on_top: Cell<bool>,
    pub hide_when_sharing: Cell<bool>,
    pub move_checked_down: Cell<bool>,
    pub status_message: RefCell<Option<String>>,
    pub notes: RefCell<Vec<FlashNote>>,
    pub search_query: RefCell<String>,
    pub selected_note_id: RefCell<Option<String>>,
    pub draft_title: RefCell<String>,
    pub draft_body: RefCell<String>,
    pub draft_pinned: Cell<bool>,
    pub editor_mode: Cell<EditorMode>,
    pub is_dirty: Cell<bool>,
    autosave_gen: Cell<u64>,
    pub tasks: RefCell<Vec<FlashTask>>,
    pub task_filter: Cell<TaskFilter>,
    pub focused_task_id: RefCell<Option<String>>,
    pub quick_add_text: RefCell<String>,
    pub quick_add_priority: Cell<TaskPriority>,
    pub quick_add_due: RefCell<String>,
    pub(super) search_entry: RefCell<Option<Entry>>,
    pub(super) title_entry: RefCell<Option<Entry>>,
    pub(super) sidebar_list: RefCell<Option<GtkBox>>,
    pub(super) editor_view: RefCell<Option<TextView>>,
    quick_add_entry: RefCell<Option<Entry>>,
    pub(super) footer_status_lbl: RefCell<Option<Label>>,
    pub(super) footer_dot: RefCell<Option<GtkBox>>,
    pub(super) suppress_signals: Cell<bool>,
}

/// Opens or focuses the Notes & Tasks window, optionally routing to a target string.
pub fn open(app: &Application, core: Arc<Core>, target: &str) {
    let existing = OPEN_NOTES.with(|s| s.borrow().clone());
    if let Some(st) = existing {
        st.reload_settings();
        st.reload_from_core();
        st.apply_open_target(target);
        st.refresh_view();
        st.window.present();
        st.focus_after_open(target);
        return;
    }
    let st = build_window(app, core, None, false, None);
    match st {
        Ok(st) => {
            st.reload_settings();
            st.reload_from_core();
            st.apply_open_target(target);
            st.refresh_view();
            st.window.present();
            st.focus_after_open(target);
            OPEN_NOTES.with(|s| *s.borrow_mut() = Some(st));
        }
        Err(e) => eprintln!("flash-linux: failed to open notes window: {e}"),
    }
}

/// Opens the Notes & Tasks window directly on today's daily note.
pub fn open_daily(app: &Application, core: Arc<Core>) {
    open(app, core, "");
    if let Some(st) = OPEN_NOTES.with(|s| s.borrow().clone()) {
        st.open_or_create_daily_note();
        st.refresh_view();
    }
}

/// Refreshes the open Notes window when `Event::NotesChanged` arrives from the core.
pub fn on_notes_changed() {
    glib::idle_add_local_once(|| {
        if let Some(st) = OPEN_NOTES.with(|s| s.borrow().clone()) {
            if st.is_dirty.get() {
                return;
            }
            // A save of this window already put the stored note here, so only somebody else's
            // change makes a difference.
            let shown = st.selected_note();
            st.reload_from_core();
            st.show_reloaded(shown);
        }
    });
}

/// Opens Notes & Tasks in a layer-shell host window on `monitor_name` for live screenshot checks.
pub fn run_host(
    app: &Application,
    core: Arc<Core>,
    monitor_name: &str,
    tab: NotesTab,
    dark_override: Option<bool>,
    sample: bool,
) -> Result<(), String> {
    if let Some(display) = gdk::Display::default() {
        let dark = dark_override
            .unwrap_or_else(|| crate::settings::portal::query_prefer_dark().unwrap_or(true));
        let blurred = theme::has_background_blur(&display);
        theme::install(&display, dark, blurred);
    }
    if sample && core.notes_list().map(|l| l.is_empty()).unwrap_or(false) {
        let _ = core.notes_save(NoteSaveInput {
            id: "",
            title: "Linux Release Checklist",
            body: "# Flash Linux\n\nVerify core flags and UI tokens before release.\n\n- Notes and tasks window (`notes: true`)\n- D-Bus Secret Service (`org.freedesktop.secrets`)\n- Calendar day, 5-day, and week views\n\n> Keep every source file under 1,000 lines.\n",
            pinned: true,
        });
        let _ = core.notes_save(NoteSaveInput {
            id: "",
            title: "Weekly Sync Notes",
            body: "Discussed keyboard shortcuts, dark/light contrast, and monitor placement on HDMI-A-1.\n\nNext step: measure every padding and radius against Swift metrics.",
            pinned: false,
        });
        let _ = core.notes_save(NoteSaveInput {
            id: "",
            title: "2026-12-28",
            body: "Finished calendar event inspector and floating timer pill.",
            pinned: false,
        });
    }
    if sample && core.tasks_list(true).map(|l| l.is_empty()).unwrap_or(false) {
        let (today, tomorrow) = model::today_and_tomorrow_iso();
        let _ = core.tasks_save(TaskSaveInput {
            id: "",
            title: "Review calendar week grid measurements",
            notes: "Verify 212 px sidebar and 52 px toolbar",
            priority: TaskPriority::High,
            due_date: &today,
            completed: false,
        });
        let _ = core.tasks_save(TaskSaveInput {
            id: "",
            title: "Test secret store against private D-Bus server",
            notes: "",
            priority: TaskPriority::Medium,
            due_date: &tomorrow,
            completed: false,
        });
        let _ = core.tasks_save(TaskSaveInput {
            id: "",
            title: "Update Settings > Timers page",
            notes: "",
            priority: TaskPriority::Low,
            due_date: "",
            completed: true,
        });
    }
    let st = build_window(app, core, Some(monitor_name), true, Some(tab))?;
    st.reload_settings();
    st.reload_from_core();
    st.active_tab.set(tab);
    if tab == NotesTab::Notes && st.selected_note_id.borrow().is_none() {
        let first_id = st.notes.borrow().first().map(|n| n.id.clone());
        if let Some(id) = first_id {
            st.select_note(&id);
        }
    }
    st.refresh_view();
    st.window.present();
    OPEN_NOTES.with(|s| *s.borrow_mut() = Some(st));
    Ok(())
}

fn build_window(
    app: &Application,
    core: Arc<Core>,
    monitor_name: Option<&str>,
    layer_host: bool,
    initial_tab: Option<NotesTab>,
) -> Result<Rc<NotesState>, String> {
    let window = Window::builder()
        .application(app)
        .title("Flash Notes & Tasks")
        .decorated(false)
        .resizable(!layer_host)
        .default_width(css::WINDOW_WIDTH)
        .default_height(css::WINDOW_HEIGHT)
        .css_classes(["flash-notes-window"])
        .build();

    if layer_host {
        window.init_layer_shell();
        window.set_layer(Layer::Overlay);
        window.set_namespace(Some("flash-notes-host"));
        window.set_keyboard_mode(KeyboardMode::None);
        window.set_anchor(Edge::Top, true);
        window.set_anchor(Edge::Bottom, true);
        window.set_anchor(Edge::Left, true);
        window.set_anchor(Edge::Right, true);
        window.set_exclusive_zone(-1);
        if let (Some(display), Some(mon)) = (gdk::Display::default(), monitor_name) {
            let info = monitor::resolve_monitor(&display, Some(mon))?;
            window.set_monitor(Some(&info.monitor));
            window.set_default_size(info.out_width, info.out_height);
        }
    }

    let shell = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .width_request(css::WINDOW_WIDTH)
        .height_request(css::WINDOW_HEIGHT)
        .overflow(gtk4::Overflow::Hidden)
        .css_classes(["flash-notes-shell"])
        .build();
    if layer_host {
        shell.set_halign(Align::Center);
        shell.set_valign(Align::Center);
        let holder = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .halign(Align::Center)
            .valign(Align::Center)
            .build();
        holder.append(&shell);
        window.set_child(Some(&holder));
    } else {
        window.set_child(Some(&shell));
    }

    let toolbar_slot = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .hexpand(true)
        .build();
    let banner_slot = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .hexpand(true)
        .build();
    let body_slot = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .hexpand(true)
        .vexpand(true)
        .build();
    let footer_slot = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .hexpand(true)
        .build();

    let toolbar_drag = WindowHandle::builder()
        .child(&toolbar_slot)
        .hexpand(true)
        .build();
    shell.append(&toolbar_drag);
    shell.append(&view_tasks::hairline());
    shell.append(&banner_slot);
    shell.append(&body_slot);
    shell.append(&view_tasks::hairline());
    shell.append(&footer_slot);

    let st = Rc::new(NotesState {
        core,
        window: window.clone(),
        body_slot,
        toolbar_slot,
        footer_slot,
        banner_slot,
        active_tab: Cell::new(initial_tab.unwrap_or(NotesTab::Notes)),
        is_sidebar_visible: Cell::new(true),
        is_always_on_top: Cell::new(true),
        hide_when_sharing: Cell::new(false),
        move_checked_down: Cell::new(false),
        status_message: RefCell::new(None),
        notes: RefCell::new(Vec::new()),
        search_query: RefCell::new(String::new()),
        selected_note_id: RefCell::new(None),
        draft_title: RefCell::new(String::new()),
        draft_body: RefCell::new(String::new()),
        draft_pinned: Cell::new(false),
        editor_mode: Cell::new(EditorMode::Edit),
        is_dirty: Cell::new(false),
        autosave_gen: Cell::new(0),
        tasks: RefCell::new(Vec::new()),
        task_filter: Cell::new(TaskFilter::All),
        focused_task_id: RefCell::new(None),
        quick_add_text: RefCell::new(String::new()),
        quick_add_priority: Cell::new(TaskPriority::None),
        quick_add_due: RefCell::new(String::new()),
        search_entry: RefCell::new(None),
        title_entry: RefCell::new(None),
        sidebar_list: RefCell::new(None),
        editor_view: RefCell::new(None),
        quick_add_entry: RefCell::new(None),
        footer_status_lbl: RefCell::new(None),
        footer_dot: RefCell::new(None),
        suppress_signals: Cell::new(false),
    });

    // Keyboard shortcuts matching `NotesWindowView.swift`.
    let keys = EventControllerKey::new();
    {
        let st_c = st.clone();
        keys.connect_key_pressed(move |_, keyval, _, mods| st_c.handle_key(keyval, mods));
    }
    window.add_controller(keys);

    {
        let st_c = st.clone();
        window.connect_close_request(move |_| {
            st_c.flush_autosave();
            OPEN_NOTES.with(|s| *s.borrow_mut() = None);
            glib::Propagation::Proceed
        });
    }

    Ok(st)
}

impl NotesState {
    pub fn reload_settings(&self) {
        self.hide_when_sharing.set(
            self.core
                .setting_get("notes.hide_when_sharing")
                .is_ok_and(|v| v.trim() == "true"),
        );
        self.move_checked_down.set(
            self.core
                .setting_get("notes.move_checked_tasks_down")
                .is_ok_and(|v| v.trim() == "true"),
        );
    }

    pub fn reload_from_core(&self) {
        match self.core.notes_list() {
            Ok(list) => *self.notes.borrow_mut() = list,
            Err(e) => {
                crate::panel::report_core_error("notes_list", &e);
                *self.status_message.borrow_mut() = Some("Could not load notes.".to_owned());
            }
        }
        match self.core.tasks_list(true) {
            Ok(list) => *self.tasks.borrow_mut() = list,
            Err(e) => {
                crate::panel::report_core_error("tasks_list", &e);
                *self.status_message.borrow_mut() = Some("Could not load tasks.".to_owned());
            }
        }
    }

    /// Puts the keyboard into the title of a note that was just created, so typing is not lost.
    fn focus_after_open(&self, target: &str) {
        if target == "new"
            && let Some(title) = self.title_entry.borrow().as_ref()
        {
            title.grab_focus();
        }
    }

    fn selected_note(&self) -> Option<FlashNote> {
        let id = self.selected_note_id.borrow();
        let notes = self.notes.borrow();
        notes.iter().find(|n| Some(&n.id) == id.as_ref()).cloned()
    }

    /// Shows what was just read from the core. The window's own saves arrive here too, while the
    /// user is typing, so the field with the keyboard and its cursor must survive.
    fn show_reloaded(self: &Rc<Self>, shown: Option<FlashNote>) {
        if self.active_tab.get() == NotesTab::Tasks {
            let cursor = self
                .quick_add_entry
                .borrow()
                .as_ref()
                .filter(|e| e.has_focus() || e.focus_child().is_some())
                .map(|e| e.position());
            self.refresh_view();
            if let Some(cursor) = cursor
                && let Some(entry) = self.quick_add_entry.borrow().as_ref()
            {
                entry.grab_focus();
                entry.set_position(cursor);
            }
            return;
        }
        match self.selected_note() {
            Some(note)
                if shown.as_ref().is_some_and(|s| {
                    s.id == note.id
                        && s.title == note.title
                        && s.body == note.body
                        && s.pinned == note.pinned
                }) =>
            {
                self.rebuild_sidebar_list();
            }
            Some(note) => {
                self.select_note(&note.id);
                self.refresh_view();
            }
            None => self.refresh_view(),
        }
    }

    pub fn apply_open_target(&self, target: &str) {
        *self.status_message.borrow_mut() = None;
        if target == "new" {
            self.active_tab.set(NotesTab::Notes);
            self.create_new_note_ref();
            return;
        }
        if target == "tab:tasks" {
            self.active_tab.set(NotesTab::Tasks);
            return;
        }
        if let Some(task_id) = target.strip_prefix("task:") {
            self.active_tab.set(NotesTab::Tasks);
            *self.focused_task_id.borrow_mut() = Some(task_id.to_owned());
            let completed = self
                .tasks
                .borrow()
                .iter()
                .find(|t| t.id == task_id)
                .is_some_and(|t| t.completed);
            self.task_filter.set(if completed {
                TaskFilter::Completed
            } else {
                TaskFilter::All
            });
            return;
        }
        if !target.is_empty() && self.notes.borrow().iter().any(|n| n.id == target) {
            self.active_tab.set(NotesTab::Notes);
            self.select_note(target);
            return;
        }
        if self.selected_note_id.borrow().is_none()
            && let Some(first) = self.notes.borrow().first().map(|n| n.id.clone())
        {
            self.select_note(&first);
        }
    }

    pub fn select_note(&self, id: &str) {
        self.flush_autosave();
        let found = self.notes.borrow().iter().find(|n| n.id == id).cloned();
        if let Some(note) = found {
            *self.selected_note_id.borrow_mut() = Some(note.id);
            *self.draft_title.borrow_mut() = note.title;
            *self.draft_body.borrow_mut() = note.body;
            self.draft_pinned.set(note.pinned);
            self.is_dirty.set(false);
        }
    }

    pub(super) fn create_new_note_ref(&self) {
        self.flush_autosave();
        let input = NoteSaveInput {
            id: "",
            title: "Untitled Note",
            body: "",
            pinned: false,
        };
        if let Ok(saved) = self.core.notes_save(input) {
            self.reload_from_core();
            *self.selected_note_id.borrow_mut() = Some(saved.id);
            *self.draft_title.borrow_mut() = saved.title;
            *self.draft_body.borrow_mut() = saved.body;
            self.draft_pinned.set(saved.pinned);
            self.editor_mode.set(EditorMode::Edit);
            self.is_dirty.set(false);
        }
    }

    fn open_or_create_daily_note(&self) {
        self.flush_autosave();
        self.active_tab.set(NotesTab::Notes);
        let (today, _) = model::today_and_tomorrow_iso();
        if let Some(id) = self
            .notes
            .borrow()
            .iter()
            .find(|n| n.title == today)
            .map(|n| n.id.clone())
        {
            self.editor_mode.set(EditorMode::Edit);
            self.select_note(&id);
            return;
        }
        let input = NoteSaveInput {
            id: "",
            title: &today,
            body: "",
            pinned: false,
        };
        match self.core.notes_save(input) {
            Ok(saved) => {
                self.reload_from_core();
                *self.selected_note_id.borrow_mut() = Some(saved.id);
                *self.draft_title.borrow_mut() = saved.title;
                *self.draft_body.borrow_mut() = saved.body;
                self.draft_pinned.set(saved.pinned);
                self.editor_mode.set(EditorMode::Edit);
                self.is_dirty.set(false);
            }
            Err(e) => {
                crate::panel::report_core_error("notes_daily", &e);
                *self.status_message.borrow_mut() = Some("Could not create daily note.".to_owned());
            }
        }
    }

    pub(super) fn schedule_autosave(self: &Rc<Self>) {
        self.is_dirty.set(true);
        let generation = self.autosave_gen.get().wrapping_add(1);
        self.autosave_gen.set(generation);
        self.update_footer_live();
        let st_c = self.clone();
        glib::timeout_add_local_once(AUTOSAVE_DEBOUNCE, move || {
            if st_c.autosave_gen.get() == generation {
                st_c.flush_autosave();
            }
        });
    }

    pub fn flush_autosave(&self) {
        if !self.is_dirty.get() {
            return;
        }
        let Some(id) = self.selected_note_id.borrow().clone() else {
            self.is_dirty.set(false);
            return;
        };
        let title = self.draft_title.borrow().clone();
        let body = self.draft_body.borrow().clone();
        let pinned = self.draft_pinned.get();
        let input = NoteSaveInput {
            id: &id,
            title: &title,
            body: &body,
            pinned,
        };
        match self.core.notes_save(input) {
            Ok(saved) => {
                self.is_dirty.set(false);
                if let Some(slot) = self.notes.borrow_mut().iter_mut().find(|n| n.id == id) {
                    *slot = saved;
                }
                self.update_footer_live();
            }
            Err(e) => {
                crate::panel::report_core_error("notes_save", &e);
                *self.status_message.borrow_mut() = Some("Could not save note.".to_owned());
            }
        }
    }

    fn update_footer_live(&self) {
        if let Some(dot) = self.footer_dot.borrow().as_ref() {
            if self.is_dirty.get() {
                dot.add_css_class("dirty");
            } else {
                dot.remove_css_class("dirty");
            }
        }
        if let Some(lbl) = self.footer_status_lbl.borrow().as_ref() {
            let body = self.draft_body.borrow();
            let words = model::word_count(&body);
            let chars = model::char_count(&body);
            let saved = if self.is_dirty.get() {
                "Saving\u{2026}"
            } else {
                "Saved"
            };
            lbl.set_label(&format!(
                "{saved} \u{00B7} {words} words \u{00B7} {chars} chars"
            ));
        }
    }

    pub(super) fn toggle_pin_selected_note(self: &Rc<Self>) {
        if self.selected_note_id.borrow().is_none() {
            return;
        }
        self.draft_pinned.set(!self.draft_pinned.get());
        self.is_dirty.set(true);
        self.flush_autosave();
        self.reload_from_core();
        self.refresh_view();
    }

    pub(super) fn delete_note(self: &Rc<Self>, id: &str) {
        if let Err(e) = self.core.notes_delete(id) {
            crate::panel::report_core_error("notes_delete", &e);
            *self.status_message.borrow_mut() = Some("Could not delete note.".to_owned());
            self.refresh_view();
            return;
        }
        let was_selected = self.selected_note_id.borrow().as_deref() == Some(id);
        self.reload_from_core();
        if was_selected {
            self.is_dirty.set(false);
            let next_id = self.notes.borrow().first().map(|n| n.id.clone());
            if let Some(nid) = next_id {
                self.select_note(&nid);
            } else {
                *self.selected_note_id.borrow_mut() = None;
                self.draft_title.borrow_mut().clear();
                self.draft_body.borrow_mut().clear();
                self.draft_pinned.set(false);
            }
        }
        self.refresh_view();
    }

    pub(super) fn export_selected_note(self: &Rc<Self>) {
        self.flush_autosave();
        let Some(id) = self.selected_note_id.borrow().clone() else {
            return;
        };
        let markdown = match self.core.notes_export_md(&id) {
            Ok(md) => md,
            Err(e) => {
                crate::panel::report_core_error("notes_export_md", &e);
                *self.status_message.borrow_mut() = Some("Could not export note.".to_owned());
                self.refresh_view();
                return;
            }
        };
        let suggested = model::suggested_export_filename(&self.draft_title.borrow());
        let dialog = FileDialog::builder()
            .title("Export Markdown")
            .initial_name(&suggested)
            .build();
        let st_c = self.clone();
        dialog.save(Some(&self.window), gio::Cancellable::NONE, move |res| {
            let Ok(file) = res else { return };
            let Some(path) = file.path() else { return };
            match std::fs::write(&path, markdown.as_bytes()) {
                Ok(()) => {
                    *st_c.status_message.borrow_mut() = Some("Exported Markdown file.".to_owned());
                }
                Err(_) => {
                    *st_c.status_message.borrow_mut() = Some("Could not write file.".to_owned());
                }
            }
            st_c.refresh_view();
        });
    }

    pub fn add_task_from_quick_add(self: &Rc<Self>) {
        let raw = self.quick_add_text.borrow().trim().to_owned();
        if raw.is_empty() {
            return;
        }
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        let today = flash_core::notes::civil_date_from_unix_ms(now_ms);
        let parsed = flash_core::notes::parse_quick_task(&raw, today);
        let prio = if self.quick_add_priority.get() != TaskPriority::None {
            self.quick_add_priority.get()
        } else {
            parsed.priority
        };
        let due = {
            let explicit = self.quick_add_due.borrow().clone();
            if !explicit.is_empty() {
                explicit
            } else {
                parsed.due_date
            }
        };
        let input = TaskSaveInput {
            id: "",
            title: &parsed.title,
            notes: "",
            priority: prio,
            due_date: &due,
            completed: false,
        };
        match self.core.tasks_save(input) {
            Ok(saved) => {
                self.quick_add_text.borrow_mut().clear();
                self.quick_add_priority.set(TaskPriority::None);
                self.quick_add_due.borrow_mut().clear();
                *self.focused_task_id.borrow_mut() = Some(saved.id);
                self.reload_from_core();
            }
            Err(e) => {
                crate::panel::report_core_error("tasks_save", &e);
                *self.status_message.borrow_mut() = Some("Could not add task.".to_owned());
            }
        }
        self.refresh_view();
        if let Some(entry) = self.quick_add_entry.borrow().as_ref() {
            entry.grab_focus();
        }
    }

    pub fn toggle_task(self: &Rc<Self>, id: &str) {
        if let Err(e) = self.core.tasks_toggle(id) {
            crate::panel::report_core_error("tasks_toggle", &e);
            *self.status_message.borrow_mut() = Some("Could not update task.".to_owned());
        } else {
            self.reload_from_core();
        }
        self.refresh_view();
    }

    pub fn set_task_priority(self: &Rc<Self>, id: &str, prio: TaskPriority) {
        let Some(existing) = self.tasks.borrow().iter().find(|t| t.id == id).cloned() else {
            return;
        };
        let input = TaskSaveInput {
            id: &existing.id,
            title: &existing.title,
            notes: &existing.notes,
            priority: prio,
            due_date: &existing.due_date,
            completed: existing.completed,
        };
        if let Err(e) = self.core.tasks_save(input) {
            crate::panel::report_core_error("tasks_save", &e);
            *self.status_message.borrow_mut() = Some("Could not update priority.".to_owned());
        } else {
            self.reload_from_core();
        }
        self.refresh_view();
    }

    pub fn set_task_due_date(self: &Rc<Self>, id: &str, due: &str) {
        let Some(existing) = self.tasks.borrow().iter().find(|t| t.id == id).cloned() else {
            return;
        };
        let input = TaskSaveInput {
            id: &existing.id,
            title: &existing.title,
            notes: &existing.notes,
            priority: existing.priority,
            due_date: due,
            completed: existing.completed,
        };
        if let Err(e) = self.core.tasks_save(input) {
            crate::panel::report_core_error("tasks_save", &e);
            *self.status_message.borrow_mut() = Some("Could not update due date.".to_owned());
        } else {
            self.reload_from_core();
        }
        self.refresh_view();
    }

    pub fn delete_task(self: &Rc<Self>, id: &str) {
        if let Err(e) = self.core.tasks_delete(id) {
            crate::panel::report_core_error("tasks_delete", &e);
            *self.status_message.borrow_mut() = Some("Could not delete task.".to_owned());
        } else {
            self.reload_from_core();
        }
        self.refresh_view();
    }

    pub fn set_move_checked_down(self: &Rc<Self>, on: bool) {
        if let Err(e) = self.core.setting_set(
            "notes.move_checked_tasks_down",
            if on { "true" } else { "false" },
        ) {
            crate::panel::report_core_error("setting_set", &e);
            return;
        }
        self.move_checked_down.set(on);
        self.refresh_view();
    }

    pub(super) fn set_hide_when_sharing(self: &Rc<Self>, on: bool) {
        if let Err(e) = self
            .core
            .setting_set("notes.hide_when_sharing", if on { "true" } else { "false" })
        {
            crate::panel::report_core_error("setting_set", &e);
            return;
        }
        self.hide_when_sharing.set(on);
        *self.status_message.borrow_mut() = Some(if on {
            "Note: Wayland compositors control screen-share capture visibility.".to_owned()
        } else {
            String::new()
        });
        if self
            .status_message
            .borrow()
            .as_deref()
            .is_some_and(str::is_empty)
        {
            *self.status_message.borrow_mut() = None;
        }
        self.refresh_view();
    }

    pub(super) fn select_adjacent_note(self: &Rc<Self>, delta: isize) {
        let notes = self.notes.borrow();
        let filtered = model::filter_notes(&notes, &self.search_query.borrow());
        if filtered.is_empty() {
            return;
        }
        let cur = self.selected_note_id.borrow().clone();
        let next_idx = cur
            .as_deref()
            .and_then(|id| filtered.iter().position(|n| n.id == id))
            .map_or(0, |i| {
                (i as isize + delta).rem_euclid(filtered.len() as isize) as usize
            });
        let next_id = filtered[next_idx].id.clone();
        drop(notes);
        self.select_note(&next_id);
        self.refresh_view();
    }

    pub(super) fn select_adjacent_task(self: &Rc<Self>, delta: isize) {
        let (today, _) = model::today_and_tomorrow_iso();
        let tasks = self.tasks.borrow();
        let filtered = model::filter_tasks(
            &tasks,
            self.task_filter.get(),
            &today,
            self.move_checked_down.get(),
        );
        if filtered.is_empty() {
            return;
        }
        let cur = self.focused_task_id.borrow().clone();
        let next_idx = cur
            .as_deref()
            .and_then(|id| filtered.iter().position(|t| t.id == id))
            .map_or(0, |i| {
                (i as isize + delta).rem_euclid(filtered.len() as isize) as usize
            });
        let next_id = filtered[next_idx].id.clone();
        drop(tasks);
        *self.focused_task_id.borrow_mut() = Some(next_id);
        self.refresh_view();
    }
}
