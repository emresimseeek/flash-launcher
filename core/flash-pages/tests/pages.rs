use std::collections::BTreeMap;

use flash_pages::form::{compile_form, validate_values};
use flash_pages::html::compile_html;
use flash_pages::markdown::compile_markdown;
use flash_pages::model::{
    DOC_STYLE_CODE, DOC_STYLE_EMPHASIS, DOC_STYLE_HEADER_CELL, DOC_STYLE_IMAGE, DOC_STYLE_LINK,
    DOC_STYLE_META_LABEL, DOC_STYLE_ORDERED, DOC_STYLE_STRIKE, DOC_STYLE_STRONG,
    DOC_STYLE_TASK_DONE, DOC_STYLE_TASK_OPEN, DocBlock,
};
use flash_plugin_protocol::limits::{DOC_RUNS, DOC_TEXT_BYTES};
use flash_plugin_protocol::pages::{
    AttachmentEntry, Field, FieldChoice, HeaderEntry, MetadataEntry, valid_address,
};

#[test]
fn markdown_compiles_headings_lists_tables_links_and_drops_raw_html() {
    let md = "\
# Heading 1

Hello **bold** *italic* ~~strike~~ `code` [link](https://example.com) [bad](javascript:alert(1)).

<script>evil()</script>
<div>raw html</div>

- [x] done item
- [ ] open item

1. first
2. second

| A | B |
|---|---|
| 1 | 2 |

```rust
let x = 1;
```

![logo](img.png)
";
    let meta = vec![MetadataEntry {
        label: "Author".to_owned(),
        text: Some("Ada".to_owned()),
        url: Some("https://ada.example".to_owned()),
    }];
    let doc = compile_markdown(md, Some("My Doc"), &meta, true, false);
    assert!(!doc.truncated);
    assert_eq!(doc.runs[0].block, DocBlock::Title);
    assert_eq!(doc.runs[0].text, "My Doc");
    assert!(doc.runs.iter().any(|r| r.block == DocBlock::Meta
        && (r.style & DOC_STYLE_META_LABEL) != 0
        && r.text == "Author"));
    assert!(
        doc.runs
            .iter()
            .any(|r| r.block == DocBlock::Heading && r.level == 1 && r.text == "Heading 1")
    );
    assert!(
        doc.runs
            .iter()
            .any(|r| (r.style & DOC_STYLE_STRONG) != 0 && r.text == "bold")
    );
    assert!(
        doc.runs
            .iter()
            .any(|r| (r.style & DOC_STYLE_EMPHASIS) != 0 && r.text == "italic")
    );
    assert!(
        doc.runs
            .iter()
            .any(|r| (r.style & DOC_STYLE_STRIKE) != 0 && r.text == "strike")
    );
    assert!(
        doc.runs
            .iter()
            .any(|r| (r.style & DOC_STYLE_CODE) != 0 && r.text == "code")
    );
    assert!(
        doc.runs
            .iter()
            .any(|r| (r.style & DOC_STYLE_LINK) != 0 && r.target == "https://example.com")
    );
    assert!(doc.runs.iter().all(|r| !r.target.contains("javascript:")));
    assert!(doc.runs.iter().all(|r| !r.text.contains("evil()")));
    assert!(doc.runs.iter().all(|r| !r.text.contains("raw html")));
    assert!(
        doc.runs
            .iter()
            .any(|r| r.block == DocBlock::ListItem && (r.style & DOC_STYLE_TASK_DONE) != 0)
    );
    assert!(
        doc.runs
            .iter()
            .any(|r| r.block == DocBlock::ListItem && (r.style & DOC_STYLE_TASK_OPEN) != 0)
    );
    assert!(doc.runs.iter().any(|r| r.block == DocBlock::ListItem
        && (r.style & DOC_STYLE_ORDERED) != 0
        && r.number == 2));
    assert!(doc.runs.iter().any(|r| r.block == DocBlock::TableRow
        && (r.style & DOC_STYLE_HEADER_CELL) != 0
        && r.text == "A"));
    assert!(
        doc.runs
            .iter()
            .any(|r| r.block == DocBlock::Code && r.text == "let x = 1;")
    );
    assert!(
        doc.runs
            .iter()
            .any(|r| (r.style & DOC_STYLE_IMAGE) != 0 && r.text == "logo" && r.target == "img.png")
    );

    // Help mode disables image targets and keeps alt text only.
    let help = compile_markdown("![logo](img.png)", None, &[], false, false);
    assert!(help.runs.iter().all(|r| r.target.is_empty()));
    assert!(help.runs.iter().any(|r| r.text == "logo"));
}

#[test]
fn html_hostile_corpus_drops_scripts_styles_hidden_and_remote_images() {
    let html = "\
<html><head><title>Secret</title><style>body{color:red}</style><base href='https://evil.test/'></head>
<body>
<div style='display: none'>Hidden preview</div>
<p hidden>Also hidden</p>
<script>alert('xss')</script>
<svg><script>svgxss()</script></svg>
<textarea>form text</textarea>
<template><p>tpl</p></template>
<p onclick='steal()'>Hello &amp; welcome&#33; <a href='  JaVaScRiPt:alert(1)'>bad</a> <a href='https://ok.example'>good</a> <a href='/rel'>rel</a></p>
<img src='https://tracker.example/p.gif' alt='logo'>
<img src='cid:pic1' alt='attached'>
<blockquote><p>Quoted &mdash; line</p></blockquote>
<b><i>misnested</b></i>
<!-- unclosed comment";
    let mut images = BTreeMap::new();
    images.insert("pic1".to_owned(), "pic1.png".to_owned());
    let headers = vec![HeaderEntry {
        label: "From".to_owned(),
        text: "Ada <ada@example.com>".to_owned(),
    }];
    let attachments = vec![AttachmentEntry {
        name: "notes.txt".to_owned(),
        path: "notes.txt".to_owned(),
        size_bytes: Some(2048),
    }];
    let doc = compile_html(
        html,
        Some("Subject"),
        &headers,
        &images,
        &attachments,
        false,
    );
    let full_text: String = doc.runs.iter().map(|r| r.text.as_str()).collect();
    for forbidden in [
        "Secret",
        "color:red",
        "Hidden preview",
        "Also hidden",
        "xss",
        "svgxss",
        "form text",
        "tpl",
        "unclosed",
    ] {
        assert!(
            !full_text.contains(forbidden),
            "leaked {forbidden} in {full_text}"
        );
    }
    assert!(full_text.contains("Hello & welcome!"));
    assert!(full_text.contains("[image: logo]"));
    assert!(
        doc.runs
            .iter()
            .any(|r| (r.style & DOC_STYLE_LINK) != 0 && r.target == "https://ok.example")
    );
    assert!(
        doc.runs
            .iter()
            .all(|r| !r.target.to_ascii_lowercase().contains("javascript:"))
    );
    assert!(doc.runs.iter().all(|r| r.target != "/rel"));
    assert!(
        doc.runs
            .iter()
            .any(|r| (r.style & DOC_STYLE_IMAGE) != 0 && r.target == "pic1.png")
    );
    assert!(
        doc.runs
            .iter()
            .any(|r| r.block == DocBlock::Attachment && r.text == "notes.txt (2.0 KB)")
    );
}

#[test]
fn html_deep_nesting_and_random_inputs_never_panic_and_hold_caps() {
    let deep = format!("{}ok{}", "<div>".repeat(10_000), "</div>".repeat(10_000));
    let doc = compile_html(&deep, None, &[], &BTreeMap::new(), &[], false);
    assert!(doc.runs.len() <= DOC_RUNS);
    assert!(doc.runs.iter().any(|r| r.text.contains("ok")));

    // Deterministic xorshift64 PRNG feeding 10,000 random tag soups.
    let mut seed: u64 = 0x5EED_CAFE_1234_5678;
    let alphabet = b"<>\"'=/&;#!abcdivpscriptstyleimgahrefsrc\0\r\n\t ";
    for _ in 0..10_000 {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        let len = usize::try_from(seed % 96).unwrap_or(0);
        let mut s = String::with_capacity(len);
        for _ in 0..len {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let idx = usize::try_from(seed).unwrap_or(0) % alphabet.len();
            s.push(alphabet[idx] as char);
        }
        let d = compile_html(&s, None, &[], &BTreeMap::new(), &[], true);
        assert!(d.runs.len() <= DOC_RUNS);
        let bytes: usize = d.runs.iter().map(|r| r.text.len()).sum();
        assert!(bytes <= DOC_TEXT_BYTES + 4);
    }
}

#[test]
fn form_validation_checks_every_field_kind_and_email_rules() {
    assert!(valid_address("ada@example.com"));
    assert!(valid_address("a.b+c@sub.example.co"));
    assert!(!valid_address("no-at"));
    assert!(!valid_address("a@localhost"));
    assert!(!valid_address("a b@example.com"));
    assert!(!valid_address("ü@example.com"));

    let fields = vec![
        Field::Text {
            id: "title".to_owned(),
            title: "Title".to_owned(),
            required: true,
            info: None,
            placeholder: None,
            default: None,
            max_chars: Some(20),
        },
        Field::Number {
            id: "count".to_owned(),
            title: "Count".to_owned(),
            required: false,
            info: None,
            placeholder: None,
            default: None,
        },
        Field::Choice {
            id: "prio".to_owned(),
            title: "Priority".to_owned(),
            required: true,
            info: None,
            choices: vec![
                FieldChoice {
                    value: "low".to_owned(),
                    title: "Low".to_owned(),
                },
                FieldChoice {
                    value: "high".to_owned(),
                    title: "High".to_owned(),
                },
            ],
            default: Some("low".to_owned()),
        },
        Field::Date {
            id: "due".to_owned(),
            title: "Due".to_owned(),
            required: false,
            info: None,
            with_time: false,
            default: None,
        },
        Field::Recipients {
            id: "to".to_owned(),
            title: "To".to_owned(),
            required: true,
            info: None,
            default: None,
            suggest: true,
            max_count: Some(5),
        },
    ];
    let form = compile_form("Compose", Some("Send"), &fields);

    let mut bad = BTreeMap::new();
    bad.insert("title".to_owned(), String::new());
    bad.insert("count".to_owned(), "nan".to_owned());
    bad.insert("prio".to_owned(), "invalid".to_owned());
    bad.insert("due".to_owned(), "2026-02-30".to_owned());
    bad.insert("to".to_owned(), "not-an-email".to_owned());
    let errs = validate_values(&form, &bad).unwrap_err();
    assert_eq!(errs.len(), 5);

    let mut good = BTreeMap::new();
    good.insert("title".to_owned(), "Hello".to_owned());
    good.insert("count".to_owned(), "42".to_owned());
    good.insert("prio".to_owned(), "high".to_owned());
    good.insert("due".to_owned(), "2026-12-05".to_owned());
    good.insert("to".to_owned(), "Ada <ada@example.com>".to_owned());
    let ok = validate_values(&form, &good).unwrap();
    assert_eq!(ok.values["title"], "Hello");
    assert_eq!(ok.values["prio"], "high");
    assert_eq!(ok.values["due"], "2026-12-05");
}

#[test]
fn html_rawtext_with_multibyte_utf8_never_panics_and_cid_rejects_https() {
    let html = "\
<script>const s = '日本語🎉😀';</script>\
<style>.é { content: '🚀'; }</style>\
<textarea>Türkçe şğüöçı</textarea>\
<p>Visible</p>\
<img src='Cid:local' alt='ok'>\
<img src='cId:remote' alt='blocked'>";
    let mut images = BTreeMap::new();
    images.insert("local".to_owned(), "inline.png".to_owned());
    images.insert(
        "remote".to_owned(),
        "https://tracker.example/pixel.png".to_owned(),
    );
    let doc = compile_html(html, None, &[], &images, &[], false);
    assert!(doc.runs.iter().any(|r| r.text == "Visible"));
    assert!(doc.runs.iter().any(|r| r.target == "inline.png"));
    assert!(
        !doc.runs
            .iter()
            .any(|r| r.target.contains("tracker.example"))
    );
    assert!(doc.runs.iter().any(|r| r.text.contains("[image: blocked]")));
}
