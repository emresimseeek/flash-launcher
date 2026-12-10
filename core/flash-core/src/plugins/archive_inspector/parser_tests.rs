//! Cancellation and the size cap of the archive read.

use std::cell::Cell;
use std::fs::{self, File};

use flash_testkit::Scratch;

use super::parser::inspect_archive_file;

const AREA: &str = "flash-core-archive";

#[test]
fn cancelled_read_stops_at_the_next_chunk() {
    let scratch = Scratch::new(AREA, "cancel-read");
    let path = scratch.path().join("big.tar");
    // Four 1 MiB read steps, so a read that ignored the signal would load them all.
    fs::write(&path, vec![0u8; 4 * 1024 * 1024]).unwrap();
    let checks = Cell::new(0u32);
    let is_cancelled = || {
        checks.set(checks.get() + 1);
        checks.get() > 1
    };

    assert_eq!(inspect_archive_file(&path, &is_cancelled), Ok(None));
    assert_eq!(checks.get(), 2);
}

#[test]
fn archive_over_the_size_cap_is_refused_before_it_is_read() {
    let scratch = Scratch::new(AREA, "over-cap");
    let path = scratch.path().join("huge.tar");
    // One byte past the 256 MiB cap; the length alone must refuse it, so nothing is read.
    File::create(&path)
        .unwrap()
        .set_len(256 * 1024 * 1024 + 1)
        .unwrap();
    let checks = Cell::new(0u32);
    let is_cancelled = || {
        checks.set(checks.get() + 1);
        false
    };

    let err = inspect_archive_file(&path, &is_cancelled).unwrap_err();

    assert!(err.contains("inspection cap"), "{err}");
    assert_eq!(checks.get(), 0);
}
