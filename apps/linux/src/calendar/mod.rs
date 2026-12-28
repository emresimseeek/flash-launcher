//! Native Calendar day / 5-day / week window with mini month, sidebar, inspector,
//! event create/edit sheet, and desktop reminder notifications.
//! Mirrors `apps/mac/Flash/Sources/FlashKit/Calendar/`.

mod chrome;
pub mod css;
pub mod decode;
pub mod glyphs;
mod grid;
mod inspector;
pub mod model;
pub mod reminders;
pub mod sample;
pub mod up_next;

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

use flash_core::Core;
use flash_core::calendar::{CALENDAR_FLAG_DEFAULT, CALENDAR_FLAG_SHOWN, CALENDAR_NATIVE_OWNER};
use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Application, Box as GtkBox, Entry, EventControllerKey, Orientation, Overlay, Window,
    WindowHandle,
};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

use self::decode::{CalAccount, CalEvent, CalSource};
use self::model::{CalendarViewMode, DayDate};
use crate::monitor;
use crate::theme;

thread_local! {
    static OPEN_CALENDAR: RefCell<Option<Rc<CalendarState>>> = const { RefCell::new(None) };
}

pub struct CalendarState {
    pub core: Arc<Core>,
    pub window: Window,
    overlay: Overlay,
    sidebar_slot: GtkBox,
    toolbar_slot: GtkBox,
    grid_slot: GtkBox,
    inspector_slot: GtkBox,
    sheet_slot: RefCell<Option<gtk4::Widget>>,
    pub accounts: RefCell<Vec<CalAccount>>,
    pub sources: RefCell<Vec<CalSource>>,
    pub events: RefCell<Vec<CalEvent>>,
    pub view_mode: Cell<CalendarViewMode>,
    pub anchor_date: Cell<DayDate>,
    pub mini_month: Cell<DayDate>,
    pub now_override: Cell<Option<(DayDate, i64)>>,
    pub sidebar_collapsed: Cell<bool>,
    pub search_query: RefCell<String>,
    pub selected_key: RefCell<Option<String>>,
    pub status_message: RefCell<Option<String>>,
    pub(super) search_entry: RefCell<Option<Entry>>,
    active_form_page: Cell<Option<u32>>,
}

/// Opens or focuses the Calendar window, optionally selecting `item_key`.
pub fn open(app: &Application, core: Arc<Core>, item_key: &str) {
    let existing = OPEN_CALENDAR.with(|s| s.borrow().clone());
    if let Some(st) = existing {
        st.reload_from_core();
        if !item_key.is_empty() {
            *st.selected_key.borrow_mut() = Some(item_key.to_owned());
        }
        st.refresh_view();
        st.window.present();
        return;
    }
    match build_window(app, core, None, false, CalendarViewMode::Week, None) {
        Ok(st) => {
            st.reload_from_core();
            if !item_key.is_empty() {
                *st.selected_key.borrow_mut() = Some(item_key.to_owned());
            }
            st.refresh_view();
            st.window.present();
            OPEN_CALENDAR.with(|s| *s.borrow_mut() = Some(st));
        }
        Err(e) => eprintln!("flash-linux: failed to open calendar window: {e}"),
    }
}

/// Handles `Event::CalendarChanged`: reloads open Calendar window and checks upcoming reminders.
pub fn on_calendar_changed(core: &Arc<Core>) {
    let core_c = Arc::clone(core);
    glib::idle_add_local_once(move || {
        if let Ok(ev_block) = core_c.calendar_events() {
            let events = decode::decode_events(&ev_block);
            let mins = core_c
                .setting_get("calendar.upcoming_minutes")
                .ok()
                .and_then(|s| s.trim().parse::<i64>().ok())
                .unwrap_or(10);
            reminders::notify_upcoming(&events, mins);
        }
        if let Some(st) = OPEN_CALENDAR.with(|s| s.borrow().clone()) {
            st.reload_from_core();
            st.refresh_view();
        }
    });
}

pub type SampleCalendarData = (Vec<CalAccount>, Vec<CalSource>, Vec<CalEvent>, DayDate, i64);

/// Opens Calendar in a layer-shell host window on `monitor_name` for live screenshot checks.
#[allow(clippy::too_many_arguments)]
pub fn run_host(
    app: &Application,
    core: Arc<Core>,
    monitor_name: &str,
    view: CalendarViewMode,
    show_inspector: bool,
    dark_override: Option<bool>,
    sample_events: Option<SampleCalendarData>,
) -> Result<(), String> {
    if let Some(display) = gdk::Display::default() {
        let dark = dark_override
            .unwrap_or_else(|| crate::settings::portal::query_prefer_dark().unwrap_or(true));
        let blurred = theme::has_background_blur(&display);
        theme::install(&display, dark, blurred);
    }
    let anchor = sample_events.as_ref().map(|x| x.3);
    let st = build_window(app, core, Some(monitor_name), true, view, anchor)?;
    if let Some((accs, srcs, evs, date, mins)) = sample_events {
        st.anchor_date.set(date);
        st.mini_month.set(date);
        st.now_override.set(Some((date, mins)));
        *st.accounts.borrow_mut() = accs;
        *st.sources.borrow_mut() = srcs;
        *st.events.borrow_mut() = evs;
    } else {
        st.reload_from_core();
    }
    if show_inspector {
        let evs = st.events.borrow();
        let first_key = evs
            .iter()
            .find(|e| e.has_join_url())
            .or_else(|| evs.first())
            .map(|e| e.item_key.clone());
        drop(evs);
        *st.selected_key.borrow_mut() = first_key;
    }
    st.refresh_view();
    st.window.present();
    OPEN_CALENDAR.with(|s| *s.borrow_mut() = Some(st));
    Ok(())
}

fn build_window(
    app: &Application,
    core: Arc<Core>,
    monitor_name: Option<&str>,
    layer_host: bool,
    initial_view: CalendarViewMode,
    initial_anchor: Option<DayDate>,
) -> Result<Rc<CalendarState>, String> {
    let window = Window::builder()
        .application(app)
        .title("Flash Calendar")
        .decorated(false)
        .resizable(!layer_host)
        .default_width(css::WINDOW_WIDTH)
        .default_height(css::WINDOW_HEIGHT)
        .css_classes(["flash-calendar-window"])
        .build();

    if layer_host {
        window.init_layer_shell();
        window.set_layer(Layer::Overlay);
        window.set_namespace(Some("flash-calendar-host"));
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
        .orientation(Orientation::Horizontal)
        .width_request(css::WINDOW_WIDTH)
        .height_request(css::WINDOW_HEIGHT)
        .overflow(gtk4::Overflow::Hidden)
        .css_classes(["flash-calendar-shell"])
        .build();

    let overlay = Overlay::builder().build();
    overlay.set_child(Some(&shell));
    if layer_host {
        shell.set_halign(Align::Center);
        shell.set_valign(Align::Center);
        overlay.set_halign(Align::Center);
        overlay.set_valign(Align::Center);
        let holder = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .halign(Align::Center)
            .valign(Align::Center)
            .build();
        holder.append(&overlay);
        window.set_child(Some(&holder));
    } else {
        window.set_child(Some(&overlay));
    }

    let sidebar_slot = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .vexpand(true)
        .build();
    let main_col = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .hexpand(true)
        .vexpand(true)
        .build();
    let toolbar_slot = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .hexpand(true)
        .build();
    let content_split = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .hexpand(true)
        .vexpand(true)
        .build();
    let grid_slot = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .hexpand(true)
        .vexpand(true)
        .build();
    let inspector_slot = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .vexpand(true)
        .build();
    content_split.append(&grid_slot);
    content_split.append(&inspector_slot);

    let toolbar_drag = WindowHandle::builder()
        .child(&toolbar_slot)
        .hexpand(true)
        .build();
    main_col.append(&toolbar_drag);
    main_col.append(&hairline());
    main_col.append(&content_split);

    shell.append(&sidebar_slot);
    shell.append(&main_col);

    let (today, _) = model::now_local();
    let anchor = initial_anchor.unwrap_or(today);
    let st = Rc::new(CalendarState {
        core,
        window: window.clone(),
        overlay,
        sidebar_slot,
        toolbar_slot,
        grid_slot,
        inspector_slot,
        sheet_slot: RefCell::new(None),
        accounts: RefCell::new(Vec::new()),
        sources: RefCell::new(Vec::new()),
        events: RefCell::new(Vec::new()),
        view_mode: Cell::new(initial_view),
        anchor_date: Cell::new(anchor),
        mini_month: Cell::new(anchor),
        now_override: Cell::new(None),
        sidebar_collapsed: Cell::new(false),
        search_query: RefCell::new(String::new()),
        selected_key: RefCell::new(None),
        status_message: RefCell::new(None),
        search_entry: RefCell::new(None),
        active_form_page: Cell::new(None),
    });

    let keys = EventControllerKey::new();
    {
        let st_c = st.clone();
        keys.connect_key_pressed(move |_, keyval, _, mods| st_c.handle_key(keyval, mods));
    }
    window.add_controller(keys);

    window.connect_close_request(|_| {
        OPEN_CALENDAR.with(|s| *s.borrow_mut() = None);
        glib::Propagation::Proceed
    });

    Ok(st)
}

impl CalendarState {
    pub fn effective_now(&self) -> (DayDate, i64) {
        self.now_override.get().unwrap_or_else(model::now_local)
    }

    pub fn reload_from_core(&self) {
        if let Ok(b) = self.core.calendar_accounts() {
            *self.accounts.borrow_mut() = decode::decode_accounts(&b);
        }
        if let Ok(b) = self.core.calendar_list(0) {
            *self.sources.borrow_mut() = decode::decode_calendars(&b);
        }
        if let Ok(b) = self.core.calendar_events() {
            *self.events.borrow_mut() = decode::decode_events(&b);
        }
    }

    pub fn visible_filtered_events(&self) -> Vec<CalEvent> {
        let srcs = self.sources.borrow();
        let evs = self.events.borrow();
        let q = self.search_query.borrow();
        let needle = q.trim().to_ascii_lowercase();
        evs.iter()
            .filter(|e| {
                let shown = srcs
                    .iter()
                    .find(|s| s.account_id == e.account_id && s.calendar_id == e.calendar_id)
                    .is_none_or(CalSource::is_shown);
                if !shown {
                    return false;
                }
                if needle.is_empty() {
                    return true;
                }
                e.title.to_ascii_lowercase().contains(&needle)
                    || e.location.to_ascii_lowercase().contains(&needle)
                    || e.calendar_name.to_ascii_lowercase().contains(&needle)
            })
            .cloned()
            .collect()
    }

    pub fn select_event(self: &Rc<Self>, key: &str) {
        *self.selected_key.borrow_mut() = Some(key.to_owned());
        self.refresh_view();
    }

    pub fn run_event_action(&self, item_key: &str, op: &str) {
        if let Err(e) = self.core.calendar_event_action(item_key, op) {
            crate::panel::report_core_error("calendar_event_action", &e);
            *self.status_message.borrow_mut() = Some("Could not update event.".to_owned());
        } else {
            self.reload_from_core();
        }
    }

    pub fn open_create_sheet(self: &Rc<Self>) {
        let _ = self.core.calendar_event_action("", "create");
        let sheet = inspector::build_event_sheet(self, None);
        self.show_sheet(sheet.upcast());
    }

    pub fn open_edit_sheet(self: &Rc<Self>, ev: &CalEvent) {
        let _ = self.core.calendar_event_action(&ev.item_key, "edit");
        let sheet = inspector::build_event_sheet(self, Some(ev));
        self.show_sheet(sheet.upcast());
    }

    fn show_sheet(&self, widget: gtk4::Widget) {
        self.close_sheet();
        self.overlay.add_overlay(&widget);
        *self.sheet_slot.borrow_mut() = Some(widget);
    }

    pub fn close_sheet(&self) {
        if let Some(w) = self.sheet_slot.borrow_mut().take() {
            self.overlay.remove_overlay(&w);
        }
        if let Some(pno) = self.active_form_page.take() {
            let _ = self.core.page_close(CALENDAR_NATIVE_OWNER, pno);
        }
    }

    pub fn submit_event_form(
        &self,
        editing_key: Option<&str>,
        values: &BTreeMap<String, String>,
    ) -> Result<(), String> {
        let page_no = self.active_form_page.get().unwrap_or(1);
        match self
            .core
            .form_submit(CALENDAR_NATIVE_OWNER, page_no, values)
        {
            Ok(()) => {
                self.reload_from_core();
                Ok(())
            }
            Err(e) => {
                // Offline/local fallback when no native form page is active.
                if editing_key.is_some() {
                    crate::panel::report_core_error("calendar_form_submit", &e);
                }
                Err("Connect a writable calendar account to save events.".to_owned())
            }
        }
    }

    pub(super) fn toggle_source(self: &Rc<Self>, src: &CalSource) {
        let mut flags = if src.is_shown() {
            0
        } else {
            CALENDAR_FLAG_SHOWN
        };
        if src.is_default() {
            flags |= CALENDAR_FLAG_DEFAULT;
        }
        if let Err(e) = self
            .core
            .calendar_set(src.account_id, src.calendar_id, flags)
        {
            crate::panel::report_core_error("calendar_set", &e);
        }
        self.reload_from_core();
        self.refresh_view();
    }

    fn handle_key(self: &Rc<Self>, keyval: gdk::Key, mods: gdk::ModifierType) -> glib::Propagation {
        let primary = mods.contains(gdk::ModifierType::CONTROL_MASK)
            || mods.contains(gdk::ModifierType::SUPER_MASK);
        if keyval == gdk::Key::Escape {
            if self.sheet_slot.borrow().is_some() {
                self.close_sheet();
            } else if self.selected_key.borrow().is_some() {
                *self.selected_key.borrow_mut() = None;
                self.refresh_view();
            } else {
                self.window.close();
            }
            return glib::Propagation::Stop;
        }
        if primary && (keyval == gdk::Key::w || keyval == gdk::Key::W) {
            self.window.close();
            return glib::Propagation::Stop;
        }
        if primary && (keyval == gdk::Key::n || keyval == gdk::Key::N) {
            self.open_create_sheet();
            return glib::Propagation::Stop;
        }
        if primary && (keyval == gdk::Key::f || keyval == gdk::Key::F) {
            if let Some(e) = self.search_entry.borrow().as_ref() {
                e.grab_focus();
            }
            return glib::Propagation::Stop;
        }
        match keyval {
            gdk::Key::bracketleft => {
                self.sidebar_collapsed.set(!self.sidebar_collapsed.get());
                self.refresh_view();
                glib::Propagation::Stop
            }
            gdk::Key::t | gdk::Key::T if !primary => {
                let (today, _) = self.effective_now();
                self.anchor_date.set(today);
                self.mini_month.set(today);
                self.refresh_view();
                glib::Propagation::Stop
            }
            gdk::Key::Left if !primary => {
                let step = if self.view_mode.get() == CalendarViewMode::Day {
                    -1
                } else {
                    -7
                };
                self.anchor_date.set(self.anchor_date.get().add_days(step));
                self.mini_month.set(self.anchor_date.get());
                self.refresh_view();
                glib::Propagation::Stop
            }
            gdk::Key::Right if !primary => {
                let step = if self.view_mode.get() == CalendarViewMode::Day {
                    1
                } else {
                    7
                };
                self.anchor_date.set(self.anchor_date.get().add_days(step));
                self.mini_month.set(self.anchor_date.get());
                self.refresh_view();
                glib::Propagation::Stop
            }
            _ => glib::Propagation::Proceed,
        }
    }

    pub fn refresh_view(self: &Rc<Self>) {
        clear_box(&self.sidebar_slot);
        clear_box(&self.toolbar_slot);
        clear_box(&self.grid_slot);
        clear_box(&self.inspector_slot);

        if !self.sidebar_collapsed.get() {
            self.sidebar_slot.append(&self.build_sidebar());
            self.sidebar_slot.append(
                &GtkBox::builder()
                    .vexpand(true)
                    .width_request(1)
                    .css_classes(["flash-cal-vhairline"])
                    .build(),
            );
        }

        self.toolbar_slot.append(&self.build_toolbar());

        let selected_event = self.selected_key.borrow().as_ref().and_then(|k| {
            self.events
                .borrow()
                .iter()
                .find(|e| &e.item_key == k)
                .cloned()
        });
        let sb_w = if self.sidebar_collapsed.get() {
            0
        } else {
            css::SIDEBAR_WIDTH + 1
        };
        let insp_w = if selected_event.is_some() {
            css::INSPECTOR_WIDTH + 1
        } else {
            0
        };
        let grid_w = (css::WINDOW_WIDTH - sb_w - insp_w).max(400);
        self.grid_slot.append(&grid::build_grid_area(self, grid_w));

        if let Some(ev) = selected_event {
            self.inspector_slot.append(
                &GtkBox::builder()
                    .vexpand(true)
                    .width_request(1)
                    .css_classes(["flash-cal-vhairline"])
                    .build(),
            );
            self.inspector_slot
                .append(&inspector::build_inspector(self, &ev));
        }
    }
}

fn hairline() -> GtkBox {
    GtkBox::builder()
        .hexpand(true)
        .height_request(1)
        .css_classes(["flash-cal-hairline"])
        .build()
}

fn clear_box(b: &GtkBox) {
    while let Some(child) = b.first_child() {
        b.remove(&child);
    }
}
