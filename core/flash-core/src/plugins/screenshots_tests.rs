//! Tests for the screenshots scope, feed, latest resolver, row actions, image sniffing,
//! and `[screenshots]` settings.

use std::fs::{self, File};
use std::io::Write;
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::Receiver;

use flash_plugin_capabilities::sniff::{
    ImageCheckError, ImageFormats, ImageKind, check_image_file, check_image_file_with,
    sniff_image_bytes, sniff_image_bytes_in,
};
use flash_plugin_protocol::limits::COPY_IMAGE_BYTES;

use crate::abi::{Pick, RecordKind, Scope};
use crate::action::Action;
use crate::clock::CoreClock;
use crate::core::{Core, CoreConfig, MAX_FLUSH};
use crate::error::Error;
use crate::plugins::screenshots::{
    MAX_LATEST_TRIES, MAX_SCREENSHOT_BYTES, MAX_SCREENSHOTS, ScreenshotInput,
};
use crate::row_actions::{
    ROW_ACTION_FLAG_NAMES_FRONT_APP, ROW_ACTION_FLAG_TERTIARY, RowActionKind, SHORTCUT_MOD_ALT,
    SHORTCUT_MOD_PRIMARY, SHORTCUT_MOD_SHIFT, ShortcutKey,
};
use crate::search::SearchRequest;
use crate::test_support::block::Row;
use crate::test_support::events::{Got, channel_sink};
use crate::test_support::row_actions::command_records;
use crate::test_support::start::{T0, temp_dir_in};
use crate::test_support::wait::{barrier, wait_for};

const MINUTE_MS: i64 = 60_000;
const HOUR_MS: i64 = 60 * MINUTE_MS;
const DAY_MS: i64 = 24 * HOUR_MS;

fn write_png(path: &Path) {
    let mut f = File::create(path).unwrap();
    f.write_all(b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR").unwrap();
}

fn write_gif(path: &Path) {
    let mut f = File::create(path).unwrap();
    f.write_all(b"GIF89a\x01\x00\x01\x00\x00\x00\x00").unwrap();
}

fn write_jpeg(path: &Path) {
    let mut f = File::create(path).unwrap();
    f.write_all(&[0xFF, 0xD8, 0xFF, 0xE0, 0, 0x10, b'J', b'F'])
        .unwrap();
}

fn write_heic(path: &Path, brand: [u8; 4]) {
    let mut bytes = [0u8; 16];
    bytes[4..8].copy_from_slice(b"ftyp");
    bytes[8..12].copy_from_slice(&brand);
    fs::write(path, bytes).unwrap();
}

fn write_tiff(path: &Path, magic: [u8; 4]) {
    let mut bytes = [0u8; 16];
    bytes[..4].copy_from_slice(&magic);
    fs::write(path, bytes).unwrap();
}

struct Fixture {
    core: Core,
    rx: Receiver<Got>,
    clock: Arc<CoreClock>,
    dir: std::path::PathBuf,
}

fn start(name: &str, screenshots: bool) -> Fixture {
    let dir = temp_dir_in("flash-core-screenshots", name);
    let (sink, rx) = channel_sink();
    let clock = Arc::new(CoreClock::fixed(T0));
    let core = Core::new(CoreConfig {
        data_dir: dir.clone(),
        events: Some(sink),
        clock: Some(Arc::clone(&clock)),
        screenshots,
        tertiary_key: true,
        ..CoreConfig::default()
    })
    .unwrap();
    Fixture {
        core,
        rx,
        clock,
        dir,
    }
}

fn search_screenshots(f: &Fixture, text: &str) -> (u64, u64, Vec<Row>) {
    let q = f
        .core
        .search(&SearchRequest {
            text,
            scope: Scope::Screenshots,
            limit: 0,
            offset: 0,
            plugin: "",
            clip_kinds: 0,
            tag: "",
        })
        .unwrap();
    match wait_for(
        &f.rx,
        |g| matches!(g, Got::Results { query_no, .. } if *query_no == q),
    ) {
        Got::Results {
            query_no,
            block_no,
            rows,
            ..
        } => (query_no, block_no, rows),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_feed_replaces_and_an_empty_feed_clears() {
    let f = start("feed-replace", true);
    let p1 = f.dir.join("one.png");
    let p2 = f.dir.join("two.png");
    let s1 = p1.to_string_lossy().into_owned();
    let s2 = p2.to_string_lossy().into_owned();
    f.core
        .set_screenshots(&[ScreenshotInput {
            created_ms: T0,
            size_bytes: 16,
            path: &s1,
        }])
        .unwrap();
    let (_, _, first) = search_screenshots(&f, "");
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].title, "one");

    f.core
        .set_screenshots(&[ScreenshotInput {
            created_ms: T0 + 10,
            size_bytes: 16,
            path: &s2,
        }])
        .unwrap();
    let (_, _, second) = search_screenshots(&f, "");
    assert_eq!(second.len(), 1);
    assert_eq!(second[0].title, "two");

    f.core.set_screenshots(&[]).unwrap();
    let (_, _, cleared) = search_screenshots(&f, "");
    assert_eq!(cleared.len(), 0);
}

#[test]
fn feed_checks_refuse_and_keep_the_old_list() {
    let f = start("feed-checks", true);
    let kept = f.dir.join("kept.png");
    let kept_str = kept.to_string_lossy().into_owned();
    f.core
        .set_screenshots(&[ScreenshotInput {
            created_ms: T0,
            size_bytes: 16,
            path: &kept_str,
        }])
        .unwrap();

    // 5001 records refused.
    let owned: Vec<String> = (0..=MAX_SCREENSHOTS)
        .map(|i| {
            f.dir
                .join(format!("s-{i}.png"))
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    let too_many: Vec<ScreenshotInput<'_>> = owned
        .iter()
        .enumerate()
        .map(|(i, p)| ScreenshotInput {
            created_ms: i64::try_from(i).unwrap(),
            size_bytes: 1,
            path: p,
        })
        .collect();
    assert!(matches!(
        f.core.set_screenshots(&too_many),
        Err(Error::InvalidArgument { what: "records" })
    ));

    // Relative path, duplicate path, NUL, negative timestamp all refused.
    let rel = ScreenshotInput {
        created_ms: T0,
        size_bytes: 1,
        path: "relative/shot.png",
    };
    assert!(matches!(
        f.core.set_screenshots(&[rel]),
        Err(Error::InvalidArgument {
            what: "record.path"
        })
    ));
    let dup = ScreenshotInput {
        created_ms: T0,
        size_bytes: 1,
        path: &kept_str,
    };
    assert!(matches!(
        f.core.set_screenshots(&[dup, dup]),
        Err(Error::InvalidArgument {
            what: "record.path"
        })
    ));
    let nul_path = format!("{kept_str}\0bad");
    assert!(matches!(
        f.core.set_screenshots(&[ScreenshotInput {
            created_ms: T0,
            size_bytes: 1,
            path: &nul_path,
        }]),
        Err(Error::InvalidArgument {
            what: "record.path"
        })
    ));
    assert!(matches!(
        f.core.set_screenshots(&[ScreenshotInput {
            created_ms: -1,
            size_bytes: 1,
            path: &kept_str,
        }]),
        Err(Error::InvalidArgument {
            what: "record.created_ms"
        })
    ));

    // Old view remains intact after every refused feed.
    let (_, _, rows) = search_screenshots(&f, "");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "kept");
}

#[test]
fn a_feed_posts_results_stale_once() {
    let f = start("feed-stale", true);
    let _ = barrier(&f.core, &f.rx);
    let p = f.dir.join("shot.png");
    let s = p.to_string_lossy().into_owned();
    f.core
        .set_screenshots(&[ScreenshotInput {
            created_ms: T0,
            size_bytes: 16,
            path: &s,
        }])
        .unwrap();
    let events = barrier(&f.core, &f.rx);
    let stale_count = events.iter().filter(|g| matches!(g, Got::Stale)).count();
    assert_eq!(stale_count, 1);

    // An empty feed posts nothing.
    f.core.set_screenshots(&[]).unwrap();
    let empty_events = barrier(&f.core, &f.rx);
    assert!(empty_events.iter().all(|g| !matches!(g, Got::Stale)));
}

#[test]
fn browse_lists_newest_first_with_path_ties() {
    let f = start("browse-order", true);
    let a = f.dir.join("a.png").to_string_lossy().into_owned();
    let b = f.dir.join("b.png").to_string_lossy().into_owned();
    let old = f.dir.join("old.png").to_string_lossy().into_owned();
    let new = f.dir.join("new.png").to_string_lossy().into_owned();
    f.core
        .set_screenshots(&[
            ScreenshotInput {
                created_ms: 100,
                size_bytes: 1,
                path: &old,
            },
            ScreenshotInput {
                created_ms: 200,
                size_bytes: 1,
                path: &b,
            },
            ScreenshotInput {
                created_ms: 200,
                size_bytes: 1,
                path: &a,
            },
            ScreenshotInput {
                created_ms: 300,
                size_bytes: 1,
                path: &new,
            },
        ])
        .unwrap();
    let (_, _, rows) = search_screenshots(&f, "");
    let titles: Vec<&str> = rows.iter().map(|r| r.title.as_str()).collect();
    assert_eq!(titles, vec!["new", "a", "b", "old"]);
}

#[test]
fn a_date_in_the_name_matches() {
    let f = start("date-match", true);
    let p1 = f
        .dir
        .join("Screenshot 2026-11-29 at 14.03.12.png")
        .to_string_lossy()
        .into_owned();
    let p2 = f
        .dir
        .join("Screenshot 2026-10-01 at 09.00.00.png")
        .to_string_lossy()
        .into_owned();
    f.core
        .set_screenshots(&[
            ScreenshotInput {
                created_ms: T0,
                size_bytes: 1,
                path: &p1,
            },
            ScreenshotInput {
                created_ms: T0 - DAY_MS,
                size_bytes: 1,
                path: &p2,
            },
        ])
        .unwrap();
    let (_, _, rows) = search_screenshots(&f, "11-29");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Screenshot 2026-11-29 at 14.03.12");
}

#[test]
fn rows_carry_the_path_as_icon_key_and_the_age_as_subtitle() {
    let f = start("age-subtitle", true);
    let just_now = f.dir.join("now.png").to_string_lossy().into_owned();
    let mins = f.dir.join("mins.png").to_string_lossy().into_owned();
    let hours = f.dir.join("hours.png").to_string_lossy().into_owned();
    let yest = f.dir.join("yest.png").to_string_lossy().into_owned();
    let days = f.dir.join("days.png").to_string_lossy().into_owned();
    f.core
        .set_screenshots(&[
            ScreenshotInput {
                created_ms: T0 - 10_000,
                size_bytes: 1,
                path: &just_now,
            },
            ScreenshotInput {
                created_ms: T0 - 5 * MINUTE_MS,
                size_bytes: 1,
                path: &mins,
            },
            ScreenshotInput {
                created_ms: T0 - 3 * HOUR_MS,
                size_bytes: 1,
                path: &hours,
            },
            ScreenshotInput {
                created_ms: T0 - (DAY_MS + HOUR_MS),
                size_bytes: 1,
                path: &yest,
            },
            ScreenshotInput {
                created_ms: T0 - 4 * DAY_MS,
                size_bytes: 1,
                path: &days,
            },
        ])
        .unwrap();
    let (_, _, rows) = search_screenshots(&f, "");
    assert_eq!(rows.len(), 5);
    assert!(rows.iter().all(|r| r.kind == RecordKind::Screenshot as u16));
    let got: Vec<(&str, &str, &str)> = rows
        .iter()
        .map(|r| (r.title.as_str(), r.subtitle.as_str(), r.icon_key.as_str()))
        .collect();
    assert_eq!(
        got,
        vec![
            ("now", "Just now", just_now.as_str()),
            ("mins", "5 min ago", mins.as_str()),
            ("hours", "3 h ago", hours.as_str()),
            ("yest", "Yesterday", yest.as_str()),
            ("days", "4 days ago", days.as_str()),
        ]
    );
    assert!(rows.iter().all(|r| r.accessory.is_empty()));

    // Advancing the core clock updates ages cleanly on next search.
    f.clock.set_fake(T0 + 2 * DAY_MS);
    let (_, _, later) = search_screenshots(&f, "");
    assert_eq!(later[0].subtitle, "2 days ago");
}

#[test]
fn primary_pastes_and_alternate_copies() {
    let f = start("activate-types", true);
    let png = f.dir.join("a.png");
    let gif = f.dir.join("b.gif");
    let jpeg = f.dir.join("c.jpg");
    let heic = f.dir.join("d.heic");
    let tiff = f.dir.join("e.tiff");
    let bad = f.dir.join("f.png");
    write_png(&png);
    write_gif(&gif);
    write_jpeg(&jpeg);
    write_heic(&heic, *b"heic");
    write_tiff(&tiff, *b"II*\0");
    fs::write(&bad, b"not an image").unwrap();

    let paths: Vec<String> = [&png, &gif, &jpeg, &heic, &tiff, &bad]
        .into_iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    let inputs: Vec<ScreenshotInput<'_>> = paths
        .iter()
        .enumerate()
        .map(|(i, p)| ScreenshotInput {
            created_ms: T0 - i64::try_from(i).unwrap(),
            size_bytes: 16,
            path: p,
        })
        .collect();
    f.core.set_screenshots(&inputs).unwrap();
    let (query_no, block_no, rows) = search_screenshots(&f, "");
    assert_eq!(rows.len(), 6);

    let expected = [
        ("png", &paths[0]),
        ("gif", &paths[1]),
        ("jpeg", &paths[2]),
        ("heic", &paths[3]),
        ("tiff", &paths[4]),
    ];
    for (idx, (tag, p)) in expected.into_iter().enumerate() {
        let want = format!("{tag}\n{p}");
        assert_eq!(
            f.core
                .activate(
                    query_no,
                    block_no,
                    u32::try_from(idx).unwrap(),
                    Pick::Primary
                )
                .unwrap(),
            Action::PasteImage(want.clone())
        );
        assert_eq!(
            f.core
                .activate(
                    query_no,
                    block_no,
                    u32::try_from(idx).unwrap(),
                    Pick::Alternate
                )
                .unwrap(),
            Action::CopyImage(want)
        );
    }

    // Invalid signature row -> INVALID_ARGUMENT; Pick::Action3 -> INVALID_ARGUMENT.
    assert!(matches!(
        f.core.activate(query_no, block_no, 5, Pick::Primary),
        Err(Error::InvalidArgument { what: "screenshot" })
    ));
    assert!(matches!(
        f.core.activate(query_no, block_no, 0, Pick::Action3),
        Err(Error::InvalidArgument { what: "pick" })
    ));
}

#[test]
fn row_actions_cover_expected_kinds_and_shortcuts() {
    let f = start("row-actions", true);
    let png = f.dir.join("a.png");
    write_png(&png);
    let path = png.to_string_lossy().into_owned();
    f.core
        .set_screenshots(&[ScreenshotInput {
            created_ms: T0,
            size_bytes: 16,
            path: &path,
        }])
        .unwrap();
    let (query_no, block_no, rows) = search_screenshots(&f, "");
    assert_eq!(rows.len(), 1);

    let actions = f.core.row_actions(query_no, block_no, 0).unwrap();
    let kinds: Vec<RowActionKind> = actions.iter().map(|a| a.kind).collect();
    if cfg!(target_os = "linux") {
        assert_eq!(
            kinds,
            vec![
                RowActionKind::Activate,
                RowActionKind::Activate,
                RowActionKind::QuickLook,
                RowActionKind::OpenWith,
                RowActionKind::CopyPath,
                RowActionKind::MoveToTrash,
            ]
        );
    } else {
        assert_eq!(
            kinds,
            vec![
                RowActionKind::Activate,
                RowActionKind::Activate,
                RowActionKind::QuickLook,
                RowActionKind::OpenWith,
                RowActionKind::CopyPath,
                RowActionKind::Share,
                RowActionKind::MoveToTrash,
            ]
        );
    }
    assert_ne!(actions[0].flags & ROW_ACTION_FLAG_NAMES_FRONT_APP, 0);
    assert_eq!(actions[0].title_with_app, "Paste to {app}");
    assert_eq!(actions[0].footer_with_app, "Paste to {app}");
    assert_eq!(actions[1].title, "Copy Screenshot");
    assert_eq!(actions[1].footer, "Copy Screenshot");
    assert_eq!(
        actions[1].shortcut.map(|s| (s.key, s.mods)),
        Some((ShortcutKey::Enter, SHORTCUT_MOD_PRIMARY))
    );
    assert_eq!(
        actions[2].shortcut.map(|s| (s.key, s.mods)),
        Some((ShortcutKey::Letter(b'Y'), SHORTCUT_MOD_PRIMARY))
    );
    assert_ne!(actions[3].flags & ROW_ACTION_FLAG_TERTIARY, 0);
    let trash_idx = if cfg!(target_os = "linux") { 5 } else { 6 };
    if cfg!(not(target_os = "windows")) {
        assert_eq!(
            actions[3].shortcut.map(|s| (s.key, s.mods)),
            Some((
                ShortcutKey::Letter(b'O'),
                SHORTCUT_MOD_PRIMARY | SHORTCUT_MOD_ALT
            ))
        );
        assert_eq!(actions[trash_idx].title, "Move to Trash");
    } else {
        assert_eq!(actions[3].shortcut, None);
        assert_eq!(actions[trash_idx].title, "Move to Recycle Bin");
    }
    assert_eq!(
        actions[4].shortcut.map(|s| (s.key, s.mods)),
        Some((
            ShortcutKey::Letter(b'C'),
            SHORTCUT_MOD_PRIMARY | SHORTCUT_MOD_SHIFT
        ))
    );
}

#[test]
fn a_path_gone_from_the_view_is_not_found() {
    let f = start("gone-from-view", true);
    let p1 = f.dir.join("first.png");
    let p2 = f.dir.join("second.png");
    write_png(&p1);
    write_png(&p2);
    let s1 = p1.to_string_lossy().into_owned();
    let s2 = p2.to_string_lossy().into_owned();
    f.core
        .set_screenshots(&[ScreenshotInput {
            created_ms: T0,
            size_bytes: 16,
            path: &s1,
        }])
        .unwrap();
    let (query_no, block_no, _) = search_screenshots(&f, "");
    f.core
        .set_screenshots(&[ScreenshotInput {
            created_ms: T0 + 1,
            size_bytes: 16,
            path: &s2,
        }])
        .unwrap();
    let err = f.core.activate(query_no, block_no, 0, Pick::Primary);
    assert!(matches!(err, Err(Error::NotFound { what: "screenshot" })));
}

#[test]
fn latest_skips_a_non_image_and_stops_after_eight() {
    let f = start("latest-limit", true);
    let bads: Vec<String> = (0..=MAX_LATEST_TRIES)
        .map(|i| {
            let p = f.dir.join(format!("bad-{i}.png"));
            fs::write(&p, b"not image").unwrap();
            p.to_string_lossy().into_owned()
        })
        .collect();
    let ninth_good = f.dir.join("good-old.png");
    write_png(&ninth_good);
    let ninth_str = ninth_good.to_string_lossy().into_owned();

    let mut recs: Vec<ScreenshotInput<'_>> = (0..MAX_LATEST_TRIES)
        .map(|i| ScreenshotInput {
            created_ms: T0 - i64::try_from(i).unwrap(),
            size_bytes: 9,
            path: &bads[i],
        })
        .collect();
    recs.push(ScreenshotInput {
        created_ms: T0 - 100,
        size_bytes: 16,
        path: &ninth_str,
    });
    assert!(matches!(
        f.core.screenshots_latest(&recs, "paste"),
        Err(Error::NotFound { what: "screenshot" })
    ));

    write_png(Path::new(&bads[MAX_LATEST_TRIES - 1]));
    let expected = format!("png\n{}", bads[MAX_LATEST_TRIES - 1]);
    assert_eq!(
        f.core.screenshots_latest(&recs, "paste").unwrap(),
        Action::PasteImage(expected.clone())
    );
    assert_eq!(
        f.core.screenshots_latest(&recs, "copy").unwrap(),
        Action::CopyImage(expected)
    );
}

#[test]
fn latest_with_no_records_is_not_found() {
    let f = start("latest-empty", true);
    assert!(matches!(
        f.core.screenshots_latest(&[], "paste"),
        Err(Error::NotFound { what: "screenshot" })
    ));
}

#[test]
fn latest_refuses_an_unknown_arg() {
    let f = start("latest-bad-arg", true);
    let p = f.dir.join("shot.png");
    write_png(&p);
    let s = p.to_string_lossy().into_owned();
    assert!(matches!(
        f.core.screenshots_latest(
            &[ScreenshotInput {
                created_ms: T0,
                size_bytes: 16,
                path: &s,
            }],
            "open"
        ),
        Err(Error::InvalidArgument { what: "arg" })
    ));
}

#[test]
fn latest_leaves_the_scope_view_unchanged() {
    let f = start("latest-preserves-view", true);
    let scope_shot = f.dir.join("scope.png");
    let newer_shot = f.dir.join("newer.png");
    write_png(&scope_shot);
    write_png(&newer_shot);
    let s1 = scope_shot.to_string_lossy().into_owned();
    let s2 = newer_shot.to_string_lossy().into_owned();
    f.core
        .set_screenshots(&[ScreenshotInput {
            created_ms: T0,
            size_bytes: 16,
            path: &s1,
        }])
        .unwrap();
    let res = f
        .core
        .screenshots_latest(
            &[ScreenshotInput {
                created_ms: T0 + 10,
                size_bytes: 16,
                path: &s2,
            }],
            "copy",
        )
        .unwrap();
    assert_eq!(res, Action::CopyImage(format!("png\n{s2}")));

    let (_, _, rows) = search_screenshots(&f, "");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "scope");
}

#[test]
fn the_signature_check_knows_heic_and_tiff() {
    for brand in [b"heic", b"heix", b"mif1", b"msf1"] {
        let mut bytes = [0u8; 16];
        bytes[4..8].copy_from_slice(b"ftyp");
        bytes[8..12].copy_from_slice(brand);
        assert_eq!(
            sniff_image_bytes_in(&bytes, ImageFormats::ALL),
            Some(ImageKind::Heic)
        );
    }
    assert_eq!(
        sniff_image_bytes_in(b"II*\0\x08\x00\x00\x00", ImageFormats::ALL),
        Some(ImageKind::Tiff)
    );
    assert_eq!(
        sniff_image_bytes_in(b"MM\0*\x00\x00\x00\x08", ImageFormats::ALL),
        Some(ImageKind::Tiff)
    );
    assert_eq!(sniff_image_bytes_in(b"II", ImageFormats::ALL), None);
    assert_eq!(
        sniff_image_bytes_in(b"\x00\x00\x00\x18ftyphei", ImageFormats::ALL),
        None
    );
}

#[test]
fn plugin_rows_still_refuse_heic_and_tiff() {
    let dir = temp_dir_in("flash-core-screenshots", "plugin-refuse");
    let heic = dir.join("shot.heic");
    let tiff = dir.join("shot.tiff");
    write_heic(&heic, *b"heic");
    write_tiff(&tiff, *b"MM\0*");
    assert_eq!(sniff_image_bytes(&fs::read(&heic).unwrap()), None);
    assert_eq!(sniff_image_bytes(&fs::read(&tiff).unwrap()), None);
    assert_eq!(
        check_image_file(&heic, false),
        Err(ImageCheckError::Invalid)
    );
    assert_eq!(
        check_image_file(&tiff, false),
        Err(ImageCheckError::Invalid)
    );
}

#[test]
fn the_screenshot_cap_is_64_mib_and_the_plugin_cap_stays_16() {
    let dir = temp_dir_in("flash-core-screenshots", "cap-diff");
    let p = dir.join("huge.png");
    {
        let mut f = File::create(&p).unwrap();
        f.write_all(b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR").unwrap();
        f.set_len(COPY_IMAGE_BYTES + 1).unwrap();
    }
    assert_eq!(check_image_file(&p, false), Err(ImageCheckError::Invalid));
    assert_eq!(
        check_image_file_with(&p, ImageFormats::ALL, MAX_SCREENSHOT_BYTES, false),
        Ok(ImageKind::Png)
    );

    let f_at_limit = File::options().write(true).open(&p).unwrap();
    f_at_limit.set_len(MAX_SCREENSHOT_BYTES).unwrap();
    assert_eq!(
        check_image_file_with(&p, ImageFormats::ALL, MAX_SCREENSHOT_BYTES, false),
        Ok(ImageKind::Png)
    );

    f_at_limit.set_len(MAX_SCREENSHOT_BYTES + 1).unwrap();
    assert_eq!(
        check_image_file_with(&p, ImageFormats::ALL, MAX_SCREENSHOT_BYTES, false),
        Err(ImageCheckError::Invalid)
    );
}

#[test]
fn screenshot_rows_never_learn() {
    let f = start("never-learn", true);
    let p = f.dir.join("shot.png");
    write_png(&p);
    let s = p.to_string_lossy().into_owned();
    let item_key = format!("screenshots:{s}");
    assert!(matches!(
        f.core.alias_add(&item_key, "ss"),
        Err(Error::InvalidArgument { what: "item_key" })
    ));
    assert!(matches!(
        f.core.hotkey_set(&item_key, "alt+Shift+KeyS"),
        Err(Error::InvalidArgument { what: "item_key" })
    ));
    assert!(matches!(
        f.core.pin_set(&item_key, 0),
        Err(Error::InvalidArgument { what: "item_key" })
    ));

    f.core
        .set_screenshots(&[ScreenshotInput {
            created_ms: T0,
            size_bytes: 16,
            path: &s,
        }])
        .unwrap();
    let before_gen = f.core.ranking_snapshot().generation();
    let (query_no, block_no, _) = search_screenshots(&f, "");
    assert_eq!(
        f.core
            .activate(query_no, block_no, 0, Pick::Primary)
            .unwrap(),
        Action::PasteImage(format!("png\n{s}"))
    );
    f.core.flush(MAX_FLUSH).unwrap();
    assert_eq!(f.core.ranking_snapshot().generation(), before_gen);
    assert!(f.core.ranking_snapshot().frecency_of(&item_key).is_none());
}

#[test]
fn without_the_bit_no_command_and_the_scope_is_refused() {
    let f = start("flag-off", false);
    let block = f.core.command_list().unwrap();
    let records = command_records(&block);
    assert!(
        !records
            .iter()
            .any(|[item_key, ..]| item_key.starts_with("commands:screenshots.")),
        "screenshot commands must stay absent when flag is off"
    );
    assert!(matches!(
        f.core.search(&SearchRequest {
            text: "",
            scope: Scope::Screenshots,
            limit: 0,
            offset: 0,
            plugin: "",
            clip_kinds: 0,
            tag: "",
        }),
        Err(Error::InvalidArgument { what: "scope" })
    ));
    assert!(matches!(
        f.core.scope_shown(Scope::Screenshots),
        Err(Error::InvalidArgument { what: "scope" })
    ));

    // `set_screenshots` and `screenshots_latest` work on every core even without the opt-in flag.
    let p = f.dir.join("shot.png");
    write_png(&p);
    let s = p.to_string_lossy().into_owned();
    f.core.set_screenshots(&[]).unwrap();
    f.core
        .set_screenshots(&[ScreenshotInput {
            created_ms: T0,
            size_bytes: 16,
            path: &s,
        }])
        .unwrap();
    assert!(matches!(
        f.core.screenshots_latest(&[], "paste"),
        Err(Error::NotFound { what: "screenshot" })
    ));
    assert_eq!(
        f.core
            .screenshots_latest(
                &[ScreenshotInput {
                    created_ms: T0,
                    size_bytes: 16,
                    path: &s,
                }],
                "paste",
            )
            .unwrap(),
        Action::PasteImage(format!("png\n{s}"))
    );
}

#[test]
fn folders_setting_refuses_bad_entries() {
    let f = start("folders-setting", true);
    let abs = f.dir.to_string_lossy().into_owned();
    let valid_toml = toml_edit::Value::from(abs.clone()).to_string();
    let initial = format!("[{valid_toml}, \"~/Pictures/Screenshots\"]");
    f.core.setting_set("screenshots.folders", &initial).unwrap();
    assert_eq!(f.core.setting_get("screenshots.folders").unwrap(), initial);

    // 9 entries refused.
    let nine: Vec<String> = (0..9)
        .map(|i| {
            let p = f.dir.join(format!("f{i}")).to_string_lossy().into_owned();
            toml_edit::Value::from(p).to_string()
        })
        .collect();
    let nine_toml = format!("[{}]", nine.join(", "));
    assert!(matches!(
        f.core.setting_set("screenshots.folders", &nine_toml),
        Err(Error::InvalidArgument { what: "value" })
    ));
    assert_eq!(f.core.setting_get("screenshots.folders").unwrap(), initial);

    // Relative entry refused, last good preserved.
    assert!(matches!(
        f.core
            .setting_set("screenshots.folders", "[\"relative/path\"]"),
        Err(Error::InvalidArgument { what: "value" })
    ));
    assert_eq!(f.core.setting_get("screenshots.folders").unwrap(), initial);

    // Duplicate entries (exact and trailing-separator) refused, last good preserved.
    let dup_toml = format!("[{valid_toml}, {valid_toml}]");
    assert!(matches!(
        f.core.setting_set("screenshots.folders", &dup_toml),
        Err(Error::InvalidArgument { what: "value" })
    ));
    let trailing = format!("{abs}{}", std::path::MAIN_SEPARATOR);
    let trailing_toml = toml_edit::Value::from(trailing).to_string();
    let dup_trailing_toml = format!("[{valid_toml}, {trailing_toml}]");
    assert!(matches!(
        f.core
            .setting_set("screenshots.folders", &dup_trailing_toml),
        Err(Error::InvalidArgument { what: "value" })
    ));
    assert!(matches!(
        f.core.setting_set("screenshots.folders", "[\"~\", \"~/\"]"),
        Err(Error::InvalidArgument { what: "value" })
    ));
    assert_eq!(f.core.setting_get("screenshots.folders").unwrap(), initial);

    let bad_config = format!("[screenshots]\nfolders = [{valid_toml}, {valid_toml}]\n");
    assert!(matches!(
        crate::settings::parse(
            &bad_config,
            &[&crate::plugins::screenshots::SCREENSHOTS_SCHEMA]
        ),
        Err(Error::ConfigInvalid { .. })
    ));
}
