//! Watchdog mode (`--watchdog <helper_pid> <journal> <heartbeat_event>`): a second copy of this
//! executable, started outside the helper's job, that waits on the helper's process handle and its
//! heartbeat event. When the helper exits, misses [`MAX_MISSES`](crate::recovery::MAX_MISSES)
//! heartbeat waits in a row, or the wait fails, the watchdog gives the native taskbar back from the
//! journal (only a journal the helper wrote; verified rounds; the journal removed only then) and
//! exits. A helper that quit cleanly has already restored and removed its journal, so the watchdog
//! then exits without touching anything. The helper side of the heartbeat is [`spawn_heartbeat`].

use std::path::Path;
use std::ptr::null;
use std::thread;

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows_sys::Win32::System::Threading::{
    CreateEventW, OpenProcess, PROCESS_SYNCHRONIZE, SetEvent, WaitForMultipleObjects,
};

use crate::journal;
use crate::recovery::{self, Cause, HEARTBEAT_PERIOD, HEARTBEAT_WAIT, Verdict, WaitResult, Watch};
use crate::taskbar::Win32Taskbar;

/// What the watchdog did, for its exit code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The helper left no journal of its own: nothing to give back.
    Clean,
    /// The taskbar was given back and verified; the journal is gone.
    Restored,
    /// The restore did not verify; the journal stays for Flash.exe's next start.
    Incomplete,
}

/// A kernel handle closed on drop.
struct Owned(HANDLE);

impl Drop for Owned {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: the handle was opened by this module and is closed exactly once, here.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Opens the named heartbeat event, creating it when the other side has not yet: an auto-reset
/// event, so each pulse releases one wait.
fn heartbeat_event(name: &str) -> Owned {
    let name = wide(name);
    // SAFETY: `name` is nul-terminated and outlives the call; null attributes mean the default
    // security of this session's namespace.
    Owned(unsafe { CreateEventW(null(), 0, 0, name.as_ptr()) })
}

/// Pulses the heartbeat event every [`HEARTBEAT_PERIOD`] from its own thread while `alive` says
/// the helper still answers. Returns false when the event could not be opened (the watchdog then
/// sees missed beats, never a false "alive").
#[must_use]
pub fn spawn_heartbeat<F>(name: &str, alive: F) -> bool
where
    F: Fn() -> bool + Send + 'static,
{
    let event = heartbeat_event(name);
    if event.0.is_null() {
        return false;
    }
    // A HANDLE is a pointer and not Send; its number is, and the thread owns the handle from here.
    let raw = event.0 as usize;
    std::mem::forget(event);
    thread::Builder::new()
        .name("flash-shell-heartbeat".to_owned())
        .spawn(move || {
            let event = Owned(raw as HANDLE);
            loop {
                if alive() {
                    // SAFETY: the event handle stays open for the life of this thread.
                    let _ = unsafe { SetEvent(event.0) };
                }
                thread::sleep(HEARTBEAT_PERIOD);
            }
        })
        .is_ok()
}

/// Runs the watchdog until it acts; see the module docs.
#[must_use]
pub fn run(helper_pid: u32, journal_path: &Path, heartbeat: &str) -> Outcome {
    // Every cause ends the same way: the helper can no longer be trusted to give the taskbar back.
    let _: Cause = wait(helper_pid, heartbeat);
    act(helper_pid, journal_path)
}

fn wait(helper_pid: u32, heartbeat: &str) -> Cause {
    // SAFETY: SYNCHRONIZE is the only right asked for; a pid that is gone returns null.
    let process = Owned(unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, helper_pid) });
    if process.0.is_null() {
        // The helper is already gone (or never was): its journal is checked at once.
        return Cause::Exited;
    }
    let event = heartbeat_event(heartbeat);
    let handles: Vec<HANDLE> = if event.0.is_null() {
        vec![process.0]
    } else {
        vec![process.0, event.0]
    };
    let count = u32::try_from(handles.len()).unwrap_or(1);
    let timeout = u32::try_from(HEARTBEAT_WAIT.as_millis()).unwrap_or(u32::MAX);
    let mut watch = Watch::default();
    loop {
        // SAFETY: `handles` holds one or two distinct handles opened above with SYNCHRONIZE,
        // alive until this function returns.
        let result = unsafe { WaitForMultipleObjects(count, handles.as_ptr(), 0, timeout) };
        let seen = match result {
            r if r == WAIT_OBJECT_0 => WaitResult::ParentExited,
            r if r == WAIT_OBJECT_0 + 1 => WaitResult::Heartbeat,
            // Without a heartbeat event a timeout says nothing about a hang: only exit counts.
            WAIT_TIMEOUT if event.0.is_null() => WaitResult::Heartbeat,
            WAIT_TIMEOUT => WaitResult::Timeout,
            // WAIT_FAILED, or anything a process and an event cannot return.
            _ => WaitResult::Failed,
        };
        if let Verdict::Act(cause) = watch.on(seen) {
            return cause;
        }
    }
}

fn act(helper_pid: u32, journal_path: &Path) -> Outcome {
    let found = journal::read(journal_path);
    let Some(state) = recovery::watchdog_target(found.as_ref(), helper_pid) else {
        return Outcome::Clean;
    };
    let report = recovery::restore_verified(&mut Win32Taskbar, state);
    if report.verified() && journal::clear(journal_path).is_ok() {
        Outcome::Restored
    } else {
        Outcome::Incomplete
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_helper_that_is_gone_with_no_journal_is_clean() {
        let journal = std::env::temp_dir().join(format!(
            "flash-shell-watchdog-none-{}.json",
            std::process::id()
        ));
        // Pid 0 is never a user process, so OpenProcess fails and the journal is read at once.
        let name = format!("Local\\Flash.Shell.Test.{}", std::process::id());
        assert_eq!(run(0, &journal, &name), Outcome::Clean);
    }

    #[test]
    fn a_journal_from_another_process_is_left_alone() {
        let dir = std::env::temp_dir().join(format!(
            "flash-shell-watchdog-foreign-{}",
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join(journal::FILE_NAME);
        let foreign = journal::Journal::new(std::process::id(), Some(0));
        journal::write(&path, &foreign).unwrap();
        assert_eq!(act(0, &path), Outcome::Clean);
        assert_eq!(journal::read(&path), Some(foreign));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_heartbeat_event_is_shared_by_name() {
        let name = format!("Local\\Flash.Shell.Test.Beat.{}", std::process::id());
        let a = heartbeat_event(&name);
        let b = heartbeat_event(&name);
        assert!(!a.0.is_null());
        assert!(!b.0.is_null());
        // SAFETY: both handles are open; a set through one is seen through the other.
        unsafe {
            assert_ne!(SetEvent(a.0), 0);
            assert_eq!(
                WaitForMultipleObjects(1, &raw const b.0, 0, 0),
                WAIT_OBJECT_0
            );
            // Auto-reset: the one wait took the pulse.
            assert_eq!(
                WaitForMultipleObjects(1, &raw const b.0, 0, 0),
                WAIT_TIMEOUT
            );
        }
    }
}
