//! The helper's side of one host connection, without the OS: what each host message does and what
//! the helper answers. `main.rs` feeds it the lines from stdin and the shell's events and writes
//! the answers to stdout.

use std::path::PathBuf;

use crate::dock::config::ShellConfig;
use crate::ipc::{FaultCode, HelperMessage, HostMessage, ReadError};
use crate::recovery::{Controller, TaskbarOps};

/// What the runner does after a step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    /// Read the next input.
    Continue,
    /// Everything is restored; exit.
    Quit,
}

/// An event from the shell watcher.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellEvent {
    /// Explorer's taskbar was created again (Explorer restarted).
    TaskbarCreated,
    /// A taskbar window came back on screen.
    TrayShown,
}

/// One host connection.
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent conditions of the taskbar decision"
)]
pub struct Session<T> {
    pid: u32,
    ops: Option<T>,
    controller: Option<Controller<T>>,
    configured: bool,
    game_mode: bool,
    hide_wanted: bool,
    tray_peek: bool,
    watchdog: bool,
    dock_shown: bool,
    appbar_px: u32,
    top: Vec<String>,
    top_px: u32,
}

impl<T: TaskbarOps> Session<T> {
    /// A session for the helper process `pid`, driving the taskbar through `ops`.
    pub fn new(pid: u32, ops: T) -> Self {
        Self {
            pid,
            ops: Some(ops),
            controller: None,
            configured: false,
            game_mode: false,
            hide_wanted: false,
            tray_peek: false,
            watchdog: false,
            dock_shown: false,
            appbar_px: 0,
            top: Vec::new(),
            top_px: 0,
        }
    }

    /// The first line the helper writes.
    #[must_use]
    pub fn hello(&self) -> HelperMessage {
        HelperMessage::Hello { pid: self.pid }
    }

    /// Whether game mode is on.
    #[must_use]
    pub fn game_mode(&self) -> bool {
        self.game_mode
    }

    /// The taskbar controller, once `config` named the journal.
    pub fn controller(&mut self) -> Option<&mut Controller<T>> {
        self.controller.as_mut()
    }

    /// Handles one line read from the host.
    pub fn on_line(&mut self, line: Result<HostMessage, ReadError>) -> (Vec<HelperMessage>, Flow) {
        match line {
            Ok(message) => self.on_message(message),
            // A broken pipe is a host that is gone: the same as the end of the stream.
            Err(ReadError::Io(_)) => (Vec::new(), self.on_end()),
            Err(error) => (vec![fault(error.fault())], Flow::Continue),
        }
    }

    /// Handles one message from the host.
    pub fn on_message(&mut self, message: HostMessage) -> (Vec<HelperMessage>, Flow) {
        match message {
            HostMessage::Config {
                journal,
                settings,
                watchdog,
            } => {
                if let Some(path) = journal.filter(|p| !p.is_empty())
                    && let Some(ops) = self.ops.take()
                {
                    self.controller = Some(Controller::new(ops, PathBuf::from(path), self.pid));
                }
                let dock = ShellConfig::read(&settings).dock;
                self.hide_wanted = dock.enabled && dock.hide_taskbar;
                self.watchdog = watchdog;
                let mut out = self.sync_taskbar();
                let reply = if self.configured {
                    self.state()
                } else {
                    self.configured = true;
                    HelperMessage::Ready {
                        surfaces: self.surfaces(),
                    }
                };
                out.insert(0, reply);
                (out, Flow::Continue)
            }
            HostMessage::Activity { .. } => (Vec::new(), Flow::Continue),
            HostMessage::GameMode { on } => {
                self.game_mode = on;
                (self.sync_taskbar(), Flow::Continue)
            }
            HostMessage::RestoreTaskbar => {
                let Some(controller) = self.controller.as_mut() else {
                    return (vec![fault(FaultCode::NotConfigured)], Flow::Continue);
                };
                let report = controller.force_restore();
                let mut out = vec![self.state()];
                if !report.verified() {
                    out.push(fault(FaultCode::RestoreIncomplete));
                }
                (out, Flow::Continue)
            }
            HostMessage::Ping { seq } => (vec![HelperMessage::Pong { seq }], Flow::Continue),
            HostMessage::Quit => {
                let out = self.give_back();
                (out, Flow::Quit)
            }
        }
    }

    /// The host's stream ended (Flash.exe quit or died): give everything back and exit.
    pub fn on_end(&mut self) -> Flow {
        let _ = self.give_back();
        Flow::Quit
    }

    /// Handles an event from the shell watcher.
    pub fn on_shell(&mut self, event: ShellEvent) -> Vec<HelperMessage> {
        match event {
            ShellEvent::TrayShown if self.tray_peek => Vec::new(),
            ShellEvent::TaskbarCreated | ShellEvent::TrayShown => {
                let done = self.controller.as_mut().is_some_and(Controller::reconcile);
                if done { vec![self.state()] } else { Vec::new() }
            }
        }
    }

    /// Starts or ends a crash-safe temporary native taskbar peek.
    pub fn on_tray_peek(&mut self, active: bool) -> Vec<HelperMessage> {
        if self.tray_peek == active {
            return Vec::new();
        }
        self.tray_peek = active;
        let changed = match self.controller.as_mut() {
            Some(c) if active => c.peek_show(),
            Some(c) => c.peek_end(),
            None => false,
        };
        if changed {
            vec![self.state()]
        } else {
            Vec::new()
        }
    }

    /// The dock came on screen or left it.
    pub fn on_dock_shown(&mut self, shown: bool) -> Vec<HelperMessage> {
        if self.dock_shown == shown {
            return Vec::new();
        }
        self.dock_shown = shown;
        let mut out = self.sync_taskbar();
        out.push(self.state());
        out
    }

    /// The dock's app bar strip changed (pixels, 0 for none).
    pub fn on_appbar(&mut self, px: u32) -> Vec<HelperMessage> {
        if self.appbar_px == px {
            return Vec::new();
        }
        self.appbar_px = px;
        vec![self.state()]
    }

    /// The top surfaces on screen (`island`, `top_bar`) or how far down they reach changed.
    pub fn on_top(&mut self, surfaces: Vec<String>, top_px: u32) -> Vec<HelperMessage> {
        if self.top == surfaces && self.top_px == top_px {
            return Vec::new();
        }
        self.top = surfaces;
        self.top_px = top_px;
        vec![self.state()]
    }

    /// Whether the native taskbar should be hidden now: the dock asks for it, is on screen and
    /// the watchdog is up (fail closed). Game mode does not bring the taskbar back: the dock steps
    /// aside only on the game's monitor and stays on the others, which keep their taskbars hidden.
    #[must_use]
    pub fn wants_hidden(&self) -> bool {
        self.hide_wanted && self.watchdog && self.dock_shown
    }

    // Applies `wants_hidden` to the controller.
    fn sync_taskbar(&mut self) -> Vec<HelperMessage> {
        let want = self.wants_hidden();
        let Some(controller) = self.controller.as_mut() else {
            return Vec::new();
        };
        match (want, controller.is_hidden()) {
            (true, false) => match controller.hide() {
                Ok(()) => vec![self.state()],
                Err(code) => vec![fault(code)],
            },
            (false, true) => {
                self.tray_peek = false;
                let verified = controller.restore().is_some_and(|r| r.verified());
                let mut out = vec![self.state()];
                if !verified {
                    out.push(fault(FaultCode::RestoreIncomplete));
                }
                out
            }
            _ => Vec::new(),
        }
    }

    fn surfaces(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.dock_shown {
            out.push("dock".to_owned());
        }
        out.extend(self.top.iter().cloned());
        out
    }

    /// What the helper holds now.
    #[must_use]
    pub fn state(&self) -> HelperMessage {
        HelperMessage::State {
            taskbar_hidden: self
                .controller
                .as_ref()
                .is_some_and(|c| c.is_hidden() && !c.is_peeking()),
            appbar_px: self.appbar_px,
            surfaces: self.surfaces(),
            top_px: self.top_px,
        }
    }

    // Only what this run holds is given back on the way out; a journal from Flash.exe's own dock
    // is never this helper's to clear.
    fn give_back(&mut self) -> Vec<HelperMessage> {
        match self.controller.as_mut() {
            Some(c) if c.is_hidden() => match c.restore() {
                Some(report) if report.verified() => Vec::new(),
                _ => vec![fault(FaultCode::RestoreIncomplete)],
            },
            _ => Vec::new(),
        }
    }
}

fn fault(code: FaultCode) -> HelperMessage {
    HelperMessage::Fault { code }
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;
