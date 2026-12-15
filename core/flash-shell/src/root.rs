//! Every surface of the helper on its one UI thread: the dock and the top (island and bar). Window
//! events go to whoever owns the window; monitor, display and shell broadcasts go to both; the
//! dock only runs its frame while it has something to move, so a playing island does not keep
//! the dock's layout busy.

use std::time::Instant;

use crate::dock::config::ShellConfig;
use crate::dock::shell::Dock;
use crate::dock::tracker::Change;
use crate::top::Top;
use crate::ui::{Command, Delivery, Event, Surfaces, Ui};

/// The dock and the top surfaces.
pub struct Root {
    dock: Dock,
    top: Top,
    dock_busy: bool,
}

impl Root {
    /// Both sides, nothing on screen until the first `config`.
    #[must_use]
    pub fn new(ui: &Ui) -> Self {
        Self {
            dock: Dock::new(ui),
            top: Top::new(),
            dock_busy: true,
        }
    }
}

impl Surfaces for Root {
    fn command(&mut self, ui: &Ui, command: Command) -> bool {
        match command {
            Command::Config(config) => {
                let top: ShellConfig = (*config).clone();
                self.top.apply(ui, top);
                self.dock_busy = true;
                self.dock.command(ui, Command::Config(config))
            }
            Command::GameMode(on) => {
                self.top.game(ui, on);
                self.dock_busy = true;
                self.dock.command(ui, Command::GameMode(on))
            }
            Command::Activity(v) => {
                self.top.activity(ui, &v);
                true
            }
            Command::Quit => {
                self.top.apply(ui, ShellConfig::default());
                self.dock.command(ui, Command::Quit)
            }
        }
    }

    fn event(&mut self, ui: &Ui, event: Event) {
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
    }

    fn deliver(&mut self, ui: &Ui, delivery: Delivery) {
        match delivery {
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
        top || self.dock_busy
    }
}
