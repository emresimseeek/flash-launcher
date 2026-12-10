use std::time::Instant;

use flash_store::{CivilDate, IMAGE_TEXT_READ, StoreError};
use flash_testkit::Scratch;

use super::{Unstored, batch_error, spawn};
use crate::error::ErrorKind;
use crate::search::Shared;
use crate::writer_state::ScreenshotTextJob;

#[test]
fn unstored_clips_are_taken_once_and_a_stored_repeat_is_forgotten() {
    let unstored = Unstored::default();
    assert!(!unstored.is_pending());
    assert_eq!(unstored.take(), Vec::<[u8; 32]>::new());
    unstored.push([1; 32]);
    unstored.push([1; 32]);
    assert_eq!(unstored.take(), [[1; 32]]);
    assert!(!unstored.is_pending());
    unstored.push([1; 32]);
    unstored.push([2; 32]);
    unstored.forget(&[1; 32]);
    assert!(unstored.is_pending());
    assert_eq!(unstored.take(), [[2; 32]]);
    unstored.push([3; 32]);
    unstored.forget(&[3; 32]);
    assert!(!unstored.is_pending(), "nothing left to apply");
}

#[test]
fn corruption_while_writing_names_the_write() {
    let err = batch_error(StoreError::Corrupt, false);
    assert_eq!(err.kind(), ErrorKind::DatabaseCorrupt);
    assert_eq!(err.details(), "writing ranking rows");
    let err = batch_error(StoreError::Corrupt, true);
    assert_eq!(err.details(), "writing clipboard rows");
    assert_eq!(
        batch_error(StoreError::Busy, false).kind(),
        ErrorKind::DatabaseBusy
    );
}

#[test]
fn stale_generation_screenshot_text_save_after_clear_all_leaves_store_empty() {
    let scratch = Scratch::new("writer", "stale-screenshot-gen");
    let db_dir = crate::core::db_dir(scratch.path());
    std::fs::create_dir_all(&db_dir).unwrap();
    let opened = flash_store::open(
        &db_dir,
        CivilDate {
            year: 2026,
            month: 12,
            day: 6,
        },
    )
    .unwrap();
    let reader = flash_store::open_reader(&db_dir).unwrap();
    let (writer, join) = spawn(
        opened.writer,
        Shared::new(),
        1,
        scratch.path().to_path_buf(),
    )
    .unwrap();

    let shot_path = scratch.path().join("shot.png");
    let shot_str = shot_path.to_string_lossy().into_owned();
    let initial_gen = writer.image_text_generation();

    let saved = writer
        .save_screenshot_text(ScreenshotTextJob {
            path: shot_str.clone(),
            size_bytes: 128,
            created_ms: 1_700_000_000_000,
            state: IMAGE_TEXT_READ,
            text: "before uninstall token".to_owned(),
            generation: initial_gen,
        })
        .unwrap();
    assert!(saved);

    writer.clear_all_image_text().unwrap();
    let cleared_gen = writer.image_text_generation();
    assert!(cleared_gen > initial_gen);

    // A late save carrying the pre-uninstall generation must be ignored by the writer thread.
    let stale_saved = writer
        .save_screenshot_text(ScreenshotTextJob {
            path: shot_str.clone(),
            size_bytes: 128,
            created_ms: 1_700_000_000_000,
            state: IMAGE_TEXT_READ,
            text: "late post uninstall secret".to_owned(),
            generation: initial_gen,
        })
        .unwrap();
    assert!(!stale_saved);

    let metas = reader.screenshot_text_metas(&[shot_str.as_str()]).unwrap();
    assert!(metas.is_empty(), "screenshot_text must remain empty");
    assert_eq!(reader.screenshot_text_by_path(&shot_str).unwrap(), None);
    let mut fts_hits = Vec::new();
    reader
        .screenshot_fts_each("\"late\"*", |_, p| {
            fts_hits.push(p.to_owned());
            true
        })
        .unwrap();
    assert!(fts_hits.is_empty(), "screenshot_fts must remain empty");

    // A save using the current post-clear generation still persists normally.
    let current_saved = writer
        .save_screenshot_text(ScreenshotTextJob {
            path: shot_str.clone(),
            size_bytes: 128,
            created_ms: 1_700_000_000_000,
            state: IMAGE_TEXT_READ,
            text: "re-enabled fresh token".to_owned(),
            generation: cleared_gen,
        })
        .unwrap();
    assert!(current_saved);
    assert_eq!(
        reader.screenshot_text_by_path(&shot_str).unwrap(),
        Some("re-enabled fresh token".to_owned())
    );

    drop(reader);
    writer.stop_at(Instant::now());
    join.join().unwrap();
}
