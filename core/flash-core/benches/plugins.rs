//! Keystrokes with installed local plugins: a search in a plugin's scope over a 500-row reply, the
//! same while misbehaving plugins run on their own threads, and a root query with ten installed
//! plugins' entry rows. The search never waits for a plugin, so these stay at the cost of the
//! rows themselves.
#![expect(clippy::expect_used, reason = "a bench fails loudly on a bad setup")]

use crate::support;

use std::hint::black_box;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use criterion::{Criterion, criterion_group};
use flash_core::abi::Scope;
use flash_core::plugins::external::ExternalDeps;
use flash_core::plugins::external::hash::FolderHasher;
use flash_core::plugins::external::wiring::{DiskManifests, FolderPin};
use flash_core::{AppRecord, Core, CoreConfig, DecimalSeparator, Event, EventSink, SearchRequest};
use flash_plugin_host::{HostEvents, Installed, PluginRows, PluginStatus, ProcessHost};
use flash_plugin_protocol::row::{QueryResult, check_rows};

use crate::core_support::{Block, read_block};

/// A host that runs nothing; the bench plays its replies.
#[derive(Default)]
struct QuietHost {
    events: OnceLock<Arc<dyn HostEvents>>,
}

impl ProcessHost for QuietHost {
    fn set_installed(&self, _installed: Vec<Installed>) {}
    fn want(&self, _plugin: &str, _query_no: u64, _text: &str) {}
    fn prewarm(&self, _plugin: &str) {}
    fn run(&self, _plugin: &str, _row: &str, _action: &str, _data: Option<serde_json::Value>) {}
    fn refresh(&self, _plugin: &str, _query_no: u64) {}
    fn set_enabled(&self, _plugin: &str, _enabled: bool) {}
    fn set_plugin_output(&self, _on: bool) {}
    fn states(&self) -> Vec<PluginStatus> {
        Vec::new()
    }
    fn begin_stop(&self) {}
    fn finish_stop(&self, _within: Duration) {}
}

fn bench_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root")
        .join("target")
        .join("bench-tmp")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn config(dir: PathBuf, tx: mpsc::Sender<Block>) -> CoreConfig {
    let tx = Mutex::new(tx);
    let sink: EventSink = Arc::new(move |event: Event| {
        if let Event::Results(block) = event
            && let Ok(tx) = tx.lock()
        {
            let _ = tx.send(read_block(&block));
        }
    });
    CoreConfig {
        data_dir: dir,
        events: Some(sink),
        clock: None,
        developer_mode: None,
        decimal_separator: DecimalSeparator::Dot,
        file_search_threads: None,
        home_dir: None,
        fallbacks: false,
        seed_web_searches: false,
        box_helper: None,
        ..CoreConfig::default()
    }
}

fn quiet_core(name: &str) -> (Core, Receiver<Block>, Arc<QuietHost>, PathBuf) {
    let dir = bench_dir(name);
    let (tx, rx) = mpsc::channel();
    let host = Arc::new(QuietHost::default());
    let fake = Arc::clone(&host);
    let deps = ExternalDeps {
        manifests: Arc::new(DiskManifests),
        pins: Arc::new(FolderHasher::default()) as Arc<dyn FolderPin>,
        host: Box::new(move |wiring| {
            let _ = fake.events.set(wiring.events);
            fake as Arc<dyn ProcessHost>
        }),
    };
    let core = Core::with_external(config(dir.clone(), tx), deps).expect("core");
    (core, rx, host, dir)
}

fn plugin_folder(root: &Path, id: &str, name: &str) -> String {
    let folder = root.join(id.replace('/', "_"));
    std::fs::create_dir_all(&folder).expect("folder");
    std::fs::write(
        folder.join("plugin.json"),
        format!(
            r#"{{"id":"{id}","name":"{name}","version":"1","api":"1.0","runtime":"node","main":"main.mts"}}"#
        ),
    )
    .expect("manifest");
    std::fs::write(folder.join("main.mts"), "export default {};\n").expect("main");
    folder.to_string_lossy().into_owned()
}

fn wait(rx: &Receiver<Block>, query_no: u64) -> Block {
    loop {
        let block = rx.recv_timeout(Duration::from_secs(5)).expect("a block");
        if block.query_no == query_no {
            return block;
        }
    }
}

fn scope_search<'a>(text: &'a str, plugin: &'a str) -> SearchRequest<'a> {
    SearchRequest {
        text,
        scope: Scope::Plugin,
        limit: 0,
        offset: 0,
        plugin,
        clip_kinds: 0,
        tag: "",
    }
}

fn reply_500() -> PluginRows {
    let rows: Vec<String> = (0..500)
        .map(|i| {
            format!(
                r#"{{"id":"r{i}","title":"Result {i}","subtitle":"Row {i} of the reply","actions":[{{"kind":"copyText","title":"Copy","text":"v{i}"}}]}}"#
            )
        })
        .collect();
    let result: QueryResult =
        serde_json::from_str(&format!("{{\"rows\":[{}]}}", rows.join(","))).expect("rows");
    PluginRows {
        query_no: 1,
        text: String::new(),
        rows: check_rows(result),
    }
}

fn keystroke_scope(c: &mut Criterion) {
    let (core, rx, host, dir) = quiet_core("plugins-keystroke-scope");
    let folder = plugin_folder(&dir.join("folders"), "bench/rows", "Rows");
    core.plugin_install(&folder).expect("install");
    let events = host.events.get().expect("events");
    events.rows("bench/rows", Arc::new(reply_500()));
    let n = core
        .search(&scope_search("res", "bench/rows"))
        .expect("search");
    assert_eq!(wait(&rx, n).titles.len(), 50, "a full window of the reply");
    let mut group = c.benchmark_group("plugins");
    group.bench_function("keystroke_scope", |b| {
        b.iter(|| {
            let n = core
                .search(&scope_search("res", "bench/rows"))
                .expect("search");
            black_box(wait(&rx, n));
        });
    });
    group.finish();
}

/// The host's misbehaving test plugins, each started once so it floods, stalls, loops or crashes
/// while the measured plugin answers.
const BAD_FIXTURES: [&str; 7] = [
    "flood", "stalled", "slow", "cpu", "throw", "noise", "midline",
];

fn keystroke_scope_bad(c: &mut Criterion) {
    let node = std::env::var("FLASH_NODE").unwrap_or_default();
    assert!(
        Path::new(&node).is_absolute(),
        "FLASH_NODE must be an absolute Node.js 24.12+"
    );
    let dir = bench_dir("plugins-keystroke-scope-bad");
    let (tx, rx) = mpsc::channel();
    let core = Core::new(config(dir, tx)).expect("core");
    core.setting_set("plugins.node", &format!("{node:?}"))
        .expect("node");
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root")
        .join("flash-plugin-host")
        .join("tests")
        .join("fixtures");
    for name in BAD_FIXTURES.iter().chain(&["normal"]) {
        core.plugin_install(&fixtures.join(name).to_string_lossy())
            .expect("install");
    }
    for name in BAD_FIXTURES {
        let id = format!("fixture/{name}");
        let n = core.search(&scope_search("flood", &id)).expect("search");
        wait(&rx, n);
    }
    // The measured plugin answers once, so the bench measures its rows, not an empty scope.
    let n = core
        .search(&scope_search("x", "fixture/normal"))
        .expect("search");
    wait(&rx, n);
    let mut group = c.benchmark_group("plugins");
    group.bench_function("keystroke_scope_bad", |b| {
        b.iter(|| {
            let n = core
                .search(&scope_search("x", "fixture/normal"))
                .expect("search");
            black_box(wait(&rx, n));
        });
    });
    group.finish();
}

fn keystroke_root_10(c: &mut Criterion) {
    let (core, rx, _host, dir) = quiet_core("plugins-keystroke-root-10");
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
    core.apps_sync(&apps).expect("sync");
    for i in 0..10 {
        let folder = plugin_folder(
            &dir.join("folders"),
            &format!("bench/p{i}"),
            &format!("Plugin {i}"),
        );
        core.plugin_install(&folder).expect("install");
    }
    let request = SearchRequest {
        text: "pl",
        scope: Scope::Root,
        limit: 0,
        offset: 0,
        plugin: "",
        clip_kinds: 0,
        tag: "",
    };
    let mut group = c.benchmark_group("plugins");
    group.bench_function("keystroke_root_10", |b| {
        b.iter(|| {
            let n = core.search(&request).expect("search");
            black_box(wait(&rx, n));
        });
    });
    group.finish();
}

fn script_folder(root: &Path, folder_index: usize) -> String {
    let folder = root.join(format!("scripts_{folder_index}"));
    std::fs::create_dir_all(&folder).expect("script folder");
    for j in 0..10 {
        let name = format!("cmd_{folder_index}_{j}");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let path = folder.join(format!("{name}.sh"));
            std::fs::write(
                &path,
                format!(
                    "#!/bin/sh\n# @flash.schemaVersion 1\n# @flash.title Script {folder_index} {j}\n# @flash.mode compact\n# @flash.keyword {name}\necho ok\n"
                ),
            )
            .expect("script");
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        }
        #[cfg(windows)]
        {
            let path = folder.join(format!("{name}.cmd"));
            std::fs::write(
                &path,
                format!(
                    "@echo off\r\nREM @flash.schemaVersion 1\r\nREM @flash.title Script {folder_index} {j}\r\nREM @flash.mode compact\r\nREM @flash.keyword {name}\r\necho ok\r\n"
                ),
            )
            .expect("script");
        }
    }
    folder.to_string_lossy().into_owned()
}

fn keystroke_root_scripts(c: &mut Criterion) {
    let (core, rx, _host, dir) = quiet_core("plugins-keystroke-root-scripts");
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
    core.apps_sync(&apps).expect("sync");
    for i in 0..10 {
        let folder = script_folder(&dir.join("scripts"), i);
        core.scripts_install(&folder).expect("install scripts");
    }
    let request = SearchRequest {
        text: "sc",
        scope: Scope::Root,
        limit: 0,
        offset: 0,
        plugin: "",
        clip_kinds: 0,
        tag: "",
    };
    let mut group = c.benchmark_group("plugins");
    group.bench_function("keystroke_root_scripts", |b| {
        b.iter(|| {
            let n = core.search(&request).expect("search");
            black_box(wait(&rx, n));
        });
    });
    group.finish();
}

criterion_group! {
    name = benches;
    config = Criterion::default().measurement_time(Duration::from_secs(3));
    targets = keystroke_scope, keystroke_scope_bad, keystroke_root_10, keystroke_root_scripts
}
