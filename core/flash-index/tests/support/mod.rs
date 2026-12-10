//! Seeded synthetic trees for the index tests and benches. No disk unless
//! asked: `write_to` lays a tree out under a temp folder for the walk bench and tests.
#![expect(
    clippy::unwrap_used,
    reason = "a generator for tests and benches fails loudly on a bad tree"
)]

use std::collections::HashSet;
use std::path::{MAIN_SEPARATOR, Path};

use flash_index::{Builder, DIR};
use flash_search::{
    Boosts, CHUNK, Candidate, DefaultMatcher, FoldedQuery, KeySource, Matcher, Query, Sink,
    search_source,
};
pub use flash_testkit::SplitMix64;

/// Top-N result sink capacity used across the index search benches and heap test.
pub const SEARCH_SINK_CAP: usize = 50;
/// Maximum subfolder children per folder during tree generation so trees stay wide but bounded.
const FOLDER_CHILD_CAP: u32 = 30;
/// Maximum total children per folder during tree generation (2-40 children per folder).
const TOTAL_CHILD_CAP: u32 = 40;
/// Prime stride between synthetic `budget-<year>.xlsx` files so about 0.1% of files match `bdgt`.
const BUDGET_FILE_INTERVAL: usize = 997;
/// Target percentage of entries that are folders in a generated tree.
const FOLDER_SHARE_PERCENT: usize = 8;

/// The one root of every generated tree.
pub const ROOT: &str = "/Users/me";

const FOLDERS: [&str; 20] = [
    "Documents",
    "Projects",
    "Photos",
    "Music",
    "Downloads",
    "Desktop",
    "src",
    "assets",
    "notes",
    "archive",
    "2024",
    "2025",
    "invoices",
    "work",
    "personal",
    "drafts",
    "old",
    "clients",
    "docs",
    "reports",
];
const WORDS: [&str; 20] = [
    "report", "invoice", "notes", "photo", "draft", "summary", "plan", "meeting", "design",
    "final", "backup", "project", "data", "todo", "letter", "resume", "scan", "contract", "README",
    "index",
];
const ACCENTED: [&str; 10] = [
    "Çağrı",
    "Müzik",
    "Şeker",
    "Gülay",
    "İstanbul",
    "Café",
    "Résumé",
    "Ödev",
    "Fotoğraf",
    "Kütüphane",
];
// Weighted: common document and image types first and more often.
const EXTENSIONS: [&str; 20] = [
    "pdf", "pdf", "docx", "docx", "xlsx", "txt", "txt", "md", "md", "jpg", "jpg", "png", "png",
    "rs", "swift", "json", "toml", "mp3", "mov", "zip",
];

/// One generated entry: its parent's index in `Tree::entries` (the root is index 0 with parent
/// `u32::MAX`), its name and whether it is a folder.
#[derive(Debug, Clone)]
pub struct Entry {
    pub parent: u32,
    pub name: String,
    pub dir: bool,
    pub depth: u8,
}

/// A generated tree of exactly `n` entries, root included.
pub struct Tree {
    pub entries: Vec<Entry>,
    pub folders: usize,
    pub budgets: usize,
    pub accented: usize,
}

// Weights of the depth a new folder lands at: most between 3 and 7.
const DEPTH_WEIGHTS: [usize; 9] = [3, 8, 16, 21, 20, 15, 9, 5, 3];

/// A seeded tree of exactly `n` entries under [`ROOT`]: 8 % folders, depth 1-10 (folders to 9) and mostly
/// 3-7, every folder with 2-40 children, every 997th file a `budget-<year>.xlsx`, about 3 %
/// non-ASCII names. Folders come first, each under an earlier one, then the files.
pub fn tree(n: usize) -> Tree {
    let mut rng = SplitMix64::new(0x0007_F11E);
    let mut entries = vec![Entry {
        parent: u32::MAX,
        name: ROOT.to_owned(),
        dir: true,
        depth: 0,
    }];
    let mut seen: HashSet<(u32, u64)> = HashSet::new();
    let mut children = vec![0_u32];
    let mut by_depth: Vec<Vec<u32>> = vec![vec![0]];
    let folders = (n * FOLDER_SHARE_PERCENT / 100).max(1).min(n);
    while entries.len() < folders {
        let mut pick = rng.below(100);
        let mut depth = 1;
        for (d, w) in DEPTH_WEIGHTS.iter().enumerate() {
            if pick < *w {
                depth = d + 1;
                break;
            }
            pick -= w;
        }
        // The parent level must exist; otherwise the deepest existing one is used.
        let level = (depth - 1).min(by_depth.len() - 1);
        let candidates = &by_depth[level];
        let parent = candidates[rng.below(candidates.len())];
        if children[parent as usize] >= FOLDER_CHILD_CAP {
            continue;
        }
        let name = unique(&mut seen, &mut rng, parent, NameKind::Folder);
        add(&mut entries, &mut children, parent, name, true);
        let d = level + 1;
        if by_depth.len() <= d {
            by_depth.push(Vec::new());
        }
        by_depth[d].push(u32::try_from(entries.len() - 1).unwrap_or(u32::MAX));
    }
    let folder_ids: Vec<u32> = (0..entries.len())
        .filter(|&i| entries[i].dir)
        .map(|i| u32::try_from(i).unwrap_or(u32::MAX))
        .collect();
    let (mut budgets, mut accented, mut files) = (0, 0, 0_usize);
    let mut next_file =
        |entries: &mut Vec<Entry>, children: &mut Vec<u32>, parent: u32, rng: &mut SplitMix64| {
            files += 1;
            let is_budget = files % BUDGET_FILE_INTERVAL == 0;
            budgets += usize::from(is_budget);
            let kind = if is_budget {
                NameKind::Budget
            } else {
                NameKind::File
            };
            let name = unique(&mut seen, rng, parent, kind);
            if !name.is_ascii() {
                accented += 1;
            }
            add(entries, children, parent, name, false);
        };
    // Two files per folder first, so no folder is empty, then the rest anywhere under the cap.
    'outer: for _ in 0..2 {
        for &f in &folder_ids {
            if entries.len() >= n {
                break 'outer;
            }
            if children[f as usize] < TOTAL_CHILD_CAP {
                next_file(&mut entries, &mut children, f, &mut rng);
            }
        }
    }
    while entries.len() < n {
        let f = folder_ids[rng.below(folder_ids.len())];
        if children[f as usize] < TOTAL_CHILD_CAP {
            next_file(&mut entries, &mut children, f, &mut rng);
        }
    }
    let tree = Tree {
        folders: folder_ids.len(),
        entries,
        budgets,
        accented,
    };
    assert_eq!(tree.entries.len(), n, "exactly n entries");
    if n >= 10_000 {
        let percent = tree.folders * 100 / n;
        assert_eq!(percent, FOLDER_SHARE_PERCENT, "folder share");
        assert!(tree.budgets >= n / 1100, "budget files {}", tree.budgets);
    }
    tree
}

fn add(entries: &mut Vec<Entry>, children: &mut Vec<u32>, parent: u32, name: String, dir: bool) {
    let depth = entries[parent as usize].depth + 1;
    children[parent as usize] += 1;
    children.push(0);
    entries.push(Entry {
        parent,
        name,
        dir,
        depth,
    });
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum NameKind {
    Folder,
    File,
    Budget,
}

// A name not yet used under `parent`.
fn unique(
    seen: &mut HashSet<(u32, u64)>,
    rng: &mut SplitMix64,
    parent: u32,
    kind: NameKind,
) -> String {
    use std::hash::{DefaultHasher, Hash, Hasher};
    for attempt in 0.. {
        let mut name = match kind {
            NameKind::Folder => FOLDERS[rng.below(FOLDERS.len())].to_owned(),
            NameKind::Budget => format!("budget-{}.xlsx", 2000 + rng.below(30)),
            NameKind::File => {
                let word = if rng.below(100) < 3 {
                    ACCENTED[rng.below(ACCENTED.len())]
                } else {
                    WORDS[rng.below(WORDS.len())]
                };
                let num = if rng.below(2) == 0 {
                    format!("-{}", rng.below(1000))
                } else {
                    String::new()
                };
                format!("{word}{num}.{}", EXTENSIONS[rng.below(EXTENSIONS.len())])
            }
        };
        if attempt > 3 {
            name = if kind == NameKind::Folder {
                format!("{name} {attempt}")
            } else {
                format!("{attempt}-{name}")
            };
        }
        let mut h = DefaultHasher::new();
        name.hash(&mut h);
        if seen.insert((parent, h.finish())) {
            return name;
        }
    }
    unreachable!("the attempt counter always ends with a fresh name")
}

/// A second root outside [`ROOT`], for the hidden-root benches.
pub const SECOND_ROOT: &str = "/Volumes/Stick";

fn builder_with(tree: &Tree, roots: &[String], first_as_root: Option<usize>) -> Builder {
    let mut b = Builder::new(roots);
    let mut ids = vec![0_u32; tree.entries.len()];
    for (i, e) in tree.entries.iter().enumerate().skip(1) {
        if first_as_root == Some(i) {
            ids[i] = 1;
            continue;
        }
        let parent = ids[e.parent as usize];
        ids[i] = b.add(parent, &e.name, if e.dir { DIR } else { 0 }).unwrap();
    }
    b
}

/// The tree as a builder with two roots: the subtree of its first top-level folder becomes
/// [`SECOND_ROOT`] (that folder's own entry is the root), so the entry count stays the same.
pub fn builder_two_roots(tree: &Tree) -> Builder {
    let first = tree
        .entries
        .iter()
        .position(|e| e.parent == 0 && e.dir)
        .unwrap();
    builder_with(
        tree,
        &[ROOT.to_owned(), SECOND_ROOT.to_owned()],
        Some(first),
    )
}

/// The tree as a builder, as a scan would hand it over.
pub fn builder(tree: &Tree) -> Builder {
    builder_with(tree, &[ROOT.to_owned()], None)
}

/// The tree as a builder under a caller-chosen root path on disk.
pub fn builder_at(tree: &Tree, root: &str) -> Builder {
    builder_with(tree, &[root.to_owned()], None)
}

/// Reusable per-keystroke buffers shared by the index search benches and heap test.
pub struct SearchBuffers {
    pub folded: FoldedQuery,
    pub matcher: DefaultMatcher,
    pub candidates: Vec<Candidate>,
}

impl SearchBuffers {
    pub fn new() -> Self {
        Self {
            folded: FoldedQuery::new(),
            matcher: DefaultMatcher::new(),
            candidates: Vec::new(),
        }
    }
}

/// Runs one keystroke over `keys` (`0..len`) into `sink` and returns the hit count.
pub fn search_once<'v, K: KeySource<'v>>(
    keys: &K,
    len: u32,
    query: &str,
    buffers: &mut SearchBuffers,
    sink: &mut Sink<'v>,
) -> usize {
    buffers.folded.set(query);
    buffers.matcher.prepare(&buffers.folded);
    sink.clear();
    let mut q = Query {
        raw: query,
        folded: &buffers.folded,
        matcher: &mut buffers.matcher,
        candidates: &mut buffers.candidates,
        chunk: CHUNK,
        boosts: Boosts::EMPTY,
    };
    search_source(keys, 2, 0..len, &mut q, sink);
    sink.finish().len()
}

/// The absolute path of entry `i` (with [`ROOT`] replaced by `root`).
pub fn path_of(tree: &Tree, i: usize, root: &str) -> String {
    let mut parts = Vec::new();
    let mut at = i;
    while at != 0 {
        parts.push(tree.entries[at].name.as_str());
        at = tree.entries[at].parent as usize;
    }
    let mut out = root.to_owned();
    for p in parts.iter().rev() {
        out.push(MAIN_SEPARATOR);
        out.push_str(p);
    }
    out
}

/// Creates the tree on disk under `root` (empty files).
pub fn write_to(tree: &Tree, root: &Path) {
    let _ = std::fs::remove_dir_all(root);
    std::fs::create_dir_all(root).unwrap();
    let root = root.to_str().unwrap();
    for i in 1..tree.entries.len() {
        let p = path_of(tree, i, root);
        if tree.entries[i].dir {
            std::fs::create_dir_all(&p).unwrap();
        } else {
            std::fs::write(&p, b"").unwrap();
        }
    }
}
