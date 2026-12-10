//! Caps and cancellation of the folder comparison.

use std::cell::Cell;
use std::fs;
use std::path::{Path, PathBuf};

use flash_testkit::Scratch;

use super::engine::{CompareLimits, DiffKind, compare_directories};

const AREA: &str = "flash-core-dir-compare";

fn sides(scratch: &Scratch) -> (PathBuf, PathBuf) {
    let left = scratch.path().join("left");
    let right = scratch.path().join("right");
    fs::create_dir_all(&left).unwrap();
    fs::create_dir_all(&right).unwrap();
    (left, right)
}

fn write_files(dir: &Path, count: usize) {
    for index in 0..count {
        fs::write(dir.join(format!("file{index}.txt")), b"0123456789").unwrap();
    }
}

#[test]
fn hash_byte_cap_never_calls_an_unhashed_pair_identical() {
    let scratch = Scratch::new(AREA, "byte-cap");
    let (left, right) = sides(&scratch);
    write_files(&left, 2);
    write_files(&right, 2);
    // Enough for one pair of 10-byte files, not for the second.
    let limits = CompareLimits {
        max_hashed_bytes: 20,
        ..CompareLimits::DEFAULT
    };

    let report = compare_directories(&left, &right, limits, &|| false)
        .unwrap()
        .unwrap();

    assert!(report.truncated);
    assert_eq!(report.identical_count, 1);
    assert_eq!(report.entries.len(), 1);
    assert_eq!(report.entries[0].rel_path, "file0.txt");
    assert_eq!(report.entries[0].kind, DiffKind::Identical);
}

#[test]
fn entry_cap_ends_a_side_with_a_partial_report() {
    let scratch = Scratch::new(AREA, "entry-cap");
    let (left, right) = sides(&scratch);
    write_files(&left, 10);
    let limits = CompareLimits {
        max_entries_per_side: 3,
        ..CompareLimits::DEFAULT
    };

    let report = compare_directories(&left, &right, limits, &|| false)
        .unwrap()
        .unwrap();

    assert!(report.truncated);
    assert_eq!(report.only_left_count, 3);
}

#[test]
fn cancelled_walk_stops_at_the_next_entry_and_reports_nothing() {
    let scratch = Scratch::new(AREA, "cancel-walk");
    let (left, right) = sides(&scratch);
    write_files(&left, 5);
    write_files(&right, 5);
    let checks = Cell::new(0u32);
    let is_cancelled = || {
        checks.set(checks.get() + 1);
        checks.get() > 2
    };

    let outcome = compare_directories(&left, &right, CompareLimits::DEFAULT, &is_cancelled);

    assert!(matches!(outcome, Ok(None)));
    assert_eq!(checks.get(), 3);
}

#[test]
fn cancelled_hash_stops_inside_the_file() {
    let scratch = Scratch::new(AREA, "cancel-hash");
    let (left, right) = sides(&scratch);
    // Sixteen 64 KiB chunks, so a hash that ignored the signal would read on to the end.
    let big = vec![4u8; 1024 * 1024];
    fs::write(left.join("big.bin"), &big).unwrap();
    fs::write(right.join("big.bin"), &big).unwrap();
    let checks = Cell::new(0u32);
    // Each walk asks twice (the folder, its one entry) and once more before the file is used;
    // the pair asks once, the left hash reads one chunk and the next check cancels.
    let is_cancelled = || {
        checks.set(checks.get() + 1);
        checks.get() > 8
    };

    let outcome = compare_directories(&left, &right, CompareLimits::DEFAULT, &is_cancelled);

    assert!(matches!(outcome, Ok(None)));
    assert_eq!(checks.get(), 9);
}
