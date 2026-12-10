use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

use flash_search::{Boosts, CHUNK, FoldedQuery, Matcher, Query, Sink, fold};

use super::BangsPlugin;
use super::parse::{ParsedBang, is_valid_trigger, parse_bang_query};
use super::table::BANGS;
use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::plugin::{Plugin, RowInput, RowScratch};
use crate::plugins::quicklinks::{QuicklinksFeatures, QuicklinksPlugin};
use crate::row_actions::{ActionsOut, RowActionKind, RowPlace};
use crate::settings::read_document;
use crate::shortcuts::Shortcuts;

fn search_plugin(
    plugin: &BangsPlugin,
    raw: &str,
) -> Vec<(RecordKind, String, String, String, String, String)> {
    let view = plugin.view();
    let mut folded = FoldedQuery::new();
    folded.set(&fold(raw));
    assert!(plugin.runs_for(Scope::Root, &folded));
    let mut matcher = flash_search::DefaultMatcher::default();
    matcher.prepare(&folded);
    let mut candidates = Vec::new();
    let mut query = Query {
        raw,
        folded: &folded,
        matcher: &mut matcher,
        candidates: &mut candidates,
        chunk: CHUNK,
        boosts: Boosts::EMPTY,
    };
    let mut sink = Sink::new(32);
    view.search(&mut query, &mut sink);
    let hits = sink.finish().to_vec();
    let input = RowInput {
        raw,
        folded: &folded,
        query_no: 1,
    };
    let mut rows = Vec::new();
    let mut scratch = RowScratch::default();
    for hit in &hits {
        scratch.clear();
        if let Some(row) = view.row(hit, &input, &mut scratch) {
            rows.push((
                row.kind,
                row.title.to_owned(),
                row.subtitle.to_owned(),
                row.accessory.to_owned(),
                row.icon_key.to_owned(),
                row.stable_id.to_owned(),
            ));
        }
    }
    rows
}

#[test]
fn static_table_has_150_sorted_unique_https_bangs_with_query() {
    assert_eq!(BANGS.len(), 150);
    let mut seen = HashSet::new();
    for pair in BANGS.windows(2) {
        assert!(
            pair[0].trigger < pair[1].trigger,
            "BANGS not strictly sorted at {} >= {}",
            pair[0].trigger,
            pair[1].trigger
        );
    }
    for entry in &BANGS {
        assert!(seen.insert(entry.trigger), "duplicate {}", entry.trigger);
        assert!(
            is_valid_trigger(entry.trigger),
            "invalid trigger {}",
            entry.trigger
        );
        assert!(
            entry.url_template.starts_with("https://"),
            "non-https url for {}",
            entry.trigger
        );
        assert!(
            entry.url_template.contains("{query}"),
            "missing placeholder for {}",
            entry.trigger
        );
        assert!(
            !entry.url_template.contains("12ft.io") && !entry.url_template.contains("freedium.cfd"),
            "dead proxy domain in {}",
            entry.trigger
        );
    }
    let required = [
        "g", "ddg", "bing", "yt", "w", "wtr", "maps", "img", "news", "scholar", "gh", "ghr", "mdn",
        "npm", "crates", "docs", "so", "pypi", "brew", "go", "rust", "swift", "apple", "caniuse",
        "regex", "hn", "lobsters", "reddit", "x", "li", "tr", "en", "tdk", "tureng", "deepl",
        "imdb", "rt", "spotify", "amz", "ebay", "wiki", "arch", "nix", "docker", "k8s", "aws",
        "gcp", "cf", "vercel", "figma", "notion", "linear", "jira", "wayback", "archive", "12ft",
        "freedium", "pdf",
    ];
    for req in required {
        assert!(seen.contains(req), "missing required bang !{req}");
    }
}

#[test]
fn parser_handles_prefix_suffix_autocomplete_and_ignores_prose() {
    assert_eq!(parse_bang_query("rust"), None);
    assert_eq!(parse_bang_query("hello!"), None);
    assert_eq!(parse_bang_query("hello! world"), None);
    assert_eq!(
        parse_bang_query("!"),
        Some(ParsedBang::Browse { query: "" })
    );
    assert_eq!(
        parse_bang_query("rustlings !"),
        Some(ParsedBang::Browse { query: "rustlings" })
    );
    assert_eq!(
        parse_bang_query("!g"),
        Some(ParsedBang::Prefix { prefix: "g" })
    );
    assert_eq!(
        parse_bang_query("  !gh  "),
        Some(ParsedBang::Prefix { prefix: "gh" })
    );
    assert_eq!(
        parse_bang_query("!gh rustlings"),
        Some(ParsedBang::Exact {
            trigger: "gh",
            query: "rustlings",
        })
    );
    assert_eq!(
        parse_bang_query("rustlings   !gh"),
        Some(ParsedBang::Exact {
            trigger: "gh",
            query: "rustlings",
        })
    );
}

#[test]
fn runs_for_exits_early_when_disabled_or_no_bang_byte() {
    let off = BangsPlugin::new(false, false, None, None);
    let mut f = FoldedQuery::new();
    f.set("!gh rust");
    assert!(!off.runs_for(Scope::Root, &f));

    let on = BangsPlugin::new(true, false, None, None);
    assert!(!on.runs_for(Scope::Files, &f));
    let mut plain = FoldedQuery::new();
    plain.set("rust cargo");
    assert!(!on.runs_for(Scope::Root, &plain));
    assert!(on.runs_for(Scope::Root, &f));
}

#[test]
fn prefix_suffix_autocomplete_percent_encoding_and_actions() {
    let plugin = BangsPlugin::new(true, true, None, None);
    assert_eq!(plugin.id(), PluginId::BANGS);
    assert!(!plugin.learns());

    // Prefix + Turkish / RFC 3986 special characters.
    let prefix_rows = search_plugin(&plugin, "!tr çay & kahve #1?x=y");
    assert_eq!(prefix_rows.len(), 1);
    let (kind, _, url, acc, icon_key, sid) = &prefix_rows[0];
    assert_eq!(*kind, RecordKind::Bang);
    assert_eq!(acc, "!tr");
    assert_eq!(sid, "tr");
    assert_eq!(icon_key, url);
    assert!(url.starts_with("https://translate.google.com/?sl=auto&tl=tr&text="));
    assert!(url.contains("%C3%A7ay%20%26%20kahve%20%231%3Fx%3Dy"));

    // Suffix syntax gives identical URL!
    let suffix_rows = search_plugin(&plugin, "çay & kahve #1?x=y !tr");
    assert_eq!(suffix_rows, prefix_rows);

    // Paywall preset bang (!archive).
    let paywall = search_plugin(&plugin, "https://example.com/post !archive");
    assert_eq!(paywall.len(), 1);
    assert_eq!(paywall[0].1, "Open Without Paywall");
    assert_eq!(
        paywall[0].2,
        "https://archive.today/newest/https%3A%2F%2Fexample.com%2Fpost"
    );

    // Primary activates OpenUrl, Alternate opens WebPanel when enabled, CopyUrl in row_actions.
    assert_eq!(
        plugin.activate("tr", url, Pick::Primary).unwrap(),
        Action::OpenUrl(url.clone())
    );
    assert_eq!(
        plugin.activate("tr", url, Pick::Alternate).unwrap(),
        Action::OpenWebPanel(url.clone())
    );
    let mut out = ActionsOut::new(RowPlace::Search, false);
    plugin.row_actions("tr", RowPlace::Search, &mut out);
    assert!(
        out.finish()
            .iter()
            .any(|a| a.kind == RowActionKind::CopyUrl)
    );

    // Autocomplete for bare `!` and prefix `!g`.
    let browse = search_plugin(&plugin, "!");
    assert_ne!(browse.len(), 0);
    let g_prefix = search_plugin(&plugin, "!g");
    assert_eq!(g_prefix[0].5, "g");
    assert!(g_prefix.iter().any(|r| r.5 == "gh"));
}

#[test]
fn quicklink_overrides_by_bang_name_unprefixed_keyword_and_alias() {
    let ql = Arc::new(QuicklinksPlugin::with_features(
        QuicklinksFeatures {
            web_panel: true,
            text_records: true,
            arguments: false,
        },
        None,
        None,
        PathBuf::from("/tmp"),
    ));
    let mut ops = Vec::new();
    let empty: [&str; 0] = [];
    // Seeded multi-word Google Search must NOT override `!g`.
    ql.add(
        "Google Search",
        "https://www.google.com/search?q={query}",
        empty,
        |o| {
            ops.extend(o);
            Ok(())
        },
    )
    .unwrap();
    // Explicit `!ddg` overrides `!ddg`.
    let ddg_id = ql
        .add(
            "!ddg",
            "https://lite.duckduckgo.com/?q={query}",
            empty,
            |o| {
                ops.extend(o);
                Ok(())
            },
        )
        .unwrap();
    // Unprefixed `gh` matches built-in trigger `gh` without `!` and overrides `!gh`.
    let gh_id = ql
        .add(
            "gh",
            "https://git.corp.example/search?q={query}",
            empty,
            |o| {
                ops.extend(o);
                Ok(())
            },
        )
        .unwrap();
    // Custom `!work` bang (not in built-in table).
    let work_id = ql
        .add("!work", "https://work.example/q/{query}", empty, |o| {
            ops.extend(o);
            Ok(())
        })
        .unwrap();
    // Alias `!so` on a separate quicklink overrides `!so`.
    let so_id = ql
        .add(
            "Internal Q&A",
            "https://qa.corp.example/search?q={query}",
            empty,
            |o| {
                ops.extend(o);
                Ok(())
            },
        )
        .unwrap();

    let shortcuts = Arc::new(Shortcuts::new());
    let table = read_document(&format!(
        "aliases = {{ \"quicklinks:{so_id}\" = [\"!so\"] }}"
    ))
    .unwrap();
    shortcuts.rebuild(&table);

    let plugin = BangsPlugin::new(true, true, Some(Arc::clone(&ql)), Some(shortcuts));

    // Built-in `!g` still wins because "Google Search" is multi-word.
    let g_rows = search_plugin(&plugin, "!g flash");
    assert_eq!(g_rows.len(), 1);
    assert_eq!(g_rows[0].5, "g");
    assert_eq!(g_rows[0].2, "https://www.google.com/search?q=flash");

    // `!ddg` is overridden (and built-in `!ddg` suppressed -> only 1 row!).
    let ddg_rows = search_plugin(&plugin, "!ddg privacy");
    assert_eq!(ddg_rows.len(), 1);
    assert_eq!(ddg_rows[0].5, format!("ql:{ddg_id}"));
    assert_eq!(ddg_rows[0].2, "https://lite.duckduckgo.com/?q=privacy");
    assert_eq!(
        plugin
            .activate(&ddg_rows[0].5, "privacy", Pick::Primary)
            .unwrap(),
        Action::OpenUrl("https://lite.duckduckgo.com/?q=privacy".to_owned())
    );

    // Unprefixed `gh` overrides `!gh`.
    let github_rows = search_plugin(&plugin, "flash !gh");
    assert_eq!(github_rows.len(), 1);
    assert_eq!(github_rows[0].5, format!("ql:{gh_id}"));
    assert_eq!(github_rows[0].2, "https://git.corp.example/search?q=flash");

    // Alias `!so` overrides `!so`.
    let so_rows = search_plugin(&plugin, "!so lifetimes");
    assert_eq!(so_rows.len(), 1);
    assert_eq!(so_rows[0].5, format!("ql:{so_id}"));
    assert_eq!(so_rows[0].2, "https://qa.corp.example/search?q=lifetimes");

    // Custom `!work` triggers cleanly and outranks built-in `!wolfram` in `!wo` autocomplete.
    let work_rows = search_plugin(&plugin, "!work sprint 4");
    assert_eq!(work_rows.len(), 1);
    assert_eq!(work_rows[0].5, format!("ql:{work_id}"));
    assert_eq!(work_rows[0].2, "https://work.example/q/sprint%204");
    let w_auto = search_plugin(&plugin, "!wo");
    assert_eq!(w_auto.len(), 2);
    assert_eq!(w_auto[0].5, format!("ql:{work_id}"));
    assert_eq!(w_auto[1].5, "wolfram");
}
