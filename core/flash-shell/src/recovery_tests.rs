use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use super::*;

/// A taskbar in memory that records every call.
#[derive(Default)]
struct Fake {
    state: u32,
    missing: bool,
    windows_visible: bool,
    /// Shows that do nothing before they start working (a slow Explorer).
    shows_ignored: u32,
    /// State writes that do not stick.
    sets_ignored: u32,
    log: Vec<String>,
}

impl Fake {
    fn shown(state: u32) -> Self {
        Self {
            state,
            windows_visible: true,
            ..Self::default()
        }
    }
}

impl TaskbarOps for Fake {
    fn read_state(&mut self) -> Option<u32> {
        self.log.push("read".to_owned());
        (!self.missing).then_some(self.state)
    }

    fn write_state(&mut self, state: u32) -> bool {
        self.log.push(format!("set {state}"));
        if self.missing {
            return false;
        }
        if self.sets_ignored > 0 {
            self.sets_ignored -= 1;
            return false;
        }
        self.state = state;
        true
    }

    fn hide_all(&mut self) -> usize {
        self.log.push("hide".to_owned());
        if self.missing {
            return 0;
        }
        self.windows_visible = false;
        2
    }

    fn show_all(&mut self) -> usize {
        self.log.push("show".to_owned());
        if self.missing {
            return 0;
        }
        if self.shows_ignored > 0 {
            self.shows_ignored -= 1;
        } else {
            self.windows_visible = true;
        }
        2
    }

    fn all_visible(&mut self) -> Option<bool> {
        (!self.missing).then_some(self.windows_visible)
    }

    fn pause(&mut self, gap: Duration) {
        assert_eq!(gap, VERIFY_GAP);
    }
}

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "flash-shell-recovery-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn journal(&self) -> PathBuf {
        self.0.join(journal::FILE_NAME)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn hide_writes_the_journal_first_then_releases_the_strip_then_hides() {
    let scratch = Scratch::new("hide");
    let mut c = Controller::new(Fake::shown(0), scratch.journal(), 10);
    assert_eq!(c.hide(), Ok(()));
    assert!(c.is_hidden());
    assert_eq!(
        journal::read(&scratch.journal()),
        Some(Journal::new(10, Some(0)))
    );
    assert_eq!(c.ops().log, ["read", "read", "set 1", "hide"]);
    assert_eq!(c.ops().state, AUTO_HIDE);
}

#[test]
fn an_unwritable_journal_hides_nothing() {
    let scratch = Scratch::new("unwritable");
    fs::create_dir_all(scratch.journal().join("x")).unwrap();
    let mut c = Controller::new(Fake::shown(0), scratch.journal(), 10);
    assert_eq!(c.hide(), Err(FaultCode::JournalUnwritable));
    assert!(!c.is_hidden());
    assert!(
        !c.ops()
            .log
            .iter()
            .any(|l| l == "hide" || l.starts_with("set"))
    );
}

#[test]
fn an_auto_hiding_taskbar_is_left_auto_hiding() {
    let scratch = Scratch::new("autohide");
    let mut c = Controller::new(Fake::shown(AUTO_HIDE), scratch.journal(), 10);
    assert_eq!(c.hide(), Ok(()));
    assert!(!c.ops().log.iter().any(|l| l.starts_with("set")));
    let report = c.restore();
    assert_eq!(report.map(|r| r.verified()), Some(true));
    assert_eq!(c.ops().state, AUTO_HIDE);
}

#[test]
fn a_dead_run_s_journal_keeps_the_user_s_state() {
    let scratch = Scratch::new("dead-run");
    // A run that died left auto-hide on (its own doing) and a journal that knows the user had it off.
    journal::write(&scratch.journal(), &Journal::new(99, Some(0))).unwrap();
    let mut c = Controller::new(Fake::shown(AUTO_HIDE), scratch.journal(), 10);
    assert_eq!(c.hide(), Ok(()));
    assert_eq!(
        journal::read(&scratch.journal()),
        Some(Journal::new(10, Some(0)))
    );
    let _ = c.restore();
    assert_eq!(c.ops().state, 0);
    assert_eq!(journal::read(&scratch.journal()), None);
}

#[test]
fn restore_sets_the_state_before_showing_and_clears_the_journal() {
    let scratch = Scratch::new("restore");
    let mut c = Controller::new(Fake::shown(0), scratch.journal(), 10);
    c.hide().unwrap();
    c.ops().log.clear();
    let report = c.restore().unwrap();
    assert_eq!(
        report,
        RestoreReport {
            state_set: true,
            visible: true,
            rounds: 1
        }
    );
    assert_eq!(c.ops().log, ["set 0", "show"]);
    assert!(!c.is_hidden());
    assert_eq!(journal::read(&scratch.journal()), None);
}

#[test]
fn a_slow_explorer_gets_more_rounds() {
    let scratch = Scratch::new("slow");
    let mut c = Controller::new(Fake::shown(0), scratch.journal(), 10);
    c.hide().unwrap();
    c.ops().shows_ignored = 2;
    let report = c.restore().unwrap();
    assert_eq!(report.rounds, 3);
    assert!(report.verified());
    assert_eq!(journal::read(&scratch.journal()), None);
}

#[test]
fn a_restore_that_never_verifies_keeps_the_journal() {
    let scratch = Scratch::new("never");
    let mut c = Controller::new(Fake::shown(0), scratch.journal(), 10);
    c.hide().unwrap();
    c.ops().sets_ignored = u32::MAX;
    let report = c.restore().unwrap();
    assert_eq!(report.rounds, RESTORE_ROUNDS);
    assert!(!report.state_set);
    assert!(report.visible);
    assert!(journal::read(&scratch.journal()).is_some());
    // The next start finds it and tries again.
    c.ops().sets_ignored = 0;
    assert_eq!(c.restore().map(|r| r.verified()), Some(true));
    assert_eq!(journal::read(&scratch.journal()), None);
}

#[test]
fn a_missing_explorer_keeps_the_journal() {
    let scratch = Scratch::new("missing");
    let mut c = Controller::new(Fake::shown(0), scratch.journal(), 10);
    c.hide().unwrap();
    c.ops().missing = true;
    let report = c.restore().unwrap();
    assert!(!report.verified());
    assert!(journal::read(&scratch.journal()).is_some());
}

#[test]
fn restore_without_a_hide_or_a_journal_does_nothing() {
    let scratch = Scratch::new("nothing");
    let mut c = Controller::new(Fake::shown(0), scratch.journal(), 10);
    assert_eq!(c.restore(), None);
    assert_eq!(c.ops().log, Vec::<String>::new());
}

#[test]
fn force_restore_shows_even_without_a_journal_and_leaves_the_state() {
    let scratch = Scratch::new("force");
    let mut fake = Fake::shown(AUTO_HIDE);
    fake.windows_visible = false;
    let mut c = Controller::new(fake, scratch.journal(), 10);
    let report = c.force_restore();
    assert!(report.verified());
    assert_eq!(c.ops().log, ["show"]);
    assert_eq!(c.ops().state, AUTO_HIDE);
}

#[test]
fn force_restore_uses_a_journal_s_state() {
    let scratch = Scratch::new("force-journal");
    journal::write(&scratch.journal(), &Journal::new(99, Some(0x2))).unwrap();
    let mut c = Controller::new(Fake::shown(AUTO_HIDE), scratch.journal(), 10);
    assert!(c.force_restore().verified());
    assert_eq!(c.ops().state, 0x2);
    assert_eq!(journal::read(&scratch.journal()), None);
}

#[test]
fn reconcile_reapplies_a_held_hide_only() {
    let scratch = Scratch::new("reconcile");
    let mut c = Controller::new(Fake::shown(0), scratch.journal(), 10);
    assert!(!c.reconcile());
    assert_eq!(c.ops().log, Vec::<String>::new());
    c.hide().unwrap();
    // Explorer restarted: a fresh taskbar, visible and not auto-hiding.
    c.ops().state = 0;
    c.ops().windows_visible = true;
    c.ops().log.clear();
    assert!(c.reconcile());
    assert_eq!(c.ops().log, ["read", "set 1", "hide"]);
    assert!(!c.ops().windows_visible);
}

#[test]
fn restore_masks_unknown_state_bits() {
    let mut fake = Fake::shown(0);
    let report = restore_verified(&mut fake, Some(0xF3 & journal::STATE_MASK));
    assert!(report.verified());
    assert_eq!(fake.state, 0x3);
}

#[test]
fn the_watch_acts_after_three_missed_beats() {
    let mut w = Watch::default();
    assert_eq!(w.on(WaitResult::Timeout), Verdict::Wait);
    assert_eq!(w.on(WaitResult::Timeout), Verdict::Wait);
    assert_eq!(w.on(WaitResult::Timeout), Verdict::Act(Cause::Hung));
}

#[test]
fn a_heartbeat_resets_the_count() {
    let mut w = Watch::default();
    assert_eq!(w.on(WaitResult::Timeout), Verdict::Wait);
    assert_eq!(w.on(WaitResult::Timeout), Verdict::Wait);
    assert_eq!(w.on(WaitResult::Heartbeat), Verdict::Wait);
    assert_eq!(w.on(WaitResult::Timeout), Verdict::Wait);
    assert_eq!(w.on(WaitResult::Timeout), Verdict::Wait);
    assert_eq!(w.on(WaitResult::Timeout), Verdict::Act(Cause::Hung));
}

#[test]
fn exit_and_wait_failure_act_at_once() {
    assert_eq!(
        Watch::default().on(WaitResult::ParentExited),
        Verdict::Act(Cause::Exited)
    );
    assert_eq!(
        Watch::default().on(WaitResult::Failed),
        Verdict::Act(Cause::WaitFailed)
    );
}

#[test]
fn the_watchdog_acts_only_on_the_helper_s_journal() {
    let mine = Journal::new(7, Some(0));
    let flash_exe = Journal::new(8, Some(0));
    assert_eq!(watchdog_target(Some(&mine), 7), Some(Some(0)));
    assert_eq!(watchdog_target(Some(&Journal::new(7, None)), 7), Some(None));
    assert_eq!(watchdog_target(Some(&flash_exe), 7), None);
    assert_eq!(watchdog_target(Some(&Journal::default()), 7), None);
    assert_eq!(watchdog_target(None, 7), None);
}

#[test]
fn the_timing_constants_match_the_contract() {
    assert_eq!(HEARTBEAT_PERIOD, Duration::from_secs(1));
    assert_eq!(HEARTBEAT_WAIT, Duration::from_secs(4));
    assert_eq!(MAX_MISSES, 3);
    assert!(HEARTBEAT_PERIOD < HEARTBEAT_WAIT);
}

#[test]
fn peek_shows_without_clearing_journal_and_reconcile_does_not_fight_it() {
    let scratch = Scratch::new("peek");
    let mut c = Controller::new(Fake::shown(0), scratch.journal(), 10);
    // Peeking when not hidden does nothing.
    assert!(!c.peek_show());
    assert!(!c.is_peeking());

    c.hide().unwrap();
    assert!(c.is_hidden());
    assert_eq!(c.ops().state, AUTO_HIDE);
    assert_eq!(
        journal::read(&scratch.journal()),
        Some(Journal::new(10, Some(0)))
    );

    c.ops().log.clear();
    assert!(c.peek_show());
    assert!(c.is_peeking());
    assert!(c.is_hidden());
    // AUTO_HIDE is cleared before showing so Explorer lays the taskbar out on-screen.
    assert_eq!(c.ops().state, 0);
    assert!(c.ops().windows_visible);
    assert_eq!(c.ops().log, ["set 0", "show"]);
    // Journal remains on disk untouched for crash recovery!
    assert_eq!(
        journal::read(&scratch.journal()),
        Some(Journal::new(10, Some(0)))
    );
    // Reconcile must not re-hide while peeking.
    assert!(!c.reconcile());
    assert!(c.ops().windows_visible);

    // Ending peek re-applies AUTO_HIDE and hides the taskbar again while preserving the journal.
    c.ops().log.clear();
    assert!(c.peek_end());
    assert!(!c.is_peeking());
    assert!(c.is_hidden());
    assert_eq!(c.ops().state, AUTO_HIDE);
    assert!(!c.ops().windows_visible);
    assert_eq!(c.ops().log, ["read", "set 1", "hide"]);
    assert_eq!(
        journal::read(&scratch.journal()),
        Some(Journal::new(10, Some(0)))
    );

    // Full restore still clears the journal and restores original state 0.
    assert!(c.restore().unwrap().verified());
    assert_eq!(c.ops().state, 0);
    assert_eq!(journal::read(&scratch.journal()), None);
}

#[test]
fn peek_round_trips_native_auto_hide_taskbar_cleanly() {
    let scratch = Scratch::new("peek-autohide");
    let mut c = Controller::new(Fake::shown(AUTO_HIDE), scratch.journal(), 10);
    c.hide().unwrap();
    assert_eq!(c.ops().state, AUTO_HIDE);
    assert_eq!(
        journal::read(&scratch.journal()),
        Some(Journal::new(10, Some(AUTO_HIDE)))
    );

    // Peeking temporarily clears AUTO_HIDE so the taskbar renders visibly on-screen.
    c.ops().log.clear();
    assert!(c.peek_show());
    assert!(c.is_peeking());
    assert_eq!(c.ops().state, 0);
    assert!(c.ops().windows_visible);
    assert_eq!(c.ops().log, ["set 0", "show"]);
    assert_eq!(
        journal::read(&scratch.journal()),
        Some(Journal::new(10, Some(AUTO_HIDE)))
    );

    // Ending peek restores AUTO_HIDE even though prior already had AUTO_HIDE set natively.
    c.ops().log.clear();
    assert!(c.peek_end());
    assert!(!c.is_peeking());
    assert_eq!(c.ops().state, AUTO_HIDE);
    assert!(!c.ops().windows_visible);
    assert_eq!(c.ops().log, ["read", "set 1", "hide"]);
    assert_eq!(
        journal::read(&scratch.journal()),
        Some(Journal::new(10, Some(AUTO_HIDE)))
    );

    // Final restore preserves the user's native AUTO_HIDE setting and removes the journal.
    assert!(c.restore().unwrap().verified());
    assert_eq!(c.ops().state, AUTO_HIDE);
    assert!(c.ops().windows_visible);
    assert_eq!(journal::read(&scratch.journal()), None);
}

#[test]
fn peek_clears_and_restores_auto_hide_when_prior_state_is_unknown() {
    let scratch = Scratch::new("peek-unknown-prior");
    let mut fake = Fake::shown(AUTO_HIDE);
    fake.missing = true;
    let mut c = Controller::new(fake, scratch.journal(), 10);
    c.hide().unwrap();
    assert_eq!(
        journal::read(&scratch.journal()),
        Some(Journal::new(10, None))
    );

    // Explorer comes back with AUTO_HIDE enabled.
    c.ops().missing = false;
    c.ops().windows_visible = false;
    c.ops().log.clear();
    assert!(c.peek_show());
    assert_eq!(c.ops().state, 0);
    assert!(c.ops().windows_visible);
    assert_eq!(c.ops().log, ["read", "set 0", "show"]);

    c.ops().log.clear();
    assert!(c.peek_end());
    assert_eq!(c.ops().state, AUTO_HIDE);
    assert!(!c.ops().windows_visible);
    assert_eq!(c.ops().log, ["set 1", "hide"]);
}

#[test]
fn peek_show_retries_when_explorer_ignores_first_show_after_state_change() {
    let scratch = Scratch::new("peek-slow-explorer");
    let mut c = Controller::new(Fake::shown(0), scratch.journal(), 10);
    c.hide().unwrap();
    c.ops().shows_ignored = 1;
    c.ops().log.clear();

    assert!(c.peek_show());
    assert!(c.is_peeking());
    assert!(c.is_hidden());
    assert_eq!(c.ops().state, 0);
    assert!(c.ops().windows_visible);
    assert_eq!(c.ops().log, ["set 0", "show", "set 0", "show"]);
    assert_eq!(
        journal::read(&scratch.journal()),
        Some(Journal::new(10, Some(0)))
    );
}
