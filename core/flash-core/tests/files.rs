//! File set v1: `tests/search/files-v1.toml` laid out as a real tree under the
//! build output, scanned through `Core::new` with explicit `[files] roots` (never a real folder),
//! then every case through the public API. Root cases run with the whole app corpus synced. Every
//! failing case is printed with its top 3; the test fails at the end if any case failed.

#[expect(dead_code, reason = "shared integration test helpers")]
mod common;

use std::path::{Path, PathBuf};
use std::time::Duration;

use flash_core::abi::{PluginId, RecordKind, Scope};
use flash_core::settings::Value;
use flash_core::{Core, CoreConfig};

use crate::common::{Live, Row, load_set};

#[derive(serde::Deserialize)]
struct Set {
    file: Vec<FileEntry>,
    case: Vec<Case>,
}

#[derive(serde::Deserialize)]
struct FileEntry {
    path: String,
    #[serde(default)]
    dir: bool,
    symlink_to: Option<String>,
}

#[derive(serde::Deserialize, Debug)]
struct Case {
    query: String,
    top: Option<String>,
    kind: Option<String>,
    scope: String,
    parent: Option<String>,
    #[serde(default)]
    none: bool,
    /// Runs on a core whose root blocks end with the fallback rows.
    #[serde(default)]
    fallbacks: bool,
    /// Runs on a core that seeded the web-search quicklinks.
    #[serde(default)]
    seed_web_searches: bool,
    /// An ordered prefix of every row of the last block, as `[plugin, title]` pairs.
    rows: Option<Vec<[String; 2]>>,
    /// An ordered prefix of the fallback section of the last block.
    fallback_rows: Option<Vec<[String; 2]>>,
    /// The last block's `[results, files, fallbacks]` counts.
    sections: Option<[u32; 3]>,
}

fn lay_out(set: &Set, root: &Path) {
    let _ = std::fs::remove_dir_all(root);
    std::fs::create_dir_all(root).unwrap_or_else(|e| panic!("tree: {e}"));
    for f in &set.file {
        let p = root.join(&f.path);
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent).unwrap_or_else(|e| panic!("tree: {e}"));
        }
        if let Some(target) = &f.symlink_to {
            #[cfg(unix)]
            std::os::unix::fs::symlink(root.join(target), &p)
                .unwrap_or_else(|e| panic!("link: {e}"));
            #[cfg(not(unix))]
            let _ = target;
        } else if f.dir {
            std::fs::create_dir_all(&p).unwrap_or_else(|e| panic!("tree: {e}"));
        } else {
            std::fs::write(&p, b"").unwrap_or_else(|e| panic!("tree: {e}"));
        }
    }
}

/// The item-key prefix of a plugin id, as the cases name plugins.
fn plugin_name(id: u16) -> &'static str {
    match id {
        PluginId::APPS => "apps",
        PluginId::FILES => "files",
        PluginId::CLIPBOARD => "clipboard",
        PluginId::SNIPPETS => "snippets",
        PluginId::COMMANDS => "commands",
        PluginId::CALCULATOR => "calculator",
        PluginId::QUICKLINKS => "quicklinks",
        PluginId::FALLBACKS => "fallbacks",
        _ => "?",
    }
}

fn pairs(rows: &[Row]) -> Vec<[String; 2]> {
    rows.iter()
        .map(|r| [plugin_name(r.plugin).to_owned(), r.title.clone()])
        .collect()
}

/// A core over `data` whose `[files]` roots are `root`, with the corpus synced and the tree
/// scanned. With the seed switch the core is started and dropped once first: dropping it joins
/// the seed worker, so the second start finds the seeded quicklinks on disk.
fn live(data: &Path, root: &Path, fallbacks: bool, seed_web_searches: bool) -> Live {
    std::fs::create_dir_all(data).unwrap_or_else(|e| panic!("data: {e}"));
    std::fs::write(
        data.join("config.toml"),
        format!(
            "[files]\nroots = [{:?}]\n",
            root.to_str().unwrap_or_default()
        ),
    )
    .unwrap_or_else(|e| panic!("config: {e}"));
    let config = || CoreConfig {
        data_dir: data.to_owned(),
        home_dir: Some(root.to_owned()),
        fallbacks,
        seed_web_searches,
        ..CoreConfig::default()
    };
    if seed_web_searches {
        drop(Core::new(config()).unwrap_or_else(|e| panic!("seed core: {e}")));
    }
    let live = Live::start_with(config());
    live.core
        .apps_sync(&common::corpus())
        .unwrap_or_else(|e| panic!("sync: {e}"));
    live.core
        .index_scan()
        .unwrap_or_else(|e| panic!("scan: {e}"));
    live.core
        .flush(Duration::from_secs(60))
        .unwrap_or_else(|e| panic!("flush: {e}"));
    live
}

/// Whether the file rows meet the case's `none`, `top`, `kind` and `parent` checks.
fn files_match(case: &Case, files: &[&Row]) -> bool {
    if case.none {
        return files.is_empty();
    }
    if case.top.is_none() {
        return true;
    }
    files.first().is_some_and(|top| {
        Some(&top.title) == case.top.as_ref()
            && case.kind.as_deref().is_none_or(|k| {
                let want = if k == "dir" {
                    RecordKind::Dir
                } else {
                    RecordKind::File
                };
                top.kind == want as u16
            })
            && case
                .parent
                .as_deref()
                .is_none_or(|p| top.subtitle.ends_with(p))
    })
}

#[test]
fn file_set_v1() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/search/files-v1.toml");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("reading {}: {e}", path.display()));
    let raw = load_set("files-v1.toml");
    for (i, case) in raw
        .get("case")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("files-v1.toml has no [[case]]"))
        .iter()
        .enumerate()
    {
        assert!(
            case.get("review").and_then(Value::as_bool).is_some(),
            "files-v1.toml case #{i} is missing a boolean `review` key"
        );
    }
    let set: Set = toml_edit::de::from_str(&text).unwrap_or_else(|e| panic!("parsing: {e}"));
    let base = flash_testkit::held("files-v1", "set");
    let root = base.join("home");
    lay_out(&set, &root);
    let plain = live(&base.join("data"), &root, false, false);
    // One core per switch pair a case asks for, each with its own data folder: the core locks no
    // data folder, so seeding into a shared one would write into another core's database.
    let mut flagged: Vec<((bool, bool), Live)> = Vec::new();
    let mut failed = 0;
    for case in &set.case {
        let flags = (case.fallbacks, case.seed_web_searches);
        if flags != (false, false) && !flagged.iter().any(|(f, _)| *f == flags) {
            let dir = base.join(format!("data-{}-{}", flags.0, flags.1));
            flagged.push((flags, live(&dir, &root, flags.0, flags.1)));
        }
        let live = flagged
            .iter()
            .find(|(f, _)| *f == flags)
            .map_or(&plain, |(_, l)| l);
        let (scope, blocks) = if case.scope == "files" {
            (Scope::Files, 1)
        } else {
            let joins = case.query.chars().filter(|c| *c != ' ').count() >= 3;
            (Scope::Root, if joins { 2 } else { 1 })
        };
        // The files plugin's cut-off is 100 ms, so a quiet 400 ms means no block is left.
        let (rows, last) = if case.none && scope == Scope::Root {
            live.search_all(&case.query, Duration::from_millis(400))
        } else {
            let block = live.search_in(&case.query, scope, blocks);
            (block.rows.clone(), block)
        };
        let files: Vec<&Row> = rows
            .iter()
            .filter(|r| r.plugin == PluginId::FILES)
            .collect();
        let counts = live
            .core
            .block_sections(last.query_no, last.block_no)
            .map_or_else(
                |e| panic!("sections of {:?}: {e}", case.query),
                |s| [s.results, s.files, s.fallbacks],
            );
        let shown = pairs(&last.rows);
        let fallback_start = (counts[0] + counts[1]) as usize;
        let tail = shown.get(fallback_start..).unwrap_or_default();
        let prefix_ok = |want: &Option<Vec<[String; 2]>>, got: &[[String; 2]]| {
            want.as_ref()
                .is_none_or(|w| got.len() >= w.len() && got[..w.len()] == w[..])
        };
        let rows_ok = prefix_ok(&case.rows, &shown)
            && prefix_ok(&case.fallback_rows, tail)
            && case.sections.is_none_or(|want| want == counts);
        let files_ok = files_match(case, &files);
        let ok = files_ok && rows_ok;
        if !rows_ok {
            println!(
                "FAIL {:?} in {}: rows {:?}, sections {counts:?}",
                case.query,
                case.scope,
                shown.iter().take(6).collect::<Vec<_>>()
            );
        }
        if !ok {
            failed += 1;
            let top3: Vec<String> = files
                .iter()
                .take(3)
                .map(|r| format!("{} ({}, kind {})", r.title, r.subtitle, r.kind))
                .collect();
            println!(
                "FAIL {:?} in {}: want {:?}; got {top3:?}",
                case.query, case.scope, case.top
            );
        }
    }
    let _ = std::fs::remove_dir_all(&base);
    assert_eq!(
        failed,
        0,
        "{failed} of {} file cases failed",
        set.case.len()
    );
}
