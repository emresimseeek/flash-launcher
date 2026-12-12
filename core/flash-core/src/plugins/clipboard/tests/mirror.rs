//! Mirror cap, key/preview limits, start-up load and image row titles/subtitles.

use std::sync::Arc;

use flash_search::fold;
use flash_store::ClipPut;

use super::super::capture::{hash_of, png_size};
use super::super::mirror::{age_of, entry_from_row, files_title, preview};
use super::super::test_support::{
    PNG, T0, disk_put, fixture, id_of, start_in, temp_dir, text_item,
};
use super::super::{ClipItem, ClipKind, KEY_BYTES, MIRROR_CAP, hex, parse_hex};
use crate::abi::Scope;
use crate::clock::CoreClock;
use crate::plugins::PREVIEW_CHARS;
use crate::test_support::records::seed_writer;

#[test]
fn the_mirror_keeps_the_newest_2000() {
    let f = fixture("mirror-cap");
    for i in 0..=MIRROR_CAP {
        f.copy_text(&format!("clip {i}"));
    }
    let view = f.plugin().view_snapshot();
    assert_eq!(view.len(), MIRROR_CAP);
    let oldest = parse_hex(&id_of("clip 0")).unwrap();
    assert!(
        view.slot_of_hash(&oldest).is_none(),
        "the oldest was evicted"
    );
    assert!(
        view.slot_of_hash(&parse_hex(&id_of("clip 1")).unwrap())
            .is_some()
    );
}

#[test]
fn a_long_text_gets_a_4096_byte_key_and_a_200_char_preview() {
    let f = fixture("mirror-key");
    let long = format!("  \n\n  Çağrı   merkezi {}", "word ".repeat(1000));
    f.copy_text(&long);
    let view = f.plugin().view_snapshot();
    let key = view.key_of(&parse_hex(&id_of(&long)).unwrap()).unwrap();
    assert!(key.len() <= KEY_BYTES, "{}", key.len());
    assert!(key.starts_with("cagri merkezi word"));
    assert_eq!(fold(key), key, "fold is idempotent on mirror keys");
    let title = &f.browse()[0];
    assert!(title.starts_with("Çağrı merkezi word"), "{title}");
    assert_eq!(title.chars().count(), PREVIEW_CHARS + 1);
    assert!(title.ends_with('…'));
}

#[test]
fn start_up_loads_the_newest_2000_by_last_use() {
    let dir = temp_dir("mirror-start");
    let extra = 100_i64;
    let total = i64::try_from(MIRROR_CAP).unwrap() + extra;
    {
        let mut w = seed_writer(&dir);
        let puts: Vec<ClipPut> = (0..total)
            .map(|i| disk_put(&format!("disk {i}"), T0 + i))
            .collect();
        w.put_clips(&puts).unwrap();
    }
    let clock = Arc::new(CoreClock::fixed(T0 + 10_000));
    let (core, _rx) = start_in(&dir, &clock);
    let view = core.test_clipboard().unwrap().view_snapshot();
    assert_eq!(view.len(), MIRROR_CAP);
    let newest = hex(&hash_of(
        ClipKind::Text,
        &format!("disk {}", total - 1),
        &[],
        &[],
    ));
    let gone = hash_of(ClipKind::Text, &format!("disk {}", extra - 1), &[], &[]);
    assert_eq!(view.hex_newest_first()[0], newest);
    assert!(view.slot_of_hash(&gone).is_none());
}

#[test]
fn previews_follow_the_rules() {
    let mut out = String::new();
    preview("\n   \n  hello \t  world  \nsecond line", &mut out);
    assert_eq!(out, "hello world");
    preview(" \n\t", &mut out);
    assert_eq!(out, "");
    files_title("/Users/me/Documents/report.pdf", 0, &mut out);
    assert_eq!(out, "report.pdf");
    files_title("C:\\Users\\me\\a.txt", 2, &mut out);
    assert_eq!(out, "a.txt and 2 more");
    files_title("/Users/me/folder/", 0, &mut out);
    assert_eq!(out, "folder");
}

/// A PNG header of `width` x `height`: the signature, then the IHDR chunk's length, type and size.
fn png_of(width: u32, height: u32) -> Vec<u8> {
    let mut png = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13];
    png.extend_from_slice(b"IHDR");
    png.extend_from_slice(&width.to_be_bytes());
    png.extend_from_slice(&height.to_be_bytes());
    png.extend_from_slice(&[8, 6, 0, 0, 0]);
    png
}

#[test]
fn an_image_title_has_its_size() {
    assert_eq!(png_size(&png_of(1280, 720)), (1280, 720));
    assert_eq!(png_size(PNG), (0, 0), "a header cut before the size");
    let mut wrong_type = png_of(10, 10);
    wrong_type[12..16].copy_from_slice(b"IDAT");
    assert_eq!(png_size(&wrong_type), (0, 0));
    let mut wrong_length = png_of(10, 10);
    wrong_length[11] = 12;
    assert_eq!(png_size(&wrong_length), (0, 0));
    assert_eq!(png_size(&png_of(0, 10)), (0, 0));
    let f = fixture("image-size");
    let png = png_of(1280, 720);
    f.copy(&ClipItem {
        kind: ClipKind::Image,
        text: "",
        png: &png,
        ..text_item("")
    });
    f.flush();
    let n = f.search("", Scope::Clipboard, 0);
    let rows = f.block(n).rows;
    assert_eq!(rows[0].title, "Image 1280\u{d7}720", "{rows:?}");
    assert_eq!(rows[0].subtitle, "Just now", "{rows:?}");
}

#[test]
fn an_image_subtitle_is_its_age() {
    const MIN: i64 = 60_000;
    const HOUR: i64 = 60 * MIN;
    const DAY: i64 = 24 * HOUR;
    let now = 10 * DAY;
    let mut out = String::new();
    for (ago, want) in [
        (0, "Just now"),
        (MIN - 1, "Just now"),
        (MIN, "1 min ago"),
        (HOUR - 1, "59 min ago"),
        (HOUR, "1 h ago"),
        (DAY - 1, "23 h ago"),
        (DAY, "Yesterday"),
        (2 * DAY - 1, "Yesterday"),
        (2 * DAY, "2 days ago"),
        (9 * DAY, "9 days ago"),
        (-MIN, "Just now"),
    ] {
        age_of(now, now - ago, &mut out);
        assert_eq!(out, want, "{ago}");
    }
}

#[test]
fn old_image_clips_read_image() {
    let row = flash_store::ClipRow {
        id: 1,
        kind: ClipKind::Image as u8,
        hash: [7; 32],
        formats: 0,
        source_app: String::new(),
        copied_at: T0,
        last_used_at: T0,
        text_head: String::new(),
        head_is_whole: true,
        line_breaks: 0,
        width: 0,
        height: 0,
        pinned: false,
        title: String::new(),
        text_bytes: 0,
        has_image_text: false,
        tags: String::new(),
    };
    assert_eq!(entry_from_row(&row).title, "Image");
    let sized = flash_store::ClipRow {
        width: 640,
        height: 480,
        ..row
    };
    assert_eq!(entry_from_row(&sized).title, "Image 640\u{d7}480");
}
