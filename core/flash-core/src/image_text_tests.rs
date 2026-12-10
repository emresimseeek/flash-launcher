//! Core integration tests for Text in Images (background OCR for copied images and screenshots).

use std::sync::mpsc::Receiver;
use std::time::Duration;

use flash_testkit::Scratch;

use crate::abi::{
    ImageTextLevel, ImageTextPurpose, ImageTextRequest, ImageTextStatus, Pick, Scope,
};
use crate::action::Action;
use crate::core::{Core, CoreConfig};
use crate::error::ErrorKind;
use crate::plugins::clipboard::{ClipClear, ClipItem, ClipKind, content_hash, hex};
use crate::plugins::screenshots::ScreenshotInput;
use crate::search::SearchRequest;
use crate::store::native::{NativeFeatures, listed_native_entries};
use crate::test_support::block::Row;
use crate::test_support::events::{Got, channel_sink};
use crate::test_support::wait::wait_for;

const PNG_A: &[u8] = b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR\x00\x00\x00\x01\x00\x00\x00\x01AAAA";
const PNG_B: &[u8] = b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR\x00\x00\x00\x01\x00\x00\x00\x01BBBB";
const PNG_C: &[u8] = b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR\x00\x00\x00\x01\x00\x00\x00\x01CCCC";

fn start_core(scratch: &Scratch, text_in_images: bool, screenshots: bool) -> (Core, Receiver<Got>) {
    let (sink, rx) = channel_sink();
    let cfg = CoreConfig {
        data_dir: scratch.path().to_path_buf(),
        events: Some(sink),
        screenshots,
        text_in_images,
        ..CoreConfig::default()
    };
    let core = Core::new(cfg).expect("core start");
    (core, rx)
}

fn image_item(png: &[u8]) -> ClipItem<'_> {
    ClipItem {
        kind: ClipKind::Image,
        text: "",
        html: &[],
        rtf: &[],
        png,
        paths: &[],
        source_app: "com.example.preview",
    }
}

fn text_item(text: &str) -> ClipItem<'_> {
    ClipItem {
        kind: ClipKind::Text,
        text,
        html: &[],
        rtf: &[],
        png: &[],
        paths: &[],
        source_app: "com.example.editor",
    }
}

fn next_image_text(rx: &Receiver<Got>) -> ImageTextRequest {
    match wait_for(rx, |ev| matches!(ev, Got::ImageTextWanted(_))) {
        Got::ImageTextWanted(req) => req,
        other => panic!("expected ImageTextWanted, got {other:?}"),
    }
}

fn drain_events(rx: &Receiver<Got>) -> Vec<Got> {
    let mut out = Vec::new();
    while let Ok(ev) = rx.try_recv() {
        out.push(ev);
    }
    out
}

fn search_until(
    core: &Core,
    rx: &Receiver<Got>,
    query: &str,
    scope: Scope,
    pred: impl Fn(&[Row]) -> bool,
) -> (u64, u64, Vec<Row>) {
    let q = core
        .search(&SearchRequest {
            text: query,
            scope,
            limit: 0,
            offset: 0,
            plugin: "",
            clip_kinds: 0,
            tag: "",
        })
        .unwrap();
    match wait_for(
        rx,
        |ev| matches!(ev, Got::Results { query_no, rows, .. } if *query_no == q && pred(rows)),
    ) {
        Got::Results {
            query_no,
            block_no,
            rows,
            ..
        } => (query_no, block_no, rows),
        other => panic!("expected matching results, got {other:?}"),
    }
}

fn has_copy_text_action(core: &Core, query_no: u64, block_no: u64, row: u32) -> bool {
    let actions = core.row_actions(query_no, block_no, row).unwrap();
    actions
        .iter()
        .any(|a| a.pick == Pick::ImageText && a.title == "Copy Text")
}

#[test]
fn a_new_image_is_wanted_only_with_the_switch_and_repeat_promotes_state_0() {
    let scratch = Scratch::new("image-text", "clip-switch");
    let (core, rx) = start_core(&scratch, true, false);

    // Switch is off by default: copying an image posts no OCR request.
    core.clipboard_changed(&image_item(PNG_A)).unwrap();
    core.flush(Duration::from_secs(5)).unwrap();
    assert!(
        !drain_events(&rx)
            .iter()
            .any(|e| matches!(e, Got::ImageTextWanted(_))),
        "no OCR request while switch is off"
    );

    // Turn switch on: repeat copy of state-0 image promotes it to state 1 and posts Clip/Fast.
    core.setting_set("text_in_images.enabled", "true").unwrap();
    core.clipboard_changed(&image_item(PNG_A)).unwrap();
    core.flush(Duration::from_secs(5)).unwrap();
    let wanted = next_image_text(&rx);
    assert_eq!(wanted.purpose, ImageTextPurpose::Clip);
    assert_eq!(wanted.level, ImageTextLevel::Fast);
    assert!(
        std::path::Path::new(&wanted.path)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
    );

    // Answer with recognized text -> Action::None, posts RESULTS_STALE.
    assert_eq!(
        core.image_text_recognized(wanted.request_id, ImageTextStatus::Read, "FLASH OCR 5381")
            .unwrap(),
        Action::None
    );
    let _stale = wait_for(&rx, |ev| matches!(ev, Got::Stale));

    // Copy a newer text clip so PNG_A is no longer row 0.
    core.clipboard_changed(&text_item("newer note")).unwrap();
    core.flush(Duration::from_secs(5)).unwrap();

    // Search clipboard for "5381" -> finds PNG_A in slow phase.
    let hash_a = hex(&content_hash(ClipKind::Image, "", PNG_A, &[]));
    let (q1, b1, rows) = search_until(&core, &rx, "5381", Scope::Clipboard, |r| {
        r.iter().any(|row| row.icon_key.contains(&hash_a))
    });
    assert_eq!(rows.len(), 1);
    assert!(rows[0].icon_key.contains(&hash_a));

    // Row actions include Copy Text (`Pick::ImageText`) and activate returns CopyText without touching.
    assert!(has_copy_text_action(&core, q1, b1, 0));
    let copied = core.activate(q1, b1, 0, Pick::ImageText).unwrap();
    assert_eq!(copied, Action::CopyText("FLASH OCR 5381".to_owned()));

    // Verify clip did not move above "newer note".
    let (_, _, browse) = search_until(&core, &rx, "", Scope::Clipboard, |r| r.len() >= 2);
    assert_eq!(
        browse[0].title, "newer note",
        "Copy Text must not move clip up"
    );

    // Repeat copy of already-read state-2 image does NOT requeue OCR.
    drain_events(&rx);
    core.clipboard_changed(&image_item(PNG_A)).unwrap();
    core.flush(Duration::from_secs(5)).unwrap();
    assert!(
        !drain_events(&rx)
            .iter()
            .any(|e| matches!(e, Got::ImageTextWanted(_))),
        "state-2 clip must not be read again"
    );
}

#[test]
fn empty_text_and_not_read_and_restart_requeue() {
    let scratch = Scratch::new("image-text", "clip-states-restart");
    {
        let (core, rx) = start_core(&scratch, true, false);
        core.setting_set("text_in_images.enabled", "true").unwrap();

        // PNG_A: answered with empty text -> state 2, no FTS row, no Copy Text.
        core.clipboard_changed(&image_item(PNG_A)).unwrap();
        core.flush(Duration::from_secs(5)).unwrap();
        let req_a = next_image_text(&rx);
        assert_eq!(
            core.image_text_recognized(req_a.request_id, ImageTextStatus::Read, "   \n ")
                .unwrap(),
            Action::None
        );
        let (q1, b1, rows) = search_until(&core, &rx, "", Scope::Clipboard, |r| r.len() == 1);
        assert_eq!(rows.len(), 1);
        assert!(!has_copy_text_action(&core, q1, b1, 0));
        assert_eq!(
            core.activate(q1, b1, 0, Pick::ImageText)
                .unwrap_err()
                .kind(),
            ErrorKind::InvalidArgument
        );

        // PNG_B: answered with NotRead -> state 3, never read again.
        core.clipboard_changed(&image_item(PNG_B)).unwrap();
        core.flush(Duration::from_secs(5)).unwrap();
        let req_b = next_image_text(&rx);
        assert_eq!(
            core.image_text_recognized(req_b.request_id, ImageTextStatus::NotRead, "")
                .unwrap(),
            Action::None
        );

        // PNG_C: left unanswered (state 1) across restart.
        core.clipboard_changed(&image_item(PNG_C)).unwrap();
        core.flush(Duration::from_secs(5)).unwrap();
        let _req_c = next_image_text(&rx);
    }

    // Restart: only PNG_C (state 1) is requeued; PNG_A (state 2) and PNG_B (state 3) are not.
    let (core2, rx2) = start_core(&scratch, true, false);
    let requeued = next_image_text(&rx2);
    let hash_c = hex(&content_hash(ClipKind::Image, "", PNG_C, &[]));
    assert_eq!(requeued.purpose, ImageTextPurpose::Clip);
    assert!(requeued.path.contains(&hash_c));
    assert_eq!(
        core2
            .image_text_recognized(requeued.request_id, ImageTextStatus::Read, "restarted")
            .unwrap(),
        Action::None
    );
    drop(core2);
}

#[test]
fn delete_clear_and_deleted_clip_late_answer() {
    let scratch = Scratch::new("image-text", "clip-delete");
    let (core, rx) = start_core(&scratch, true, false);
    core.setting_set("text_in_images.enabled", "true").unwrap();

    core.clipboard_changed(&image_item(PNG_A)).unwrap();
    core.flush(Duration::from_secs(5)).unwrap();
    let req_a = next_image_text(&rx);
    core.image_text_recognized(req_a.request_id, ImageTextStatus::Read, "alpha token")
        .unwrap();
    let hash_a = hex(&content_hash(ClipKind::Image, "", PNG_A, &[]));
    core.clip_delete(&hash_a).unwrap();

    // Deleted clip no longer matches FTS.
    let (_, _, rows) = search_until(&core, &rx, "alpha", Scope::Clipboard, |_| true);
    assert!(!rows.iter().any(|r| r.icon_key.contains(&hash_a)));

    // Delete while OCR is in flight: late answer is ignored cleanly.
    core.clipboard_changed(&image_item(PNG_B)).unwrap();
    core.flush(Duration::from_secs(5)).unwrap();
    let req_b = next_image_text(&rx);
    let hash_b = hex(&content_hash(ClipKind::Image, "", PNG_B, &[]));
    core.clip_delete(&hash_b).unwrap();
    assert_eq!(
        core.image_text_recognized(req_b.request_id, ImageTextStatus::Read, "beta token")
            .unwrap(),
        Action::None
    );

    // Clear all removes image text FTS rows too.
    core.clipboard_changed(&image_item(PNG_C)).unwrap();
    core.flush(Duration::from_secs(5)).unwrap();
    let req_c = next_image_text(&rx);
    core.image_text_recognized(req_c.request_id, ImageTextStatus::Read, "gamma token")
        .unwrap();
    core.clip_clear(ClipClear::All).unwrap();
    let (_, _, rows) = search_until(&core, &rx, "gamma", Scope::Clipboard, |_| true);
    assert_eq!(rows.len(), 0);
}

#[test]
fn screenshots_ocr_search_invalidate_prune_empty_feed_and_uninstall() {
    let scratch = Scratch::new("image-text", "screenshots");
    let p1 = scratch.path().join("shot1.png");
    let p2 = scratch.path().join("shot2.png");
    std::fs::write(&p1, PNG_A).unwrap();
    std::fs::write(&p2, PNG_B).unwrap();
    let s1 = p1.to_string_lossy().into_owned();
    let s2 = p2.to_string_lossy().into_owned();

    let (core, rx) = start_core(&scratch, true, true);
    core.setting_set("text_in_images.enabled", "true").unwrap();

    // Feed 2 screenshots (newest first: s1 @ 2000, s2 @ 1000).
    core.set_screenshots(&[
        ScreenshotInput {
            created_ms: 1000,
            size_bytes: 100,
            path: &s2,
        },
        ScreenshotInput {
            created_ms: 2000,
            size_bytes: 200,
            path: &s1,
        },
    ])
    .unwrap();

    // First request is newest (s1), purpose Screenshot, level Fast.
    let req1 = next_image_text(&rx);
    assert_eq!(req1.purpose, ImageTextPurpose::Screenshot);
    assert_eq!(req1.level, ImageTextLevel::Fast);
    assert_eq!(req1.path, s1);

    // Empty feed drops waiting s2, while in-flight s1 can still store its answer.
    core.set_screenshots(&[]).unwrap();
    core.image_text_recognized(req1.request_id, ImageTextStatus::Read, "FLASH OCR 6624")
        .unwrap();
    assert!(
        !drain_events(&rx)
            .iter()
            .any(|e| matches!(e, Got::ImageTextWanted(_))),
        "s2 must have been dropped by empty feed"
    );

    // Re-feed s1 (unchanged) + s2: s1 uses stored text (not requeued), only s2 is queued.
    core.set_screenshots(&[
        ScreenshotInput {
            created_ms: 2000,
            size_bytes: 200,
            path: &s1,
        },
        ScreenshotInput {
            created_ms: 1000,
            size_bytes: 100,
            path: &s2,
        },
    ])
    .unwrap();
    let req2 = next_image_text(&rx);
    assert_eq!(req2.path, s2);
    core.image_text_recognized(req2.request_id, ImageTextStatus::Read, "second shot")
        .unwrap();

    // Search screenshots by OCR text "6624" -> finds s1!
    let (q1, b1, rows) = search_until(&core, &rx, "6624", Scope::Screenshots, |r| {
        r.iter().any(|row| row.icon_key == s1)
    });
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].icon_key, s1);

    // Row actions include Copy Text and Pick::ImageText returns CopyText.
    assert!(has_copy_text_action(&core, q1, b1, 0));
    assert_eq!(
        core.activate(q1, b1, 0, Pick::ImageText).unwrap(),
        Action::CopyText("FLASH OCR 6624".to_owned())
    );

    // Changed file (size_bytes changed on s1) is invalidated and requeued.
    core.set_screenshots(&[
        ScreenshotInput {
            created_ms: 2000,
            size_bytes: 999,
            path: &s1,
        },
        ScreenshotInput {
            created_ms: 1000,
            size_bytes: 100,
            path: &s2,
        },
    ])
    .unwrap();
    let req_changed = next_image_text(&rx);
    assert_eq!(req_changed.path, s1);
    core.image_text_recognized(
        req_changed.request_id,
        ImageTextStatus::Read,
        "updated 7777",
    )
    .unwrap();
}

#[test]
fn uninstall_drops_screenshot_text_and_other_plugins_refuse_image_text_pick() {
    let scratch = Scratch::new("image-text", "uninstall");
    let p1 = scratch.path().join("shot1.png");
    std::fs::write(&p1, PNG_A).unwrap();
    let s1 = p1.to_string_lossy().into_owned();

    let (core, rx) = start_core(&scratch, true, true);
    core.setting_set("text_in_images.enabled", "true").unwrap();
    core.set_screenshots(&[ScreenshotInput {
        created_ms: 2000,
        size_bytes: 200,
        path: &s1,
    }])
    .unwrap();
    let req1 = next_image_text(&rx);
    core.image_text_recognized(req1.request_id, ImageTextStatus::Read, "before uninstall")
        .unwrap();

    // Uninstall (turn switch off) drops every stored text and waiting request.
    core.setting_set("text_in_images.enabled", "false").unwrap();
    let (q_after, b_after, after_rows) =
        search_until(&core, &rx, "", Scope::Screenshots, |r| !r.is_empty());
    assert_eq!(after_rows.len(), 1);
    assert!(!has_copy_text_action(&core, q_after, b_after, 0));
    assert_eq!(
        core.activate(q_after, b_after, 0, Pick::ImageText)
            .unwrap_err()
            .kind(),
        ErrorKind::InvalidArgument
    );

    // Other plugins refuse Pick::ImageText.
    let (q_cmd, b_cmd, _) = search_until(&core, &rx, "search screenshots", Scope::Root, |r| {
        !r.is_empty()
    });
    assert_eq!(
        core.activate(q_cmd, b_cmd, 0, Pick::ImageText)
            .unwrap_err()
            .kind(),
        ErrorKind::InvalidArgument
    );
}

#[test]
fn nothing_is_wanted_without_the_bit_and_store_entry_is_gated() {
    let scratch = Scratch::new("image-text", "no-bit");
    let (core, rx) = start_core(&scratch, false, true);
    core.setting_set("text_in_images.enabled", "true").unwrap();
    core.clipboard_changed(&image_item(PNG_A)).unwrap();
    core.flush(Duration::from_secs(5)).unwrap();
    assert!(
        !drain_events(&rx)
            .iter()
            .any(|e| matches!(e, Got::ImageTextWanted(_)))
    );

    let without = NativeFeatures::default();
    assert!(
        !listed_native_entries("macos", without)
            .iter()
            .any(|e| e.id == "native.text_in_images")
    );
    let with = NativeFeatures {
        text_in_images: true,
        ..NativeFeatures::default()
    };
    assert!(
        listed_native_entries("macos", with)
            .iter()
            .any(|e| e.id == "native.text_in_images")
    );
    assert!(
        listed_native_entries("windows", with)
            .iter()
            .any(|e| e.id == "native.text_in_images")
    );
}

#[test]
fn off_then_on_requeues_in_flight_clip_and_screenshot_and_ignores_stale_answers() {
    let scratch = Scratch::new("image-text", "off-on-requeue");
    let p1 = scratch.path().join("shot1.png");
    std::fs::write(&p1, PNG_A).unwrap();
    let s1 = p1.to_string_lossy().into_owned();

    let (core, rx) = start_core(&scratch, true, true);
    core.setting_set("text_in_images.enabled", "true").unwrap();

    // Start in-flight clip request, toggle off then on, and re-copy the same image.
    core.clipboard_changed(&image_item(PNG_A)).unwrap();
    core.flush(Duration::from_secs(5)).unwrap();
    let stale_clip = next_image_text(&rx);
    assert_eq!(stale_clip.purpose, ImageTextPurpose::Clip);

    core.setting_set("text_in_images.enabled", "false").unwrap();
    core.setting_set("text_in_images.enabled", "true").unwrap();

    core.clipboard_changed(&image_item(PNG_A)).unwrap();
    core.flush(Duration::from_secs(5)).unwrap();

    // Finishing the stale clip drops its text and posts the fresh queued request.
    assert_eq!(
        core.image_text_recognized(
            stale_clip.request_id,
            ImageTextStatus::Read,
            "stale clip 911"
        )
        .unwrap(),
        Action::None
    );
    let fresh_clip = next_image_text(&rx);
    assert_eq!(fresh_clip.purpose, ImageTextPurpose::Clip);
    assert_ne!(fresh_clip.request_id, stale_clip.request_id);
    assert_eq!(
        core.image_text_recognized(
            fresh_clip.request_id,
            ImageTextStatus::Read,
            "fresh clip 912"
        )
        .unwrap(),
        Action::None
    );

    let (_, _, stale_rows) = search_until(&core, &rx, "911", Scope::Clipboard, |_| true);
    assert_eq!(stale_rows.len(), 0);
    let (_, _, fresh_rows) = search_until(&core, &rx, "912", Scope::Clipboard, |r| !r.is_empty());
    assert_eq!(fresh_rows.len(), 1);

    // Start in-flight screenshot request, toggle off then on, and re-feed the same screenshot.
    let shots = [ScreenshotInput {
        created_ms: 2000,
        size_bytes: 200,
        path: &s1,
    }];
    core.set_screenshots(&shots).unwrap();
    let stale_shot = next_image_text(&rx);
    assert_eq!(stale_shot.purpose, ImageTextPurpose::Screenshot);

    core.setting_set("text_in_images.enabled", "false").unwrap();
    core.setting_set("text_in_images.enabled", "true").unwrap();
    core.set_screenshots(&shots).unwrap();

    assert_eq!(
        core.image_text_recognized(
            stale_shot.request_id,
            ImageTextStatus::Read,
            "stale shot 811"
        )
        .unwrap(),
        Action::None
    );
    let fresh_shot = next_image_text(&rx);
    assert_eq!(fresh_shot.purpose, ImageTextPurpose::Screenshot);
    assert_ne!(fresh_shot.request_id, stale_shot.request_id);
    assert_eq!(
        core.image_text_recognized(
            fresh_shot.request_id,
            ImageTextStatus::Read,
            "fresh shot 812"
        )
        .unwrap(),
        Action::None
    );

    let (_, _, stale_shot_rows) = search_until(&core, &rx, "811", Scope::Screenshots, |_| true);
    assert_eq!(stale_shot_rows.len(), 0);
    let (_, _, fresh_shot_rows) =
        search_until(&core, &rx, "812", Scope::Screenshots, |r| !r.is_empty());
    assert_eq!(fresh_shot_rows.len(), 1);
    assert_eq!(fresh_shot_rows[0].icon_key, s1);
}

fn assert_screenshot_text_cleared(
    plugin: &crate::plugins::screenshots::ScreenshotsPlugin,
    db: &std::path::Path,
    shot_str: &str,
) {
    use crate::plugin::Plugin;

    let mut actions =
        crate::row_actions::ActionsOut::new(crate::row_actions::RowPlace::Search, false);
    plugin.row_actions(shot_str, crate::row_actions::RowPlace::Search, &mut actions);
    assert!(
        !actions.finish().iter().any(|a| a.pick == Pick::ImageText),
        "Copy Text flag must never survive disable"
    );
    let check_reader = flash_store::open_reader(db).unwrap();
    assert!(
        check_reader
            .screenshot_text_metas(&[shot_str])
            .unwrap()
            .is_empty(),
        "screenshot_text must be empty after uninstall clear"
    );
    let mut fts_rows = Vec::new();
    check_reader
        .screenshot_fts_each("\"4242\"*", |_, p| {
            fts_rows.push(p.to_owned());
            true
        })
        .unwrap();
    assert_eq!(
        fts_rows,
        Vec::<String>::new(),
        "screenshot_fts must be empty after uninstall clear"
    );
}

#[test]
fn screenshots_view_lock_and_uninstall_clear_never_leak_post_uninstall_text() {
    use std::sync::Arc;

    use crate::clock::CoreClock;
    use crate::core::db_dir;
    use crate::image_text::{ImageTextLane, ScreenshotAnswer};
    use crate::plugins::screenshots::ScreenshotsPlugin;
    use crate::search::Shared;
    use crate::writer;

    let scratch = Scratch::new("image-text", "concurrent-uninstall");
    let db = db_dir(scratch.path());
    std::fs::create_dir_all(&db).unwrap();
    let opened = flash_store::open(
        &db,
        flash_store::CivilDate {
            year: 2026,
            month: 12,
            day: 6,
        },
    )
    .unwrap();
    let shared = Shared::new();
    let clock = Arc::new(CoreClock::fixed(1_700_000_000_000));
    let (writer_handle, join) = writer::spawn(
        opened.writer,
        Arc::clone(&shared),
        1,
        scratch.path().to_path_buf(),
    )
    .unwrap();
    let lane = ImageTextLane::new(Arc::clone(&shared), false, true);
    let plugin = Arc::new(ScreenshotsPlugin::new(clock, Arc::clone(&shared), true));
    plugin.attach_text_store(db.clone(), writer_handle.clone(), Arc::clone(&lane));

    let shot_path = scratch.path().join("shot.png");
    std::fs::write(&shot_path, PNG_A).unwrap();
    let shot_str = shot_path.to_string_lossy().into_owned();

    for round in 0..20 {
        lane.set_background_enabled(true);
        plugin.set_text_in_images_enabled(true);
        let records = [ScreenshotInput {
            created_ms: 2000 + round,
            size_bytes: 200,
            path: &shot_str,
        }];
        plugin.set(&records).unwrap();

        let lane_gen = lane.background_generation();
        let p_answer = Arc::clone(&plugin);
        let p_set = Arc::clone(&plugin);
        let p_clear = Arc::clone(&plugin);
        let s_answer = shot_str.clone();
        let s_set = shot_str.clone();
        let w_clear = writer_handle.clone();
        let l_clear = Arc::clone(&lane);
        let p_disable = Arc::clone(&plugin);

        std::thread::scope(|scope| {
            scope.spawn(move || {
                p_answer.apply_image_text_answer(ScreenshotAnswer {
                    generation: lane_gen,
                    path: s_answer,
                    size_bytes: 200,
                    created_ms: 2000 + round,
                    status: ImageTextStatus::Read,
                    text: "concurrent secret 4242".to_owned(),
                });
            });
            scope.spawn(move || {
                let _ = p_set.set(&[ScreenshotInput {
                    created_ms: 2000 + round,
                    size_bytes: 200,
                    path: &s_set,
                }]);
            });
            scope.spawn(move || {
                p_clear.clear_view();
            });
            scope.spawn(move || {
                l_clear.set_background_enabled(false);
                p_disable.set_text_in_images_enabled(false);
                w_clear.clear_all_image_text().unwrap();
            });
        });

        assert_screenshot_text_cleared(&plugin, &db, &shot_str);
    }

    plugin.detach_readers();
    writer_handle.stop_at(std::time::Instant::now());
    join.join().unwrap();
}
