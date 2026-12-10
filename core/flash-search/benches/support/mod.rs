//! Shared by the flash-search benches, the quality tests and the flash-core keystroke bench and
//! wiring test: the committed corpus and seeded generators. No `rand`, no network.

use std::fmt::Write as _;
use std::path::PathBuf;
use std::time::Duration;

use flash_search::{
    Boosts, CHUNK, Candidate, FoldedQuery, KeySet, Matcher, Query, Sink, search_keys,
};
pub use flash_testkit::SplitMix64;

/// Top-N result sink capacity used across the search benches and quality tests.
pub const BENCH_SINK_CAP: usize = 50;
/// Each 1M-key iteration scans a million entries; ten samples keep the gate to a few seconds.
pub const LONG_SAMPLE_SIZE: usize = 10;
/// Measurement window for the 1M-key benches alongside [`LONG_SAMPLE_SIZE`].
pub const LONG_MEASUREMENT_TIME: Duration = Duration::from_secs(8);
/// Prime stride between synthetic `budget-<year>.xlsx` files so about 0.1% of paths match `bdgt`.
pub const BUDGET_INTERVAL: usize = 997;

/// The committed app corpus built into a [`KeySet`], alongside its titles and all raw names.
pub struct BuiltCorpus {
    pub set: KeySet,
    pub titles: Vec<String>,
    pub names: Vec<String>,
}

/// Builds the committed app corpus once for search benches and quality tests.
pub fn corpus_set() -> BuiltCorpus {
    let apps = corpus();
    let mut builder = KeySet::builder();
    let mut names = Vec::new();
    for app in &apps {
        let alts: Vec<&str> = app.alt.iter().map(String::as_str).collect();
        builder.push_item(&app.name, &alts);
        names.push(app.name.clone());
        names.extend(app.alt.iter().cloned());
    }
    BuiltCorpus {
        set: builder.build(),
        titles: apps.into_iter().map(|a| a.name).collect(),
        names,
    }
}

/// Builds a [`KeySet`] of `n` synthetic file paths.
pub fn paths_set(n: usize) -> KeySet {
    let mut builder = KeySet::builder();
    for path in paths(n) {
        builder.push_item(&path, &[]);
    }
    builder.build()
}

/// Reusable per-keystroke buffers shared by the search and comparison benches.
pub struct Keystroke {
    pub folded: FoldedQuery,
    pub candidates: Vec<Candidate>,
}

impl Keystroke {
    pub fn new() -> Self {
        Self {
            folded: FoldedQuery::new(),
            candidates: Vec::new(),
        }
    }

    /// One keystroke: fold the query, prepare the matcher, rank every key, sort the best.
    pub fn run<'v>(
        &mut self,
        set: &'v KeySet,
        query: &str,
        matcher: &mut dyn Matcher,
        sink: &mut Sink<'v>,
    ) -> usize {
        self.folded.set(query);
        matcher.prepare(&self.folded);
        sink.clear();
        let mut q = Query {
            raw: query,
            folded: &self.folded,
            matcher,
            candidates: &mut self.candidates,
            chunk: CHUNK,
            boosts: Boosts::EMPTY,
        };
        search_keys(set, 1, &mut q, sink);
        sink.finish().len()
    }
}

/// One corpus entry.
pub struct App {
    pub id: String,
    pub name: String,
    pub alt: Vec<String>,
}

/// One quality case: the query and the title that must come first (`None` = no result).
pub struct Case {
    pub query: String,
    pub top: Option<String>,
    pub kind: String,
}

/// The repository's search set folder, `tests/search`.
pub fn search_dir() -> PathBuf {
    // Both crates that include this file sit in core/, so the repo root is two levels up.
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/search")
}

fn read<T: serde::de::DeserializeOwned>(file: &str) -> T {
    let path = search_dir().join(file);
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("reading {}: {e}", path.display()));
    toml_edit::de::from_str(&text).unwrap_or_else(|e| panic!("parsing {}: {e}", path.display()))
}

#[derive(serde::Deserialize)]
struct AppsFile {
    app: Vec<AppEntry>,
}

#[derive(serde::Deserialize)]
struct AppEntry {
    id: String,
    name: String,
    #[serde(default)]
    alt: Vec<String>,
}

#[derive(serde::Deserialize)]
struct CasesFile {
    case: Vec<CaseEntry>,
}

#[derive(serde::Deserialize)]
struct CaseEntry {
    query: String,
    top: Option<String>,
    #[serde(default)]
    kind: String,
    #[serde(default)]
    none: bool,
}

/// The committed app corpus, `tests/search/apps.toml`.
pub fn corpus() -> Vec<App> {
    let file: AppsFile = read("apps.toml");
    file.app
        .into_iter()
        .map(|e| App {
            id: e.id,
            name: e.name,
            alt: e.alt,
        })
        .collect()
}

/// The quality cases, `tests/search/cases-v1.toml`.
pub fn cases() -> Vec<Case> {
    let file: CasesFile = read("cases-v1.toml");
    file.case
        .into_iter()
        .map(|e| Case {
            query: e.query,
            top: if e.none { None } else { e.top },
            kind: e.kind,
        })
        .collect()
}

/// Every bench corpus comes from this seed, so runs are comparable across machines.
pub const SEED: u64 = 0x5EED_F1A5_0000_0002;

const FOLDERS: [&str; 24] = [
    "Documents",
    "Projects",
    "src",
    "assets",
    "reports",
    "2024",
    "2025",
    "2026",
    "Downloads",
    "Desktop",
    "Pictures",
    "Music",
    "archive",
    "notes",
    "clients",
    "invoices",
    "drafts",
    "build",
    "design",
    "photos",
    "backup",
    "work",
    "personal",
    "shared",
];
const WORDS: [&str; 24] = [
    "report", "summary", "draft", "final", "notes", "invoice", "plan", "meeting", "photo",
    "design", "spec", "readme", "index", "main", "config", "data", "export", "review", "slides",
    "letter", "budget", "chart", "todo", "list",
];
// Repeats weight the common extensions.
const EXTENSIONS: [&str; 16] = [
    "txt", "md", "rs", "swift", "cs", "json", "pdf", "pdf", "xlsx", "docx", "docx", "png", "png",
    "jpg", "jpg", "jpg",
];

/// `n` absolute-looking file paths, depth 2-9; every 997th file is `budget-<year>.xlsx`.
pub fn paths(n: usize) -> Vec<String> {
    let mut rng = SplitMix64::new(SEED);
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let mut path = String::from("/Users/me");
        let depth = 2 + rng.below(8);
        for _ in 0..depth {
            path.push('/');
            path.push_str(rng.pick(&FOLDERS));
        }
        path.push('/');
        if i % BUDGET_INTERVAL == BUDGET_INTERVAL - 1 {
            let _ = write!(path, "budget-{}.xlsx", 2020 + rng.below(7));
        } else {
            path.push_str(rng.pick(&WORDS));
            if rng.below(2) == 0 {
                path.push('-');
                path.push_str(rng.pick(&WORDS));
            }
            if rng.below(3) == 0 {
                let _ = write!(path, "-{}", rng.below(1000));
            }
            path.push('.');
            path.push_str(rng.pick(&EXTENSIONS));
        }
        out.push(path);
    }
    out
}

const NAME_A: [&str; 16] = [
    "Alpha", "Blue", "Cloud", "Delta", "Echo", "Fast", "Green", "Hyper", "Iron", "Jade", "Kilo",
    "Lumen", "Metro", "Nova", "Orbit", "Pixel",
];
const NAME_B: [&str; 16] = [
    "Notes", "Studio", "Player", "Editor", "Viewer", "Manager", "Mail", "Chat", "Board", "Sync",
    "Writer", "Reader", "Tracker", "Planner", "Camera", "Books",
];

/// The corpus plus synthetic two-word apps, `n` in total (or the corpus alone when larger).
pub fn apps(n: usize) -> Vec<App> {
    let mut out = corpus();
    let mut rng = SplitMix64::new(SEED);
    let mut i = 0_usize;
    while out.len() < n {
        let name = format!("{} {} {i}", rng.pick(&NAME_A), rng.pick(&NAME_B));
        out.push(App {
            id: format!("synthetic.app{i}"),
            name,
            alt: Vec::new(),
        });
        i += 1;
    }
    out
}
