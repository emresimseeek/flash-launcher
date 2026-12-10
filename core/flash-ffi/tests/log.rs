//! `flash_log_init` and `flash_log`.
//!
//! The subscriber is process-wide, so every test in this binary initialises the same folder.

#[expect(
    dead_code,
    reason = "each test binary uses only part of the shared helpers"
)]
mod common;

use std::path::PathBuf;
use std::ptr;
use std::sync::LazyLock;

use common::{log_init, log_line, take_error, temp_dir, wait_for_logs};
use flash_ffi::{FlashStatus, flash_log, flash_log_init};

static DIR: LazyLock<PathBuf> = LazyLock::new(|| temp_dir("log").join("logs"));

#[expect(
    clippy::unwrap_used,
    reason = "the temp path is ASCII; a failure fails the calling test"
)]
fn dir() -> &'static str {
    DIR.to_str().unwrap()
}

#[test]
fn init_twice_is_ok() {
    assert_eq!(log_init(dir(), 2), FlashStatus::Ok);
    assert_eq!(log_init(dir(), 4), FlashStatus::Ok);
}

#[test]
fn init_rejects_bad_dir_and_level() {
    let bad = [0xff_u8, 0xfe];
    let mut err = ptr::null_mut();
    // SAFETY: `bad` is valid for the call; out_err is a valid local.
    let status = unsafe { flash_log_init(bad.as_ptr(), bad.len(), 2, &raw mut err) };
    assert_eq!(status, FlashStatus::InvalidArgument);
    assert_eq!(take_error(err).0, 1);
    assert_eq!(log_init("", 2), FlashStatus::InvalidArgument);
    assert_eq!(log_init(dir(), 99), FlashStatus::InvalidArgument);
}

#[test]
fn log_rejects_unknown_values() {
    assert_eq!(log_line(2, 3, "x"), FlashStatus::InvalidArgument);
    assert_eq!(log_line(5, 0, "x"), FlashStatus::InvalidArgument);
    let bad = [0xff_u8];
    // SAFETY: `bad` is valid for the call.
    let status = unsafe { flash_log(2, 0, bad.as_ptr(), bad.len(), ptr::null_mut()) };
    assert_eq!(status, FlashStatus::InvalidArgument);
}

#[test]
fn a_logged_marker_reaches_the_file() {
    assert_eq!(log_init(dir(), 2), FlashStatus::Ok);
    let marker = format!("marker-{}", std::process::id());
    assert_eq!(log_line(2, 1, &marker), FlashStatus::Ok);
    let text = wait_for_logs(&DIR, |t| t.contains(&marker));
    let line = text
        .lines()
        .find(|l| l.contains(&marker))
        .unwrap_or_default();
    assert!(line.contains("INFO"), "{text}");
    assert!(line.contains("flash::mac"), "{text}");
    // Plain text: no ANSI colour codes in a file users send us.
    assert!(!text.contains('\u{1b}'));
}
