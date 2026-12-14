//! The command line: helper mode (spoken to over stdio) or watchdog mode.

use std::path::PathBuf;

/// How the process was asked to run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mode {
    /// The helper: NDJSON on stdin and stdout; pulses `heartbeat` when given.
    Helper {
        /// The named heartbeat event the watchdog waits on.
        heartbeat: Option<String>,
    },
    /// The watchdog: waits on the helper and restores the taskbar if it dies or hangs.
    Watchdog {
        /// The helper's process id.
        helper_pid: u32,
        /// The recovery journal's path.
        journal: PathBuf,
        /// The named heartbeat event the helper pulses.
        heartbeat: String,
    },
}

/// The usage line printed for a bad command line.
pub const USAGE: &str = "usage: flash-shell [--heartbeat <event>] | flash-shell --watchdog <helper_pid> <journal_path> <heartbeat_event>";

/// The namespace every heartbeat event lives in: per session, never global.
pub const EVENT_PREFIX: &str = "Local\\Flash.Shell.";

/// Parses the arguments after the program name.
pub fn parse(args: &[String]) -> Result<Mode, &'static str> {
    match args {
        [] => Ok(Mode::Helper { heartbeat: None }),
        [flag, event] if flag == "--heartbeat" => Ok(Mode::Helper {
            heartbeat: Some(event_name(event)?),
        }),
        [flag, pid, journal, event] if flag == "--watchdog" => {
            let helper_pid = pid
                .parse::<u32>()
                .ok()
                .filter(|&p| p != 0)
                .ok_or("the helper pid must be a non-zero number")?;
            if journal.is_empty() {
                return Err("the journal path is empty");
            }
            Ok(Mode::Watchdog {
                helper_pid,
                journal: PathBuf::from(journal),
                heartbeat: event_name(event)?,
            })
        }
        _ => Err(USAGE),
    }
}

/// Only Flash's own heartbeat names are opened, so the helper can never be pointed at another
/// program's kernel object.
fn event_name(name: &str) -> Result<String, &'static str> {
    let tail = name
        .strip_prefix(EVENT_PREFIX)
        .ok_or("the heartbeat event must be in Local\\Flash.Shell.")?;
    if tail.is_empty()
        || tail.len() > 200
        || !tail
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
    {
        return Err("the heartbeat event name has characters outside [A-Za-z0-9._-]");
    }
    Ok(name.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn helper_mode() {
        assert_eq!(parse(&[]), Ok(Mode::Helper { heartbeat: None }));
        assert_eq!(
            parse(&args(&[
                "--heartbeat",
                r"Local\Flash.Shell.Heartbeat.12.ab"
            ])),
            Ok(Mode::Helper {
                heartbeat: Some(r"Local\Flash.Shell.Heartbeat.12.ab".to_owned())
            })
        );
    }

    #[test]
    fn watchdog_mode() {
        assert_eq!(
            parse(&args(&[
                "--watchdog",
                "4321",
                r"C:\Data\taskbar-hidden.json",
                r"Local\Flash.Shell.Heartbeat.4321.ff00"
            ])),
            Ok(Mode::Watchdog {
                helper_pid: 4321,
                journal: PathBuf::from(r"C:\Data\taskbar-hidden.json"),
                heartbeat: r"Local\Flash.Shell.Heartbeat.4321.ff00".to_owned(),
            })
        );
    }

    #[test]
    fn bad_command_lines_are_refused() {
        let event = r"Local\Flash.Shell.Heartbeat.1.a";
        for bad in [
            args(&["--watchdog"]),
            args(&["--watchdog", "0", "j", event]),
            args(&["--watchdog", "-1", "j", event]),
            args(&["--watchdog", "x", "j", event]),
            args(&["--watchdog", "12", "", event]),
            args(&["--watchdog", "12", "j", r"Global\Flash.Shell.x"]),
            args(&["--watchdog", "12", "j", r"Local\Other"]),
            args(&["--heartbeat", r"Local\Flash.Shell."]),
            args(&["--heartbeat", r"Local\Flash.Shell.a\b"]),
            args(&["--heartbeat", r"Local\Flash.Shell.a b"]),
            args(&["--unknown"]),
            args(&["--heartbeat"]),
        ] {
            assert!(parse(&bad).is_err(), "{bad:?}");
        }
        let long = format!("{EVENT_PREFIX}{}", "a".repeat(201));
        assert!(parse(&args(&["--heartbeat", &long])).is_err());
    }
}
