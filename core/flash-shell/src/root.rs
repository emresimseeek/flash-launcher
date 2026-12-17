//! Every surface of the helper on its one UI thread: the dock, the top (island and bar), the
//! shared Glass System Tray Popover, the `Shell_TrayWnd` proxy lifecycle and the crash-safe
//! native taskbar peek controller. Window events go to whoever owns the window; monitor, display
//! and shell broadcasts go to both; the dock only runs its frame while it has something to move.

use std::time::Instant;

use crate::dock::config::ShellConfig;
use crate::dock::shell::Dock;
use crate::dock::system;
use crate::dock::tracker::Change;
use crate::gfx;
use crate::glass::math::{self, Fill, Style};
use crate::top::Top;
use crate::topbar::tray_popup::{TrayAnchor, TrayOutcome, TrayPopup};
use crate::tray::dispatch::{self, ClickKind};
use crate::tray::menu_watch::{self, MENU_WATCH_POLL_MS, MenuAction, MenuWatch};
use crate::tray::model::TrayStore;
use crate::tray::overflow::{NativeOverflow, ToggleOutcome};
use crate::tray::peek::{
    self, CORNER_HEIGHT_DIP, CORNER_WIDTH_DIP, CornerTrigger, PeekAction, PeekMachine,
};
use crate::tray::proxy::{self, TrayProxy};
use crate::ui::{self, Command, Delivery, Event, Report, Surfaces, Ui};
use crate::units;

const TIMER_TRAY_PRUNE: usize = 0x91;
const TIMER_PEEK_WATCH: usize = 0x92;
const TIMER_CORNER_PEEK: usize = 0x93;
const TIMER_MENU_WATCH: usize = 0x94;
const TIMER_OVERFLOW_ANCHOR: usize = 0x95;

const PRUNE_MS: u32 = 5_000;
const PEEK_WATCH_MS: u32 = 150;
const CORNER_POLL_MS: u32 = 120;

/// The dock, the top surfaces and the shared system tray controller.
pub struct Root {
    dock: Dock,
    top: Top,
    config: ShellConfig,
    tray_proxy: Option<TrayProxy>,
    tray_store: TrayStore,
    tray_popup: Option<TrayPopup>,
    overflow: NativeOverflow,
    menu_watch: MenuWatch,
    peek: PeekMachine,
    corner: CornerTrigger,
    started_at: Instant,
    dock_busy: bool,
}

impl Root {
    /// Both sides, nothing on screen until the first `config`.
    #[must_use]
    pub fn new(ui: &Ui) -> Self {
        Self {
            dock: Dock::new(ui),
            top: Top::new(),
            config: ShellConfig::default(),
            tray_proxy: None,
            tray_store: TrayStore::new(),
            tray_popup: None,
            overflow: NativeOverflow::new(ui.courier.clone(), TIMER_OVERFLOW_ANCHOR),
            menu_watch: MenuWatch::default(),
            peek: PeekMachine::default(),
            corner: CornerTrigger::default(),
            started_at: Instant::now(),
            dock_busy: true,
        }
    }

    fn now_ms(&self) -> u64 {
        u64::try_from(self.started_at.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    fn dark(&self) -> bool {
        self.config.theme.dark.unwrap_or_else(system::system_dark)
    }

    fn fill(&self, dark: bool, scale: f32) -> Fill {
        let transparency = self
            .config
            .theme
            .transparency
            .unwrap_or_else(system::transparency);
        math::resolve(
            Style {
                mode: self.config.dock.glass,
                dark,
                transparency,
                opacity: self.config.dock.glass_opacity,
            },
            scale,
        )
    }

    fn sync_tray_services(&mut self, ui: &Ui) {
        let want_proxy = want_tray_proxy(&self.config);
        match (want_proxy, self.tray_proxy.is_some()) {
            (true, false) => {
                self.tray_proxy = TrayProxy::start(ui.courier.clone());
            }
            (false, true) => {
                self.close_tray_popup(ui);
                self.tray_proxy = None;
                self.tray_store.clear();
            }
            _ => {}
        }

        let hide_active = self.config.dock.enabled && self.config.dock.hide_taskbar;
        if !hide_active && self.peek.is_active() {
            self.end_peek(ui);
        }
        if hide_active && self.config.dock.tray_peek {
            ui::set_timer(ui.control, TIMER_CORNER_PEEK, CORNER_POLL_MS);
        } else {
            ui::kill_timer(ui.control, TIMER_CORNER_PEEK);
            self.corner.reset();
        }
    }

    fn toggle_tray_popup(&mut self, ui: &Ui, anchor: TrayAnchor) {
        self.top.dismiss_tip();
        if self.tray_popup.is_some() {
            self.close_tray_popup(ui);
            return;
        }
        if self.overflow.toggle(ui.control, self.now_ms(), anchor) == ToggleOutcome::FallbackToGlass
        {
            self.open_glass_tray_popup(ui, anchor);
        }
    }

    fn open_glass_tray_popup(&mut self, ui: &Ui, anchor: TrayAnchor) {
        self.top.dismiss_tip();
        let _ = self.tray_store.prune_dead(proxy::is_window_alive);
        let Ok((gfx, host)) = gfx::shared() else {
            return;
        };
        let dark = self.dark();
        let fill = self.fill(dark, anchor.scale);
        let icons = self.tray_store.visible_snapshot();
        if let Ok(popup) = TrayPopup::open(&gfx, &host, icons, anchor, (dark, fill)) {
            self.tray_popup = Some(popup);
            ui::set_timer(ui.control, TIMER_TRAY_PRUNE, PRUNE_MS);
        }
    }

    fn close_tray_popup(&mut self, ui: &Ui) {
        self.stop_menu_watch(ui);
        if self.tray_popup.take().is_some() {
            ui::kill_timer(ui.control, TIMER_TRAY_PRUNE);
        }
    }

    fn stop_menu_watch(&mut self, ui: &Ui) {
        if self.menu_watch.is_active() {
            self.menu_watch.stop();
            ui::kill_timer(ui.control, TIMER_MENU_WATCH);
        }
    }

    fn refresh_tray_popup(&mut self) {
        if let Some(popup) = &mut self.tray_popup
            && let Ok((gfx, host)) = gfx::shared()
        {
            popup.update_icons(&gfx, &host, self.tray_store.visible_snapshot());
        }
    }

    fn handle_tray_outcome(&mut self, ui: &Ui, outcome: TrayOutcome) {
        match outcome {
            TrayOutcome::Stay => {}
            TrayOutcome::Click(icon, ClickKind::RightClick, pos) => {
                // Keep the Glass Tray Popover open behind the app's native context menu (matching
                // Windows 11 overflow UX). Lower our Z-order band to HWND_NOTOPMOST before
                // dispatching so topmost `#32768` and custom menus always render cleanly above it.
                let Some(owner_pid) = dispatch::owner_pid(&icon) else {
                    if self.tray_store.prune_dead(proxy::is_window_alive) {
                        self.refresh_tray_popup();
                    }
                    return;
                };
                if let Some(popup) = &mut self.tray_popup {
                    popup.set_topmost(false);
                }
                if dispatch::send(&icon, ClickKind::RightClick, pos) {
                    self.menu_watch.start(self.now_ms(), owner_pid);
                    ui::set_timer(ui.control, TIMER_MENU_WATCH, MENU_WATCH_POLL_MS);
                } else if !self.menu_watch.is_active()
                    && let Some(popup) = &mut self.tray_popup
                {
                    popup.set_topmost(true);
                }
            }
            TrayOutcome::Click(icon, kind, pos) => {
                // Close our TOPMOST glass popover first so it never steals focus or Z-order from
                // the app's own restored window.
                self.close_tray_popup(ui);
                let _ = dispatch::send(&icon, kind, pos);
            }
            TrayOutcome::OpenWindowsTray => {
                self.close_tray_popup(ui);
                self.start_peek(ui);
            }
        }
    }

    fn start_peek(&mut self, ui: &Ui) {
        if !(self.config.dock.enabled && self.config.dock.hide_taskbar) {
            return;
        }
        self.close_tray_popup(ui);
        self.peek.start(self.now_ms(), peek::foreground_hwnd());
        self.dock.set_tray_peek(true);
        self.dock_busy = true;
        let _ = ui.reports.send(Report::TrayPeek(true));
        ui::set_timer(ui.control, TIMER_PEEK_WATCH, PEEK_WATCH_MS);
    }

    fn end_peek(&mut self, ui: &Ui) {
        if !self.peek.is_active() {
            return;
        }
        self.peek.stop();
        ui::kill_timer(ui.control, TIMER_PEEK_WATCH);
        self.dock.set_tray_peek(false);
        self.dock_busy = true;
        let _ = ui.reports.send(Report::TrayPeek(false));
        if let Some(proxy) = &self.tray_proxy {
            proxy.reassert_topmost();
        }
    }

    fn handle_tray_popup_event(&mut self, ui: &Ui, event: &Event) -> bool {
        let Some(popup_hwnd) = self.tray_popup.as_ref().map(|p| p.hwnd) else {
            return false;
        };
        let mine = match *event {
            Event::Mouse { hwnd, .. }
            | Event::Leave(hwnd)
            | Event::CaptureLost(hwnd)
            | Event::Drop(hwnd, _)
            | Event::Timer(hwnd, _)
            | Event::Activate(hwnd, _)
            | Event::Key(hwnd, _)
            | Event::Close(hwnd)
            | Event::AppBar(hwnd, _) => hwnd == popup_hwnd,
            Event::Dpi(..) | Event::Display | Event::Shell(_) => false,
        };
        if !mine {
            return false;
        }
        match *event {
            Event::Mouse { kind, x, y, .. } => {
                let outcome = match (gfx::shared().ok(), self.tray_popup.as_mut()) {
                    (Some((gfx, _)), Some(p)) => p.on_mouse(&gfx, kind, x, y),
                    _ => TrayOutcome::Stay,
                };
                self.handle_tray_outcome(ui, outcome);
            }
            Event::Leave(_) => {
                if let (Ok((gfx, _)), Some(p)) = (gfx::shared(), self.tray_popup.as_mut()) {
                    p.on_leave(&gfx);
                }
            }
            Event::Timer(_, id) => {
                let outcome = self
                    .tray_popup
                    .as_mut()
                    .map_or(TrayOutcome::Stay, |p| p.on_timer(id));
                self.handle_tray_outcome(ui, outcome);
            }
            Event::Activate(_, false) => {
                if !self.menu_watch.is_active() {
                    self.close_tray_popup(ui);
                }
            }
            Event::Close(_) | Event::Key(_, 0x1B) => {
                self.close_tray_popup(ui);
            }
            _ => {}
        }
        true
    }

    fn handle_root_timer(&mut self, ui: &Ui, id: usize) -> bool {
        match id {
            TIMER_TRAY_PRUNE => {
                if self.tray_store.prune_dead(proxy::is_window_alive) {
                    self.refresh_tray_popup();
                }
                true
            }
            TIMER_MENU_WATCH => {
                let (Some(popup_hwnd), Some(owner_pid)) = (
                    self.tray_popup.as_ref().map(|p| p.hwnd),
                    self.menu_watch.owner_pid(),
                ) else {
                    self.stop_menu_watch(ui);
                    return true;
                };
                let probe = menu_watch::probe(self.now_ms(), popup_hwnd, owner_pid);
                match self.menu_watch.step(probe) {
                    MenuAction::KeepWatching => {}
                    MenuAction::ReturnToPopup => {
                        ui::kill_timer(ui.control, TIMER_MENU_WATCH);
                        if let Some(popup) = &mut self.tray_popup {
                            popup.set_topmost(true);
                        }
                    }
                    MenuAction::ClosePopup => {
                        self.close_tray_popup(ui);
                    }
                }
                true
            }
            TIMER_PEEK_WATCH => {
                if self.peek.step(peek::probe(self.now_ms())) == PeekAction::Dismiss {
                    self.end_peek(ui);
                }
                true
            }
            TIMER_CORNER_PEEK => {
                if !self.peek.is_active()
                    && self.tray_popup.is_none()
                    && self.config.dock.enabled
                    && self.config.dock.hide_taskbar
                    && self.config.dock.tray_peek
                    && let Some((bounds, scale)) = peek::primary_bounds()
                {
                    let pt = system::cursor();
                    let cw = units::px(units::f(CORNER_WIDTH_DIP) * scale);
                    let ch = units::px(units::f(CORNER_HEIGHT_DIP) * scale);
                    if self
                        .corner
                        .check((pt.x, pt.y), bounds, (cw, ch), self.now_ms())
                    {
                        self.start_peek(ui);
                    }
                }
                true
            }
            TIMER_OVERFLOW_ANCHOR => {
                if let Some(anchor) = self.overflow.on_timer(ui.control, self.now_ms()) {
                    self.open_glass_tray_popup(ui, anchor);
                }
                true
            }
            _ => false,
        }
    }
}

impl Surfaces for Root {
    fn command(&mut self, ui: &Ui, command: Command) -> bool {
        match command {
            Command::Config(config) => {
                self.config = (*config).clone();
                self.sync_tray_services(ui);
                let top: ShellConfig = (*config).clone();
                self.top.apply(ui, top);
                self.dock_busy = true;
                self.dock.command(ui, Command::Config(config))
            }
            Command::GameMode(on) => {
                if on {
                    self.close_tray_popup(ui);
                    self.overflow.close_if_open(ui.control, self.now_ms());
                    self.end_peek(ui);
                }
                self.top.game(ui, on);
                self.dock_busy = true;
                self.dock.command(ui, Command::GameMode(on))
            }
            Command::Activity(v) => {
                self.top.activity(ui, &v);
                true
            }
            Command::Quit => {
                self.end_peek(ui);
                self.close_tray_popup(ui);
                self.overflow.disarm(ui.control);
                self.tray_proxy = None;
                self.tray_store.clear();
                ui::kill_timer(ui.control, TIMER_CORNER_PEEK);
                ui::kill_timer(ui.control, TIMER_PEEK_WATCH);
                ui::kill_timer(ui.control, TIMER_TRAY_PRUNE);
                ui::kill_timer(ui.control, TIMER_MENU_WATCH);
                ui::kill_timer(ui.control, TIMER_OVERFLOW_ANCHOR);
                self.top.apply(ui, ShellConfig::default());
                self.dock.command(ui, Command::Quit)
            }
        }
    }

    fn event(&mut self, ui: &Ui, event: Event) {
        if self.handle_tray_popup_event(ui, &event) {
            return;
        }
        if let Event::Timer(hwnd, id) = event
            && hwnd == ui.control
            && self.handle_root_timer(ui, id)
        {
            return;
        }
        let owner = match &event {
            Event::Mouse { hwnd, .. }
            | Event::Leave(hwnd)
            | Event::CaptureLost(hwnd)
            | Event::Drop(hwnd, _)
            | Event::Timer(hwnd, _)
            | Event::Activate(hwnd, _)
            | Event::Key(hwnd, _)
            | Event::Close(hwnd)
            | Event::AppBar(hwnd, _) => Some(self.top.owns(*hwnd)),
            Event::Dpi(..) | Event::Display | Event::Shell(_) => None,
        };
        match owner {
            Some(true) => self.top.event(ui, &event),
            Some(false) => {
                self.dock_busy = true;
                self.dock.event(ui, event);
            }
            None => {
                if matches!(event, Event::Shell(Change::Foreground)) {
                    crate::dock::tracker::follow_foreground();
                }
                self.top.event(ui, &event);
                // A window move only arms the dock's overlap check; nothing on screen moves yet.
                if !matches!(event, Event::Shell(Change::Moved)) {
                    self.dock_busy = true;
                }
                self.dock.event(ui, event);
            }
        }
        if let Some(anchor) = self
            .top
            .take_tray_request()
            .or_else(|| self.dock.take_tray_request())
        {
            self.toggle_tray_popup(ui, anchor);
        }
    }

    fn deliver(&mut self, ui: &Ui, delivery: Delivery) {
        match delivery {
            Delivery::Tray(update) => {
                if self.tray_store.apply(update) {
                    self.refresh_tray_popup();
                }
            }
            Delivery::OverflowFailed(seq) => {
                if let Some(anchor) = self.overflow.on_invoke_failed(ui.control, seq) {
                    self.open_glass_tray_popup(ui, anchor);
                }
            }
            Delivery::Icon(loaded) if self.top.wants(&loaded) => self.top.art(loaded),
            Delivery::Chips(answer) => self.top.answer(answer),
            other => {
                self.dock_busy = true;
                self.dock.deliver(ui, other);
            }
        }
    }

    fn frame(&mut self, ui: &Ui, now: Instant) -> bool {
        let top = self.top.frame(ui, now);
        if self.dock_busy {
            self.dock_busy = self.dock.frame(ui, now);
        }
        let overflow = self.overflow.frame(ui.control, self.now_ms());
        top || self.dock_busy || overflow
    }
}

/// Whether the `Shell_TrayWnd` mirror proxy should run for `config`.
///
/// The proxy runs whenever a surface that can open the Glass System Tray Popover is active:
/// the Top Bar, a Dock replacing the native taskbar (which auto-enables the Dock `^` button when
/// the Top Bar is off), or a Dock whose `^` tray button is explicitly enabled.
#[must_use]
pub(crate) fn want_tray_proxy(config: &ShellConfig) -> bool {
    config.top_bar.enabled
        || (config.dock.enabled && (config.dock.hide_taskbar || config.dock.buttons.tray))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn want_tray_proxy_covers_all_surface_combinations() {
        for top_bar in [false, true] {
            for dock in [false, true] {
                for hide_taskbar in [false, true] {
                    for tray_button in [false, true] {
                        let mut config = ShellConfig::default();
                        config.top_bar.enabled = top_bar;
                        config.dock.enabled = dock;
                        config.dock.hide_taskbar = hide_taskbar;
                        config.dock.buttons.tray = tray_button;

                        let expected = top_bar || (dock && (hide_taskbar || tray_button));
                        assert_eq!(
                            want_tray_proxy(&config),
                            expected,
                            "top_bar={top_bar} dock={dock} hide_taskbar={hide_taskbar} tray_button={tray_button}"
                        );
                    }
                }
            }
        }

        // Explicitly enabling the Dock `^` tray button without Top Bar or taskbar hiding keeps
        // the proxy alive so live tray icons are captured.
        let mut dock_tray_only = ShellConfig::default();
        dock_tray_only.top_bar.enabled = false;
        dock_tray_only.dock.enabled = true;
        dock_tray_only.dock.hide_taskbar = false;
        dock_tray_only.dock.buttons.tray = true;
        assert!(want_tray_proxy(&dock_tray_only));

        // Disabled dock never starts the proxy even if its tray button or hide_taskbar is set.
        dock_tray_only.dock.enabled = false;
        dock_tray_only.dock.hide_taskbar = true;
        assert!(!want_tray_proxy(&dock_tray_only));
    }
}
