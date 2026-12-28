//! Unit and Core integration tests for Pack-16G (Batch 2f):
//! #13 Fast Image Tools (`Scope::ImageTools`, `PluginId::IMAGE_TOOLS`).

use std::fs;
use std::path::Path;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use crate::abi::{Pick, Scope};
use crate::action::Action;
use crate::clock::CoreClock;
use crate::core::{Core, CoreConfig, Event, EventSink};
use crate::error::ErrorKind;
use crate::plugins::file_selection::FileSelectionRecord;
use crate::plugins::image_tools::{
    IMAGE_TOOLS_PROGRAM_PREFIX, ImageFormat, ImageOp, ImageToolJob, compute_output_path,
    is_protected_dir, is_supported_image_extension, is_supported_image_path, parse_image_query,
};
use crate::search::SearchRequest;
use crate::test_support::block::{Row, read_block};
use crate::test_support::start::{T0, temp_dir_in};
use crate::test_support::wait::EVENT_WAIT;

fn pack16g_core(name: &str, home: &Path, enabled: bool) -> (Core, Receiver<Event>) {
    let dir = temp_dir_in("flash-core-pack16g", name);
    fs::create_dir_all(&dir).unwrap();
    let (tx, rx) = mpsc::channel();
    let tx_lock = Mutex::new(tx);
    let sink: EventSink = Arc::new(move |ev| {
        let _ = tx_lock.lock().unwrap().send(ev);
    });
    let core = Core::new(CoreConfig {
        data_dir: dir,
        events: Some(sink),
        clock: Some(Arc::new(CoreClock::fixed(T0))),
        home_dir: Some(home.to_path_buf()),
        file_selection: true,
        pack16_g: enabled,
        ..CoreConfig::default()
    })
    .unwrap();
    (core, rx)
}

fn search_rows(
    core: &Core,
    rx: &Receiver<Event>,
    scope: Scope,
    text: &str,
) -> (u64, u64, Vec<Row>) {
    let q = core
        .search(&SearchRequest {
            text,
            scope,
            limit: 0,
            offset: 0,
            plugin: "",
            clip_kinds: 0,
            tag: "",
        })
        .unwrap();
    let deadline = Instant::now() + EVENT_WAIT;
    while let Ok(ev) = rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
        if let Event::Results(raw) = ev {
            let block = read_block(&raw);
            if block.query_no == q {
                return (block.query_no, block.block_no, block.rows);
            }
        }
    }
    panic!("timed out waiting for block of {scope:?} query {text:?}");
}

#[test]
fn scope_refused_and_command_hidden_when_pack16_g_flag_is_off() {
    let home = temp_dir_in("flash-core-pack16g", "flag_off_home");
    fs::create_dir_all(&home).unwrap();
    let (core, rx) = pack16g_core("flag_off", &home, false);

    let err = core
        .search(&SearchRequest {
            text: "",
            scope: Scope::ImageTools,
            limit: 0,
            offset: 0,
            plugin: "",
            clip_kinds: 0,
            tag: "",
        })
        .unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidArgument);

    let (_q, _b, rows) = search_rows(&core, &rx, Scope::Root, "image tools");
    assert!(!rows.iter().any(|r| r.icon_key == "files.image_tools"));
}

#[test]
fn supported_extensions_and_path_safety_rules() {
    for ext in ["png", "PNG", ".jpg", "jpeg", "webp", "heic", "tiff", "tif"] {
        assert!(is_supported_image_extension(ext), "{ext}");
    }
    for ext in ["pdf", "txt", "svg", "exe", ""] {
        assert!(!is_supported_image_extension(ext), "{ext}");
    }
    assert!(is_supported_image_path(Path::new("/tmp/photo.png")));
    assert!(!is_supported_image_path(Path::new("/tmp/../etc/photo.png")));
    assert!(!is_supported_image_path(Path::new("/tmp/readme.md")));
    assert!(is_protected_dir(Path::new("/System/Library")));
    assert!(is_protected_dir(Path::new("/usr/bin")));
    assert!(is_protected_dir(Path::new("C:\\Windows\\System32")));
    assert!(!is_protected_dir(Path::new("/Users/test/Desktop")));
}

#[test]
fn image_query_parser_handles_all_operations_and_paths() {
    let home = Path::new("/Users/tester");

    let q1 = parse_image_query("resize 1200", Some(home));
    assert_eq!(q1.op, Some(ImageOp::ResizeWidth(1200)));
    assert_eq!(q1.explicit_path, None);

    let q2 = parse_image_query("resize 800x600 ~/Desktop/pic.png", Some(home));
    assert_eq!(
        q2.op,
        Some(ImageOp::ResizeFit {
            width: 800,
            height: 600
        })
    );
    assert_eq!(q2.explicit_path, Some(home.join("Desktop/pic.png")));

    let q3 = parse_image_query("50%", Some(home));
    assert_eq!(q3.op, Some(ImageOp::ResizePercent(50)));

    let q4 = parse_image_query("resize 75%", Some(home));
    assert_eq!(q4.op, Some(ImageOp::ResizePercent(75)));

    let q5 = parse_image_query("compress 80", Some(home));
    assert_eq!(q5.op, Some(ImageOp::Compress(80)));

    let q6 = parse_image_query("to webp", Some(home));
    assert_eq!(q6.op, Some(ImageOp::Convert(ImageFormat::Webp)));

    let q7 = parse_image_query("convert to jpg", Some(home));
    assert_eq!(q7.op, Some(ImageOp::Convert(ImageFormat::Jpg)));

    let q8 = parse_image_query("remove background", Some(home));
    assert_eq!(q8.op, Some(ImageOp::RemoveBackground));

    let q9 = parse_image_query("remove bg", Some(home));
    assert_eq!(q9.op, Some(ImageOp::RemoveBackground));

    // Out-of-range quality or dimensions are rejected cleanly.
    assert_eq!(parse_image_query("compress 0", Some(home)).op, None);
    assert_eq!(parse_image_query("compress 101", Some(home)).op, None);
    assert_eq!(parse_image_query("resize 4", Some(home)).op, None);
    assert_eq!(parse_image_query("resize 999%", Some(home)).op, None);
}

#[test]
fn output_path_is_deterministic_and_avoids_collisions() {
    let dir = temp_dir_in("flash-core-pack16g", "collision_dir");
    fs::create_dir_all(&dir).unwrap();
    let input = dir.join("hero.jpg");
    fs::write(&input, b"fake").unwrap();

    // First resize output -> hero_1200w.jpg
    let out1 = compute_output_path(&input, ImageOp::ResizeWidth(1200), None).unwrap();
    assert_eq!(out1, dir.join("hero_1200w.jpg"));

    // Simulate existing file -> increments to hero_1200w_2.jpg
    fs::write(&out1, b"existing").unwrap();
    let out2 = compute_output_path(&input, ImageOp::ResizeWidth(1200), None).unwrap();
    assert_eq!(out2, dir.join("hero_1200w_2.jpg"));

    // Remove background always outputs transparent PNG with _nobg suffix.
    let nobg = compute_output_path(&input, ImageOp::RemoveBackground, None).unwrap();
    assert_eq!(nobg, dir.join("hero_nobg.png"));

    // Convert same format never overwrites input: hero.jpg -> hero_2.jpg.
    let same_fmt = compute_output_path(&input, ImageOp::Convert(ImageFormat::Jpg), None).unwrap();
    assert_eq!(same_fmt, dir.join("hero_2.jpg"));

    // Convert to WebP: hero.jpg -> hero.webp.
    let webp = compute_output_path(&input, ImageOp::Convert(ImageFormat::Webp), None).unwrap();
    assert_eq!(webp, dir.join("hero.webp"));

    // Protected system folder is refused.
    assert_eq!(
        compute_output_path(
            Path::new("/System/photo.png"),
            ImageOp::RemoveBackground,
            None
        ),
        None
    );
}

#[test]
fn image_tools_scope_resolves_selection_and_emits_structured_program_job() {
    let home = temp_dir_in("flash-core-pack16g", "scope_home");
    let pics = home.join("Pictures");
    fs::create_dir_all(&pics).unwrap();
    let p1 = pics.join("banner.png");
    let p2 = pics.join("avatar.jpg");
    let doc = pics.join("notes.txt");
    fs::write(&p1, b"png").unwrap();
    fs::write(&p2, b"jpg").unwrap();
    fs::write(&doc, b"txt").unwrap();

    let (core, rx) = pack16g_core("scope_e2e", &home, true);

    // Empty state before any selection or clipboard image.
    let (_q0, _b0, empty_rows) = search_rows(&core, &rx, Scope::ImageTools, "");
    assert_eq!(empty_rows.len(), 1);
    assert_eq!(empty_rows[0].title, "No Image Selected");

    // Feed Finder selection containing 2 images + 1 non-image file (non-image must be skipped).
    core.set_file_selection(vec![
        FileSelectionRecord {
            path: p1.to_string_lossy().into_owned(),
            flags: 0,
        },
        FileSelectionRecord {
            path: doc.to_string_lossy().into_owned(),
            flags: 0,
        },
        FileSelectionRecord {
            path: p2.to_string_lossy().into_owned(),
            flags: 0,
        },
    ])
    .unwrap();

    // Empty query lists default presets targeting the 2 images (Linux omits Remove Background).
    let (_q1, _b1, presets) = search_rows(&core, &rx, Scope::ImageTools, "");
    if cfg!(target_os = "linux") {
        assert_eq!(presets.len(), 6);
        assert_eq!(presets[0].title, "Resize to 1200px wide (2 images)");
        assert_eq!(presets[0].accessory, "1200px");
    } else {
        assert_eq!(presets.len(), 7);
        assert_eq!(presets[0].title, "Remove Background (2 images)");
        assert_eq!(presets[0].accessory, "PNG");
    }

    // Specific command query: resize 800x600.
    let (q2, b2, rows2) = search_rows(&core, &rx, Scope::ImageTools, "resize 800x600");
    assert_eq!(rows2.len(), 1);
    assert_eq!(rows2[0].title, "Resize to 800x600 (2 images)");
    assert_eq!(rows2[0].accessory, "800x600");

    // Primary returns Action::RunProgram("image_tools:<json>").
    let act = core.activate(q2, b2, 0, Pick::Primary).unwrap();
    let Action::RunProgram(payload) = act else {
        panic!("expected RunProgram, got {act:?}");
    };
    let json = payload
        .strip_prefix(IMAGE_TOOLS_PROGRAM_PREFIX)
        .expect("payload must start with image_tools:");
    let job: ImageToolJob = serde_json::from_str(json).unwrap();
    assert_eq!(job.op, "resize");
    assert_eq!(job.width, Some(800));
    assert_eq!(job.height, Some(600));
    assert_eq!(job.items.len(), 2);
    assert_eq!(
        Path::new(&job.items[0].output),
        pics.join("banner_800x600.png")
    );
    assert_eq!(
        Path::new(&job.items[1].output),
        pics.join("avatar_800x600.jpg")
    );

    // Alternate copies the first deterministic output path.
    let alt = core.activate(q2, b2, 0, Pick::Alternate).unwrap();
    assert_eq!(
        alt,
        Action::CopyText(
            pics.join("banner_800x600.png")
                .to_string_lossy()
                .into_owned()
        )
    );

    // Explicit path in query overrides Finder selection.
    let query = format!("remove background {}", p1.to_string_lossy());
    let (q3, b3, rows3) = search_rows(&core, &rx, Scope::ImageTools, &query);
    assert_eq!(rows3.len(), 1);
    assert_eq!(rows3[0].title, "Remove Background");
    let Action::RunProgram(bg_payload) = core.activate(q3, b3, 0, Pick::Primary).unwrap() else {
        panic!("expected RunProgram for remove background");
    };
    let bg_job: ImageToolJob =
        serde_json::from_str(bg_payload.strip_prefix(IMAGE_TOOLS_PROGRAM_PREFIX).unwrap()).unwrap();
    assert_eq!(bg_job.op, "remove_bg");
    assert_eq!(bg_job.format.as_deref(), Some("png"));
    assert_eq!(bg_job.items.len(), 1);
    assert_eq!(
        Path::new(&bg_job.items[0].output),
        pics.join("banner_nobg.png")
    );
}
