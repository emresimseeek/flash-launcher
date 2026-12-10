//! Root blocks in parts (Results, then Files, then the fallback rows), the root file match rule,
//! bundles as packages, and the fallbacks plugin through a real core.

use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::core::Core;
use crate::error::ErrorKind;
use crate::plugins::fallbacks::FallbackEdit;
#[cfg(target_os = "macos")]
use crate::plugins::files::test_support::start_with_home;
use crate::plugins::files::test_support::{
    FLUSH, Fixture, config_text, root, start_flagged, start_with, touch,
};
use crate::test_support::block::u32_at;
use crate::test_support::fallbacks::{
    OFF, ON, fallback_list, keys, last, sections, start, start_empty, titles_of,
};
use crate::test_support::records::app;

// ---- sections -----------------------------------------------------------------------------------

#[test]
fn root_blocks_put_results_then_files() {
    let (f, _) = start("parts", OFF);
    // The file is a prefix match and the app a word-start one, so by rank the file would lead.
    f.core
        .apps_sync(&[app("com.example.notes", "Notes Budget")])
        .unwrap();
    let blocks = f.root_numbered("budget");
    assert_eq!(blocks.len(), 2, "a fast and a files block");
    let (q, b, rows) = blocks.last().unwrap();
    assert_eq!(rows[0].title, "Notes Budget", "{rows:?}");
    let files = titles_of(rows, PluginId::FILES);
    assert!(files.len() >= 2, "{rows:?}");
    assert!(
        rows[1..].iter().all(|r| r.plugin == PluginId::FILES),
        "{rows:?}"
    );
    assert_eq!(
        sections(&f, *q, *b),
        (1, u32::try_from(files.len()).unwrap(), 0)
    );
    // The files keep their own rank order inside their part.
    assert_eq!(files[0], "budget-2026.xlsx", "{files:?}");
}

#[test]
fn an_aliased_file_stays_in_results() {
    let (f, t) = start("aliased", OFF);
    let key = format!("files:{}", t.join("README.md").to_str().unwrap());
    f.core.alias_add(&key, "rdq").unwrap();
    let (q, b, rows) = last(&f, "rdq");
    assert_eq!(rows[0].title, "README.md", "{rows:?}");
    let (results, files, _) = sections(&f, q, b);
    assert_eq!(results, 1, "{rows:?}");
    assert_eq!(files, 0, "{rows:?}");
}

#[test]
fn block_sections_match_the_rows() {
    let (f, _) = start("counts", ON);
    f.core
        .apps_sync(&[app("com.example.notes", "Notes Budget")])
        .unwrap();
    let blocks = f.root_numbered("budget");
    assert_eq!(blocks.len(), 2);
    let (q, fast, fast_rows) = &blocks[0];
    let (_, slow, slow_rows) = &blocks[1];
    let (r, fl, fb) = sections(&f, *q, *fast);
    assert_eq!((r + fl + fb) as usize, fast_rows.len());
    assert_eq!((r, fl), (1, 0), "the fast block has no file rows yet");
    let (r2, f2, fb2) = sections(&f, *q, *slow);
    assert_eq!((r2 + f2 + fb2) as usize, slow_rows.len());
    assert!(f2 >= 2);
    assert_eq!(fb, fb2, "both blocks end with the same section");
    assert!(fb >= 2, "Search Files and Clipboard History at least");
    // A newer delivered query supersedes both.
    let _ = last(&f, "readme");
    assert_eq!(
        f.core.block_sections(*q, *slow).map_err(|e| e.kind()),
        Err(ErrorKind::NotFound)
    );
}

#[test]
fn an_empty_window_block_has_no_search_sections() {
    let (f, _) = start("home-parts", ON);
    let (block, _) = f.core.home(&crate::home::HomeRequest::default()).unwrap();
    let q = u64::from_le_bytes(block[8..16].try_into().unwrap());
    let b = u64::from_le_bytes(block[24..32].try_into().unwrap());
    assert_eq!(
        f.core.block_sections(q, b).map_err(|e| e.kind()),
        Err(ErrorKind::InvalidArgument)
    );
}

// ---- root ranking -------------------------------------------------------------------------------

#[test]
fn a_root_file_needs_a_contiguous_or_word_start_match() {
    let (f, _) = start("fuzzy-root", OFF);
    let root_files: Vec<String> = f
        .root_blocks("bdgt")
        .iter()
        .flat_map(|rows| titles_of(rows, PluginId::FILES))
        .collect();
    assert!(root_files.is_empty(), "{root_files:?}");
    let (_, _, scoped) = f.search_in("bdgt", Scope::Files, 1);
    assert_eq!(scoped[0].title, "budget-2026.xlsx", "{scoped:?}");
}

#[test]
fn dockr_ranks_docker_first() {
    let base = root("dockr");
    let t = base.join("tree");
    // A fuzzy-only file name and an app one typo away.
    touch(&t.join("notes/dock-report.txt"));
    let f = start_flagged(&base.join("data"), &[&t], None, OFF);
    f.scan();
    f.core
        .apps_sync(&[app("com.docker.docker", "Docker")])
        .unwrap();
    let (_, _, rows) = last(&f, "dockr");
    assert_eq!(rows[0].title, "Docker", "{rows:?}");
    assert!(titles_of(&rows, PluginId::FILES).is_empty(), "{rows:?}");
}

#[cfg(target_os = "macos")]
#[test]
fn an_xcresult_bundle_is_a_package() {
    let base = root("xcresult");
    let t = base.join("tree");
    touch(&t.join("build/run.xcresult/Data/xqzvjk-data.bin"));
    let f = start_flagged(&base.join("data"), &[&t], None, OFF);
    f.scan();
    let inside: Vec<String> = f
        .root_blocks("xqzvjk")
        .iter()
        .flat_map(|rows| titles_of(rows, PluginId::FILES))
        .collect();
    assert!(inside.is_empty(), "{inside:?}");
    assert_eq!(f.titles("xqzvjk"), Vec::<String>::new());
    assert_eq!(f.titles("run.xcresult"), ["run.xcresult"]);
}

#[cfg(target_os = "macos")]
#[test]
fn an_app_link_in_an_app_folder_is_hidden_in_root() {
    let base = root("app-link");
    let home = base.join("home");
    let target = base.join("system/Quokkalink.app");
    touch(&target.join("Contents/Info.plist"));
    std::fs::create_dir_all(home.join("Applications")).unwrap();
    let link = home.join("Applications/Quokkalink.app");
    if !link.exists() {
        std::os::unix::fs::symlink(&target, &link).unwrap();
    }
    touch(&home.join("Downloads/quokkalink-notes.txt"));
    let f = start_with_home(&base.join("data"), &[&home], &home);
    f.scan();
    let root_files: Vec<String> = f
        .root_blocks("quokkalink")
        .iter()
        .flat_map(|rows| titles_of(rows, PluginId::FILES))
        .collect();
    assert!(
        !root_files.iter().any(|t| t == "Quokkalink.app"),
        "{root_files:?}"
    );
    assert!(
        root_files.iter().any(|t| t == "quokkalink-notes.txt"),
        "{root_files:?}"
    );
}

// ---- the fallback section -----------------------------------------------------------------------

#[test]
fn zero_results_list_only_the_fallbacks() {
    let (f, _) = start("zero", ON);
    let blocks = f.root_numbered("xqzvjk");
    assert_ne!(blocks.len(), 0);
    for (q, b, rows) in &blocks {
        assert_eq!(rows[0].title, "Search Files", "{rows:?}");
        assert!(rows.iter().all(|r| r.plugin == PluginId::FALLBACKS));
        assert_eq!(sections(&f, *q, *b), (0, 0, 2));
        assert_eq!(
            f.core.activate(*q, *b, 0, Pick::Primary).unwrap(),
            Action::SearchList("files\nxqzvjk".to_owned())
        );
    }
}

#[test]
fn the_fallbacks_end_every_root_block() {
    let f = start_empty("long", ON);
    let many: Vec<_> = (0..60)
        .map(|i| app(&format!("com.example.a{i}"), &format!("Alpha {i}")))
        .collect();
    f.core.apps_sync(&many).unwrap();
    let (q, b, rows) = last(&f, "alpha");
    assert_eq!(rows.len(), 50 + 2, "limit rows, then the section");
    assert_eq!(sections(&f, q, b), (50, 0, 2));
    let tail: Vec<&str> = rows[50..].iter().map(|r| r.title.as_str()).collect();
    assert_eq!(tail, ["Search Files", "Clipboard History"]);
    assert!(rows[50..].iter().all(|r| r.matches == 0), "no highlights");
    assert_eq!(rows[50].kind, RecordKind::Command as u16);
    // A later page carries no section.
    let (q, b, page) = f.root_page("alpha", 5, 50).pop().unwrap();
    assert_eq!(page.len(), 5, "{page:?}");
    assert_eq!(sections(&f, q, b), (5, 0, 0));
}

#[test]
fn order_and_hidden_follow_the_settings() {
    let f = start_empty("order", ON);
    let a = f
        .core
        .quicklink_add("Alpha", "https://a.test/?q={query}")
        .unwrap();
    let b = f
        .core
        .quicklink_add("Beta", "https://b.test/?q={query}")
        .unwrap();
    let plain = f.core.quicklink_add("Plain", "https://p.test/").unwrap();
    assert_eq!(
        keys(&f.core),
        [
            "commands:files.search",
            "commands:clipboard.history",
            &format!("quicklinks:{a}"),
            &format!("quicklinks:{b}"),
        ],
        "a quicklink without {{query}} is not offered"
    );
    f.core
        .setting_set(
            "fallbacks.order",
            &format!("[\"quicklinks:{b}\", \"quicklinks:999\", \"commands:clipboard.history\"]"),
        )
        .unwrap();
    f.core
        .setting_set(
            "fallbacks.hidden",
            &format!("[\"commands:files.search\", \"commands:clipboard.history\", \"quicklinks:{plain}\"]"),
        )
        .unwrap();
    f.core.flush(FLUSH).unwrap();
    let list = fallback_list(&f.core);
    let shown: Vec<(&str, bool)> = list.iter().map(|e| (e.0.as_str(), e.3)).collect();
    assert_eq!(
        shown,
        [
            (format!("quicklinks:{b}").as_str(), false),
            ("commands:clipboard.history", false),
            (format!("quicklinks:{a}").as_str(), false),
            ("commands:files.search", true),
        ],
        "an explicit order wins over hidden, a missing quicklink is ignored"
    );
    let (_, _, rows) = last(&f, "zzqx");
    let titles: Vec<&str> = rows.iter().map(|r| r.title.as_str()).collect();
    assert_eq!(titles, ["Beta", "Clipboard History", "Alpha"]);
}

#[test]
fn a_new_query_quicklink_joins_the_end() {
    let f = start_empty("joins", ON);
    f.core
        .setting_set("fallbacks.order", "[\"commands:clipboard.history\"]")
        .unwrap();
    f.core.flush(FLUSH).unwrap();
    let id = f
        .core
        .quicklink_add("Gamma", "https://g.test/{query}")
        .unwrap();
    let (_, _, rows) = last(&f, "zzqx");
    let titles: Vec<&str> = rows.iter().map(|r| r.title.as_str()).collect();
    assert_eq!(titles, ["Clipboard History", "Search Files", "Gamma"]);
    f.core.quicklink_remove(id).unwrap();
    let (_, _, rows) = last(&f, "zzqx");
    assert!(!rows.iter().any(|r| r.title == "Gamma"), "{rows:?}");
}

#[test]
fn a_quicklink_without_query_is_not_offered() {
    let f = start_empty("plain", ON);
    let id = f.core.quicklink_add("Docs", "https://docs.test/").unwrap();
    assert!(!keys(&f.core).contains(&format!("quicklinks:{id}")));
    let (_, _, rows) = last(&f, "zzqx");
    assert!(!rows.iter().any(|r| r.title == "Docs"));
    // Taking {query} later makes it eligible.
    f.core
        .quicklink_update(id, "Docs", "https://docs.test/?q={query}")
        .unwrap();
    assert!(keys(&f.core).contains(&format!("quicklinks:{id}")));
}

#[test]
fn a_quicklink_edit_shows_in_the_list_at_once() {
    let f = start_empty("fresh", OFF);
    let id = f
        .core
        .quicklink_add("Delta", "https://d.test/{query}")
        .unwrap();
    assert!(keys(&f.core).contains(&format!("quicklinks:{id}")));
    f.core
        .quicklink_update(id, "Delta", "https://d.test/")
        .unwrap();
    assert!(!keys(&f.core).contains(&format!("quicklinks:{id}")));
    f.core
        .quicklink_update(id, "Delta 2", "https://d.test/{query}")
        .unwrap();
    assert!(
        fallback_list(&f.core)
            .iter()
            .any(|e| e.0 == format!("quicklinks:{id}") && e.1 == "Delta 2")
    );
    f.core.quicklink_remove(id).unwrap();
    assert!(!keys(&f.core).contains(&format!("quicklinks:{id}")));
}

#[test]
fn a_fallback_quicklink_gets_the_whole_query() {
    let f = start_empty("whole", ON);
    let gh = f
        .core
        .quicklink_add("gh", "https://github.com/search?q={query}")
        .unwrap();
    let _web = f
        .core
        .quicklink_add("Web", "https://web.test/?q={query}")
        .unwrap();
    let (q, b, rows) = last(&f, "gh rust");
    let web = rows.iter().position(|r| r.title == "Web").unwrap();
    assert_eq!(
        f.core
            .activate(q, b, u32::try_from(web).unwrap(), Pick::Primary)
            .unwrap(),
        Action::OpenUrl("https://web.test/?q=gh%20rust".to_owned())
    );
    let keyword = rows.iter().position(|r| r.title == "gh").unwrap();
    assert_eq!(
        f.core
            .activate(q, b, u32::try_from(keyword).unwrap(), Pick::Primary)
            .unwrap(),
        Action::OpenUrl("https://github.com/search?q=rust".to_owned())
    );
    let _ = gh;
}

#[test]
fn a_keyword_quicklink_is_not_repeated_in_the_fallbacks() {
    let f = start_empty("keyword", ON);
    f.core
        .quicklink_add("gh", "https://github.com/search?q={query}")
        .unwrap();
    let aliased = f
        .core
        .quicklink_add("Code Search", "https://code.test/?q={query}")
        .unwrap();
    f.core
        .alias_add(&format!("quicklinks:{aliased}"), "cs")
        .unwrap();
    for text in ["gh rust", "gh", "cs rust", "cs"] {
        let (q, b, rows) = last(&f, text);
        let (_, _, fallbacks) = sections(&f, q, b);
        let start = rows.len() - fallbacks as usize;
        let tail: Vec<&str> = rows[start..].iter().map(|r| r.title.as_str()).collect();
        let named = if text.starts_with("gh") {
            "gh"
        } else {
            "Code Search"
        };
        assert!(!tail.contains(&named), "{text}: {tail:?}");
        assert_eq!(
            rows.iter().filter(|r| r.title == named).count(),
            1,
            "{text}: {rows:?}"
        );
    }
}

#[test]
fn search_files_carries_the_text() {
    let f = start_empty("carry-files", ON);
    let (q, b, rows) = last(&f, "  report q3 ");
    let at = rows.iter().position(|r| r.title == "Search Files").unwrap();
    assert_eq!(
        f.core
            .activate(q, b, u32::try_from(at).unwrap(), Pick::Alternate)
            .unwrap(),
        Action::SearchList("files\nreport q3".to_owned())
    );
}

#[test]
fn clipboard_history_carries_the_text() {
    let f = start_empty("carry-clips", ON);
    let (q, b, rows) = last(&f, "zzqx");
    let at = rows
        .iter()
        .position(|r| r.title == "Clipboard History")
        .unwrap();
    assert_eq!(
        f.core
            .activate(q, b, u32::try_from(at).unwrap(), Pick::Primary)
            .unwrap(),
        Action::SearchList("clipboard\nzzqx".to_owned())
    );
}

#[test]
fn fallbacks_never_learn() {
    let f = start_empty("learn", ON);
    let (q, b, _) = last(&f, "zzqx");
    f.core.activate(q, b, 0, Pick::Primary).unwrap();
    f.core.flush(FLUSH).unwrap();
    let ranking = f.core.ranking_snapshot();
    assert!(
        ranking.frecency_of("fallbacks").is_none(),
        "no frecency row for a fallback"
    );
    assert!(
        ranking.picks_for("zzqx").is_empty(),
        "no query pick for a fallback"
    );
    let (_, home) = f.core.home(&crate::home::HomeRequest::default()).unwrap();
    assert_eq!(home.suggested, 0, "nothing is suggested");
}

#[test]
fn fallback_keys_cannot_be_pinned_aliased_or_hotkeyed() {
    let f = start_empty("refuse", ON);
    let (q, b, _) = last(&f, "zzqx");
    let key = f.core.row_item_key(q, b, 0).unwrap();
    assert_eq!(key, "fallbacks:commands:files.search");
    let invalid = Err(ErrorKind::InvalidArgument);
    assert_eq!(f.core.pin_set(&key, 0).map_err(|e| e.kind()), invalid);
    assert_eq!(f.core.alias_add(&key, "zz").map_err(|e| e.kind()), invalid);
    assert_eq!(
        f.core
            .hotkey_set(&key, "cmd+shift+KeyZ")
            .map_err(|e| e.kind()),
        invalid
    );
    assert_eq!(f.core.suggestion_hide(&key).map_err(|e| e.kind()), invalid);
}

#[test]
fn an_alias_on_a_command_keeps_its_fallback_row() {
    let f = start_empty("alias-command", ON);
    f.core.alias_add("commands:files.search", "sf").unwrap();
    f.core.flush(FLUSH).unwrap();
    for text in ["sf notes", "sf"] {
        let (_, _, rows) = last(&f, text);
        assert_eq!(
            titles_of(&rows, PluginId::FALLBACKS),
            ["Search Files", "Clipboard History"],
            "{text}: only a quicklink named by its keyword leaves the section"
        );
    }
}

#[test]
fn a_fallback_row_offers_enter_only() {
    let f = start_empty("fallback-actions", ON);
    f.core
        .quicklink_add("Web", "https://web.test/?q={query}")
        .unwrap();
    let (q, b, rows) = last(&f, "zzqx");
    let words: Vec<Vec<(crate::row_actions::RowActionKind, Pick, &str, &str)>> = rows
        .iter()
        .enumerate()
        .filter(|(_, r)| r.plugin == PluginId::FALLBACKS)
        .map(|(row, _)| {
            f.core
                .row_actions(q, b, u32::try_from(row).unwrap())
                .unwrap()
                .iter()
                .map(|a| {
                    (
                        a.kind,
                        a.pick,
                        crate::row_actions::static_text(&a.title),
                        crate::row_actions::static_text(&a.footer),
                    )
                })
                .collect()
        })
        .collect();
    let enter = |w: &'static str| {
        vec![(
            crate::row_actions::RowActionKind::Activate,
            Pick::Primary,
            w,
            w,
        )]
    };
    assert_eq!(
        words,
        [
            enter("Search Files"),
            enter("Open Clipboard History"),
            enter("Open Link")
        ]
    );
}

#[test]
fn without_the_flag_root_blocks_have_no_fallbacks() {
    let f = start_empty("off", OFF);
    let blocks = f.root_numbered("zzqx");
    for (q, b, rows) in &blocks {
        assert!(rows.is_empty(), "{rows:?}");
        assert_eq!(sections(&f, *q, *b), (0, 0, 0));
    }
    assert_eq!(keys(&f.core).len(), 2, "the list works without the flag");
}

#[test]
fn the_section_is_capped_at_12() {
    let f = start_empty("cap", ON);
    for i in 0..14 {
        f.core
            .quicklink_add(&format!("Site {i}"), "https://s.test/{query}")
            .unwrap();
    }
    let (q, b, rows) = last(&f, "zzqx");
    assert_eq!(rows.len(), 12);
    assert_eq!(sections(&f, q, b), (0, 0, 12));
    assert_eq!(fallback_list(&f.core).len(), 16, "the list is never cut");
}

#[test]
fn removing_a_quicklink_cleans_the_fallback_lists() {
    let f = start_empty("clean", ON);
    let id = f
        .core
        .quicklink_add("Epsilon", "https://e.test/{query}")
        .unwrap();
    let key = format!("quicklinks:{id}");
    f.core
        .setting_set("fallbacks.order", &format!("[\"{key}\"]"))
        .unwrap();
    f.core
        .setting_set("fallbacks.hidden", &format!("[\"{key}\"]"))
        .unwrap();
    f.core.quicklink_remove(id).unwrap();
    f.core.flush(FLUSH).unwrap();
    assert_eq!(f.core.setting_get("fallbacks.order").unwrap(), "[]");
    assert_eq!(f.core.setting_get("fallbacks.hidden").unwrap(), "[]");
}

#[test]
fn a_listed_quicklink_id_is_never_reused() {
    let f = start_empty("reuse", ON);
    f.core
        .setting_set("fallbacks.hidden", "[\"quicklinks:40\"]")
        .unwrap();
    f.core.flush(FLUSH).unwrap();
    let id = f
        .core
        .quicklink_add("Zeta", "https://z.test/{query}")
        .unwrap();
    assert!(id > 40, "{id}");
}

#[test]
fn fallback_settings_refuse_bad_keys() {
    let f = start_empty("bad", ON);
    f.core
        .setting_set("fallbacks.order", "[\"commands:clipboard.history\"]")
        .unwrap();
    for bad in [
        "[\"apps:com.apple.Safari\"]",
        "[\"commands:system.lock\"]",
        "[\"quicklinks:07\"]",
        "[\"commands:files.search\", \"commands:files.search\"]",
    ] {
        assert_eq!(
            f.core
                .setting_set("fallbacks.order", bad)
                .map_err(|e| e.kind()),
            Err(ErrorKind::InvalidArgument),
            "{bad}"
        );
        // The same list in a hand edit is a config error, and the last good settings stay.
        let text = format!("[fallbacks]\norder = {bad}\n");
        assert_eq!(
            crate::settings::parse(&text, &[&crate::plugins::fallbacks::FALLBACKS_SCHEMA])
                .map(|_| ())
                .map_err(|e| e.kind()),
            Err(ErrorKind::ConfigInvalid),
            "{bad}"
        );
    }
    assert_eq!(
        f.core.setting_get("fallbacks.order").unwrap(),
        "[\"commands:clipboard.history\"]"
    );
}

#[test]
fn fallback_lists_hold_500_entries() {
    let f = start_empty("five-hundred", ON);
    for i in 0..70 {
        f.core
            .quicklink_add(&format!("Q {i}"), "https://q.test/{query}")
            .unwrap();
    }
    let list = |n: usize| {
        let items: Vec<String> = (1..=n).map(|i| format!("\"quicklinks:{i}\"")).collect();
        format!("[{}]", items.join(", "))
    };
    f.core.setting_set("fallbacks.order", &list(500)).unwrap();
    f.core.setting_set("fallbacks.hidden", &list(500)).unwrap();
    assert_eq!(
        f.core
            .setting_set("fallbacks.order", &list(501))
            .map_err(|e| e.kind()),
        Err(ErrorKind::InvalidArgument)
    );
    f.core.flush(FLUSH).unwrap();
    assert_eq!(fallback_list(&f.core).len(), 72);
}

#[test]
fn the_package_list_joins_the_fingerprint() {
    use crate::plugins::files::FilesSettings;
    use crate::settings::{Table, Value};
    let mut values = Table::new();
    values.insert(
        "roots".to_owned(),
        Value::Array(vec![Value::String("/r".to_owned())]),
    );
    let settings = FilesSettings::from_table(&values, None);
    // The hash as it was before the package list joined it: roots, a separator, skip names and
    // the hidden switch.
    let old = flash_index::hash::Hasher::new()
        .write(settings.roots[0].as_bytes())
        .write(&[0])
        .write(&[1])
        .write(&[1])
        .finish();
    assert_ne!(settings.fingerprint, old, "an old index reads STALE once");
}

// ---- seeded web searches ------------------------------------------------------------------------

/// A core over `base`'s data and empty tree; dropping it joins the seed worker.
fn open_at(base: &std::path::Path, flags: (bool, bool)) -> Fixture {
    let t = base.join("tree");
    std::fs::create_dir_all(&t).unwrap();
    start_flagged(&base.join("data"), &[&t], None, flags)
}

fn names(core: &Core) -> Vec<String> {
    core.quicklinks()
        .unwrap()
        .into_iter()
        .map(|q| q.name)
        .collect()
}

#[test]
fn web_searches_are_seeded_once() {
    let base = root("seed-once");
    drop(open_at(&base, (true, true)));
    let f = open_at(&base, (true, true));
    assert_eq!(names(&f.core), ["Google Search", "DuckDuckGo Search"]);
    let google = f.core.quicklinks().unwrap()[0].id;
    f.core.quicklink_remove(google).unwrap();
    drop(f);
    drop(open_at(&base, (true, true)));
    let f = open_at(&base, (false, false));
    assert_eq!(
        names(&f.core),
        ["DuckDuckGo Search"],
        "a deleted seed stays deleted"
    );
    let (_, _, rows) = last(&open_at_fallbacks(&base), "zzqx");
    assert!(rows.iter().any(|r| r.title == "DuckDuckGo Search"));
}

// The same data with the rows on; the earlier fixture must be dropped before this opens.
fn open_at_fallbacks(base: &std::path::Path) -> Fixture {
    open_at(base, (true, false))
}

#[test]
fn a_matching_template_is_not_seeded_twice() {
    let base = root("seed-twice");
    let f = open_at(&base, (false, false));
    f.core
        .quicklink_add("My Google", "https://www.google.com/search?q={query}")
        .unwrap();
    drop(f);
    drop(open_at(&base, (false, true)));
    let f = open_at(&base, (false, false));
    assert_eq!(names(&f.core), ["My Google", "DuckDuckGo Search"]);
}

#[test]
fn no_seed_without_the_flag() {
    let base = root("seed-off");
    drop(open_at(&base, (true, false)));
    let f = open_at(&base, (false, false));
    assert_eq!(names(&f.core), Vec::<String>::new());
}

// ---- the empty window fills up ------------------------------------------------------------------

fn home_keys(f: &Fixture, fill_rows: u32) -> (Vec<String>, crate::home::HomeSections, u64, u64) {
    let (block, sections) = f
        .core
        .home(&crate::home::HomeRequest {
            fill_rows,
            ..crate::home::HomeRequest::default()
        })
        .unwrap();
    let q = u64::from_le_bytes(block[8..16].try_into().unwrap());
    let b = u64::from_le_bytes(block[24..32].try_into().unwrap());
    let count = u32_at(&block, 4);
    let keys = (0..count)
        .map(|row| f.core.row_item_key(q, b, row).unwrap())
        .collect();
    (keys, sections, q, b)
}

const FILL: [&str; 8] = [
    "commands:files.search",
    "commands:clipboard.history",
    "commands:flash.settings",
    "commands:system.lock",
    "commands:system.screen_saver",
    "commands:system.sleep_displays",
    "commands:system.sleep",
    "commands:flash.reload_apps",
];

#[test]
fn commands_fill_the_empty_window() {
    let f = start_empty("fill", ON);
    // Cold start: the settings row leads, so the commands skip it.
    let (keys, s, _, _) = home_keys(&f, 8);
    assert_eq!(
        (s.flash_rows, s.pinned, s.suggested, s.commands),
        (1, 0, 0, 7)
    );
    assert_eq!(keys[0], "commands:flash.settings");
    let want: Vec<&str> = FILL
        .iter()
        .copied()
        .filter(|k| *k != "commands:flash.settings")
        .collect();
    assert_eq!(keys[1..], want[..]);
    // With a pin, the commands skip the pinned one and stop at the total.
    f.core.pin_set("commands:system.lock", 0).unwrap();
    let (keys, s, _, _) = home_keys(&f, 8);
    assert_eq!((s.flash_rows, s.pinned, s.commands), (0, 1, 7));
    assert_eq!(
        keys.iter().filter(|k| *k == "commands:system.lock").count(),
        1
    );
    assert_eq!(keys.len(), 8);
    // With a suggestion, there is less room.
    f.core
        .apps_sync(&[app("com.example.notes", "Notes")])
        .unwrap();
    let (q, b, rows) = last(&f, "notes");
    let at = rows.iter().position(|r| r.title == "Notes").unwrap();
    f.core
        .activate(q, b, u32::try_from(at).unwrap(), Pick::Primary)
        .unwrap();
    let (keys, s, _, _) = home_keys(&f, 8);
    assert_eq!((s.pinned, s.suggested, s.commands), (1, 1, 6), "{keys:?}");
    // None when the other parts already fill it.
    let (_, s, _, _) = home_keys(&f, 2);
    assert_eq!(s.commands, 0);
}

#[test]
fn excluded_commands_never_fill() {
    let f = start_empty("fill-excluded", ON);
    let (keys, s, _, _) = home_keys(&f, 64);
    assert_eq!(s.commands as usize + 1, keys.len());
    for key in &keys {
        assert!(
            FILL.contains(&key.as_str()),
            "only the fill list's commands: {key}"
        );
    }
    assert_eq!(
        f.core
            .home(&crate::home::HomeRequest {
                fill_rows: 65,
                ..crate::home::HomeRequest::default()
            })
            .map(|_| ())
            .map_err(|e| e.kind()),
        Err(ErrorKind::InvalidArgument)
    );
}

#[test]
fn fill_rows_zero_keeps_three_parts() {
    let f = start_empty("fill-zero", ON);
    let (keys, s, _, _) = home_keys(&f, 0);
    assert_eq!(s.commands, 0);
    assert_eq!(keys, ["commands:flash.settings"]);
}

#[test]
fn place_of_answers_commands() {
    let f = start_empty("fill-place", ON);
    let (keys, _, q, b) = home_keys(&f, 8);
    let row = keys
        .iter()
        .position(|k| k == "commands:system.lock")
        .unwrap();
    let in_home = f
        .core
        .row_actions(q, b, u32::try_from(row).unwrap())
        .unwrap();
    let (sq, sb, srows) = last(
        &f,
        if cfg!(target_os = "windows") {
            "lock"
        } else {
            "lock screen"
        },
    );
    let at = srows
        .iter()
        .position(|r| r.plugin == PluginId::COMMANDS)
        .unwrap();
    let in_search = f
        .core
        .row_actions(sq, sb, u32::try_from(at).unwrap())
        .unwrap();
    let kinds = |list: &[crate::row_actions::RowAction]| -> Vec<_> {
        list.iter().map(|a| a.kind).collect()
    };
    assert_eq!(kinds(&in_home), kinds(&in_search));
    assert!(
        !in_home
            .iter()
            .any(|a| a.kind == crate::row_actions::RowActionKind::HideSuggestion)
    );
}

#[test]
fn the_fallback_lists_apply_at_start() {
    let base = root("lists-at-start");
    let f = open_at(&base, (true, false));
    let id = f
        .core
        .quicklink_add("Eta", "https://e.test/{query}")
        .unwrap();
    drop(f);
    // A hand-written config.toml, read when the core starts.
    let t = base.join("tree");
    let extra = format!(
        "[fallbacks]\norder = [\"quicklinks:{id}\"]\nhidden = [\"commands:clipboard.history\"]\n"
    );
    let data = base.join("data");
    std::fs::write(
        data.join("config.toml"),
        format!("{}{extra}", config_text(&[&t])),
    )
    .unwrap();
    let f = start_with(&data, None, None, Some(data.join("no-home")), (true, false));
    let keys: Vec<(String, bool)> = fallback_list(&f.core)
        .into_iter()
        .map(|e| (e.0, e.3))
        .collect();
    assert_eq!(
        keys,
        [
            (format!("quicklinks:{id}"), false),
            ("commands:files.search".to_owned(), false),
            ("commands:clipboard.history".to_owned(), true),
        ]
    );
    let (_, _, rows) = last(&f, "zzqx");
    let titles: Vec<&str> = rows.iter().map(|r| r.title.as_str()).collect();
    assert_eq!(titles, ["Eta", "Search Files"]);
}

// ---- edits --------------------------------------------------------------------------------------

/// A core with three `{query}` quicklinks: the default order is Search Files, Clipboard History,
/// then the three by id.
fn three_links(name: &str) -> (Fixture, [String; 3]) {
    let f = start_empty(name, ON);
    let link = |n: &str| {
        let id = f
            .core
            .quicklink_add(n, &format!("https://{n}.test/?q={{query}}"))
            .unwrap();
        format!("quicklinks:{id}")
    };
    let keys = [link("a"), link("b"), link("c")];
    (f, keys)
}

fn shown(core: &Core) -> Vec<String> {
    fallback_list(core)
        .into_iter()
        .filter(|e| !e.3)
        .map(|e| e.0)
        .collect()
}

#[test]
fn a_move_writes_the_shortest_order() {
    let (f, [a, b, c]) = three_links("edit-move");
    f.core.fallback_edit(&c, FallbackEdit::Move(0)).unwrap();
    assert_eq!(
        f.core.setting_get("fallbacks.order").unwrap(),
        format!("[\"{c}\"]"),
        "the rest already follows the default order"
    );
    assert_eq!(
        shown(&f.core),
        [
            &c,
            "commands:files.search",
            "commands:clipboard.history",
            &a,
            &b
        ]
    );
    // Back past the end: the default order needs no list at all.
    f.core
        .fallback_edit(&c, FallbackEdit::Move(u32::MAX))
        .unwrap();
    assert_eq!(f.core.setting_get("fallbacks.order").unwrap(), "[]");
    // Search Files one down: only Clipboard History has to be named.
    f.core
        .fallback_edit("commands:files.search", FallbackEdit::Move(1))
        .unwrap();
    assert_eq!(
        f.core.setting_get("fallbacks.order").unwrap(),
        "[\"commands:clipboard.history\"]"
    );
    assert_eq!(
        shown(&f.core),
        [
            "commands:clipboard.history",
            "commands:files.search",
            &a,
            &b,
            &c
        ]
    );
}

#[test]
fn a_move_keeps_an_entry_both_lists_name_in_the_order() {
    let (f, [a, b, c]) = three_links("edit-both");
    f.core
        .setting_set("fallbacks.order", "[\"commands:clipboard.history\"]")
        .unwrap();
    f.core
        .setting_set("fallbacks.hidden", "[\"commands:clipboard.history\"]")
        .unwrap();
    f.core
        .fallback_edit("commands:files.search", FallbackEdit::Move(0))
        .unwrap();
    // Left to the default order, the hidden entry would leave the rows.
    assert_eq!(
        f.core.setting_get("fallbacks.order").unwrap(),
        "[\"commands:files.search\", \"commands:clipboard.history\"]"
    );
    assert_eq!(
        shown(&f.core),
        [
            "commands:files.search",
            "commands:clipboard.history",
            &a,
            &b,
            &c
        ]
    );
}

#[test]
fn a_remove_leaves_the_order_for_hidden_and_an_add_brings_it_back_at_its_default_place() {
    let (f, [a, b, c]) = three_links("edit-remove");
    f.core.fallback_edit(&b, FallbackEdit::Move(0)).unwrap();
    f.core.fallback_edit(&b, FallbackEdit::Remove).unwrap();
    assert_eq!(f.core.setting_get("fallbacks.order").unwrap(), "[]");
    assert_eq!(
        f.core.setting_get("fallbacks.hidden").unwrap(),
        format!("[\"{b}\"]")
    );
    assert_eq!(
        fallback_list(&f.core)
            .into_iter()
            .map(|e| (e.0, e.3))
            .collect::<Vec<_>>(),
        [
            ("commands:files.search".to_owned(), false),
            ("commands:clipboard.history".to_owned(), false),
            (a.clone(), false),
            (c.clone(), false),
            (b.clone(), true),
        ]
    );
    // Removing a removed entry again changes nothing.
    f.core.fallback_edit(&b, FallbackEdit::Remove).unwrap();
    assert_eq!(
        f.core.setting_get("fallbacks.hidden").unwrap(),
        format!("[\"{b}\"]")
    );
    f.core.fallback_edit(&b, FallbackEdit::Add).unwrap();
    assert_eq!(f.core.setting_get("fallbacks.hidden").unwrap(), "[]");
    assert_eq!(
        shown(&f.core),
        [
            "commands:files.search",
            "commands:clipboard.history",
            &a,
            &b,
            &c
        ]
    );
    // Adding a shown entry changes nothing.
    f.core.fallback_edit(&b, FallbackEdit::Add).unwrap();
    assert_eq!(f.core.setting_get("fallbacks.hidden").unwrap(), "[]");
}

#[test]
fn a_remove_at_the_cap_drops_entries_that_name_nothing_first() {
    let f = start_empty("edit-cap", ON);
    let stale: Vec<String> = (1000..1500)
        .map(|i| format!("\"quicklinks:{i}\""))
        .collect();
    f.core
        .setting_set("fallbacks.hidden", &format!("[{}]", stale.join(", ")))
        .unwrap();
    f.core
        .fallback_edit("commands:clipboard.history", FallbackEdit::Remove)
        .unwrap();
    assert_eq!(
        f.core.setting_get("fallbacks.hidden").unwrap(),
        "[\"commands:clipboard.history\"]"
    );
}

#[test]
fn edits_refuse_what_is_no_fallback_entry() {
    let (f, [a, ..]) = three_links("edit-refuse");
    let kind = |key: &str, edit| f.core.fallback_edit(key, edit).map_err(|e| e.kind());
    assert_eq!(
        kind("apps:x", FallbackEdit::Remove),
        Err(ErrorKind::InvalidArgument)
    );
    assert_eq!(
        kind("quicklinks:999", FallbackEdit::Add),
        Err(ErrorKind::NotFound)
    );
    f.core.fallback_edit(&a, FallbackEdit::Remove).unwrap();
    assert_eq!(
        kind(&a, FallbackEdit::Move(0)),
        Err(ErrorKind::NotFound),
        "a removed entry is not in the shown list"
    );
    assert_eq!(f.core.setting_get("fallbacks.order").unwrap(), "[]");
}

#[test]
fn a_move_far_down_names_only_the_entries_before_it() {
    let f = start_empty("edit-far", ON);
    let links: Vec<String> = (0..70)
        .map(|i| {
            let id = f
                .core
                .quicklink_add(&format!("Q {i}"), "https://q.test/{query}")
                .unwrap();
            format!("\"quicklinks:{id}\"")
        })
        .collect();
    // Search Files to place 71 of 72: the 70 entries before it are named, the last link is left to
    // the default order.
    f.core
        .fallback_edit("commands:files.search", FallbackEdit::Move(70))
        .unwrap();
    let mut want = vec!["\"commands:clipboard.history\"".to_owned()];
    want.extend(links[..69].iter().cloned());
    assert_eq!(
        f.core.setting_get("fallbacks.order").unwrap(),
        format!("[{}]", want.join(", "))
    );
}
