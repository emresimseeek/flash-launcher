//! Tests for snippet placeholders, date formatting, modifiers, clipboard lookup, template echo,
//! picks, and privacy logging.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::Receiver;
use std::time::Duration;

use flash_search::Key;

use super::date::{DateWords, MAX_DATE_WORDS_BYTES};
use super::template::{
    MAX_CLIPBOARD_OFFSET, MAX_CURSOR_TAIL_SCALARS, MAX_PLACEHOLDER_BYTES, MAX_RENDERED_BYTES,
    RenderDeps, SNIPPET_RENDER_FLAG_CLIPBOARD_UNRECORDED, SnippetRenderRequest,
    has_valid_placeholder, render_template,
};
use crate::abi::{ExpandMode, Pick};
use crate::action::Action;
use crate::clock::CoreClock;
use crate::core::{Core, CoreConfig, KeyDecision};
use crate::devtools::random::RandomStream;
use crate::devtools::random::tests::TEST_KEY;
use crate::devtools::url::encode_url;
use crate::error::ErrorKind;
use crate::plugins::clipboard::{ClipItem, ClipKind};
use crate::plugins::text::transforms::{lower, trim_whitespace, upper};
use crate::test_support::events::{Got, channel_sink};
use crate::test_support::query::search;
use crate::test_support::start::temp_dir;

/// Fixed instant 2100-01-01T00:00:00Z in Unix milliseconds.
const Y2100_MS: i64 = 4_102_444_800_000;
/// 2026-11-29T18:45:09.345Z in Unix milliseconds (Sunday, day 333).
const SAMPLE_MS: i64 = 1_795_977_909_345;

fn template_core(name: &str, now_ms: i64) -> (Core, Receiver<Got>, PathBuf) {
    let dir = temp_dir(name);
    let (events, rx) = channel_sink();
    let cfg = CoreConfig {
        data_dir: dir.clone(),
        events: Some(events),
        clock: Some(Arc::new(CoreClock::fixed(now_ms))),
        snippet_templates: true,
        random_key: Some(TEST_KEY),
        ..CoreConfig::default()
    };
    let core = Core::new(cfg).unwrap();
    (core, rx, dir)
}

fn turkish_words() -> String {
    let lines = [
        "d MMM y",
        "HH:mm",
        "d MMM y HH:mm",
        "Ocak",
        "Şubat",
        "Mart",
        "Nisan",
        "Mayıs",
        "Haziran",
        "Temmuz",
        "Ağustos",
        "Eylül",
        "Ekim",
        "Kasım",
        "Aralık",
        "Oca",
        "Şub",
        "Mar",
        "Nis",
        "May",
        "Haz",
        "Tem",
        "Ağu",
        "Eyl",
        "Eki",
        "Kas",
        "Ara",
        "Ocak",
        "Şubat",
        "Mart",
        "Nisan",
        "Mayıs",
        "Haziran",
        "Temmuz",
        "Ağustos",
        "Eylül",
        "Ekim",
        "Kasım",
        "Aralık",
        "Oca",
        "Şub",
        "Mar",
        "Nis",
        "May",
        "Haz",
        "Tem",
        "Ağu",
        "Eyl",
        "Eki",
        "Kas",
        "Ara",
        "Pazar",
        "Pazartesi",
        "Salı",
        "Çarşamba",
        "Perşembe",
        "Cuma",
        "Cumartesi",
        "Paz",
        "Pzt",
        "Sal",
        "Çar",
        "Per",
        "Cum",
        "Cmt",
        "ÖÖ",
        "ÖS",
    ];
    lines.join("\n")
}

fn type_str(core: &Core, s: &str) -> Vec<KeyDecision> {
    s.chars()
        .map(|c| core.key_typed(Key::Char(c)).unwrap())
        .filter(|d| *d != KeyDecision::None)
        .collect()
}

fn push_text_clip(core: &Core, text: &str) {
    let item = ClipItem {
        kind: ClipKind::Text,
        text,
        html: &[],
        rtf: &[],
        png: &[],
        paths: &[],
        source_app: "com.example.App",
    };
    core.clipboard_changed(&item).unwrap();
}

#[test]
fn every_name_option_and_modifier_parses() {
    let (core, _rx, _dir) = template_core("tpl-parse", Y2100_MS);
    core.snippet_add("Sig", ";sig", "Best regards").unwrap();
    push_text_clip(&core, "  hello world  ");
    core.flush(Duration::from_secs(5)).unwrap();

    let req = SnippetRenderRequest::default();
    let r = core
        .snippet_render(
            "{date format=\"yyyy-MM-dd\" offset=\"+1d\"}|{time}|{datetime}|{day}|{clipboard offset=0 | trim | uppercase}|{uuid | lowercase}|{snippet name=\"Sig\" | percent-encode}|{snippet name=\"Sig\" | json-stringify | raw}{cursor}",
            &req,
        )
        .unwrap();
    assert!(
        r.text
            .starts_with("2100-01-02|00:00|1 Jan 2100 00:00|Friday|HELLO WORLD|")
    );
    assert!(r.text.contains("|Best%20regards|\"Best regards\""));
    assert_eq!(r.cursor_at as usize, r.text.len());
}

#[test]
fn invalid_placeholders_stay_as_typed() {
    let (core, _rx, _dir) = template_core("tpl-invalid", Y2100_MS);
    let cases = [
        "{dat}",
        "{date foo=bar}",
        "{date format=\"yyyy\" format=\"MM\"}",
        "{date format=\"yyyy-QQ\"}",
        "{date locale=\"fr-FR\"}",
        "{date offset=\"+1x\"}",
        "{date offset=\"+1234567d\"}",
        "{clipboard offset=100}",
        "{clipboard offset=-1}",
        "{clipboard offset=abc}",
        "{cursor | uppercase}",
        "{cursor offset=1}",
        "{uuid format=x}",
        "{snippet}",
        "{snippet name=\"Missing\"}",
        "{date | unknown}",
        "{date |}",
        "{date }",
        "{selection}",
        "{calculator}",
        "{argument name=\"x\"}",
        "{browser-tab:bogus}",
        "{browser-tab format=\"html\"}",
        "if (x) { return { a: 1 }; }",
    ];
    let req = SnippetRenderRequest::default();
    for case in cases {
        let r = core.snippet_render(case, &req).unwrap();
        assert_eq!(r.text, case, "case should stay literal: {case}");
    }
}

#[test]
fn a_lone_brace_and_a_double_brace() {
    let (core, _rx, _dir) = template_core("tpl-braces", Y2100_MS);
    let req = SnippetRenderRequest::default();
    assert_eq!(core.snippet_render("{", &req).unwrap().text, "{");
    assert_eq!(core.snippet_render("}", &req).unwrap().text, "}");
    assert_eq!(
        core.snippet_render("{{date}}", &req).unwrap().text,
        "{1 Jan 2100}"
    );
    assert_eq!(
        core.snippet_render("{not valid {date}", &req).unwrap().text,
        "{not valid 1 Jan 2100"
    );
}

#[test]
fn a_candidate_longer_than_512_bytes_is_text() {
    let padding = "a".repeat(MAX_PLACEHOLDER_BYTES);
    let text = format!("{{date format=\"{padding}\"}}");
    assert!(!has_valid_placeholder(&text, |_| false));
}

#[test]
fn default_shapes_with_built_in_words() {
    let (core, _rx, _dir) = template_core("tpl-defaults", SAMPLE_MS);
    let req = SnippetRenderRequest::default();
    let r = core
        .snippet_render("{date} / {time} / {datetime} / {day}", &req)
        .unwrap();
    assert_eq!(r.text, "29 Nov 2026 / 18:45 / 29 Nov 2026 18:45 / Sunday");
}

#[test]
fn each_pattern_letter_and_width() {
    let (core, _rx, _dir) = template_core("tpl-letters", SAMPLE_MS);
    let req = SnippetRenderRequest {
        flags: 0,
        utc_offset_s: 3 * 3600, // +03:00 -> 21:45:09.345 on 2026-11-29 (Sunday, day 333)
        date_words: "",
        argument_values: None,
    };
    let cases = [
        ("y", "2026"),
        ("yy", "26"),
        ("yyyy", "2026"),
        ("yyyyy", "02026"),
        ("M", "11"),
        ("MM", "11"),
        ("MMM", "Nov"),
        ("MMMM", "November"),
        ("L", "11"),
        ("LL", "11"),
        ("LLL", "Nov"),
        ("LLLL", "November"),
        ("d", "29"),
        ("dd", "29"),
        ("D", "333"),
        ("DD", "333"),
        ("DDD", "333"),
        ("E", "Sun"),
        ("EEE", "Sun"),
        ("EEEE", "Sunday"),
        ("a", "PM"),
        ("aaa", "PM"),
        ("h", "9"),
        ("hh", "09"),
        ("H", "21"),
        ("HH", "21"),
        ("K", "9"),
        ("KK", "09"),
        ("k", "21"),
        ("kk", "21"),
        ("m", "45"),
        ("mm", "45"),
        ("s", "9"),
        ("ss", "09"),
        ("S", "3"),
        ("SS", "34"),
        ("SSS", "345"),
        ("Z", "+0300"),
        ("ZZZ", "+0300"),
        ("ZZZZZ", "+03:00"),
    ];
    for (pat, expected) in cases {
        let input = format!("{{date format=\"{pat}\"}}");
        let got = core.snippet_render(&input, &req).unwrap().text;
        assert_eq!(got, expected, "pattern {pat}");
    }
    // Midnight (00:00:00Z) tests h=12, H=0, K=0, k=24, ZZZZZ=Z.
    let (core_mid, _rx2, _dir2) = template_core("tpl-mid", Y2100_MS);
    let req_utc = SnippetRenderRequest::default();
    let got = core_mid
        .snippet_render("{date format=\"h H K k a Z ZZZZZ\"}", &req_utc)
        .unwrap()
        .text;
    assert_eq!(got, "12 0 0 24 AM +0000 Z");
}

#[test]
fn quoted_text_and_doubled_quotes() {
    let (core, _rx, _dir) = template_core("tpl-quotes", Y2100_MS);
    let req = SnippetRenderRequest::default();
    let r = core
        .snippet_render("{date format=\"yyyy 'at' HH:mm 'o''clock' ''\"}", &req)
        .unwrap();
    assert_eq!(r.text, "2100 at 00:00 o'clock '");
    // Unclosed quote is invalid -> literal.
    let bad = "{date format=\"yyyy 'unclosed\"}";
    assert_eq!(core.snippet_render(bad, &req).unwrap().text, bad);
}

#[test]
fn unsupported_letters_make_the_placeholder_literal() {
    let (core, _rx, _dir) = template_core("tpl-bad-letters", Y2100_MS);
    let req = SnippetRenderRequest::default();
    for pat in [
        "Y", "w", "Q", "G", "e", "c", "b", "B", "x", "X", "ZZZZ", "MMMMM", "EEEEE", "ddd", "DDDD",
        "aaaa", "hhh", "SSSS",
    ] {
        let input = format!("{{date format=\"{pat}\"}}");
        assert_eq!(core.snippet_render(&input, &req).unwrap().text, input);
    }
}

#[test]
fn offsets_sum_per_unit_and_clamp_the_day() {
    // 2024-01-31T10:00:00Z (2024 is leap year)
    let jan31_2024_ms = 1_706_695_200_000;
    let (core, _rx, _dir) = template_core("tpl-clamp", jan31_2024_ms);
    let req = SnippetRenderRequest::default();
    assert_eq!(
        core.snippet_render("{date format=\"yyyy-MM-dd\" offset=\"+1M\"}", &req)
            .unwrap()
            .text,
        "2024-02-29"
    );
    assert_eq!(
        core.snippet_render("{date format=\"yyyy-MM-dd\" offset=\"+1M +1y\"}", &req)
            .unwrap()
            .text,
        "2025-02-28"
    );
    assert_eq!(
        core.snippet_render(
            "{date format=\"yyyy-MM-dd HH:mm\" offset=\"+1d +2d -3h +15m\"}",
            &req
        )
        .unwrap()
        .text,
        "2024-02-03 07:15"
    );
}

#[test]
fn negative_offsets_cross_the_year() {
    let (core, _rx, _dir) = template_core("tpl-neg-off", Y2100_MS);
    let req = SnippetRenderRequest::default();
    assert_eq!(
        core.snippet_render("{date format=\"yyyy-MM-dd HH:mm\" offset=\"-1m\"}", &req)
            .unwrap()
            .text,
        "2099-12-31 23:59"
    );
    assert_eq!(
        core.snippet_render("{date format=\"yyyy-MM-dd\" offset=\"-1y -2M\"}", &req)
            .unwrap()
            .text,
        "2098-11-01"
    );
}

#[test]
fn utc_offset_moves_the_wall_clock() {
    let (core, _rx, _dir) = template_core("tpl-utc-off", Y2100_MS);
    let minus12 = SnippetRenderRequest {
        flags: 0,
        utc_offset_s: -12 * 3600,
        date_words: "",
        argument_values: None,
    };
    assert_eq!(
        core.snippet_render("{date format=\"yyyy-MM-dd HH:mm ZZZZZ\"}", &minus12)
            .unwrap()
            .text,
        "2099-12-31 12:00 -12:00"
    );
    let plus14 = SnippetRenderRequest {
        flags: 0,
        utc_offset_s: 14 * 3600,
        date_words: "",
        argument_values: None,
    };
    assert_eq!(
        core.snippet_render("{date format=\"yyyy-MM-dd HH:mm ZZZZZ\"}", &plus14)
            .unwrap()
            .text,
        "2100-01-01 14:00 +14:00"
    );
}

#[test]
fn years_outside_1_to_9999_are_literal() {
    let (core, _rx, _dir) = template_core("tpl-year-bounds", Y2100_MS);
    let req = SnippetRenderRequest::default();
    let too_high = "{date offset=\"+8000y\"}";
    assert_eq!(core.snippet_render(too_high, &req).unwrap().text, too_high);
    let too_low = "{date offset=\"-2100y\"}";
    assert_eq!(core.snippet_render(too_low, &req).unwrap().text, too_low);
}

#[test]
fn words_replace_names_and_patterns() {
    let (core, _rx, _dir) = template_core("tpl-tr-words", SAMPLE_MS);
    let words = turkish_words();
    let req = SnippetRenderRequest {
        flags: 0,
        utc_offset_s: 0,
        date_words: &words,
        argument_values: None,
    };
    let r = core
        .snippet_render("{date} / {day} / {date format=\"MMMM LLLL a\"}", &req)
        .unwrap();
    assert_eq!(r.text, "29 Kas 2026 / Pazar / Kasım Kasım ÖS");
}

#[test]
fn bad_words_are_refused() {
    assert_eq!(
        DateWords::parse("only\ntwo").unwrap_err().kind(),
        ErrorKind::InvalidArgument
    );
    let mut lines: Vec<String> = turkish_words().lines().map(str::to_owned).collect();
    // Trailing LF produces 68 lines.
    assert_eq!(
        DateWords::parse(&format!("{}\n", turkish_words()))
            .unwrap_err()
            .kind(),
        ErrorKind::InvalidArgument
    );
    // Empty line.
    lines[3] = String::new();
    assert_eq!(
        DateWords::parse(&lines.join("\n")).unwrap_err().kind(),
        ErrorKind::InvalidArgument
    );
    // Control char.
    lines[3] = "Oc\x07ak".to_owned();
    assert_eq!(
        DateWords::parse(&lines.join("\n")).unwrap_err().kind(),
        ErrorKind::InvalidArgument
    );
    // Unsupported pattern letter.
    lines[3] = "Ocak".to_owned();
    lines[0] = "yyyy-QQ".to_owned();
    assert_eq!(
        DateWords::parse(&lines.join("\n")).unwrap_err().kind(),
        ErrorKind::InvalidArgument
    );
    // Over 16 KiB.
    let huge = "a".repeat(MAX_DATE_WORDS_BYTES + 1);
    assert_eq!(
        DateWords::parse(&huge).unwrap_err().kind(),
        ErrorKind::InvalidArgument
    );
}

#[test]
fn clipboard_reads_the_newest_text_entry() {
    let (core, _rx, _dir) = template_core("tpl-clip-newest", Y2100_MS);
    push_text_clip(&core, "first");
    push_text_clip(&core, "second");
    core.flush(Duration::from_secs(5)).unwrap();
    let req = SnippetRenderRequest::default();
    assert_eq!(
        core.snippet_render("{clipboard}", &req).unwrap().text,
        "second"
    );
}

#[test]
fn images_are_skipped_and_files_give_their_paths() {
    let (core, _rx, _dir) = template_core("tpl-clip-kinds", Y2100_MS);
    push_text_clip(&core, "oldest-text");
    let files_item = ClipItem {
        kind: ClipKind::Files,
        text: "",
        html: &[],
        rtf: &[],
        png: &[],
        paths: &["/tmp/a.txt", "/tmp/b.txt"],
        source_app: "com.example.App",
    };
    core.clipboard_changed(&files_item).unwrap();
    // Minimal 1x1 valid PNG header + IHDR bytes for ClipKind::Image.
    let png = [
        0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, b'I', b'H', b'D',
        b'R', 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90,
        0x77, 0x53, 0xDE,
    ];
    let img_item = ClipItem {
        kind: ClipKind::Image,
        text: "",
        html: &[],
        rtf: &[],
        png: &png,
        paths: &[],
        source_app: "com.example.App",
    };
    core.clipboard_changed(&img_item).unwrap();
    core.flush(Duration::from_secs(5)).unwrap();

    let req = SnippetRenderRequest::default();
    assert_eq!(
        core.snippet_render("{clipboard} | {clipboard offset=1}", &req)
            .unwrap()
            .text,
        "/tmp/a.txt\n/tmp/b.txt | oldest-text"
    );
}

#[test]
fn offsets_count_back_and_stop_at_99() {
    let (core, _rx, _dir) = template_core("tpl-clip-off", Y2100_MS);
    for i in 0..=MAX_CLIPBOARD_OFFSET {
        push_text_clip(&core, &format!("clip-{i}"));
    }
    core.flush(Duration::from_secs(5)).unwrap();
    let req = SnippetRenderRequest::default();
    assert_eq!(
        core.snippet_render("{clipboard offset=0}/{clipboard offset=99}", &req)
            .unwrap()
            .text,
        "clip-99/clip-0"
    );
    assert_eq!(
        core.snippet_render("{clipboard offset=100}", &req)
            .unwrap()
            .text,
        "{clipboard offset=100}"
    );
}

#[test]
fn unrecorded_empties_offset_zero_and_shifts_the_rest() {
    let (core, _rx, _dir) = template_core("tpl-clip-unrec", Y2100_MS);
    push_text_clip(&core, "older");
    push_text_clip(&core, "newer");
    core.flush(Duration::from_secs(5)).unwrap();
    let req = SnippetRenderRequest {
        flags: SNIPPET_RENDER_FLAG_CLIPBOARD_UNRECORDED,
        utc_offset_s: 0,
        date_words: "",
        argument_values: None,
    };
    assert_eq!(
        core.snippet_render(
            "[{clipboard}][{clipboard offset=1}][{clipboard offset=2}]",
            &req
        )
        .unwrap()
        .text,
        "[][newer][older]"
    );
}

#[test]
fn a_missing_entry_renders_empty() {
    let (core, _rx, _dir) = template_core("tpl-clip-empty", Y2100_MS);
    let req = SnippetRenderRequest::default();
    assert_eq!(
        core.snippet_render("a{clipboard}b", &req).unwrap().text,
        "ab"
    );
}

#[test]
fn a_queued_clip_is_written_first() {
    let (core, _rx, _dir) = template_core("tpl-clip-queued", Y2100_MS);
    push_text_clip(&core, "queued-value");
    // No explicit flush: render must flush through the clipboard read path.
    let req = SnippetRenderRequest::default();
    assert_eq!(
        core.snippet_render("{clipboard}", &req).unwrap().text,
        "queued-value"
    );
}

#[test]
fn each_offset_is_read_once() {
    let reads = AtomicUsize::new(0);
    let random = RandomStream::new(TEST_KEY);
    let read_clip = |offset: usize| {
        reads.fetch_add(1, Ordering::Relaxed);
        Ok(Some(format!("c{offset}")))
    };
    let lookup = |_name: &str| None;
    let read_tab = |_field: super::template::BrowserTabField| Ok(None);
    let deps = RenderDeps {
        now_ms: Y2100_MS,
        paste_threshold: 100,
        random: &random,
        read_clip: &read_clip,
        lookup_snippet: &lookup,
        read_browser_tab: &read_tab,
    };
    let req = SnippetRenderRequest::default();
    let r = render_template(
        "{clipboard}-{clipboard offset=0}-{clipboard offset=1}-{clipboard offset=1}",
        &req,
        &deps,
    )
    .unwrap();
    assert_eq!(r.text, "c0-c0-c1-c1");
    assert_eq!(reads.load(Ordering::Relaxed), 2);
}

#[test]
fn the_first_cursor_wins_and_the_rest_go() {
    let (core, _rx, _dir) = template_core("tpl-cursor-first", Y2100_MS);
    let req = SnippetRenderRequest::default();
    let r = core.snippet_render("a{cursor}b{cursor}c", &req).unwrap();
    assert_eq!(r.text, "abc");
    assert_eq!(r.cursor_at, 1);
}

#[test]
fn cursor_at_is_a_byte_offset() {
    let (core, _rx, _dir) = template_core("tpl-cursor-utf8", Y2100_MS);
    let req = SnippetRenderRequest::default();
    let r = core.snippet_render("Ayşe {cursor}!", &req).unwrap();
    assert_eq!(r.text, "Ayşe !");
    assert_eq!(r.cursor_at as usize, "Ayşe ".len());
}

#[test]
fn a_long_tail_keeps_the_caret_at_the_end() {
    let (core, _rx, _dir) = template_core("tpl-cursor-cap", Y2100_MS);
    let req = SnippetRenderRequest::default();
    let exact = format!("x{{cursor}}{}", "a".repeat(MAX_CURSOR_TAIL_SCALARS));
    let r_exact = core.snippet_render(&exact, &req).unwrap();
    assert_eq!(r_exact.cursor_at, 1);

    let over = format!("x{{cursor}}{}", "a".repeat(MAX_CURSOR_TAIL_SCALARS + 1));
    let r_over = core.snippet_render(&over, &req).unwrap();
    assert_eq!(r_over.cursor_at as usize, r_over.text.len());
}

#[test]
fn an_inserted_snippet_loses_its_cursor() {
    let (core, _rx, _dir) = template_core("tpl-snip-cursor", Y2100_MS);
    core.snippet_add("Inner", ";in", "hi {cursor}there")
        .unwrap();
    let req = SnippetRenderRequest::default();
    let r = core
        .snippet_render("A {snippet name=\"Inner\"} B", &req)
        .unwrap();
    assert_eq!(r.text, "A hi there B");
    assert_eq!(r.cursor_at as usize, r.text.len());
}

#[test]
fn uuids_are_version_4_upper_case_and_distinct() {
    let (core, _rx, _dir) = template_core("tpl-uuid-v4", Y2100_MS);
    let req = SnippetRenderRequest::default();
    let r = core.snippet_render("{uuid},{uuid}", &req).unwrap();
    let (a, b) = r.text.split_once(',').unwrap();
    assert_ne!(a, b);
    for u in [a, b] {
        assert_eq!(u.len(), 36);
        let bytes = u.as_bytes();
        assert_eq!(bytes[14], b'4');
        assert!(matches!(bytes[19], b'8' | b'9' | b'A' | b'B'));
        assert!(
            u.bytes()
                .all(|c| c == b'-' || c.is_ascii_digit() || (b'A'..=b'F').contains(&c))
        );
    }
}

#[test]
fn a_fixed_key_gives_the_pinned_uuids() {
    let (core1, _rx1, _dir1) = template_core("tpl-uuid-pin1", Y2100_MS);
    let (core2, _rx2, _dir2) = template_core("tpl-uuid-pin2", Y2100_MS);
    let req = SnippetRenderRequest::default();
    let first_a = core1.snippet_render("{uuid}", &req).unwrap().text;
    let first_b = core2.snippet_render("{uuid}", &req).unwrap().text;
    assert_eq!(first_a, first_b);
    let second_a = core1.snippet_render("{uuid}", &req).unwrap().text;
    assert_ne!(first_a, second_a);
}

#[test]
fn uuid_is_the_generate_uuid_value_in_upper_case() {
    let dir1 = temp_dir("tpl-uuid-match1");
    let core1 = Core::new(CoreConfig {
        data_dir: dir1,
        clock: Some(Arc::new(CoreClock::fixed(Y2100_MS))),
        snippet_templates: true,
        random_key: Some(TEST_KEY),
        ..CoreConfig::default()
    })
    .unwrap();
    let dir2 = temp_dir("tpl-uuid-match2");
    let (events2, rx2) = channel_sink();
    let core2 = Core::new(CoreConfig {
        data_dir: dir2,
        events: Some(events2),
        clock: Some(Arc::new(CoreClock::fixed(Y2100_MS))),
        dev_tools: true,
        random_key: Some(TEST_KEY),
        ..CoreConfig::default()
    })
    .unwrap();
    let rendered = core1
        .snippet_render("{uuid}", &SnippetRenderRequest::default())
        .unwrap()
        .text;
    let (shown, titles) = search(&core2, &rx2, "generate uuid");
    let row = titles
        .iter()
        .position(|t| t == "Generate UUID")
        .expect("Generate UUID command row");
    let Action::CopyText(cmd_uuid) = core2
        .activate(
            shown.query_no,
            shown.block_no,
            u32::try_from(row).unwrap(),
            Pick::Primary,
        )
        .unwrap()
    else {
        panic!("expected CopyText from Generate UUID");
    };
    assert_eq!(rendered, cmd_uuid.to_ascii_uppercase());
}

#[test]
fn snippet_inserts_by_exact_name_lowest_id() {
    let (core, _rx, _dir) = template_core("tpl-snip-dup", Y2100_MS);
    core.snippet_add("Sig", ";s1", "First").unwrap();
    core.snippet_add("Sig", ";s2", "Second").unwrap();
    let req = SnippetRenderRequest::default();
    assert_eq!(
        core.snippet_render("{snippet name=\"Sig\"}", &req)
            .unwrap()
            .text,
        "First"
    );
}

#[test]
fn a_nested_snippet_stays_as_typed() {
    let (core, _rx, _dir) = template_core("tpl-snip-nest", Y2100_MS);
    core.snippet_add("A", ";aa", "inner {snippet name=\"B\"}")
        .unwrap();
    core.snippet_add("B", ";bb", "leaf").unwrap();
    let req = SnippetRenderRequest::default();
    assert_eq!(
        core.snippet_render("{snippet name=\"A\"}", &req)
            .unwrap()
            .text,
        "inner {snippet name=\"B\"}"
    );
}

#[test]
fn a_disabled_snippet_still_inserts() {
    let dir = temp_dir("tpl-snip-dis");
    {
        let core = Core::new(CoreConfig {
            data_dir: dir.clone(),
            ..CoreConfig::default()
        })
        .unwrap();
        core.snippet_add("First", ";k1", "one").unwrap();
        core.snippet_add("Second", ";k2", "two").unwrap();
    }
    // Create a keyword clash directly on disk so the second snippet loads disabled.
    let db = crate::test_support::records::db_writer(&dir);
    db.execute("UPDATE snippet SET keyword = ';k1' WHERE id = 2", [])
        .unwrap();
    drop(db);

    let core = Core::new(CoreConfig {
        data_dir: dir,
        clock: Some(Arc::new(CoreClock::fixed(Y2100_MS))),
        snippet_templates: true,
        random_key: Some(TEST_KEY),
        ..CoreConfig::default()
    })
    .unwrap();
    assert!(core.snippets().unwrap()[1].is_disabled);
    assert_eq!(
        core.snippet_render(
            "{snippet name=\"Second\"}",
            &SnippetRenderRequest::default()
        )
        .unwrap()
        .text,
        "two"
    );
}

#[test]
fn modifiers_chain_left_to_right() {
    let (core, _rx, _dir) = template_core("tpl-mod-chain", Y2100_MS);
    push_text_clip(&core, "  Hello World  ");
    core.flush(Duration::from_secs(5)).unwrap();
    let req = SnippetRenderRequest::default();
    assert_eq!(
        core.snippet_render("{clipboard | trim | lowercase | percent-encode}", &req)
            .unwrap()
            .text,
        "hello%20world"
    );
}

#[test]
fn case_and_trim_match_the_text_actions() {
    let (core, _rx, _dir) = template_core("tpl-mod-text", Y2100_MS);
    let sample = "  \u{2003}Straße & İstanbul\t ";
    push_text_clip(&core, sample);
    core.flush(Duration::from_secs(5)).unwrap();
    let req = SnippetRenderRequest::default();
    assert_eq!(
        core.snippet_render("{clipboard | uppercase}", &req)
            .unwrap()
            .text,
        upper(sample)
    );
    assert_eq!(
        core.snippet_render("{clipboard | lowercase}", &req)
            .unwrap()
            .text,
        lower(sample)
    );
    assert_eq!(
        core.snippet_render("{clipboard | trim}", &req)
            .unwrap()
            .text,
        trim_whitespace(sample)
    );
}

#[test]
fn percent_encode_matches_url_encode() {
    let (core, _rx, _dir) = template_core("tpl-mod-url", Y2100_MS);
    let sample = "a b&c=é/~?#+";
    push_text_clip(&core, sample);
    core.flush(Duration::from_secs(5)).unwrap();
    let mut expected = String::new();
    encode_url(sample, &mut expected).unwrap();
    assert_eq!(
        core.snippet_render(
            "{clipboard | percent-encode}",
            &SnippetRenderRequest::default()
        )
        .unwrap()
        .text,
        expected
    );
}

#[test]
fn json_stringify_quotes_and_escapes() {
    let (core, _rx, _dir) = template_core("tpl-mod-json", Y2100_MS);
    push_text_clip(&core, "Foo \"Bar\"");
    core.flush(Duration::from_secs(5)).unwrap();
    let req = SnippetRenderRequest::default();
    assert_eq!(
        core.snippet_render("{clipboard | json-stringify}", &req)
            .unwrap()
            .text,
        "\"Foo \\\"Bar\\\"\""
    );
    push_text_clip(&core, "a\\b\nc\rd\te\x08\x0C\x01");
    core.flush(Duration::from_secs(5)).unwrap();
    assert_eq!(
        core.snippet_render("{clipboard | json-stringify}", &req)
            .unwrap()
            .text,
        "\"a\\\\b\\nc\\rd\\te\\b\\f\\u0001\""
    );
}

#[test]
fn uppercase_is_not_turkish_aware() {
    let (core, _rx, _dir) = template_core("tpl-mod-notr", Y2100_MS);
    push_text_clip(&core, "istanbul");
    core.flush(Duration::from_secs(5)).unwrap();
    assert_eq!(
        core.snippet_render("{clipboard | uppercase}", &SnippetRenderRequest::default())
            .unwrap()
            .text,
        "ISTANBUL"
    );
}

#[test]
fn the_rendered_text_is_capped() {
    let random = RandomStream::new(TEST_KEY);
    let big = "a".repeat(1_000_000);
    let read_clip = |_offset: usize| Ok(Some(big.clone()));
    let lookup = |_name: &str| None;
    let read_tab = |_field: super::template::BrowserTabField| Ok(None);
    let deps = RenderDeps {
        now_ms: Y2100_MS,
        paste_threshold: 100,
        random: &random,
        read_clip: &read_clip,
        lookup_snippet: &lookup,
        read_browser_tab: &read_tab,
    };
    let template = "{clipboard}".repeat((MAX_RENDERED_BYTES / 1_000_000) + 2);
    let err = render_template(&template, &SnippetRenderRequest::default(), &deps).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidArgument);
}

#[test]
fn the_mode_follows_the_rendered_text() {
    let (core, _rx, _dir) = template_core("tpl-mode", Y2100_MS);
    let req = SnippetRenderRequest::default();
    push_text_clip(&core, "short");
    core.flush(Duration::from_secs(5)).unwrap();
    assert_eq!(
        core.snippet_render("{clipboard}", &req).unwrap().mode,
        ExpandMode::Type
    );
    push_text_clip(&core, "line1\nline2");
    core.flush(Duration::from_secs(5)).unwrap();
    assert_eq!(
        core.snippet_render("{clipboard}", &req).unwrap().mode,
        ExpandMode::Paste
    );
    push_text_clip(&core, &"x".repeat(100));
    core.flush(Duration::from_secs(5)).unwrap();
    assert_eq!(
        core.snippet_render("{clipboard}", &req).unwrap().mode,
        ExpandMode::Paste
    );
}

#[test]
fn a_template_fires_as_expand_template_with_the_flag() {
    let (core, _rx, _dir) = template_core("tpl-key-on", Y2100_MS);
    core.snippet_add("Today", ";dt", "On {date}").unwrap();
    let got = type_str(&core, ";dt");
    assert_eq!(got.len(), 1);
    assert_eq!(
        got[0],
        KeyDecision::ExpandTemplate {
            erase: 3,
            text: Arc::from("On {date}"),
        }
    );
}

#[test]
fn without_the_flag_a_template_expands_as_text() {
    let dir = temp_dir("tpl-key-off");
    let core = Core::new(CoreConfig {
        data_dir: dir,
        ..CoreConfig::default()
    })
    .unwrap();
    core.snippet_add("Today", ";dt", "On {date}").unwrap();
    let got = type_str(&core, ";dt");
    assert_eq!(got.len(), 1);
    assert!(matches!(got[0], KeyDecision::Expand(_)));
}

#[test]
fn a_plain_snippet_is_unchanged_with_the_flag() {
    let (core, _rx, _dir) = template_core("tpl-key-plain", Y2100_MS);
    core.snippet_add("Mail", ";em", "user@example.com").unwrap();
    let got = type_str(&core, ";em");
    assert_eq!(got.len(), 1);
    assert!(matches!(got[0], KeyDecision::Expand(_)));
}

#[test]
fn a_brace_heavy_code_snippet_still_expands_as_text() {
    let (core, _rx, _dir) = template_core("tpl-key-code", Y2100_MS);
    core.snippet_add("Func", ";fn", "function f() { return { a: 1 }; }")
        .unwrap();
    core.snippet_add("Json", ";js", "{\"k\": [1, 2, {\"v\": true}]}")
        .unwrap();
    assert!(matches!(type_str(&core, ";fn")[0], KeyDecision::Expand(_)));
    core.key_typed(Key::Other).unwrap();
    assert!(matches!(type_str(&core, ";js")[0], KeyDecision::Expand(_)));
}

#[test]
fn render_needs_the_template_bit() {
    let dir = temp_dir("tpl-needs-bit");
    let core = Core::new(CoreConfig {
        data_dir: dir,
        ..CoreConfig::default()
    })
    .unwrap();
    let err = core
        .snippet_render("{date}", &SnippetRenderRequest::default())
        .unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidArgument);
}

#[test]
fn the_template_echo_swallows_until_a_word_end() {
    let (core, _rx, _dir) = template_core("tpl-echo", Y2100_MS);
    core.snippet_add("Today", ";dt", "On {date}").unwrap();
    core.snippet_add("Other", ";ok", "plain").unwrap();
    assert!(matches!(
        type_str(&core, ";dt")[0],
        KeyDecision::ExpandTemplate { erase: 3, .. }
    ));
    // Backspaces for erase (3) + swallowed chars including space and another keyword.
    for _ in 0..3 {
        assert_eq!(core.key_typed(Key::Backspace).unwrap(), KeyDecision::None);
    }
    assert_eq!(type_str(&core, "hello ;ok world"), []);
    // Other disarms the swallow; now `;ok` fires.
    assert_eq!(core.key_typed(Key::Other).unwrap(), KeyDecision::None);
    assert!(matches!(type_str(&core, ";ok")[0], KeyDecision::Expand(_)));

    // Also test Backspace after erase count is exhausted disarms the swallow.
    core.key_typed(Key::Other).unwrap();
    assert!(matches!(
        type_str(&core, ";dt")[0],
        KeyDecision::ExpandTemplate { erase: 3, .. }
    ));
    for _ in 0..4 {
        assert_eq!(core.key_typed(Key::Backspace).unwrap(), KeyDecision::None);
    }
    assert!(matches!(type_str(&core, ";ok")[0], KeyDecision::Expand(_)));
}

#[test]
fn a_keyword_right_after_a_template_misses_once_but_never_misfires() {
    let (core, _rx, _dir) = template_core("tpl-miss", Y2100_MS);
    core.snippet_add("Today", ";dt", "{clipboard}").unwrap();
    core.snippet_add("Sig", ";sig", "Signature").unwrap();
    assert!(matches!(
        type_str(&core, ";dt")[0],
        KeyDecision::ExpandTemplate { .. }
    ));
    // Without OTHER, typing `;sig` is swallowed (no misfire).
    assert_eq!(type_str(&core, ";sig"), []);
    // After Enter, `;sig` expands normally.
    assert_eq!(core.key_typed(Key::Enter).unwrap(), KeyDecision::None);
    assert!(matches!(type_str(&core, ";sig")[0], KeyDecision::Expand(_)));
}

#[test]
fn the_view_marks_templates_and_follows_snippet_names() {
    let (core, _rx, _dir) = template_core("tpl-view-names", Y2100_MS);
    core.snippet_add("Outer", ";out", "Use {snippet name=\"Sig\"}")
        .unwrap();
    // "Sig" does not exist yet -> Outer is plain.
    assert!(matches!(type_str(&core, ";out")[0], KeyDecision::Expand(_)));
    core.key_typed(Key::Other).unwrap();

    // Adding "Sig" makes Outer a template.
    let sig_id = core.snippet_add("Sig", ";sig", "Best").unwrap();
    assert!(matches!(
        type_str(&core, ";out")[0],
        KeyDecision::ExpandTemplate { .. }
    ));
    core.key_typed(Key::Other).unwrap();

    // Removing "Sig" makes Outer plain again.
    core.snippet_remove(sig_id).unwrap();
    assert!(matches!(type_str(&core, ";out")[0], KeyDecision::Expand(_)));
}

#[test]
fn template_picks_answer_paste_and_copy_snippet() {
    let (core, rx, _dir) = template_core("tpl-picks", Y2100_MS);
    core.snippet_add("Today", ";dt", "Date: {date}").unwrap();
    let (shown, titles) = search(&core, &rx, "Today");
    let row = titles
        .iter()
        .position(|t| t == "Today")
        .expect("Today snippet row");
    assert_eq!(
        core.activate(
            shown.query_no,
            shown.block_no,
            u32::try_from(row).unwrap(),
            Pick::Primary
        )
        .unwrap(),
        Action::PasteSnippet("Date: {date}".to_owned())
    );
    assert_eq!(
        core.activate(
            shown.query_no,
            shown.block_no,
            u32::try_from(row).unwrap(),
            Pick::Alternate
        )
        .unwrap(),
        Action::CopySnippet("Date: {date}".to_owned())
    );
}

#[test]
fn plain_picks_are_unchanged() {
    let (core, rx, _dir) = template_core("tpl-picks-plain", Y2100_MS);
    core.snippet_add("Mail", ";em", "user@example.com").unwrap();
    let (shown, titles) = search(&core, &rx, "Mail");
    let row = titles
        .iter()
        .position(|t| t == "Mail")
        .expect("Mail snippet row");
    assert_eq!(
        core.activate(
            shown.query_no,
            shown.block_no,
            u32::try_from(row).unwrap(),
            Pick::Primary
        )
        .unwrap(),
        Action::PasteText("user@example.com".to_owned())
    );
    assert_eq!(
        core.activate(
            shown.query_no,
            shown.block_no,
            u32::try_from(row).unwrap(),
            Pick::Alternate
        )
        .unwrap(),
        Action::CopyText("user@example.com".to_owned())
    );
}

#[test]
fn a_snippet_hotkey_answers_paste_snippet() {
    let (core, _rx, _dir) = template_core("tpl-hotkey", Y2100_MS);
    let id = core.snippet_add("Today", ";dt", "Date: {date}").unwrap();
    core.hotkey_set(&format!("snippets:{id}"), "cmd+shift+KeyD")
        .unwrap();
    assert_eq!(
        core.hotkey_fired("cmd+shift+KeyD").unwrap(),
        Action::PasteSnippet("Date: {date}".to_owned())
    );
}

#[test]
fn rendering_logs_no_text() {
    let (core, _rx, _dir) = template_core("tpl-log-privacy", Y2100_MS);
    let secret_clip = "SUPER_SECRET_CLIP_VALUE_98765";
    let secret_snip = "SECRET_SNIPPET_NAME_43210";
    let secret_tpl =
        format!("SECRET_PREFIX {{clipboard}} {{snippet name=\"{secret_snip}\"}} {{uuid}}");
    core.snippet_add(secret_snip, ";sec", "SECRET_BODY_11111")
        .unwrap();
    push_text_clip(&core, secret_clip);
    core.flush(Duration::from_secs(5)).unwrap();

    let cap = crate::test_log::capture();
    let rendered = core
        .snippet_render(&secret_tpl, &SnippetRenderRequest::default())
        .unwrap();
    let captured = cap.all_lines().join("\n");
    for forbidden in [
        secret_clip,
        secret_snip,
        "SECRET_PREFIX",
        "SECRET_BODY_11111",
        &rendered.text,
    ] {
        assert!(
            !captured.contains(forbidden),
            "log leaked sensitive text: {forbidden}"
        );
    }
}
