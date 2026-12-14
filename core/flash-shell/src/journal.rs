//! The taskbar recovery journal: the file that says the native taskbar was hidden and not yet given
//! back, with Explorer's taskbar state from before.
//!
//! It is the same file, in the same format, that Flash.exe's `FileTaskbarSentinel` writes and reads
//! (`<Data>\taskbar-hidden.json`: `{"taskbar_hidden":true,"pid":N,"prior_state":N}`, the state
//! left out when unknown), so Flash.exe's startup repair and `--restore-taskbar` keep working
//! whichever process hid the taskbar. It is written before anything changes (no journal, no hide)
//! and removed only after a verified restore. A file that is there but cannot be read or parsed
//! still asks for the taskbar to be shown, with the state left alone.

use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde_json::Value;

/// The journal's file name in Flash's data folder.
pub const FILE_NAME: &str = "taskbar-hidden.json";

/// The bits of Explorer's taskbar state a restore may set: `ABS_AUTOHIDE | ABS_ALWAYSONTOP`.
pub const STATE_MASK: u32 = 0x3;

const HIDDEN_KEY: &str = "taskbar_hidden";
const PID_KEY: &str = "pid";
const PRIOR_STATE_KEY: &str = "prior_state";

/// One journal entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Journal {
    /// The process that hid the taskbar, when known.
    pub pid: Option<u32>,
    /// Explorer's taskbar state before the hide (`ABM_GETSTATE`), when known.
    pub prior_state: Option<u32>,
}

impl Journal {
    /// A journal for a hide by `pid` with the state read before it.
    #[must_use]
    pub fn new(pid: u32, prior_state: Option<u32>) -> Self {
        Self {
            pid: Some(pid),
            prior_state,
        }
    }

    /// The taskbar state a restore sets, or `None` to leave the state as it is.
    #[must_use]
    pub fn restore_state(&self) -> Option<u32> {
        self.prior_state.map(|state| state & STATE_MASK)
    }

    /// Whether this journal was written by `pid`.
    #[must_use]
    pub fn is_owned_by(&self, pid: u32) -> bool {
        self.pid == Some(pid)
    }
}

/// Who a found journal belongs to, from the helper's point of view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner {
    /// Written by this process.
    Mine,
    /// Written by a process that is gone: the taskbar was left hidden by a run that died.
    Stale,
    /// Written by another live process (Flash.exe's own dock): not this helper's to touch.
    Live,
    /// No process id in the file (broken or old): only an explicit restore acts on it.
    Unknown,
}

/// Classifies `journal` for the process `me`, asking `alive` whether another writer still runs.
pub fn owner(journal: &Journal, me: u32, alive: impl Fn(u32) -> bool) -> Owner {
    match journal.pid {
        None => Owner::Unknown,
        Some(pid) if pid == me => Owner::Mine,
        Some(pid) if alive(pid) => Owner::Live,
        Some(_) => Owner::Stale,
    }
}

/// The state to remember for a new hide: a journal left by a run that died knows the user's state
/// (the live one may be that run's auto-hide); otherwise the state read now.
#[must_use]
pub fn prior_for_hide(existing: Option<&Journal>, live: Option<u32>) -> Option<u32> {
    existing.and_then(|j| j.prior_state).or(live)
}

/// Parses the journal; a broken file is a journal with nothing known.
#[must_use]
pub fn parse(bytes: &[u8]) -> Journal {
    let Ok(Value::Object(map)) = serde_json::from_slice::<Value>(bytes) else {
        return Journal::default();
    };
    let number = |key: &str| {
        map.get(key)
            .and_then(Value::as_u64)
            .and_then(|n| u32::try_from(n).ok())
    };
    Journal {
        pid: number(PID_KEY),
        prior_state: number(PRIOR_STATE_KEY),
    }
}

/// The journal's bytes, in the order Flash.exe writes them.
#[must_use]
pub fn format(journal: &Journal) -> Vec<u8> {
    // Written by hand so the key order matches Flash.exe's writer exactly.
    let mut text = format!("{{\"{HIDDEN_KEY}\":true");
    if let Some(pid) = journal.pid {
        let _ = write!(text, ",\"{PID_KEY}\":{pid}");
    }
    if let Some(state) = journal.prior_state {
        let _ = write!(text, ",\"{PRIOR_STATE_KEY}\":{state}");
    }
    text.push('}');
    text.into_bytes()
}

/// Reads the journal at `path`: `None` when there is none; a file that is there but unreadable is
/// a journal with nothing known, so it still asks for the taskbar back.
#[must_use]
pub fn read(path: &Path) -> Option<Journal> {
    match fs::read(path) {
        Ok(bytes) => Some(parse(&bytes)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(_) => Some(Journal::default()),
    }
}

/// Writes the journal atomically: a temporary file beside it, flushed to disk, then renamed over
/// it, so a crash leaves either the old journal or the new one, never half of one.
pub fn write(path: &Path, journal: &Journal) -> io::Result<()> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        fs::create_dir_all(dir)?;
    }
    let temp = temp_path(path);
    let result = (|| {
        let mut file = File::create(&temp)?;
        file.write_all(&format(journal))?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

/// Removes the journal; a journal that is already gone is fine.
pub fn clear(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

// Its own temporary name, so it never collides with Flash.exe's `<path>.tmp`.
fn temp_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".shell.tmp");
    PathBuf::from(name)
}

#[cfg(test)]
#[path = "journal_tests.rs"]
mod tests;
