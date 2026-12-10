//! File search keystrokes through the core: `Core::search` to the block at the
//! event sink over a 1 M-entry index, in the files scope and in the root list with 1000 apps.

use crate::support;
use crate::tree_support;

use std::hint::black_box;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use criterion::{Criterion, criterion_group};
use flash_core::abi::Scope;
use flash_core::{
    AppRecord, Core, CoreConfig, Event, EventSink, FileChange, FileChangeKind, SearchRequest,
};

fn query_no(block: &[u8]) -> u64 {
    block
        .get(8..16)
        .and_then(|b| b.try_into().ok())
        .map_or(0, u64::from_le_bytes)
}

fn files_core(hidden_root: bool) -> (Core, Receiver<u64>) {
    let name = if hidden_root { "files-hidden" } else { "files" };
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../target/bench-tmp")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    let index = dir.join("index");
    std::fs::create_dir_all(&index).unwrap_or_else(|e| panic!("bench dir: {e}"));
    let tree = tree_support::tree(1_000_000);
    let builder = if hidden_root {
        tree_support::builder_two_roots(&tree)
    } else {
        tree_support::builder(&tree)
    };
    builder
        .finish(0, 0, 1)
        .write_atomic(&index)
        .unwrap_or_else(|e| panic!("index: {e}"));
    drop(tree);
    let roots = if hidden_root {
        // The second root's volume is absent: marked in the roots file before the core starts, so
        // the core loads it hidden with no probe. Stamped now, so no 30-day check drops it mid-run.
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        flash_index::roots::write(
            &index,
            &[flash_index::RootRecord {
                path: tree_support::SECOND_ROOT.to_owned(),
                anchor: String::new(),
                state: flash_index::RootState::Unreachable,
                since: now,
            }],
        )
        .unwrap_or_else(|e| panic!("roots: {e}"));
        format!("{:?}, {:?}", tree_support::ROOT, tree_support::SECOND_ROOT)
    } else {
        format!("{:?}", tree_support::ROOT)
    };
    // The bench's index is generated, never scanned, and its roots do not exist on disk.
    std::fs::write(
        dir.join("config.toml"),
        format!("[files]\nroots = [{roots}]\n"),
    )
    .unwrap_or_else(|e| panic!("config: {e}"));
    let (tx, rx) = mpsc::channel();
    let tx = Mutex::new(tx);
    let sink: EventSink = Arc::new(move |event: Event| {
        if let Event::Results(block) = event
            && let Ok(tx) = tx.lock()
        {
            let _ = tx.send(query_no(&block));
        }
    });
    let core = Core::new(CoreConfig {
        data_dir: dir.clone(),
        events: Some(sink),
        home_dir: Some(dir.join("no-home")),
        ..CoreConfig::default()
    })
    .unwrap_or_else(|e| panic!("core: {e}"));
    core.flush(Duration::from_secs(60))
        .unwrap_or_else(|e| panic!("flush: {e}"));
    let apps: Vec<AppRecord> = support::apps(1000)
        .into_iter()
        .map(|a| AppRecord {
            launch: a.id.clone(),
            stable_id: a.id.clone(),
            name: a.name,
            alt_names: a.alt,
            icon_key: String::new(),
            modified_ms: 0,
            reveal_path: a.id.clone(),
        })
        .collect();
    core.apps_sync(&apps)
        .unwrap_or_else(|e| panic!("sync: {e}"));
    (core, rx)
}

/// Searches and waits for `blocks` blocks of that query.
fn keystroke(core: &Core, rx: &Receiver<u64>, req: &SearchRequest<'_>, blocks: usize) {
    let n = core
        .search(black_box(req))
        .unwrap_or_else(|e| panic!("search: {e}"));
    let mut got = 0;
    while got < blocks {
        match rx.recv_timeout(Duration::from_secs(5)) {
            Ok(q) if q == n => got += 1,
            Ok(_) => {}
            Err(e) => panic!("no block for query {n}: {e}"),
        }
    }
}

fn request(text: &str, scope: Scope) -> SearchRequest<'_> {
    SearchRequest {
        text,
        scope,
        limit: 0,
        offset: 0,
        plugin: "",
        clip_kinds: 0,
        tag: "",
    }
}

fn files(c: &mut Criterion) {
    let (core, rx) = files_core(false);
    // The setup's stale events and notices go out before the first measured query.
    keystroke(&core, &rx, &request("bdgt", Scope::Files), 1);
    let mut group = c.benchmark_group("files");
    // Each keystroke searches a million names; ten samples keep the gate to a few seconds.
    group.sample_size(10);
    group.measurement_time(Duration::from_secs(8));
    let scope = request("bdgt", Scope::Files);
    group.bench_function("keystroke_scope_1m", |b| {
        b.iter(|| keystroke(&core, &rx, &scope, 1));
    });
    let root = request("bdgt", Scope::Root);
    group.bench_function("keystroke_root_1m", |b| {
        b.iter(|| keystroke(&core, &rx, &root, 2));
    });
    group.finish();
    let short = request("bd", Scope::Root);
    let mut group = c.benchmark_group("files");
    // A thread hand-off per iteration is noisier than pure compute; more samples steady it.
    group.sample_size(200);
    group.bench_function("keystroke_root_short", |b| {
        b.iter(|| keystroke(&core, &rx, &short, 1));
    });
    group.finish();
}

// The same keystrokes with the second root's volume absent: every candidate pays the hidden-set
// test, held to the plain keystrokes' budgets.
fn files_hidden_root(c: &mut Criterion) {
    let (core, rx) = files_core(true);
    keystroke(&core, &rx, &request("bdgt", Scope::Files), 1);
    // Equal medians would also follow from a roots file the core never read, so the setup proves
    // the root is hidden.
    let status = core
        .index_status()
        .unwrap_or_else(|e| panic!("status: {e}"));
    assert!(
        status.flags & flash_core::INDEX_FLAG_UNREACHABLE != 0,
        "{status:?}"
    );
    assert!(status.entries < 999_998, "{status:?}");
    let mut group = c.benchmark_group("files");
    group.sample_size(10);
    group.measurement_time(Duration::from_secs(8));
    let scope = request("bdgt", Scope::Files);
    group.bench_function("keystroke_scope_1m_hidden_root", |b| {
        b.iter(|| keystroke(&core, &rx, &scope, 1));
    });
    let root = request("bdgt", Scope::Root);
    group.bench_function("keystroke_root_1m_hidden_root", |b| {
        b.iter(|| keystroke(&core, &rx, &root, 2));
    });
    group.finish();
}

const RESCAN_BENCH_DIRS: usize = 64;
const RESCAN_BENCH_FILES_PER_DIR: usize = 8;

fn rescan_dirs_core() -> (Core, Vec<String>) {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../target/bench-tmp/files-rescan");
    let _ = std::fs::remove_dir_all(&dir);
    let index = dir.join("index");
    let root = dir.join("root");
    std::fs::create_dir_all(&index).unwrap_or_else(|e| panic!("bench index dir: {e}"));
    std::fs::create_dir_all(&root).unwrap_or_else(|e| panic!("bench root dir: {e}"));
    let root = std::fs::canonicalize(&root).unwrap_or_else(|e| panic!("canonicalize root: {e}"));
    let root_str = root.to_string_lossy().into_owned();
    let tree = tree_support::tree(1_000_000);
    let mut builder = tree_support::builder_at(&tree, &root_str);
    drop(tree);
    let mut folders = Vec::with_capacity(RESCAN_BENCH_DIRS);
    for i in 0..RESCAN_BENCH_DIRS {
        let name = format!("rescan-bench-{i:02}");
        let folder = root.join(&name);
        std::fs::create_dir_all(&folder).unwrap_or_else(|e| panic!("folder: {e}"));
        let dir_id = builder
            .add(0, &name, flash_index::DIR)
            .unwrap_or_else(|| panic!("add dir"));
        for f in 0..RESCAN_BENCH_FILES_PER_DIR {
            let file_name = format!("item-{f}.txt");
            std::fs::write(folder.join(&file_name), b"x").unwrap_or_else(|e| panic!("file: {e}"));
            let _ = builder
                .add(dir_id, &file_name, 0)
                .unwrap_or_else(|| panic!("add file"));
        }
        folders.push(folder.to_string_lossy().into_owned());
    }
    builder
        .finish(0, 0, 1)
        .write_atomic(&index)
        .unwrap_or_else(|e| panic!("index: {e}"));
    std::fs::write(
        dir.join("config.toml"),
        format!("[files]\nroots = [{root_str:?}]\n"),
    )
    .unwrap_or_else(|e| panic!("config: {e}"));
    let core = Core::new(CoreConfig {
        data_dir: dir.clone(),
        home_dir: Some(dir.join("no-home")),
        ..CoreConfig::default()
    })
    .unwrap_or_else(|e| panic!("core: {e}"));
    core.flush(Duration::from_secs(60))
        .unwrap_or_else(|e| panic!("flush: {e}"));
    (core, folders)
}

fn rescan_dirs_64_1m(c: &mut Criterion) {
    let (core, folders) = rescan_dirs_core();
    let changes: Vec<FileChange<'_>> = folders
        .iter()
        .map(|path| FileChange {
            kind: FileChangeKind::RescanDir,
            is_dir: true,
            path,
            old_path: "",
        })
        .collect();
    // Warm up one batch so the root state and OS directory caches are settled before timing.
    core.files_changed(&changes, 0)
        .unwrap_or_else(|e| panic!("warmup: {e}"));
    core.flush(Duration::from_secs(60))
        .unwrap_or_else(|e| panic!("warmup flush: {e}"));
    let mut group = c.benchmark_group("files");
    group.sample_size(10);
    group.measurement_time(Duration::from_secs(10));
    group.bench_function("rescan_dirs_64_1m", |b| {
        b.iter(|| {
            core.files_changed(black_box(&changes), 0)
                .unwrap_or_else(|e| panic!("files_changed: {e}"));
            core.flush(Duration::from_secs(60))
                .unwrap_or_else(|e| panic!("flush: {e}"));
        });
    });
    group.finish();
}

criterion_group!(benches, files, files_hidden_root, rescan_dirs_64_1m);
