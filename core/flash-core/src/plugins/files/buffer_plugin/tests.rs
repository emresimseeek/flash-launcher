use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime};

use super::transfer::{
    CopyLog, copy_entry_safe, move_across_devices, remove_moved_tree, rollback_moves,
};
use crate::test_support::start::temp_dir_in;

#[test]
fn copy_onto_a_file_that_appeared_at_the_target_keeps_its_bytes() {
    let dir = temp_dir_in("flash-core-file-buffer", "copy-occupied");
    let src = dir.join("report.pdf");
    let dst = dir.join("dest").join("report.pdf");
    fs::create_dir_all(dst.parent().unwrap()).unwrap();
    fs::write(&src, b"from-buffer").unwrap();
    fs::write(&dst, b"downloaded meanwhile").unwrap();

    copy_entry_safe(&src, &dst, 0, &mut CopyLog::default()).unwrap_err();

    assert_eq!(fs::read(&dst).unwrap(), b"downloaded meanwhile");
    assert_eq!(fs::read(&src).unwrap(), b"from-buffer");
}

#[test]
fn rollback_keeps_a_file_recreated_at_the_original_name() {
    let dir = temp_dir_in("flash-core-file-buffer", "rollback-recreated");
    let src = dir.join("settings.json");
    let dst = dir.join("dest").join("settings.json");
    fs::create_dir_all(dst.parent().unwrap()).unwrap();
    fs::write(&dst, b"moved").unwrap();
    fs::write(&src, b"recreated by its app").unwrap();

    let rollback = rollback_moves(&[(src.clone(), dst.clone())]);

    assert_eq!(rollback.stuck, ["settings.json"]);
    assert_eq!(rollback.split, Vec::<String>::new());

    assert_eq!(fs::read(&src).unwrap(), b"recreated by its app");
    assert_eq!(fs::read(&dst).unwrap(), b"moved");
}

/// Plants a file link, or returns `false` where this account may not create links (Windows
/// without Developer Mode).
fn plant_link(target: &Path, link: &Path) -> bool {
    #[cfg(unix)]
    let made = std::os::unix::fs::symlink(target, link);
    #[cfg(windows)]
    let made = std::os::windows::fs::symlink_file(target, link);
    made.is_ok()
}

#[test]
fn a_folder_moved_to_another_drive_arrives_whole_and_leaves_the_source() {
    let dir = temp_dir_in("flash-core-file-buffer", "cross-device-whole");
    let src = dir.join("photos");
    let dst = dir.join("dest").join("photos");
    fs::create_dir_all(src.join("2024")).unwrap();
    fs::create_dir_all(dst.parent().unwrap()).unwrap();
    fs::write(src.join("2024").join("a.jpg"), b"a").unwrap();

    assert!(move_across_devices(&src, &dst).is_ok());

    assert_eq!(fs::read(dst.join("2024").join("a.jpg")).unwrap(), b"a");
    assert!(!src.exists());
}

#[test]
fn a_folder_holding_a_link_is_not_moved_to_another_drive() {
    let dir = temp_dir_in("flash-core-file-buffer", "cross-device-link");
    let src = dir.join("project");
    let dst = dir.join("dest").join("project");
    fs::create_dir_all(&src).unwrap();
    fs::create_dir_all(dst.parent().unwrap()).unwrap();
    fs::write(src.join("notes.txt"), b"keep").unwrap();
    fs::write(dir.join("elsewhere.txt"), b"target").unwrap();
    if !plant_link(&dir.join("elsewhere.txt"), &src.join("shortcut")) {
        return;
    }

    let mut log = CopyLog::default();
    copy_entry_safe(&src, &dir.join("plain-copy"), 0, &mut log).unwrap();
    assert_eq!(log.skipped, 1);

    assert!(move_across_devices(&src, &dst).is_err());

    assert!(!dst.exists());
    assert_eq!(fs::read(src.join("notes.txt")).unwrap(), b"keep");
    assert!(
        fs::symlink_metadata(src.join("shortcut"))
            .unwrap()
            .file_type()
            .is_symlink()
    );
}

#[test]
fn a_folder_copy_that_fails_partway_leaves_no_partial_tree() {
    let dir = temp_dir_in("flash-core-file-buffer", "cross-device-partial");
    let src = dir.join("deep");
    let dst = dir.join("dest").join("deep");
    fs::create_dir_all(dst.parent().unwrap()).unwrap();
    let mut leaf = src.clone();
    for _ in 0..40 {
        leaf.push("d");
    }
    fs::create_dir_all(&leaf).unwrap();
    fs::write(src.join("top.txt"), b"keep").unwrap();

    assert!(move_across_devices(&src, &dst).is_err());

    assert!(!dst.exists());
    assert_eq!(fs::read(src.join("top.txt")).unwrap(), b"keep");
    assert!(leaf.is_dir());
}

#[test]
fn a_file_added_to_the_source_during_the_copy_is_not_deleted() {
    let dir = temp_dir_in("flash-core-file-buffer", "cross-device-late-file");
    let src = dir.join("album");
    let dst = dir.join("dest").join("album");
    fs::create_dir_all(src.join("inner")).unwrap();
    fs::create_dir_all(dst.parent().unwrap()).unwrap();
    fs::write(src.join("inner").join("a.jpg"), b"a").unwrap();
    let mut log = CopyLog::default();
    copy_entry_safe(&src, &dst, 0, &mut log).unwrap();
    fs::write(src.join("inner").join("late.jpg"), b"late").unwrap();

    remove_moved_tree(&src, &dst, &log, 0).unwrap_err();

    assert_eq!(
        fs::read(src.join("inner").join("late.jpg")).unwrap(),
        b"late"
    );
    assert_eq!(fs::read(dst.join("inner").join("a.jpg")).unwrap(), b"a");
}

#[test]
fn a_file_saved_during_the_copy_keeps_its_new_bytes() {
    let dir = temp_dir_in("flash-core-file-buffer", "cross-device-saved");
    let src = dir.join("docs");
    let dst = dir.join("dest").join("docs");
    fs::create_dir_all(&src).unwrap();
    fs::create_dir_all(dst.parent().unwrap()).unwrap();
    fs::write(src.join("notes.txt"), b"draft").unwrap();
    let mut log = CopyLog::default();
    copy_entry_safe(&src, &dst, 0, &mut log).unwrap();
    // A same-length save that only moves the modified time, as an editor writing in place does.
    fs::write(src.join("notes.txt"), b"final").unwrap();
    set_modified(
        &src.join("notes.txt"),
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000),
    );

    remove_moved_tree(&src, &dst, &log, 0).unwrap_err();

    assert_eq!(fs::read(src.join("notes.txt")).unwrap(), b"final");
}

#[cfg(windows)]
#[test]
fn a_read_only_source_folder_is_still_removed_after_the_copy() {
    let dir = temp_dir_in("flash-core-file-buffer", "cross-device-read-only");
    let src = dir.join("styled");
    let dst = dir.join("dest").join("styled");
    fs::create_dir_all(src.join("inner")).unwrap();
    fs::create_dir_all(dst.parent().unwrap()).unwrap();
    fs::write(src.join("inner").join("a.txt"), b"a").unwrap();
    let mut log = CopyLog::default();
    copy_entry_safe(&src, &dst, 0, &mut log).unwrap();
    let mut permissions = fs::metadata(src.join("inner")).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(src.join("inner"), permissions).unwrap();

    remove_moved_tree(&src, &dst, &log, 0).unwrap();

    assert!(!src.exists());
    assert_eq!(fs::read(dst.join("inner").join("a.txt")).unwrap(), b"a");
}

fn set_modified(path: &Path, when: SystemTime) {
    fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(when)
        .unwrap();
}

#[test]
fn files_dated_ahead_of_this_clock_still_move_to_another_drive() {
    let dir = temp_dir_in("flash-core-file-buffer", "cross-device-future");
    let ahead = SystemTime::now() + Duration::from_hours(3);
    let folder = dir.join("DCIM");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("IMG_0001.JPG"), b"photo").unwrap();
    set_modified(&folder.join("IMG_0001.JPG"), ahead);
    let file = dir.join("archive.zip");
    fs::write(&file, b"zip").unwrap();
    set_modified(&file, ahead);
    fs::create_dir_all(dir.join("dest")).unwrap();

    assert!(move_across_devices(&folder, &dir.join("dest").join("DCIM")).is_ok());
    assert!(move_across_devices(&file, &dir.join("dest").join("archive.zip")).is_ok());

    assert!(!folder.exists());
    assert!(!file.exists());
    assert_eq!(
        fs::read(dir.join("dest").join("DCIM").join("IMG_0001.JPG")).unwrap(),
        b"photo"
    );
}
