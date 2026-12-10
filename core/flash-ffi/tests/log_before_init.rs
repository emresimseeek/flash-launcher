//! `flash_log` before `flash_log_init` drops the line and still succeeds, and bad arguments
//! are refused even then (arguments are checked before the log state). Own binary, so no
//! other test can have initialised logging first.

#[expect(
    dead_code,
    reason = "each test binary uses only part of the shared helpers"
)]
mod common;

use common::log_line;
use flash_ffi::FlashStatus;

#[test]
fn log_before_init_is_ok() {
    assert_eq!(log_line(2, 0, "dropped"), FlashStatus::Ok);
    assert_eq!(log_line(9, 0, "bad level"), FlashStatus::InvalidArgument);
    assert_eq!(log_line(2, 9, "bad source"), FlashStatus::InvalidArgument);
}
