//! The helper's side of one host connection, without the OS: what each host message does and what
//! the helper answers. `main.rs` feeds it the lines from stdin and the shell's events and writes
//! the answers to stdout.

use std::path::PathBuf;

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
}

/// One host connection.
pub struct Session<T> {
    pid: u32,
    ops: Option<T>,
    controller: Option<Controller<T>>,
    configured: bool,
    game_mode: bool,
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
            HostMessage::Config { journal, .. } => {
                if let Some(path) = journal.filter(|p| !p.is_empty())
                    && let Some(ops) = self.ops.take()
                {
                    self.controller = Some(Controller::new(ops, PathBuf::from(path), self.pid));
                }
                let reply = if self.configured {
                    self.state()
                } else {
                    self.configured = true;
                    HelperMessage::Ready {
                        surfaces: Vec::new(),
                    }
                };
                (vec![reply], Flow::Continue)
            }
            HostMessage::Activity { .. } => (Vec::new(), Flow::Continue),
            HostMessage::GameMode { on } => {
                self.game_mode = on;
                (Vec::new(), Flow::Continue)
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
            ShellEvent::TaskbarCreated => {
                let done = self.controller.as_mut().is_some_and(Controller::reconcile);
                if done { vec![self.state()] } else { Vec::new() }
            }
        }
    }

    /// What the helper holds now.
    #[must_use]
    pub fn state(&self) -> HelperMessage {
        HelperMessage::State {
            taskbar_hidden: self.controller.as_ref().is_some_and(Controller::is_hidden),
            appbar_px: 0,
            surfaces: Vec::new(),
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
