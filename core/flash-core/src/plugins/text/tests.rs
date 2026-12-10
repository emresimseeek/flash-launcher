//! Unit and core integration tests for the text plugin and text input.

use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::actions::{ACTIONS, TextActionKind, TextFlags};
use super::counts::count_all;
use super::sort::sort_lines;
use super::title_form::title_form;
use super::transforms::{
    IdentStyle, PREVIEW_MAX_CHARS, ident_case, lower, lower_turkish, preview_char_count,
    reset_preview_char_count, sentence_case, title_case, trim_lines, trim_whitespace, upper,
    upper_turkish, visit_ident_words,
};
use super::{TEXT_SCHEMA, TextPlugin};
use crate::abi::{
    Pick, RecordKind, Scope, TEXT_INPUT_FLAG_NOT_EDITABLE, TEXT_INPUT_FLAG_TURKISH,
    TEXT_INPUT_MAX_BYTES, TEXT_RESULT_MAX_BYTES, TextSource,
};
use crate::action::Action;
use crate::core::{Core, CoreConfig, Event};
use crate::error::ErrorKind;
use crate::plugins::clipboard::{ClipItem, ClipKind};
use crate::search::SearchRequest;
use crate::test_support::block::read_block;
use crate::test_support::wait::EVENT_WAIT;

struct Fixture {
    core: Core,
    rx: Receiver<crate::AlignedBytes>,
    dir: flash_testkit::Scratch,
}

impl Fixture {
    fn new(name: &str, selected_text: bool, fallbacks: bool) -> Self {
        let dir = flash_testkit::Scratch::new("text", name);
        let (tx, rx) = mpsc::channel();
        let core = Core::new(CoreConfig {
            data_dir: dir.path().to_path_buf(),
            events: Some(Arc::new(move |ev| {
                if let Event::Results(block) = ev {
                    let _ = tx.send(block);
                }
            })),
            selected_text,
            fallbacks,
            ..CoreConfig::default()
        })
        .unwrap();
        Self { core, rx, dir }
    }

    fn search_in(&self, text: &str, scope: Scope) -> (u64, u64, crate::AlignedBytes) {
        let q = self
            .core
            .search(&SearchRequest {
                text,
                scope,
                limit: 50,
                offset: 0,
                plugin: "",
                clip_kinds: 0,
                tag: "",
            })
            .unwrap();
        let deadline = Instant::now() + EVENT_WAIT;
        loop {
            let block = self
                .rx
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .unwrap_or_else(|e| panic!("no block for {text:?} in {scope:?}: {e}"));
            let parsed = read_block(&block);
            if parsed.query_no == q {
                return (parsed.query_no, parsed.block_no, block);
            }
        }
    }
}

fn text_clip(text: &str) -> ClipItem<'_> {
    ClipItem {
        kind: ClipKind::Text,
        text,
        source_app: "com.apple.TextEdit",
        png: &[],
        html: &[],
        rtf: &[],
        paths: &[],
    }
}

fn image_clip() -> ClipItem<'static> {
    const PNG: &[u8] = &[
        0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, b'I', b'H', b'D',
        b'R', 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90,
        0x77, 0x53, 0xDE,
    ];
    ClipItem {
        kind: ClipKind::Image,
        text: "",
        source_app: "com.apple.Preview",
        png: PNG,
        html: &[],
        rtf: &[],
        paths: &[],
    }
}

#[test]
fn prose_cases_match_exact_values() {
    assert_eq!(upper("istanbul straße ǆ"), "ISTANBUL STRASSE Ǆ");
    assert_eq!(lower("İSTANBUL ΟΔΟΣ"), "i\u{307}stanbul οδος");
    assert_eq!(
        title_case("hello wORLD, it's well-known", false),
        "Hello World, It's Well-known"
    );
    assert_eq!(
        title_case("ﬁle ǆep ßen ᾠ ანი", false),
        "File ǅep Ssen ᾨ ანი"
    );
    assert_eq!(
        sentence_case("hello WORLD. how are you? fine\nnext line", false),
        "Hello world. How are you? Fine\nNext line"
    );
    assert_eq!(sentence_case("ßen. ﬁne", false), "Ssen. Fine");
    assert_eq!(upper(""), "");
    assert_eq!(lower(""), "");
    assert_eq!(title_case("", false), "");
    assert_eq!(sentence_case("", false), "");
}

#[test]
fn turkish_upper_and_lower_map_the_four_i_letters() {
    assert_eq!(upper_turkish("istanbul ılık"), "İSTANBUL ILIK");
    assert_eq!(lower_turkish("İSTANBUL ILIK"), "istanbul ılık");
    assert_eq!(lower_turkish("I\u{0307}STANBUL"), "istanbul");
    assert_eq!(title_case("istanbul izmir", true), "İstanbul İzmir");
    assert_eq!(sentence_case("istanbul. İZMİR", true), "İstanbul. İzmir");
}

#[test]
fn default_lower_keeps_the_combining_dot() {
    assert_eq!(lower("İ"), "i\u{307}");
}

#[test]
fn title_form_covers_the_four_classes() {
    let as_str = |c: char| -> String { title_form(c).as_slice().iter().collect() };
    assert_eq!(as_str('ა'), "ა");
    assert_eq!(as_str('Ǆ'), "ǅ");
    assert_eq!(as_str('ǅ'), "ǅ");
    assert_eq!(as_str('ǆ'), "ǅ");
    assert_eq!(as_str('Ǉ'), "ǈ");
    assert_eq!(as_str('ǉ'), "ǈ");
    assert_eq!(as_str('Ǌ'), "ǋ");
    assert_eq!(as_str('ǌ'), "ǋ");
    assert_eq!(as_str('Ǳ'), "ǲ");
    assert_eq!(as_str('ǳ'), "ǲ");
    assert_eq!(as_str('ᾠ'), "ᾨ");
    assert_eq!(as_str('ᾨ'), "ᾨ");
    assert_eq!(as_str('ß'), "Ss");
    assert_eq!(as_str('ﬁ'), "Fi");
    assert_eq!(as_str('ﬅ'), "St");
    assert_eq!(as_str('ﬓ'), "Մն");
}

#[test]
fn every_first_letter_row_uses_the_title_form() {
    assert_eq!(title_case("ǆep", false), "ǅep");
    assert_eq!(sentence_case("ǆep", false), "ǅep");
    assert_eq!(ident_case("a ǆep", IdentStyle::Camel), "aǅep");
    assert_eq!(ident_case("ǆep ﬁle", IdentStyle::Pascal), "ǅepFile");
    assert_eq!(title_case("ǆep", true), "ǅep");
    assert_eq!(sentence_case("ǆep", true), "ǅep");
}

#[test]
fn no_case_mapping_grows_a_char_past_three_times() {
    for cp in 0..=0x10_FFFF_u32 {
        let Some(c) = char::from_u32(cp) else {
            continue;
        };
        let orig_len = c.len_utf8();
        let max_allowed = orig_len * 3;
        let upper_len: usize = c.to_uppercase().map(char::len_utf8).sum();
        assert!(
            upper_len <= max_allowed,
            "U+{cp:04X} upper {upper_len} > {max_allowed}"
        );
        let lower_len: usize = c.to_lowercase().map(char::len_utf8).sum();
        assert!(
            lower_len <= max_allowed,
            "U+{cp:04X} lower {lower_len} > {max_allowed}"
        );
        let title_len: usize = title_form(c)
            .as_slice()
            .iter()
            .map(|ch| ch.len_utf8())
            .sum();
        assert!(
            title_len <= max_allowed,
            "U+{cp:04X} title {title_len} > {max_allowed}"
        );
        let mut lower_chars = c.to_lowercase();
        if let Some(first) = lower_chars.next() {
            let raised_first: usize = title_form(first)
                .as_slice()
                .iter()
                .map(|ch| ch.len_utf8())
                .sum();
            let rest: usize = lower_chars.map(char::len_utf8).sum();
            assert!(
                raised_first + rest <= max_allowed,
                "U+{cp:04X} lower-then-title {} > {max_allowed}",
                raised_first + rest
            );
        }
    }
}

#[test]
fn identifier_rows_stay_within_three_times() {
    let input = "ΐX";
    for style in [
        IdentStyle::Camel,
        IdentStyle::Pascal,
        IdentStyle::Snake,
        IdentStyle::Kebab,
        IdentStyle::Constant,
    ] {
        let out = ident_case(input, style);
        assert!(
            out.len() <= input.len() * 3,
            "{style:?}: {} > {}",
            out.len(),
            input.len() * 3
        );
    }
    assert_eq!(ident_case(input, IdentStyle::Constant).len(), 8);
}

#[test]
fn words_split_at_case_and_acronym_boundaries() {
    fn words_of(s: &str) -> Vec<&str> {
        let mut out = Vec::new();
        visit_ident_words(s, |w| {
            out.push(w);
            true
        });
        out
    }
    assert_eq!(
        words_of("fooBar HTTPServer v2_update-now"),
        vec!["foo", "Bar", "HTTP", "Server", "v2", "update", "now"]
    );
    assert_eq!(words_of("XMLHttpRequest"), vec!["XML", "Http", "Request"]);
    assert_eq!(words_of("über_Straße"), vec!["über", "Straße"]);

    let sample = "fooBar HTTPServer v2_update-now";
    assert_eq!(
        ident_case(sample, IdentStyle::Camel),
        "fooBarHttpServerV2UpdateNow"
    );
    assert_eq!(
        ident_case(sample, IdentStyle::Pascal),
        "FooBarHttpServerV2UpdateNow"
    );
    assert_eq!(
        ident_case(sample, IdentStyle::Snake),
        "foo_bar_http_server_v2_update_now"
    );
    assert_eq!(
        ident_case(sample, IdentStyle::Kebab),
        "foo-bar-http-server-v2-update-now"
    );
    assert_eq!(
        ident_case(sample, IdentStyle::Constant),
        "FOO_BAR_HTTP_SERVER_V2_UPDATE_NOW"
    );
    assert_eq!(ident_case("a b\r\nc d", IdentStyle::Camel), "aB\r\ncD");
    assert_eq!(ident_case("---", IdentStyle::Snake), "");
}

#[test]
fn trim_exact_values() {
    assert_eq!(trim_whitespace("  \n hello \n  "), "hello");
    assert_eq!(trim_lines("  a  \n\tb\t\r\n"), "a\nb\r\n");
    assert_eq!(trim_whitespace(""), "");
    assert_eq!(trim_lines(""), "");
}

#[test]
fn sort_is_folded_natural_then_code_point() {
    let input = ["b", "a10", "A2", "ç", "c", "a2"].join("\n");
    let asc = sort_lines(&input, false);
    assert_eq!(asc, "A2\na2\na10\nb\nc\nç");
    let desc = sort_lines(&input, true);
    assert_eq!(desc, "ç\nc\nb\na10\na2\nA2");
}

#[test]
fn sort_ties_on_whitespace_fall_back_to_code_points() {
    let input = ["a b", "a", "a  b", " a", "a\tb"].join("\n");
    assert_eq!(sort_lines(&input, false), " a\na\na\tb\na  b\na b");
}

#[test]
fn sort_keeps_the_text_line_break() {
    assert_eq!(sort_lines("b\r\na\r\n", false), "a\r\nb\r\n");
    assert_eq!(sort_lines("b\r\na\nc", false), "a\nb\nc");
    assert_eq!(sort_lines("", false), "");
}

#[test]
fn sort_desc_reverses_the_ascending_result() {
    let input = "c\na\nb\n";
    assert_eq!(sort_lines(input, false), "a\nb\nc\n");
    assert_eq!(sort_lines(input, true), "c\nb\na\n");
}

#[test]
fn counts_join_marks_modifiers_zwj_flags_and_crlf() {
    let counts = count_all("Héllo wörld 👍🏽\n🇹🇷 e\u{301}");
    assert_eq!(counts.chars, 17);
    assert_eq!(counts.chars_no_space, 13);
    assert_eq!(counts.words, 3);
    assert_eq!(counts.lines, 2);

    let family = count_all("\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}");
    assert_eq!(family.chars, 1);
    assert_eq!(family.words, 0);

    let keycap = count_all("1\u{FE0F}\u{20E3}");
    assert_eq!(keycap.chars, 1);

    let crlf = count_all("a\r\nb");
    assert_eq!(crlf.chars, 3);
    assert_eq!(crlf.chars_no_space, 2);
    assert_eq!(crlf.lines, 2);

    let empty = count_all("");
    assert_eq!(
        (empty.chars, empty.chars_no_space, empty.words, empty.lines),
        (0, 0, 0, 0)
    );

    assert_eq!(count_all("a\nb\n").lines, 2);
    assert_eq!(count_all("— 👍 e-mail").words, 1);
}

#[test]
fn previews_match_the_first_line_of_the_full_result() {
    let sigma_at_cut = format!("{}ΟΔΟΣ more", "a".repeat(PREVIEW_MAX_CHARS - 4));
    let sigma_mid_at_cut = format!("{}ΟΔΟΣΑ more", "a".repeat(PREVIEW_MAX_CHARS - 4));
    let acronym_at_cut = format!("{}HTTPServer", "a".repeat(PREVIEW_MAX_CHARS - 4));
    let fixtures = [
        "hello world",
        "  \n  first non blank  \nsecond",
        "b\na\nc",
        "istanbul İZMİR ß ﬁle ǆep",
        sigma_at_cut.as_str(),
        sigma_mid_at_cut.as_str(),
        acronym_at_cut.as_str(),
        "   ",
    ];
    let flags = TextFlags::default();
    for fixture in fixtures {
        for entry in ACTIONS {
            if entry.dev_tools_only || !matches!(entry.kind, TextActionKind::Transform) {
                continue;
            }
            let full = (entry.apply)(fixture, flags).unwrap();
            let first = match full.find('\n') {
                Some(pos) => full[..pos].strip_suffix('\r').unwrap_or(&full[..pos]),
                None => &full,
            };
            let expected = if first.is_empty() {
                "Empty".to_owned()
            } else if first.chars().count() > PREVIEW_MAX_CHARS {
                let cut: String = first.chars().take(PREVIEW_MAX_CHARS).collect();
                format!("{cut}…")
            } else {
                first.to_owned()
            };
            let got = (entry.preview)(fixture, flags).unwrap();
            assert_eq!(
                got,
                expected,
                "preview mismatch for {} on fixture len {}",
                entry.id,
                fixture.len()
            );
        }
    }
}

#[test]
fn a_preview_stops_at_its_cut() {
    let one_mib = "a".repeat(TEXT_INPUT_MAX_BYTES);
    let flags = TextFlags::default();
    for entry in ACTIONS {
        if entry.dev_tools_only || !matches!(entry.kind, TextActionKind::Transform) {
            continue;
        }
        reset_preview_char_count();
        let preview = (entry.preview)(&one_mib, flags).unwrap();
        assert!(preview.ends_with('…'), "{}", entry.id);
        let written = preview_char_count();
        assert!(
            written <= PREVIEW_MAX_CHARS + 1,
            "{} wrote {written} preview chars (> {})",
            entry.id,
            PREVIEW_MAX_CHARS + 1
        );
    }
}

#[test]
fn rows_are_built_once_per_generation() {
    let f = Fixture::new("text-once-per-gen", true, false);
    f.core
        .text_input_set("hello world", TextSource::Selection, 0)
        .unwrap();
    let _ = f.search_in("", Scope::Text);
    let _ = f.search_in("upper", Scope::Text);
    let _ = f.search_in("snake", Scope::Text);
    assert_eq!(f.core.test_text_rows_built(), 1);
    f.core
        .text_input_set("second input", TextSource::Selection, 0)
        .unwrap();
    let _ = f.search_in("", Scope::Text);
    assert_eq!(f.core.test_text_rows_built(), 2);
}

#[test]
fn turkish_rows_only_with_the_flag() {
    let f = Fixture::new("text-turkish-flag", true, false);
    f.core
        .text_input_set("istanbul", TextSource::Selection, 0)
        .unwrap();
    let (_, _, block) = f.search_in("", Scope::Text);
    let titles: Vec<String> = read_block(&block)
        .rows
        .into_iter()
        .map(|r| r.title)
        .collect();
    assert!(!titles.iter().any(|t| t.contains("(Turkish)")));

    f.core
        .text_input_set("istanbul", TextSource::Selection, TEXT_INPUT_FLAG_TURKISH)
        .unwrap();
    let (_, _, block) = f.search_in("", Scope::Text);
    let titles: Vec<String> = read_block(&block)
        .rows
        .into_iter()
        .map(|r| r.title)
        .collect();
    assert!(titles.iter().any(|t| t == "UPPER CASE (Turkish)"));
    assert!(titles.iter().any(|t| t == "lower case (Turkish)"));
    assert!(titles.iter().any(|t| t == "Title Case (Turkish)"));
    assert!(titles.iter().any(|t| t == "Sentence case (Turkish)"));
}

#[test]
fn set_clear_stale_generation_and_cap() {
    let f = Fixture::new("text-set-clear", true, false);
    f.core
        .text_input_set("hello world", TextSource::Selection, 0)
        .unwrap();
    let (q1, b1, block1) = f.search_in("upper", Scope::Text);
    assert_eq!(read_block(&block1).rows[0].title, "UPPER CASE");

    f.core
        .text_input_set("other", TextSource::Selection, 0)
        .unwrap();
    let err = f.core.activate(q1, b1, 0, Pick::Primary).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::NotFound);

    let too_big = "x".repeat(TEXT_INPUT_MAX_BYTES + 1);
    let err = f
        .core
        .text_input_set(&too_big, TextSource::Selection, 0)
        .unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidArgument);
    let (q2, b2, _) = f.search_in("upper", Scope::Text);
    assert_eq!(
        f.core.activate(q2, b2, 0, Pick::Primary).unwrap(),
        Action::PasteText("OTHER".to_owned())
    );

    f.core.text_input_clear().unwrap();
    let (_, _, empty_block) = f.search_in("", Scope::Text);
    assert_eq!(read_block(&empty_block).rows.len(), 0);
}

#[test]
fn clipboard_history_source_behaviour() {
    let f = Fixture::new("text-clip-history", true, false);
    let err = f
        .core
        .text_input_set("", TextSource::ClipboardHistory, 0)
        .unwrap_err();
    assert_eq!(err.kind(), ErrorKind::NotFound);

    let long_text = "hello ".repeat(3500);
    assert!(long_text.len() > 20_000);
    f.core.clipboard_changed(&text_clip(&long_text)).unwrap();
    f.core.clipboard_changed(&image_clip()).unwrap();
    f.core.flush(Duration::from_secs(5)).unwrap();

    f.core
        .text_input_set("", TextSource::ClipboardHistory, 0)
        .unwrap();
    let (q, b, _) = f.search_in("upper", Scope::Text);
    let action = f.core.activate(q, b, 0, Pick::Primary).unwrap();
    assert_eq!(action, Action::PasteText(long_text.to_uppercase()));

    let actions = f.core.row_actions(q, b, 0).unwrap();
    assert_eq!(actions[0].title_with_app, "Paste to {app}");
}

#[test]
fn clipboard_history_over_the_cap_is_invalid_argument() {
    let f = Fixture::new("text-clip-over-cap", true, false);
    let over_cap = "a".repeat(TEXT_INPUT_MAX_BYTES + 10);
    f.core.clipboard_changed(&text_clip(&over_cap)).unwrap();
    f.core.flush(Duration::from_secs(5)).unwrap();
    let err = f
        .core
        .text_input_set("", TextSource::ClipboardHistory, 0)
        .unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidArgument);
}

#[test]
fn a_result_may_outgrow_the_input() {
    let f = Fixture::new("text-3mib-growth", true, false);
    let input = "\u{0390}".repeat(TEXT_INPUT_MAX_BYTES / 2);
    assert_eq!(input.len(), TEXT_INPUT_MAX_BYTES);
    f.core
        .text_input_set(&input, TextSource::Selection, 0)
        .unwrap();
    let (q, b, _) = f.search_in("upper", Scope::Text);
    let Action::PasteText(result) = f.core.activate(q, b, 0, Pick::Primary).unwrap() else {
        panic!("expected PasteText");
    };
    assert_eq!(result.len(), TEXT_RESULT_MAX_BYTES);
}

#[test]
fn without_the_bit_set_and_scope_and_command_are_refused() {
    let f = Fixture::new("text-no-bit", false, false);
    let err = f
        .core
        .text_input_set("hello", TextSource::Selection, 0)
        .unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidArgument);
    let err = f
        .core
        .search(&SearchRequest {
            text: "",
            scope: Scope::Text,
            limit: 20,
            offset: 0,
            plugin: "",
            clip_kinds: 0,
            tag: "",
        })
        .unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidArgument);

    let (_, _, block) = f.search_in("selected text", Scope::Root);
    assert!(
        !read_block(&block)
            .rows
            .iter()
            .any(|r| r.title == "Selected Text")
    );
}

#[test]
fn not_editable_swaps_the_transform_picks() {
    let f = Fixture::new("text-not-editable", true, false);
    f.core
        .text_input_set("hello", TextSource::Selection, TEXT_INPUT_FLAG_NOT_EDITABLE)
        .unwrap();
    let (q, b, _) = f.search_in("upper", Scope::Text);
    assert_eq!(
        f.core.activate(q, b, 0, Pick::Primary).unwrap(),
        Action::CopyText("HELLO".to_owned())
    );
    assert_eq!(
        f.core.activate(q, b, 0, Pick::Alternate).unwrap(),
        Action::PasteText("HELLO".to_owned())
    );
    let actions = f.core.row_actions(q, b, 0).unwrap();
    assert_eq!(actions[0].title, "Copy Result");
    assert_eq!(actions[1].title_with_app, "Replace Text in {app}");

    let (qc, bc, _) = f.search_in("word count", Scope::Text);
    assert_eq!(
        f.core.activate(qc, bc, 0, Pick::Primary).unwrap(),
        Action::CopyText("1".to_owned())
    );
    assert_eq!(
        f.core.activate(qc, bc, 0, Pick::Alternate).unwrap(),
        Action::CopyText("1".to_owned())
    );
}

#[test]
fn the_filter_matches_titles_and_alt_names_and_counts_copy() {
    let f = Fixture::new("text-filter", true, false);
    f.core
        .text_input_set("hello world", TextSource::Selection, 0)
        .unwrap();
    let (q, b, block) = f.search_in("caps", Scope::Text);
    let rows = read_block(&block).rows;
    assert_eq!(rows[0].title, "UPPER CASE");
    assert_eq!(rows[0].kind, RecordKind::TextAction as u16);
    assert_eq!(
        f.core.activate(q, b, 0, Pick::Primary).unwrap(),
        Action::PasteText("HELLO WORLD".to_owned())
    );
    assert_eq!(
        f.core.activate(q, b, 0, Pick::Alternate).unwrap(),
        Action::CopyText("HELLO WORLD".to_owned())
    );

    let (qc, bc, cblock) = f.search_in("word count", Scope::Text);
    let crows = read_block(&cblock).rows;
    assert_eq!(crows[0].title, "2 Words");
    assert_eq!(
        f.core.activate(qc, bc, 0, Pick::Primary).unwrap(),
        Action::CopyText("2".to_owned())
    );
}

#[test]
fn the_command_shows_the_text_list() {
    let f = Fixture::new("text-command", true, false);
    let (q, b, block) = f.search_in("selected text", Scope::Root);
    let rows = read_block(&block).rows;
    assert_eq!(rows[0].title, "Selected Text");
    assert_eq!(
        f.core.activate(q, b, 0, Pick::Primary).unwrap(),
        Action::ShowList("text".to_owned())
    );
}

#[test]
fn text_scope_fallbacks_and_block_sections() {
    let f = Fixture::new("text-fallbacks", true, true);
    f.core
        .text_input_set("  hello world  ", TextSource::Selection, 0)
        .unwrap();
    let (q, b, _block) = f.search_in("", Scope::Text);
    let sections = f.core.block_sections(q, b).unwrap();
    assert!(sections.results > 0);
    assert!(sections.fallbacks >= 2);
    assert_eq!(sections.files, 0);

    let fb_row = sections.results;
    let action = f.core.activate(q, b, fb_row, Pick::Primary).unwrap();
    assert_eq!(action, Action::SearchList("files\nhello world".to_owned()));

    let long = "a".repeat(1025);
    f.core
        .text_input_set(&long, TextSource::Selection, 0)
        .unwrap();
    let (q2, b2, _) = f.search_in("", Scope::Text);
    let sections2 = f.core.block_sections(q2, b2).unwrap();
    assert!(sections2.results > 0);
    assert_eq!(sections2.fallbacks, 0);
}

#[test]
fn set_posts_results_stale() {
    let dir = flash_testkit::Scratch::new("text", "text-stale-event");
    let stale_count = Arc::new(Mutex::new(0usize));
    let seen = Arc::clone(&stale_count);
    let core = Core::new(CoreConfig {
        data_dir: dir.path().to_path_buf(),
        selected_text: true,
        events: Some(Arc::new(move |ev| {
            if matches!(ev, Event::ResultsStale) {
                *seen.lock().unwrap() += 1;
            }
        })),
        ..CoreConfig::default()
    })
    .unwrap();
    core.text_input_set("hello", TextSource::Selection, 0)
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    while *stale_count.lock().unwrap() == 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(*stale_count.lock().unwrap() >= 1);
}

#[test]
fn the_input_never_reaches_disk_and_text_rows_never_learn() {
    let marker = "FLASH_PRIVACY_MARKER_987654321";
    let f = Fixture::new("text-privacy", true, false);
    f.core
        .text_input_set(marker, TextSource::Selection, 0)
        .unwrap();
    let (q, b, block) = f.search_in("", Scope::Text);
    let count = read_block(&block).rows.len();
    for i in 0..count {
        let row = u32::try_from(i).unwrap();
        let _ = f.core.activate(q, b, row, Pick::Primary).unwrap();
        let _ = f.core.activate(q, b, row, Pick::Alternate).unwrap();
    }
    f.core.text_input_clear().unwrap();
    f.core.flush(Duration::from_secs(5)).unwrap();
    let dir_path = f.dir.path().to_path_buf();
    drop(f.core);

    scan_dir_for_marker(&dir_path, marker.as_bytes());
}

fn scan_dir_for_marker(dir: &std::path::Path, needle: &[u8]) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            scan_dir_for_marker(&path, needle);
        } else if let Ok(bytes) = std::fs::read(&path) {
            assert!(
                !bytes.windows(needle.len()).any(|w| w == needle),
                "marker leaked into {}",
                path.display()
            );
        }
    }
}

#[test]
fn copy_fallback_defaults_to_false() {
    assert_eq!(TEXT_SCHEMA.section, "text");
    assert_eq!(TEXT_SCHEMA.settings[0].key, "copy_fallback");
    assert_eq!(TEXT_SCHEMA.settings[0].default, "false");
    let _ = std::any::type_name::<TextPlugin>();
}

#[test]
fn natural_comparator_is_transitive_with_leading_zeros() {
    use std::cmp::Ordering;

    use super::sort::cmp_natural;

    let samples = ["001", "1b", "01a", "1", "01", "001a", "1a", "2"];
    for &a in &samples {
        assert_eq!(cmp_natural(a, a), Ordering::Equal, "reflexivity: {a}");
        for &b in &samples {
            assert_eq!(
                cmp_natural(a, b),
                cmp_natural(b, a).reverse(),
                "antisymmetry: {a} vs {b}"
            );
            for &c in &samples {
                let ab = cmp_natural(a, b);
                let bc = cmp_natural(b, c);
                let ac = cmp_natural(a, c);
                if ab != Ordering::Greater && bc != Ordering::Greater {
                    assert_ne!(
                        ac,
                        Ordering::Greater,
                        "transitivity violated: {a} <= {b} <= {c} but {a} > {c}"
                    );
                }
                if ab == Ordering::Equal && bc == Ordering::Equal {
                    assert_eq!(
                        ac,
                        Ordering::Equal,
                        "eq transitivity violated: {a} == {b} == {c}"
                    );
                }
            }
        }
    }
    let sorted = sort_lines("001\n1b\n01a\n1\n01", false);
    assert_eq!(sorted, "001\n01\n1\n01a\n1b");
}
