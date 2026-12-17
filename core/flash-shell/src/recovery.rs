//! Taskbar ownership without the OS: the hide and restore sequences, the verified-restore rounds and
//! the watchdog's wait decisions, written against [`TaskbarOps`] so every path runs in tests with a
//! fake taskbar. `taskbar.rs` is the real one.

use std::path::PathBuf;
use std::time::Duration;

use crate::ipc::FaultCode;
use crate::journal::{self, Journal};

/// `ABS_AUTOHIDE`: the taskbar hides at the edge and gives its work-area strip back.
pub const AUTO_HIDE: u32 = 0x1;

/// How many show-and-verify rounds a restore tries before it gives up and keeps the journal.
pub const RESTORE_ROUNDS: u32 = 3;

/// The pause between the two visibility checks of one round, and after showing.
pub const VERIFY_GAP: Duration = Duration::from_millis(60);

/// How often the helper pulses its heartbeat.
pub const HEARTBEAT_PERIOD: Duration = Duration::from_secs(1);

/// How long the watchdog waits for one heartbeat.
pub const HEARTBEAT_WAIT: Duration = Duration::from_secs(4);

/// How many missed heartbeat waits in a row mean the helper hangs.
pub const MAX_MISSES: u32 = 3;

/// The native taskbar as the recovery code needs it.
pub trait TaskbarOps {
    /// Explorer's taskbar state (`ABM_GETSTATE`); `None` when its taskbar is missing or hung.
    fn read_state(&mut self) -> Option<u32>;
    /// Sets Explorer's taskbar state (`ABM_SETSTATE`); true when reading it back shows it.
    fn write_state(&mut self, state: u32) -> bool;
    /// Hides every taskbar window; returns how many were found.
    fn hide_all(&mut self) -> usize;
    /// Shows every taskbar window; returns how many were found.
    fn show_all(&mut self) -> usize;
    /// Whether every taskbar window is visible; `None` when the primary one is missing.
    fn all_visible(&mut self) -> Option<bool>;
    /// Waits; the fake records instead.
    fn pause(&mut self, gap: Duration);
}

/// How a restore went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RestoreReport {
    /// The remembered state was set and read back (or there was none to set).
    pub state_set: bool,
    /// Every taskbar window was seen visible twice in a row.
    pub visible: bool,
    /// How many rounds ran.
    pub rounds: u32,
}

impl RestoreReport {
    /// Whether the restore is verified, so the journal may go.
    #[must_use]
    pub fn verified(&self) -> bool {
        self.state_set && self.visible
    }
}

/// Gives the taskbar back: per round the state first (so Explorer lays out its strip before its
/// windows show), then every window shown, then two visibility checks a gap apart; up to
/// [`RESTORE_ROUNDS`] rounds until both hold.
pub fn restore_verified<T: TaskbarOps>(ops: &mut T, state: Option<u32>) -> RestoreReport {
    let mut report = RestoreReport {
        state_set: false,
        visible: false,
        rounds: 0,
    };
    while report.rounds < RESTORE_ROUNDS {
        report.rounds += 1;
        report.state_set = state.is_none_or(|s| ops.write_state(s));
        let _ = ops.show_all();
        ops.pause(VERIFY_GAP);
        let first = ops.all_visible() == Some(true);
        ops.pause(VERIFY_GAP);
        report.visible = first && ops.all_visible() == Some(true);
        if report.verified() {
            break;
        }
    }
    report
}

/// Holds the native taskbar for the helper: hides it only after the journal is written, restores
/// it with verification and removes the journal only then.
pub struct Controller<T> {
    ops: T,
    journal: PathBuf,
    pid: u32,
    hidden: bool,
    peeking: bool,
    prior: Option<u32>,
    peek_cleared_state: Option<u32>,
}

impl<T: TaskbarOps> Controller<T> {
    /// A controller for the process `pid` with its journal at `journal`.
    pub fn new(ops: T, journal: PathBuf, pid: u32) -> Self {
        Self {
            ops,
            journal,
            pid,
            hidden: false,
            peeking: false,
            prior: None,
            peek_cleared_state: None,
        }
    }

    /// Whether this controller holds the taskbar hidden.
    #[must_use]
    pub fn is_hidden(&self) -> bool {
        self.hidden
    }

    /// Whether the taskbar is temporarily shown for a crash-safe native tray peek.
    #[must_use]
    pub fn is_peeking(&self) -> bool {
        self.peeking
    }

    /// The taskbar access, for the code that also needs it (tests read the fake's record).
    pub fn ops(&mut self) -> &mut T {
        &mut self.ops
    }

    /// Hides the taskbar (again, when Explorer brought it back). The journal is written first; when
    /// it cannot be, nothing is hidden.
    pub fn hide(&mut self) -> Result<(), FaultCode> {
        if !self.hidden {
            let existing = journal::read(&self.journal);
            let live = self.ops.read_state();
            let prior = journal::prior_for_hide(existing.as_ref(), live);
            if journal::write(&self.journal, &Journal::new(self.pid, prior)).is_err() {
                return Err(FaultCode::JournalUnwritable);
            }
            self.prior = prior;
            self.hidden = true;
        }
        self.peeking = false;
        self.peek_cleared_state = None;
        self.release_strip();
        let _ = self.ops.hide_all();
        Ok(())
    }

    /// Temporarily shows Explorer's taskbar while keeping `hidden`, `prior` and the on-disk
    /// recovery journal intact so crash recovery remains 100% safe.
    ///
    /// Clears `AUTO_HIDE` before showing and verifies visibility through [`restore_verified`] so
    /// Explorer finishes its auto-hide-off transition and renders the taskbar on-screen.
    pub fn peek_show(&mut self) -> bool {
        if !self.hidden || self.peeking {
            return false;
        }
        self.peeking = true;
        self.peek_cleared_state = None;
        let state = if let Some(prior) = self.prior {
            Some((prior & journal::STATE_MASK) & !AUTO_HIDE)
        } else if let Some(now) = self.ops.read_state()
            && now & AUTO_HIDE != 0
        {
            let masked = now & journal::STATE_MASK;
            self.peek_cleared_state = Some(masked);
            Some(masked & !AUTO_HIDE)
        } else {
            None
        };
        let report = restore_verified(&mut self.ops, state);
        if self.prior.is_none() && !report.state_set {
            self.peek_cleared_state = None;
        }
        true
    }

    /// Ends a temporary taskbar peek and hides Explorer's taskbar again.
    pub fn peek_end(&mut self) -> bool {
        if !self.peeking {
            return false;
        }
        self.peeking = false;
        let cleared_unknown = self.peek_cleared_state.take();
        if self.hidden {
            if let Some(prior) = self.prior {
                if self
                    .ops
                    .read_state()
                    .is_some_and(|now| now & AUTO_HIDE == 0)
                {
                    let _ = self
                        .ops
                        .write_state((prior & journal::STATE_MASK) | AUTO_HIDE);
                }
            } else if let Some(saved) = cleared_unknown {
                let _ = self.ops.write_state(saved | AUTO_HIDE);
            }
            let _ = self.ops.hide_all();
            true
        } else {
            false
        }
    }

    /// Gives the taskbar back when this run, or a run that died, left it hidden.
    pub fn restore(&mut self) -> Option<RestoreReport> {
        let state = if self.hidden {
            Some(self.prior)
        } else {
            journal::read(&self.journal).map(|j| j.prior_state)
        };
        state.map(|prior| self.put_back(prior))
    }

    /// The explicit way out: shows the taskbar whether or not a journal is there, and sets the
    /// remembered state when one knows it.
    pub fn force_restore(&mut self) -> RestoreReport {
        let prior = if self.hidden {
            self.prior
        } else {
            journal::read(&self.journal).and_then(|j| j.prior_state)
        };
        self.put_back(prior)
    }

    /// After Explorer restarted: a new taskbar is visible and not auto-hiding, so a held hide is
    /// applied again. Returns whether anything was done. Never fights an active taskbar peek.
    pub fn reconcile(&mut self) -> bool {
        if !self.hidden || self.peeking {
            return false;
        }
        self.release_strip();
        self.ops.hide_all() > 0
    }

    // A taskbar that was not auto-hiding is switched to auto-hide so Explorer stops reserving its
    // strip; the state is read now because Explorer may have reset it.
    fn release_strip(&mut self) {
        if let Some(prior) = self.prior
            && prior & AUTO_HIDE == 0
            && self
                .ops
                .read_state()
                .is_some_and(|now| now & AUTO_HIDE == 0)
        {
            let _ = self.ops.write_state(prior | AUTO_HIDE);
        }
    }

    fn put_back(&mut self, prior: Option<u32>) -> RestoreReport {
        let state = prior.map(|p| p & journal::STATE_MASK);
        let report = restore_verified(&mut self.ops, state);
        self.hidden = false;
        self.peeking = false;
        self.prior = None;
        self.peek_cleared_state = None;
        if report.verified() {
            let _ = journal::clear(&self.journal);
        }
        report
    }
}

/// What one watchdog wait returned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaitResult {
    /// The heartbeat event was set.
    Heartbeat,
    /// The watched process exited.
    ParentExited,
    /// No heartbeat within [`HEARTBEAT_WAIT`].
    Timeout,
    /// The wait itself failed.
    Failed,
}

/// Why the watchdog acts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cause {
    /// The helper exited.
    Exited,
    /// The helper missed [`MAX_MISSES`] heartbeat waits in a row.
    Hung,
    /// The wait failed, so the watchdog can no longer tell; it acts rather than leave the taskbar.
    WaitFailed,
}

/// The watchdog's next step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Wait again.
    Wait,
    /// Restore from the journal (when it is the helper's) and exit.
    Act(Cause),
}

/// Counts missed heartbeats.
#[derive(Debug, Default)]
pub struct Watch {
    misses: u32,
}

impl Watch {
    /// The step after `result`.
    pub fn on(&mut self, result: WaitResult) -> Verdict {
        match result {
            WaitResult::Heartbeat => {
                self.misses = 0;
                Verdict::Wait
            }
            WaitResult::Timeout => {
                self.misses += 1;
                if self.misses >= MAX_MISSES {
                    Verdict::Act(Cause::Hung)
                } else {
                    Verdict::Wait
                }
            }
            WaitResult::ParentExited => Verdict::Act(Cause::Exited),
            WaitResult::Failed => Verdict::Act(Cause::WaitFailed),
        }
    }
}

/// What the watchdog restores once it acts: only a journal the watched helper wrote is its to
/// act on (a journal from Flash.exe's own dock, or one without a process id, is left to
/// Flash.exe's startup repair). `Some(state)` restores and sets `state` when known.
#[must_use]
pub fn watchdog_target(journal: Option<&Journal>, helper_pid: u32) -> Option<Option<u32>> {
    journal
        .filter(|j| j.is_owned_by(helper_pid))
        .map(Journal::restore_state)
}

#[cfg(test)]
#[path = "recovery_tests.rs"]
mod tests;
