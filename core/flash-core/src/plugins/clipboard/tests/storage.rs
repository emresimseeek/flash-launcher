//! Clip storage: get, delete, clear, side files and start-up orphan sweep.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use super::super::capture::hash_of;
use super::super::test_support::{PNG, T0, fixture, id_of, start_in, text_item};
use super::super::{ClipClear, ClipItem, ClipKind, hex};
use crate::abi::Scope;
use crate::clock::CoreClock;
use crate::error::ErrorKind;
use crate::test_support::records::{db_writer, kind};
use crate::test_support::wait::FLUSH_WAIT;

#[test]
fn get_returns_paths_and_formats() {
    let f = fixture("get");
    f.copy(&ClipItem {
        html: b"<b>rich</b>",
        rtf: b"{\\rtf1 rich}",
        ..text_item("rich")
    });
    f.copy(&ClipItem {
        kind: ClipKind::Image,
        text: "",
        png: PNG,
        ..text_item("")
    });
    f.copy(&ClipItem {
        kind: ClipKind::Files,
        text: "",
        paths: &["/tmp/a.txt", "/tmp/b.txt"],
        ..text_item("")
    });
    f.flush();
    let rich = f.core.clip_get(&id_of("rich")).unwrap();
    assert_eq!(
        std::fs::read(rich.html_path.unwrap()).unwrap(),
        b"<b>rich</b>"
    );
    assert_eq!(
        std::fs::read(rich.rtf_path.unwrap()).unwrap(),
        b"{\\rtf1 rich}"
    );
    assert!(rich.copied_at <= rich.last_used_at);
    let image_id = hex(&hash_of(ClipKind::Image, "", PNG, &[]));
    let image = f.core.clip_get(&image_id).unwrap();
    assert_eq!(image.kind, ClipKind::Image);
    assert_eq!(std::fs::read(image.image_path.unwrap()).unwrap(), PNG);
    let files_id = hex(&hash_of(
        ClipKind::Files,
        "",
        &[],
        &["/tmp/a.txt", "/tmp/b.txt"],
    ));
    let files = f.core.clip_get(&files_id).unwrap();
    assert_eq!(files.text, "/tmp/a.txt\n/tmp/b.txt");
    let n = f.search("", Scope::Clipboard, 0);
    let rows = f.block(n).rows;
    let image_row = rows.iter().find(|r| r.title == "Image").unwrap();
    assert_eq!(image_row.icon_key, format!("images/{image_id}.png"));
}

#[test]
fn get_rejects_invalid_and_unknown_ids() {
    let f = fixture("get-errors");
    assert_eq!(
        kind(f.core.clip_get("nope")),
        Err(ErrorKind::InvalidArgument)
    );
    assert_eq!(
        kind(f.core.clip_get(&hex(&[1; 32]))),
        Err(ErrorKind::NotFound)
    );
}

#[test]
fn delete_removes_the_row_then_the_files() {
    let f = fixture("delete");
    f.copy(&ClipItem {
        kind: ClipKind::Image,
        text: "",
        png: PNG,
        ..text_item("")
    });
    f.copy_text("keep me");
    f.flush();
    let id = hex(&hash_of(ClipKind::Image, "", PNG, &[]));
    let path = f.core.clip_get(&id).unwrap().image_path.unwrap();
    let stats = f.core.writer_stats().unwrap();
    stats.events.lock().unwrap().clear();
    f.core.clip_delete(&id).unwrap();
    assert_eq!(
        *stats.events.lock().unwrap(),
        ["clip rows removed", "side files deleted"]
    );
    assert!(!path.exists());
    assert_eq!(kind(f.core.clip_get(&id)), Err(ErrorKind::NotFound));
    assert_eq!(kind(f.core.clip_delete(&id)), Err(ErrorKind::NotFound));
    assert_eq!(f.browse(), ["keep me"]);
}

#[test]
fn deleting_a_text_clip_removes_its_fts_row() {
    let f = fixture("delete-fts");
    f.copy_text("keep me");
    f.flush();
    f.core.clip_delete(&id_of("keep me")).unwrap();
    let (first, second) = f.clip_blocks("keep");
    assert_eq!(
        (first.rows.len(), second.rows.len()),
        (0, 0),
        "the FTS row went too"
    );
}

#[test]
fn clear_by_time_removes_older_clips_and_rejects_non_positive_cutoff() {
    let f = fixture("clear-time");
    f.copy_text("old one");
    let t1 = *f.now.lock().unwrap();
    f.copy_text("new one");
    let t2 = *f.now.lock().unwrap();
    assert!(t1 < t2);
    assert_eq!(
        kind(f.core.clip_clear(ClipClear::LastUsedBefore(0))),
        Err(ErrorKind::InvalidArgument)
    );
    assert_eq!(f.core.clip_clear(ClipClear::LastUsedBefore(t2)).unwrap(), 1);
    assert_eq!(f.browse(), ["new one"]);
}

#[test]
fn clear_all_empties_the_history() {
    let f = fixture("clear-all");
    f.copy_text("one");
    f.copy_text("two");
    assert_eq!(f.core.clip_clear(ClipClear::All).unwrap(), 2);
    assert_eq!(f.browse().len(), 0);
}

#[test]
fn a_busy_delete_changes_nothing() {
    let f = fixture("delete-busy");
    f.copy_text("stays");
    f.flush();
    let stats = f.core.writer_stats().unwrap();
    stats.busy_timeout_ms.store(50, Ordering::SeqCst);
    let other = db_writer(&f.dir);
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    assert_eq!(
        kind(f.core.clip_delete(&id_of("stays"))),
        Err(ErrorKind::DatabaseBusy)
    );
    other.execute_batch("ROLLBACK").unwrap();
    assert_eq!(f.browse(), ["stays"]);
    assert_eq!(f.core.clip_get(&id_of("stays")).unwrap().text, "stays");
}

#[test]
fn side_files_are_written_before_their_row() {
    let f = fixture("files-order");
    f.flush();
    let stats = f.core.writer_stats().unwrap();
    stats.events.lock().unwrap().clear();
    f.copy(&ClipItem {
        html: b"<p>x</p>",
        ..text_item("with html")
    });
    f.flush();
    let events = stats.events.lock().unwrap().clone();
    assert_eq!(events, ["side files written", "clip batch committed"]);
}

#[test]
fn an_image_the_disk_refused_leaves_the_mirror_and_a_later_copy_stores_it() {
    let f = fixture("files-image-refused");
    f.copy_text("text stays");
    f.flush();
    // A plain file where the images folder belongs makes the PNG write fail.
    let blocker = f.dir.join("images");
    std::fs::write(&blocker, b"not a folder").unwrap();
    let image = ClipItem {
        kind: ClipKind::Image,
        png: PNG,
        ..text_item("")
    };
    let id = hex(&hash_of(ClipKind::Image, "", PNG, &[]));
    f.copy(&image);
    f.flush();
    assert_eq!(f.browse(), ["text stays"], "no row that can never paste");
    assert_eq!(kind(f.core.clip_get(&id)), Err(ErrorKind::NotFound));
    assert_eq!(f.errors(), [ErrorKind::Io]);
    std::fs::remove_file(&blocker).unwrap();
    f.copy(&image);
    f.flush();
    assert_eq!(f.browse(), ["Image", "text stays"]);
    let clip = f.core.clip_get(&id).unwrap();
    assert!(clip.image_path.is_some_and(|p| p.is_file()));
}

#[test]
fn the_sweep_removes_orphans_and_keeps_backed_files() {
    let f = fixture("sweep");
    f.copy(&ClipItem {
        html: b"<p>x</p>",
        ..text_item("backed")
    });
    f.flush();
    let backed = f
        .core
        .clip_get(&id_of("backed"))
        .unwrap()
        .html_path
        .unwrap();
    let dir = f.dir.clone();
    let orphan_png = dir.join("images").join(format!("{}.png", hex(&[3; 32])));
    let tmp = dir.join("images").join("half.png.tmp");
    let no_bit = dir.join("rich").join(format!("{}.rtf", id_of("backed")));
    let foreign = dir.join("images").join("readme.txt");
    std::fs::create_dir_all(dir.join("images")).unwrap();
    for p in [&orphan_png, &tmp, &no_bit, &foreign] {
        std::fs::write(p, b"x").unwrap();
    }
    drop(f);
    let clock = Arc::new(CoreClock::fixed(T0 + 100_000));
    let (core, _rx) = start_in(&dir, &clock);
    core.flush(FLUSH_WAIT).unwrap();
    assert!(backed.exists());
    assert!(foreign.exists(), "names that are not ours stay");
    for p in [&orphan_png, &tmp, &no_bit] {
        assert!(!p.exists(), "{}", p.display());
    }
}
