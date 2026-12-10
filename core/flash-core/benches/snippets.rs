//! Snippets inside the core: every typed key through `Core::key_typed`
//! (the strictest budget), and a root query over apps plus snippets.

use crate::support;
use crate::typing;

use std::hint::black_box;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use criterion::{Criterion, criterion_group};
use flash_core::{
    ClipItem, ClipKind, Core, CoreClock, CoreConfig, DecimalSeparator, Key, KeyDecision, Snippet,
    SnippetRenderRequest, SnippetsView,
};
use flash_search::KeywordSet;

use crate::core_support::{BENCH_NOW_MS, apps_core_seeded, request, search, wait_for};

const BENCH_RANDOM_KEY: [u8; 32] = [0x5A; 32];

fn template_core(name: &str, seed_fn: impl FnOnce(&Path)) -> Core {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../target/bench-tmp")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    seed_fn(&dir);
    Core::new(CoreConfig {
        data_dir: dir,
        clock: Some(Arc::new(CoreClock::fixed(BENCH_NOW_MS))),
        decimal_separator: DecimalSeparator::Dot,
        snippet_templates: true,
        random_key: Some(BENCH_RANDOM_KEY),
        ..CoreConfig::default()
    })
    .unwrap_or_else(|e| panic!("start template core: {e}"))
}

// Typical snippet names; only "Mail signature" holds both words of the query, so 10 of the 200
// match it, as a real list would, instead of a block full of near-identical rows.
const NAMES: [&str; 20] = [
    "Mail signature",
    "Home address",
    "Meeting link",
    "Reply thanks",
    "Phone number",
    "Bank details",
    "Out of office",
    "Greeting",
    "Code review note",
    "Bug report template",
    "Shipping address",
    "Invoice footer",
    "Standup update",
    "Calendar invite",
    "Support answer",
    "Release notes",
    "Interview follow-up",
    "Weekly report",
    "Short bio",
    "Tax number",
];

/// Writes the snippets into db/flash.db before the core starts.
fn seed(dir: &Path, snippets: &[typing::Snippet]) {
    let db = flash_core::db_dir(dir);
    std::fs::create_dir_all(&db).unwrap_or_else(|e| panic!("db folder: {e}"));
    let today = flash_store::CivilDate {
        year: 2026,
        month: 11,
        day: 25,
    };
    let mut writer = flash_store::open(&db, today)
        .unwrap_or_else(|e| panic!("open: {e}"))
        .writer;
    let ops: Vec<flash_store::WriteOp> = (1_i64..)
        .zip(snippets)
        .map(|(id, s)| flash_store::WriteOp::SnippetPut {
            id,
            name: s.name.clone(),
            keyword: s.keyword.clone(),
            text: s.text.clone(),
            tags: String::new(),
            sync_id: None,
        })
        .collect();
    writer.apply(&ops).unwrap_or_else(|e| panic!("seed: {e}"));
}

fn key_typed_1k(c: &mut Criterion) {
    let stream = typing::stream_1k();
    let set = KeywordSet::build(stream.snippets.iter().map(|s| s.keyword.as_str()));
    assert_eq!(set.disabled_count(), 0);
    let (core, _rx) = apps_core_seeded("snippets-keys", None, |dir| seed(dir, &stream.snippets));
    let expanded = stream
        .keys
        .iter()
        .filter(|&&k| {
            matches!(
                core.key_typed(k).unwrap_or_else(|e| panic!("key: {e}")),
                KeyDecision::Expand(_)
            )
        })
        .count();
    assert!(expanded >= 5, "the stream expands only {expanded} times");
    let mut group = c.benchmark_group("snippets");
    group.bench_function("key_typed_1k", |b| {
        b.iter(|| {
            // A fresh window and no echo, so every iteration sees the same decisions.
            core.key_typed(Key::Other)
                .unwrap_or_else(|e| panic!("key: {e}"));
            for &key in &stream.keys {
                black_box(
                    core.key_typed(black_box(key))
                        .unwrap_or_else(|e| panic!("key: {e}")),
                );
            }
        });
    });
    group.finish();
}

/// The `keystroke_all` setup (quicklinks, aliases, hotkeys over 1000 apps) plus 200 snippets.
fn keystroke_root(c: &mut Criterion) {
    let stream = typing::stream_1k();
    let snippets: Vec<typing::Snippet> = stream
        .snippets
        .into_iter()
        .take(200)
        .enumerate()
        .map(|(i, s)| typing::Snippet {
            name: format!("{} {i}", NAMES[i % NAMES.len()]),
            ..s
        })
        .collect();
    let (core, rx) = apps_core_seeded("snippets-root", None, |dir| seed(dir, &snippets));
    for i in 0..50 {
        core.quicklink_add(&format!("link {i}"), "https://example.com/search?q={query}")
            .unwrap_or_else(|e| panic!("quicklink: {e}"));
    }
    let apps = support::apps(1000);
    for (i, app) in apps.iter().take(10).enumerate() {
        core.alias_add(&format!("apps:{}", app.id), &format!("al{i}"))
            .unwrap_or_else(|e| panic!("alias: {e}"));
        core.alias_add(&format!("quicklinks:{}", i + 1), &format!("ql{i}"))
            .unwrap_or_else(|e| panic!("alias: {e}"));
        core.hotkey_set(&format!("apps:{}", app.id), &format!("ctrl+alt+Digit{i}"))
            .unwrap_or_else(|e| panic!("hotkey: {e}"));
    }
    let first = search(&core, &rx, "mail sig");
    assert!(
        first.titles.iter().any(|t| t.starts_with("Mail signature")),
        "{:?}",
        first.titles
    );
    let req = request("mail sig");
    let mut group = c.benchmark_group("snippets");
    group.sample_size(200);
    group.bench_function("keystroke_root", |b| {
        b.iter(|| {
            let n = core
                .search(black_box(&req))
                .unwrap_or_else(|e| panic!("search: {e}"));
            wait_for(&rx, n);
        });
    });
    group.finish();
}

fn key_typed_templates_1k(c: &mut Criterion) {
    let mut stream = typing::stream_1k();
    for (i, s) in stream.snippets.iter_mut().enumerate() {
        if i % 10 == 0 {
            s.text = format!("{} {{date format=\"yyyy-MM-dd\"}}", s.text);
        }
    }
    let core = template_core("snippets-keys-templates", |dir| seed(dir, &stream.snippets));
    let mut group = c.benchmark_group("snippets");
    group.bench_function("key_typed_templates_1k", |b| {
        b.iter(|| {
            core.key_typed(Key::Other)
                .unwrap_or_else(|e| panic!("key: {e}"));
            for &key in &stream.keys {
                black_box(
                    core.key_typed(black_box(key))
                        .unwrap_or_else(|e| panic!("key: {e}")),
                );
            }
        });
    });
    group.finish();
}

fn render_text(c: &mut Criterion) {
    let core = template_core("snippets-render-text", |_| {});
    let mut template = String::with_capacity(1100);
    template.push_str(
        "Date: {date} / Offset: {date format=\"yyyy-MM-dd\" offset=\"+2d\" | uppercase}\n\
         ID: {uuid | lowercase}\n\
         Body: [{cursor}] ",
    );
    while template.len() < 1024 {
        template.push_str("Quick brown fox jumps over the lazy dog. ");
    }
    let req = SnippetRenderRequest::default();
    let check = core
        .snippet_render(&template, &req)
        .unwrap_or_else(|e| panic!("render_text: {e}"));
    assert!(check.text.len() > 900);
    let mut group = c.benchmark_group("snippets");
    group.bench_function("render_text", |b| {
        b.iter(|| {
            black_box(
                core.snippet_render(black_box(&template), black_box(&req))
                    .unwrap_or_else(|e| panic!("render: {e}")),
            );
        });
    });
    group.finish();
}

fn render_clipboard(c: &mut Criterion) {
    let core = template_core("snippets-render-clip", |_| {});
    let payload = "clip-payload-".repeat(320); // ~4 KiB
    let item = ClipItem {
        kind: ClipKind::Text,
        text: &payload,
        html: &[],
        rtf: &[],
        png: &[],
        paths: &[],
        source_app: "",
    };
    core.clipboard_changed(&item)
        .unwrap_or_else(|e| panic!("clip: {e}"));
    core.flush(std::time::Duration::from_secs(5))
        .unwrap_or_else(|e| panic!("flush: {e}"));
    let req = SnippetRenderRequest::default();
    let check = core
        .snippet_render("{clipboard}", &req)
        .unwrap_or_else(|e| panic!("render_clipboard: {e}"));
    assert!(check.text.len() >= 4000);
    let mut group = c.benchmark_group("snippets");
    group.bench_function("render_clipboard", |b| {
        b.iter(|| {
            black_box(
                core.snippet_render(black_box("{clipboard}"), black_box(&req))
                    .unwrap_or_else(|e| panic!("render: {e}")),
            );
        });
    });
    group.finish();
}

fn build_10k_rows(with_braces: bool) -> Vec<Snippet> {
    (1_usize..=10_000)
        .map(|i| {
            let text = if !with_braces {
                format!("Standard snippet body number {i} for everyday replies.")
            } else if i % 10 == 0 {
                format!("{{\"id\": {i}, \"date\": \"{{date format=\\\"yyyy-MM-dd\\\"}}\"}}")
            } else {
                format!("fn item_{i}(x: i32) {{ return x + {i}; }}")
            };
            Snippet {
                id: i64::try_from(i).unwrap_or(0),
                name: format!("{} {i}", NAMES[i % NAMES.len()]),
                keyword: format!(";s{i:05}"),
                text,
                tags: String::new(),
                is_disabled: false,
            }
        })
        .collect()
}

fn view_build_10k(c: &mut Criterion) {
    let plain = build_10k_rows(false);
    let braces = build_10k_rows(true);
    let mut group = c.benchmark_group("snippets");
    group.sample_size(20);
    group.bench_function("view_build_10k", |b| {
        b.iter(|| black_box(SnippetsView::from_snippets(black_box(&plain))));
    });
    group.bench_function("view_build_10k_braces", |b| {
        b.iter(|| black_box(SnippetsView::from_snippets(black_box(&braces))));
    });
    group.finish();
}

criterion_group!(
    benches,
    key_typed_1k,
    keystroke_root,
    key_typed_templates_1k,
    render_text,
    render_clipboard,
    view_build_10k
);
