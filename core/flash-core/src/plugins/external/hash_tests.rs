//! The folder hash: one canonical stream on both OSes, links that stay inside, and the cache.

use std::sync::atomic::Ordering;

use flash_plugin_host::{FolderCheck, FolderVerdict};
use flash_testkit::Scratch;

use super::hash::{FolderHasher, HashRefusal};

fn tree(name: &str) -> Scratch {
    let s = Scratch::new("flash-core-hash", name);
    std::fs::create_dir_all(s.path().join("src")).unwrap();
    std::fs::write(s.path().join("plugin.json"), "{}\r\n").unwrap();
    std::fs::write(s.path().join("src").join("main.mts"), "export {};\r\n").unwrap();
    std::fs::create_dir_all(s.path().join(".git")).unwrap();
    std::fs::write(s.path().join(".git").join("HEAD"), "ref").unwrap();
    s
}

#[test]
fn one_tree_has_one_hash_whatever_git_holds() {
    let (a, b) = (tree("same-a"), tree("same-b"));
    std::fs::write(b.path().join(".git").join("HEAD"), "other").unwrap();
    let hasher = FolderHasher::default();
    assert_eq!(hasher.pin(a.path()).unwrap(), hasher.pin(b.path()).unwrap());
    // Pinned from the stream itself: a change here changes every installed pin.
    assert_eq!(
        hasher.pin(a.path()).unwrap(),
        "blake3:0ac76e7de8331a0829a9440bbcfc60977ffe4ad812868e72961ed79a0475b414"
    );
}

#[test]
fn crlf_bytes_are_hashed_as_they_are() {
    let (a, b) = (tree("crlf-a"), tree("crlf-b"));
    std::fs::write(b.path().join("plugin.json"), "{}\n").unwrap();
    let hasher = FolderHasher::default();
    assert_ne!(hasher.pin(a.path()).unwrap(), hasher.pin(b.path()).unwrap());
}

#[cfg(unix)]
#[test]
fn a_file_and_a_link_with_the_same_text_hash_differently() {
    let (a, b) = (tree("type-a"), tree("type-b"));
    std::fs::write(a.path().join("x"), "plugin.json").unwrap();
    std::os::unix::fs::symlink("plugin.json", b.path().join("x")).unwrap();
    let hasher = FolderHasher::default();
    assert_ne!(hasher.pin(a.path()).unwrap(), hasher.pin(b.path()).unwrap());
}

#[cfg(unix)]
#[test]
fn a_link_out_of_the_folder_or_a_dangling_one_is_refused() {
    let out = tree("link-out");
    std::os::unix::fs::symlink("/etc", out.path().join("away")).unwrap();
    let hasher = FolderHasher::default();
    assert_eq!(hasher.pin(out.path()), Err(HashRefusal::LinkLeaves));
    let dangling = tree("link-dangling");
    std::os::unix::fs::symlink("nothing-here", dangling.path().join("gone")).unwrap();
    assert_eq!(hasher.pin(dangling.path()), Err(HashRefusal::LinkLeaves));
    assert_eq!(
        hasher.check(out.path(), "blake3:00"),
        FolderVerdict::Invalid("a link leaves the folder".to_owned())
    );
}

#[cfg(windows)]
#[test]
fn a_junction_out_of_the_folder_is_refused() {
    let out = tree("junction-out");
    let target = std::env::temp_dir();
    let status = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(out.path().join("away"))
        .arg(&target)
        .status()
        .unwrap();
    assert!(status.success());
    assert_eq!(
        FolderHasher::default().pin(out.path()),
        Err(HashRefusal::LinkLeaves)
    );
}

#[test]
fn an_unchanged_tree_is_not_read_again_and_a_changed_one_is() {
    let t = tree("cache");
    let hasher = FolderHasher::default();
    let pin = hasher.pin(t.path()).unwrap();
    let reads = || hasher.content_reads.load(Ordering::Relaxed);
    let after_pin = reads();
    assert_eq!(hasher.check(t.path(), &pin), FolderVerdict::Matches);
    assert_eq!(reads(), after_pin, "the listing matched: no content read");
    // Same size, new bytes and a new mtime: read again, and no longer the pinned tree.
    let main = t.path().join("src").join("main.mts");
    std::fs::write(&main, "export [];\r\n").unwrap();
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
    std::fs::File::options()
        .write(true)
        .open(&main)
        .unwrap()
        .set_modified(later)
        .unwrap();
    assert_eq!(hasher.check(t.path(), &pin), FolderVerdict::Changed);
    assert!(reads() > after_pin);
}

#[test]
fn an_empty_pin_is_changed_without_a_walk() {
    let t = tree("empty-pin");
    let hasher = FolderHasher::default();
    assert_eq!(hasher.check(t.path(), ""), FolderVerdict::Changed);
    assert_eq!(hasher.content_reads.load(Ordering::Relaxed), 0);
}
