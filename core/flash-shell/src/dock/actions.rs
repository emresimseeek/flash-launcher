//! What clicking the dock does to the rest of Windows: open a program, shortcut, folder or
//! installed app; bring a window forward or minimize it; close windows; read and empty the
//! Recycle Bin off the UI thread; list a folder stack's newest entries. Every target is used,
//! never logged.

use std::path::Path;
use std::thread;

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput,
    VIRTUAL_KEY,
};
use windows::Win32::UI::Shell::{
    SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, SHERB_NOSOUND, SHEmptyRecycleBinW,
    SHQUERYRBINFO, SHQueryRecycleBinW, ShellExecuteExW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    ASFW_ANY, AllowSetForegroundWindow, IsIconic, PostMessageW, SW_MINIMIZE, SW_RESTORE,
    SW_SHOWNORMAL, SetForegroundWindow, ShowWindow, WM_CLOSE,
};
use windows::core::{HSTRING, PCWSTR, w};

use crate::ui::{Courier, Delivery};

fn hwnd(raw: isize) -> HWND {
    HWND(raw as *mut _)
}

/// Opens `target` with `verb` (`None`: the default verb, `runas`: elevated).
pub fn open(target: &str, verb: Option<&str>) -> bool {
    let file = HSTRING::from(target);
    let verb = verb.map(HSTRING::from);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: u32::try_from(size_of::<SHELLEXECUTEINFOW>()).unwrap_or(112),
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: verb.as_ref().map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr())),
        lpFile: PCWSTR(file.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..SHELLEXECUTEINFOW::default()
    };
    // SAFETY: the strings outlive the call; the structure is complete.
    unsafe { ShellExecuteExW(&raw mut info) }.is_ok()
}

/// Opens a jump list entry: the app it starts may take the foreground from the dock.
#[must_use]
pub fn open_entry(target: &str) -> bool {
    // SAFETY: plain call; failure only means the new window may open behind.
    let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
    open(target, None)
}

/// Sends a shortcut: `keys` go down in order and come up in reverse (a system shortcut such as
/// Win+Tab). Returns whether every event was injected.
#[must_use]
pub fn send_keys(keys: &[u16]) -> bool {
    if keys.is_empty() {
        return false;
    }
    let event = |vk: u16, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(vk),
                wScan: 0,
                dwFlags: if up {
                    KEYEVENTF_KEYUP
                } else {
                    KEYBD_EVENT_FLAGS(0)
                },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let mut inputs: Vec<INPUT> = keys.iter().map(|&k| event(k, false)).collect();
    inputs.extend(keys.iter().rev().map(|&k| event(k, true)));
    let size = i32::try_from(size_of::<INPUT>()).unwrap_or(40);
    // SAFETY: the slice of complete keyboard inputs outlives the call.
    let sent = unsafe { SendInput(&inputs, size) };
    usize::try_from(sent).is_ok_and(|n| n == inputs.len())
}

/// Brings `window` to the front, restoring it when minimized.
pub fn activate(window: isize) {
    let h = hwnd(window);
    // SAFETY: plain window calls; a stale handle makes them fail harmlessly.
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        let _ = SetForegroundWindow(h);
    }
}

/// Minimizes `window`.
pub fn minimize(window: isize) {
    // SAFETY: plain window call; a stale handle fails harmlessly.
    let _ = unsafe { ShowWindow(hwnd(window), SW_MINIMIZE) };
}

/// Asks `window` to close (it may ask to save first).
pub fn close(window: isize) {
    // SAFETY: posting to a window handle is safe even when it is gone.
    let _ = unsafe { PostMessageW(Some(hwnd(window)), WM_CLOSE, WPARAM(0), LPARAM(0)) };
}

/// Asks, on a worker thread, whether the Recycle Bin holds anything.
pub fn query_recycle_bin(courier: Courier) {
    let _ = thread::Builder::new()
        .name("flash-shell-recycle".to_owned())
        .spawn(move || {
            let mut info = SHQUERYRBINFO {
                cbSize: u32::try_from(size_of::<SHQUERYRBINFO>()).unwrap_or(24),
                ..SHQUERYRBINFO::default()
            };
            // SAFETY: `info` is sized and outlives the call; null root = every drive.
            let ok = unsafe { SHQueryRecycleBinW(PCWSTR::null(), &raw mut info) }.is_ok();
            courier.deliver(Delivery::Recycle(ok.then_some(info.i64NumItems > 0)));
        });
}

/// Empties the Recycle Bin on a worker thread (the shell asks the user to confirm), then
/// reports its new state.
pub fn empty_recycle_bin(courier: Courier) {
    let _ = thread::Builder::new()
        .name("flash-shell-recycle".to_owned())
        .spawn(move || {
            // SAFETY: no window owner; the shell shows its own confirmation.
            let _ = unsafe { SHEmptyRecycleBinW(None, PCWSTR::null(), SHERB_NOSOUND) };
            query_recycle_bin(courier);
        });
}

/// The Recycle Bin's shell folder.
pub const RECYCLE_BIN: PCWSTR = w!("shell:RecycleBinFolder");

/// The newest entries of a folder (at most `limit`, folders first by name, files by newest).
#[must_use]
pub fn stack_entries(folder: &str, limit: usize) -> Vec<(String, String)> {
    let Ok(read) = std::fs::read_dir(Path::new(folder)) else {
        return Vec::new();
    };
    let mut entries: Vec<(std::time::SystemTime, String, String)> = read
        .filter_map(Result::ok)
        .take(4096)
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || name.eq_ignore_ascii_case("desktop.ini") {
                return None;
            }
            let modified = e
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(std::time::UNIX_EPOCH);
            Some((modified, name, e.path().to_string_lossy().into_owned()))
        })
        .collect();
    entries.sort_by_key(|e| std::cmp::Reverse(e.0));
    entries
        .into_iter()
        .take(limit)
        .map(|(_, name, path)| (name, path))
        .collect()
}
