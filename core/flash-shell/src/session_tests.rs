use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::Value;

use super::*;
use crate::journal::{self, Journal};
use crate::recovery::Controller;

#[derive(Default)]
struct Fake {
    hidden: bool,
    state: u32,
    shows: u32,
}

impl TaskbarOps for Fake {
    fn read_state(&mut self) -> Option<u32> {
        Some(self.state)
    }
    fn write_state(&mut self, state: u32) -> bool {
        self.state = state;
        true
    }
    fn hide_all(&mut self) -> usize {
        self.hidden = true;
        1
    }
    fn show_all(&mut self) -> usize {
        self.hidden = false;
        self.shows += 1;
        1
    }
    fn all_visible(&mut self) -> Option<bool> {
        Some(!self.hidden)
    }
    fn pause(&mut self, _: Duration) {}
}

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("flash-shell-session-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn journal(&self) -> PathBuf {
        self.0.join(journal::FILE_NAME)
    }

    fn config(&self) -> HostMessage {
        HostMessage::Config {
            journal: Some(self.journal().to_string_lossy().into_owned()),
            settings: Value::Null,
            watchdog: false,
        }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn idle_state() -> HelperMessage {
    HelperMessage::State {
        taskbar_hidden: false,
        appbar_px: 0,
        surfaces: Vec::new(),
        top_px: 0,
    }
}

#[test]
fn handshake_then_ping_then_quit() {
    let scratch = Scratch::new("handshake");
    let mut s = Session::new(7, Fake::default());
    assert_eq!(s.hello(), HelperMessage::Hello { pid: 7 });
    assert_eq!(
        s.on_message(scratch.config()),
        (
            vec![HelperMessage::Ready {
                surfaces: Vec::new(),
            }],
            Flow::Continue
        )
    );
    assert_eq!(
        s.on_message(HostMessage::Ping { seq: 4 }),
        (vec![HelperMessage::Pong { seq: 4 }], Flow::Continue)
    );
    assert_eq!(s.on_message(HostMessage::Quit), (Vec::new(), Flow::Quit));
}

#[test]
fn a_second_config_answers_with_the_state() {
    let scratch = Scratch::new("second-config");
    let mut s = Session::new(7, Fake::default());
    let _ = s.on_message(scratch.config());
    assert_eq!(
        s.on_message(scratch.config()),
        (vec![idle_state()], Flow::Continue)
    );
}

#[test]
fn activity_and_game_mode_are_taken_silently() {
    let mut s = Session::new(7, Fake::default());
    assert_eq!(
        s.on_message(HostMessage::GameMode { on: true }),
        (Vec::new(), Flow::Continue)
    );
    assert!(s.game_mode());
    assert_eq!(
        s.on_message(HostMessage::Activity {
            activity: Value::Null
        }),
        (Vec::new(), Flow::Continue)
    );
}

#[test]
fn bad_lines_answer_with_a_fault_and_go_on() {
    let mut s = Session::new(7, Fake::default());
    assert_eq!(
        s.on_line(Err(ReadError::TooLong)),
        (
            vec![HelperMessage::Fault {
                code: FaultCode::LineTooLong
            }],
            Flow::Continue
        )
    );
    assert_eq!(s.on_line(Err(ReadError::UnknownType)).1, Flow::Continue);
}

#[test]
fn a_broken_pipe_ends_the_session() {
    let mut s = Session::new(7, Fake::default());
    assert_eq!(
        s.on_line(Err(ReadError::Io(std::io::ErrorKind::BrokenPipe))),
        (Vec::new(), Flow::Quit)
    );
}

#[test]
fn restore_before_config_is_refused() {
    let mut s = Session::new(7, Fake::default());
    assert_eq!(
        s.on_message(HostMessage::RestoreTaskbar),
        (
            vec![HelperMessage::Fault {
                code: FaultCode::NotConfigured
            }],
            Flow::Continue
        )
    );
}

#[test]
fn restore_taskbar_shows_and_reports() {
    let scratch = Scratch::new("restore");
    let mut s = Session::new(7, Fake::default());
    let _ = s.on_message(scratch.config());
    assert_eq!(
        s.on_message(HostMessage::RestoreTaskbar),
        (vec![idle_state()], Flow::Continue)
    );
    assert_eq!(s.controller().map(|c| c.ops().shows), Some(1));
}

#[test]
fn quit_gives_back_a_held_hide_and_clears_the_journal() {
    let scratch = Scratch::new("quit");
    let mut s = Session::new(7, Fake::default());
    let _ = s.on_message(scratch.config());
    assert_eq!(s.controller().map(Controller::hide), Some(Ok(())));
    assert_eq!(
        journal::read(&scratch.journal()),
        Some(Journal::new(7, Some(0)))
    );
    assert_eq!(s.on_message(HostMessage::Quit), (Vec::new(), Flow::Quit));
    assert_eq!(journal::read(&scratch.journal()), None);
    assert_eq!(s.controller().map(|c| c.ops().hidden), Some(false));
}

#[test]
fn the_end_of_the_stream_gives_back_a_held_hide() {
    let scratch = Scratch::new("eof");
    let mut s = Session::new(7, Fake::default());
    let _ = s.on_message(scratch.config());
    let _ = s.controller().map(Controller::hide);
    assert_eq!(s.on_end(), Flow::Quit);
    assert_eq!(journal::read(&scratch.journal()), None);
}

#[test]
fn quit_never_touches_another_process_journal() {
    let scratch = Scratch::new("foreign");
    // Flash.exe's own dock holds the taskbar: its journal stays for its own restore.
    journal::write(&scratch.journal(), &Journal::new(1234, Some(0))).unwrap();
    let mut s = Session::new(7, Fake::default());
    let _ = s.on_message(scratch.config());
    assert_eq!(s.on_message(HostMessage::Quit), (Vec::new(), Flow::Quit));
    assert_eq!(
        journal::read(&scratch.journal()),
        Some(Journal::new(1234, Some(0)))
    );
    assert_eq!(s.controller().map(|c| c.ops().shows), Some(0));
}

#[test]
fn taskbar_created_reapplies_a_held_hide() {
    let scratch = Scratch::new("explorer-restart");
    let mut s = Session::new(7, Fake::default());
    assert_eq!(s.on_shell(ShellEvent::TaskbarCreated), Vec::new());
    let _ = s.on_message(scratch.config());
    assert_eq!(s.on_shell(ShellEvent::TaskbarCreated), Vec::new());
    let _ = s.controller().map(Controller::hide);
    if let Some(c) = s.controller() {
        c.ops().hidden = false;
    }
    assert_eq!(
        s.on_shell(ShellEvent::TaskbarCreated),
        vec![HelperMessage::State {
            taskbar_hidden: true,
            appbar_px: 0,
            surfaces: Vec::new(),
            top_px: 0,
        }]
    );
    assert_eq!(s.controller().map(|c| c.ops().hidden), Some(true));
    let _ = s.on_end();
}

fn dock_config(scratch: &Scratch, enabled: bool, hide: bool, watchdog: bool) -> HostMessage {
    HostMessage::Config {
        journal: Some(scratch.journal().to_string_lossy().into_owned()),
        settings: serde_json::json!({"dock": {"enabled": enabled, "hide_taskbar": hide}}),
        watchdog,
    }
}

fn hidden(session: &mut Session<Fake>) -> bool {
    session.controller().is_some_and(|c| c.ops().hidden)
}

#[test]
fn the_taskbar_hides_only_with_the_dock_shown_and_the_watchdog_up() {
    let scratch = Scratch::new("hide-policy");
    let mut session = Session::new(7, Fake::default());
    let _ = session.on_message(dock_config(&scratch, true, true, false));
    let _ = session.on_dock_shown(true);
    assert!(!hidden(&mut session), "no watchdog: fail closed");
    let _ = session.on_message(dock_config(&scratch, true, true, true));
    assert!(hidden(&mut session));
    assert!(journal::read(&scratch.journal()).is_some());
    // Game mode leaves the taskbar hidden: the docks on other monitors still stand in for it.
    let _ = session.on_message(HostMessage::GameMode { on: true });
    assert!(hidden(&mut session));
    let _ = session.on_message(HostMessage::GameMode { on: false });
    assert!(hidden(&mut session));
    // The dock leaving the screen restores it, verified, and the journal goes.
    let out = session.on_dock_shown(false);
    assert!(!hidden(&mut session));
    assert!(!out.iter().any(|m| matches!(m, HelperMessage::Fault { .. })));
    assert_eq!(journal::read(&scratch.journal()), None);
}

#[test]
fn turning_the_switch_off_restores_the_taskbar() {
    let scratch = Scratch::new("hide-off");
    let mut session = Session::new(7, Fake::default());
    let _ = session.on_dock_shown(true);
    let _ = session.on_message(dock_config(&scratch, true, true, true));
    assert!(hidden(&mut session));
    let _ = session.on_message(dock_config(&scratch, true, false, true));
    assert!(!hidden(&mut session));
    let _ = session.on_message(dock_config(&scratch, true, true, true));
    assert!(hidden(&mut session));
    let _ = session.on_message(dock_config(&scratch, false, true, true));
    assert!(!hidden(&mut session));
}

#[test]
fn state_reports_the_dock_and_its_strip() {
    let scratch = Scratch::new("state-dock");
    let mut session = Session::new(7, Fake::default());
    let _ = session.on_message(dock_config(&scratch, true, false, true));
    let shown = session.on_dock_shown(true);
    assert!(shown.contains(&HelperMessage::State {
        taskbar_hidden: false,
        appbar_px: 0,
        surfaces: vec!["dock".to_owned()],
        top_px: 0,
    }));
    assert_eq!(session.on_dock_shown(true), Vec::new());
    assert_eq!(
        session.on_appbar(84),
        vec![HelperMessage::State {
            taskbar_hidden: false,
            appbar_px: 84,
            surfaces: vec!["dock".to_owned()],
            top_px: 0,
        }]
    );
    assert_eq!(session.on_appbar(84), Vec::new());
}

#[test]
fn top_surfaces_join_the_state_once_per_change() {
    let mut session = Session::new(7, Fake::default());
    let changed = session.on_top(vec!["island".to_owned(), "top_bar".to_owned()], 44);
    assert_eq!(
        changed,
        vec![HelperMessage::State {
            taskbar_hidden: false,
            appbar_px: 0,
            surfaces: vec!["island".to_owned(), "top_bar".to_owned()],
            top_px: 44,
        }]
    );
    assert_eq!(
        session.on_top(vec!["island".to_owned(), "top_bar".to_owned()], 44),
        Vec::new()
    );
}

#[test]
fn a_taskbar_that_shows_again_is_hidden_again() {
    let scratch = Scratch::new("tray-shown");
    let mut s = Session::new(7, Fake::default());
    let _ = s.on_message(scratch.config());
    // Not hidden by us: a shown taskbar is left alone.
    assert_eq!(s.on_shell(ShellEvent::TrayShown), Vec::new());
    let _ = s.controller().map(Controller::hide);
    if let Some(c) = s.controller() {
        c.ops().hidden = false;
    }
    let _ = s.on_shell(ShellEvent::TrayShown);
    assert_eq!(s.controller().map(|c| c.ops().hidden), Some(true));
    let _ = s.on_end();
}

#[test]
fn tray_peek_shows_taskbar_ignores_tray_shown_and_restores_on_end() {
    let scratch = Scratch::new("tray-peek");
    let mut s = Session::new(7, Fake::default());
    let _ = s.on_dock_shown(true);
    let _ = s.on_message(dock_config(&scratch, true, true, true));
    assert!(hidden(&mut s));
    assert!(journal::read(&scratch.journal()).is_some());

    // Enter peek: taskbar shows, journal stays, TrayShown is ignored.
    let out = s.on_tray_peek(true);
    assert!(out.contains(&HelperMessage::State {
        taskbar_hidden: false,
        appbar_px: 0,
        surfaces: vec!["dock".to_owned()],
        top_px: 0,
    }));
    assert!(!hidden(&mut s));
    assert!(journal::read(&scratch.journal()).is_some());
    assert_eq!(s.on_shell(ShellEvent::TrayShown), Vec::new());
    assert!(!hidden(&mut s));

    // End peek: taskbar hides again.
    let out = s.on_tray_peek(false);
    assert!(out.contains(&HelperMessage::State {
        taskbar_hidden: true,
        appbar_px: 0,
        surfaces: vec!["dock".to_owned()],
        top_px: 0,
    }));
    assert!(hidden(&mut s));
    assert!(journal::read(&scratch.journal()).is_some());
    let _ = s.on_end();
    assert_eq!(journal::read(&scratch.journal()), None);
}
