//! `flash-shell` entry point: helper mode over stdio, or watchdog mode. Windows only; elsewhere it
//! builds (the workspace gates build every member) and refuses to run.
#![deny(unsafe_code)]

use std::process::ExitCode;

#[cfg(windows)]
fn main() -> ExitCode {
    use flash_shell::cli::{self, Mode};

    let args: Vec<String> = std::env::args().skip(1).collect();
    match cli::parse(&args) {
        Ok(Mode::Helper { heartbeat }) => helper::run(heartbeat.as_deref()),
        Ok(Mode::Watchdog {
            helper_pid,
            journal,
            heartbeat,
        }) => {
            let _ = flash_shell::watchdog::run(helper_pid, &journal, &heartbeat);
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("flash-shell: {message}");
            ExitCode::from(2)
        }
    }
}

#[cfg(not(windows))]
fn main() -> ExitCode {
    eprintln!("flash-shell: runs on Windows only");
    ExitCode::FAILURE
}

#[cfg(windows)]
mod helper {
    use std::io::{self, Write};
    use std::process::ExitCode;
    use std::sync::mpsc;
    use std::thread;

    use flash_shell::dock::config::ShellConfig;
    use flash_shell::ipc::{self, HelperMessage, HostMessage, LineReader, ReadError};
    use flash_shell::root::Root;
    use flash_shell::session::{Flow, Session, ShellEvent};
    use flash_shell::taskbar::{self, Win32Taskbar};
    use flash_shell::ui::{self, Command, Report, UiHandle};
    use flash_shell::watchdog;

    enum Input {
        Line(Result<HostMessage, ReadError>),
        End,
        Shell(ShellEvent),
        Ui(Report),
    }

    /// Speaks the protocol until `quit` or the end of stdin, with Explorer's events merged in.
    pub fn run(heartbeat: Option<&str>) -> ExitCode {
        let (tx, rx) = mpsc::channel::<Input>();
        let lines = tx.clone();
        let reader = thread::Builder::new()
            .name("flash-shell-stdin".to_owned())
            .spawn(move || read_stdin(&lines));
        if reader.is_err() {
            return ExitCode::FAILURE;
        }

        let (report_tx, report_rx) = mpsc::channel::<Report>();
        let dock = ui::spawn(report_tx, Root::new);
        let reports = tx.clone();
        let _ = thread::Builder::new()
            .name("flash-shell-reports".to_owned())
            .spawn(move || {
                for report in report_rx {
                    if reports.send(Input::Ui(report)).is_err() {
                        return;
                    }
                }
            });

        let (shell_tx, shell_rx) = mpsc::channel::<ShellEvent>();
        if taskbar::spawn_shell_watcher(shell_tx) {
            let shell = tx;
            let _ = thread::Builder::new()
                .name("flash-shell-events".to_owned())
                .spawn(move || {
                    for event in shell_rx {
                        if shell.send(Input::Shell(event)).is_err() {
                            return;
                        }
                    }
                });
        } else {
            drop(tx);
        }
        // No heartbeat event means the watchdog counts missed beats; the helper never hides the
        // taskbar without one (the host only asks once the watchdog is up).
        if let Some(name) = heartbeat {
            let probe = dock.clone();
            // A hung UI thread stops the beat, so the watchdog gives the taskbar back.
            let _ = watchdog::spawn_heartbeat(name, move || {
                probe.as_ref().is_none_or(UiHandle::responsive)
            });
        }

        let mut session = Session::new(std::process::id(), Win32Taskbar);
        let mut out = io::stdout().lock();
        if send(&mut out, &[session.hello()]).is_err() {
            let _ = session.on_end();
            return ExitCode::SUCCESS;
        }
        for input in rx {
            let (replies, flow) = match input {
                Input::Line(line) => {
                    forward(dock.as_ref(), &line);
                    session.on_line(line)
                }
                Input::End => (Vec::new(), session.on_end()),
                Input::Shell(event) => (session.on_shell(event), Flow::Continue),
                Input::Ui(Report::Send(message)) => (vec![message], Flow::Continue),
                Input::Ui(Report::DockShown(shown)) => {
                    (session.on_dock_shown(shown), Flow::Continue)
                }
                Input::Ui(Report::AppBar(px)) => (session.on_appbar(px), Flow::Continue),
                Input::Ui(Report::Top(surfaces, px)) => {
                    (session.on_top(surfaces, px), Flow::Continue)
                }
                Input::Ui(Report::TrayPeek(on)) => (session.on_tray_peek(on), Flow::Continue),
            };
            if send(&mut out, &replies).is_err() {
                // The host is gone: the same as the end of its stream.
                let _ = session.on_end();
                break;
            }
            if flow == Flow::Quit {
                break;
            }
        }
        if let Some(dock) = &dock {
            dock.send(Command::Quit);
        }
        ExitCode::SUCCESS
    }

    // The surfaces hear every settings snapshot, activity and game-mode change; the session keeps
    // the taskbar.
    fn forward(dock: Option<&UiHandle>, line: &Result<HostMessage, ReadError>) {
        let Some(dock) = dock else {
            return;
        };
        match line {
            Ok(HostMessage::Config { settings, .. }) => {
                dock.send(Command::Config(Box::new(ShellConfig::read(settings))));
            }
            Ok(HostMessage::GameMode { on }) => dock.send(Command::GameMode(*on)),
            Ok(HostMessage::Activity { activity }) => {
                dock.send(Command::Activity(activity.clone()));
            }
            Ok(HostMessage::Quit) | Err(ReadError::Io(_)) => dock.send(Command::Quit),
            _ => {}
        }
    }

    fn read_stdin(tx: &mpsc::Sender<Input>) {
        let stdin = io::stdin().lock();
        let mut lines = LineReader::new(stdin);
        while let Some(line) = lines.next_message::<HostMessage>() {
            let broken = matches!(line, Err(ReadError::Io(_)));
            if tx.send(Input::Line(line)).is_err() || broken {
                return;
            }
        }
        let _ = tx.send(Input::End);
    }

    fn send<W: Write>(out: &mut W, messages: &[HelperMessage]) -> io::Result<()> {
        for message in messages {
            ipc::write_message(out, message)?;
        }
        Ok(())
    }
}
