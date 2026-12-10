use std::fs;

use super::{
    execute_two_phase_rename, parse_rename_rule, plan_batch_rename, validate_target_filename,
};
use crate::test_support::start::temp_dir_in;

fn names_in(dir: &std::path::Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn rename_onto_an_unrelated_existing_file_is_refused_and_both_survive() {
    let dir = temp_dir_in("flash-core-batch-rename", "onto-existing");
    let a = dir.join("a.txt");
    let b = dir.join("b.txt");
    fs::write(&a, b"from-a").unwrap();
    fs::write(&b, b"bystander").unwrap();

    let err = execute_two_phase_rename(&[(a.clone(), b.clone())]).unwrap_err();

    assert_eq!(err, "target 'b.txt' already exists");
    assert_eq!(fs::read(&a).unwrap(), b"from-a");
    assert_eq!(fs::read(&b).unwrap(), b"bystander");
}

#[test]
fn two_sources_renamed_to_one_target_refuse_the_batch_and_keep_both() {
    let dir = temp_dir_in("flash-core-batch-rename", "one-target");
    let a = dir.join("a.txt");
    let b = dir.join("b.txt");
    let c = dir.join("c.txt");
    fs::write(&a, b"from-a").unwrap();
    fs::write(&b, b"from-b").unwrap();

    let err = execute_two_phase_rename(&[(a.clone(), c.clone()), (b.clone(), c)]).unwrap_err();

    assert_eq!(err, "target 'c.txt' already exists");
    assert_eq!(fs::read(&a).unwrap(), b"from-a");
    assert_eq!(fs::read(&b).unwrap(), b"from-b");
    assert_eq!(names_in(&dir), ["a.txt", "b.txt"]);
}

#[test]
fn case_only_rename_of_the_same_file_still_works() {
    let dir = temp_dir_in("flash-core-batch-rename", "case-only");
    let a = dir.join("a.txt");
    fs::write(&a, b"from-a").unwrap();
    let rule = parse_rename_rule("{upper}.{ext}").unwrap();
    let plan = plan_batch_rename(std::slice::from_ref(&a), &rule);
    assert_eq!(plan.first_conflict, None);

    execute_two_phase_rename(&[(a, plan.items[0].dst.clone())]).unwrap();

    assert_eq!(names_in(&dir), ["A.txt"]);
    assert_eq!(fs::read(dir.join("A.txt")).unwrap(), b"from-a");
}

#[test]
fn plan_refuses_a_name_with_a_path_separator() {
    let dir = temp_dir_in("flash-core-batch-rename", "separator-name");
    let a = dir.join("a.txt");
    fs::write(&a, b"from-a").unwrap();
    let rule = parse_rename_rule("s/a/sub\\x/").unwrap();

    let plan = plan_batch_rename(std::slice::from_ref(&a), &rule);

    assert_eq!(
        plan.first_conflict.as_deref(),
        Some("filename 'sub\\x.txt' contains a path separator")
    );
}

#[test]
fn name_with_a_colon_is_refused_on_windows_only() {
    assert_eq!(validate_target_filename("D:x.txt").is_err(), cfg!(windows));
}

#[test]
fn rename_into_another_folder_is_refused_and_moves_nothing() {
    let dir = temp_dir_in("flash-core-batch-rename", "other-folder");
    let elsewhere = dir.join("elsewhere");
    fs::create_dir_all(&elsewhere).unwrap();
    let a = dir.join("a.txt");
    fs::write(&a, b"from-a").unwrap();

    let err = execute_two_phase_rename(&[(a.clone(), elsewhere.join("a.txt"))]).unwrap_err();

    assert_eq!(err, "target 'a.txt' is outside the folder of 'a.txt'");
    assert_eq!(fs::read(&a).unwrap(), b"from-a");
    assert_eq!(names_in(&elsewhere), Vec::<String>::new());
}

#[cfg(windows)]
#[test]
fn case_only_rename_of_a_file_held_without_sharing_is_not_refused() {
    use std::os::windows::fs::OpenOptionsExt;

    let dir = temp_dir_in("flash-core-batch-rename", "case-only-held");
    let a = dir.join("a.txt");
    fs::write(&a, b"from-a").unwrap();
    // No sharing: any open that asks to read the file fails while this handle is open.
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&a)
        .unwrap();
    let rule = parse_rename_rule("{upper}.{ext}").unwrap();

    let plan = plan_batch_rename(std::slice::from_ref(&a), &rule);

    drop(held);
    assert_eq!(plan.first_conflict, None);
    assert_eq!(plan.items[0].dst, dir.join("A.txt"));
}

#[cfg(unix)]
#[test]
fn identity_of_a_fifo_is_read_without_opening_it() {
    use std::sync::mpsc;

    use super::entry_identity::is_same_entry;
    use crate::test_support::wait::CONDITION_WAIT;

    let dir = temp_dir_in("flash-core-batch-rename", "fifo-identity");
    fs::create_dir_all(dir.join("sub")).unwrap();
    for name in ["pipe", "other"] {
        let status = std::process::Command::new("mkfifo")
            .arg(dir.join(name))
            .status()
            .unwrap();
        assert!(status.success());
    }
    let pipe = dir.join("pipe");
    let same_pipe = dir.join("sub").join("..").join("pipe");
    let other = dir.join("other");
    let (tx, rx) = mpsc::channel();
    // Opening a FIFO for reading blocks until a writer appears, so the check runs on its own
    // thread and a hang shows up as a timeout instead of a stuck test.
    std::thread::spawn(move || {
        let _ = tx.send((
            is_same_entry(&pipe, &same_pipe).unwrap(),
            is_same_entry(&pipe, &other).unwrap(),
        ));
    });

    assert_eq!(rx.recv_timeout(CONDITION_WAIT).unwrap(), (true, false));
}
