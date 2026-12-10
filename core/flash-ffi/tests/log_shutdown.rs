//! `flash_log_shutdown` writes out every queued line before it returns, so the lines logged
//! just before an app quits reach the file that "Copy diagnostics" sends. Own binary,
//! because shutting the log down is final for the process.

#[expect(
    dead_code,
    reason = "each test binary uses only part of the shared helpers"
)]
mod common;

use common::{log_init, log_line, read_logs, temp_dir};
use flash_ffi::{FlashStatus, flash_log_shutdown};

#[test]
fn shutdown_flushes_every_queued_line_and_is_final() {
    let logs = temp_dir("log-shutdown").join("logs");
    let dir = logs.to_str().unwrap();
    assert_eq!(log_init(dir, 2), FlashStatus::Ok);
    let pid = std::process::id();
    // Enough lines that some are still queued for the writer thread when shutdown starts.
    for i in 0..2000 {
        assert_eq!(log_line(2, 1, &format!("line-{pid}-{i}")), FlashStatus::Ok);
    }
    let last = format!("last-before-quit-{pid}");
    assert_eq!(log_line(0, 1, &last), FlashStatus::Ok);

    flash_log_shutdown();

    // Read at once, no polling: shutdown must have written everything already.
    let text = read_logs(&logs);
    assert!(text.contains(&last), "the last line before quit is missing");
    let written = text
        .lines()
        .filter(|l| l.contains(&format!("line-{pid}-")))
        .count();
    assert_eq!(written, 2000);

    let after = format!("after-shutdown-{pid}");
    assert_eq!(log_line(2, 1, &after), FlashStatus::Ok);
    // A second shutdown is a no-op.
    flash_log_shutdown();
    assert_eq!(log_init(dir, 2), FlashStatus::Ok);
    assert!(!read_logs(&logs).contains(&after));
    // Arguments are checked before the log state, so a bad value is still
    // INVALID_ARGUMENT after shutdown, and a NULL out_err is fine.
    assert_eq!(log_line(9, 1, "bad level"), FlashStatus::InvalidArgument);
    assert_eq!(log_line(2, 9, "bad source"), FlashStatus::InvalidArgument);
    assert_eq!(log_init("", 2), FlashStatus::InvalidArgument);
    assert_eq!(log_init(dir, 9), FlashStatus::InvalidArgument);
}
