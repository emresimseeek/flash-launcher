//! Physical file identity, caps and cancellation of the duplicate scan.

use std::cell::Cell;
use std::fs;
use std::path::{Path, PathBuf};

use flash_testkit::Scratch;

use super::plugin::DuplicateFinderState;
use super::scanner::{
    DuplicateFile, DuplicateGroup, DuplicateScanReport, ScanLimits, delete_verified_duplicate,
    scan_duplicates,
};
use crate::error::Error;

const AREA: &str = "flash-core-duplicates";
const PAYLOAD: &[u8] = b"the same bytes in more than one place";

fn full_scan(roots: &[PathBuf]) -> DuplicateScanReport {
    scan_duplicates(roots, ScanLimits::DEFAULT, &|| false).expect("a scan nobody cancels finishes")
}

fn file_names(group: &DuplicateGroup) -> Vec<String> {
    group
        .files
        .iter()
        .map(|file| {
            file.path
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned()
        })
        .collect()
}

#[test]
fn hard_linked_pair_is_one_file_not_a_duplicate() {
    let scratch = Scratch::new(AREA, "hard-link-pair");
    let root = scratch.path().to_path_buf();
    fs::write(root.join("a.bin"), PAYLOAD).unwrap();
    fs::hard_link(root.join("a.bin"), root.join("b.bin")).unwrap();

    let report = full_scan(std::slice::from_ref(&root));

    assert_eq!(report.files_scanned, 2);
    assert_eq!(report.groups, Vec::new());
    assert_eq!(report.total_reclaimable_bytes, 0);
}

#[test]
fn hard_link_and_real_copy_keep_one_path_per_physical_file() {
    let scratch = Scratch::new(AREA, "hard-link-copy");
    let root = scratch.path().to_path_buf();
    fs::write(root.join("a.bin"), PAYLOAD).unwrap();
    fs::hard_link(root.join("a.bin"), root.join("b.bin")).unwrap();
    fs::write(root.join("c.bin"), PAYLOAD).unwrap();

    let report = full_scan(std::slice::from_ref(&root));

    assert_eq!(report.groups.len(), 1);
    let names = file_names(&report.groups[0]);
    assert_eq!(names.len(), 2);
    assert!(names.contains(&"c.bin".to_owned()));
    assert_eq!(report.total_duplicates, 1);
}

#[test]
fn file_reached_through_two_roots_is_not_its_own_duplicate() {
    let scratch = Scratch::new(AREA, "two-roots");
    let root = scratch.path().to_path_buf();
    fs::create_dir_all(root.join("sub")).unwrap();
    fs::write(root.join("only.bin"), PAYLOAD).unwrap();
    let same_folder_other_spelling = root.join("sub").join("..");

    let report = full_scan(&[root, same_folder_other_spelling]);

    assert_eq!(report.groups, Vec::new());
}

#[test]
fn delete_refuses_when_the_only_other_copy_is_a_hard_link_of_the_target() {
    let scratch = Scratch::new(AREA, "delete-hard-link");
    let root = scratch.path();
    let original = root.join("original.bin");
    let linked = root.join("linked.bin");
    fs::write(&original, PAYLOAD).unwrap();
    fs::hard_link(&original, &linked).unwrap();
    let size = PAYLOAD.len() as u64;
    let file = |path: &Path, is_original| DuplicateFile {
        path: path.to_path_buf(),
        size,
        modified_secs: 0,
        is_original,
    };
    let group = DuplicateGroup {
        hash_hex: blake3::hash(PAYLOAD).to_hex().to_string(),
        size,
        files: vec![file(&original, true), file(&linked, false)],
        reclaimable_bytes: size,
    };

    let err = delete_verified_duplicate(&group, &linked).unwrap_err();

    assert!(matches!(
        err,
        Error::InvalidArgument {
            what: "last_remaining_copy"
        }
    ));
    assert_eq!(fs::read(&linked).unwrap(), PAYLOAD);
}

#[test]
fn cancelled_walk_stops_at_the_next_entry_and_reports_nothing() {
    let scratch = Scratch::new(AREA, "cancel-walk");
    let root = scratch.path().to_path_buf();
    for index in 0..20 {
        fs::write(root.join(format!("file{index}.bin")), PAYLOAD).unwrap();
    }
    let checks = Cell::new(0u32);
    let is_cancelled = || {
        checks.set(checks.get() + 1);
        checks.get() > 2
    };

    assert_eq!(
        scan_duplicates(&[root], ScanLimits::DEFAULT, &is_cancelled),
        None
    );
    assert_eq!(checks.get(), 3);
}

#[test]
fn cancelled_hash_stops_inside_the_file() {
    let scratch = Scratch::new(AREA, "cancel-hash");
    let root = scratch.path().to_path_buf();
    // Sixteen 64 KiB chunks per file, so a hash that ignored the signal would ask nothing more
    // while it read the rest of the file.
    let big = vec![5u8; 1024 * 1024];
    fs::write(root.join("one.bin"), &big).unwrap();
    fs::write(root.join("two.bin"), &big).unwrap();
    let checks = Cell::new(0u32);
    // Two walk entries, two identity reads, two partial hashes, one full-hash start, then the
    // first chunk is read and the second chunk's check cancels.
    let is_cancelled = || {
        checks.set(checks.get() + 1);
        checks.get() > 8
    };

    assert_eq!(
        scan_duplicates(&[root], ScanLimits::DEFAULT, &is_cancelled),
        None
    );
    assert_eq!(checks.get(), 9);
}

#[test]
fn entry_cap_ends_the_walk_with_a_truncated_report() {
    let scratch = Scratch::new(AREA, "entry-cap");
    let root = scratch.path().to_path_buf();
    for index in 0..10 {
        fs::write(root.join(format!("file{index}.bin")), PAYLOAD).unwrap();
    }
    let limits = ScanLimits {
        max_entries: 3,
        ..ScanLimits::DEFAULT
    };

    let report = scan_duplicates(&[root], limits, &|| false).unwrap();

    assert!(report.truncated);
    assert_eq!(report.files_scanned, 3);
}

#[test]
fn hash_byte_cap_skips_files_it_cannot_cover_whole() {
    let scratch = Scratch::new(AREA, "byte-cap");
    let root = scratch.path().to_path_buf();
    let file_bytes = 64 * 1024u64;
    let content = vec![9u8; 64 * 1024];
    fs::write(root.join("one.bin"), &content).unwrap();
    fs::write(root.join("two.bin"), &content).unwrap();
    // Both partial reads (16 KiB each) and one full hash fit; the second full hash does not.
    let limits = ScanLimits {
        max_hashed_bytes: 2 * 16 * 1024 + file_bytes,
        ..ScanLimits::DEFAULT
    };

    let capped = scan_duplicates(std::slice::from_ref(&root), limits, &|| false).unwrap();
    let uncapped = full_scan(&[root]);

    assert!(capped.truncated);
    assert_eq!(capped.groups, Vec::new());
    assert!(!uncapped.truncated);
    assert_eq!(uncapped.groups.len(), 1);
}

#[test]
fn cancelled_scan_is_not_kept_for_the_next_query() {
    let scratch = Scratch::new(AREA, "cancel-not-kept");
    let root = scratch.path().to_path_buf();
    fs::write(root.join("a.bin"), PAYLOAD).unwrap();
    fs::write(root.join("b.bin"), PAYLOAD).unwrap();
    let roots = vec![root];
    let state = DuplicateFinderState::new();

    assert_eq!(state.report_for_roots(&roots, &|| true), None);
    let report = state
        .report_for_roots(&roots, &|| false)
        .expect("a scan nobody cancels finishes");

    assert_eq!(report.groups.len(), 1);
    assert_eq!(report.total_duplicates, 1);
}

#[test]
fn capped_scan_with_no_groups_says_it_is_partial() {
    let scratch = Scratch::new(AREA, "partial-row");
    let root = scratch.path().to_path_buf();
    for index in 0..4 {
        fs::write(root.join(format!("file{index}.bin")), PAYLOAD).unwrap();
    }
    let limits = ScanLimits {
        max_entries: 1,
        ..ScanLimits::DEFAULT
    };
    let report = scan_duplicates(&[root], limits, &|| false).unwrap();

    let rows = super::plugin::build_rows(&report, "");

    assert_eq!(rows[0].accessory, "Partial");
    assert!(rows[0].subtitle.contains("results are partial"));
}
