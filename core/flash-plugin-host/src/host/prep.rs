//! Blocking prep threads: Node discovery, Wasm box compilation, manifest checks, and process registration.

use std::collections::{HashSet, VecDeque};
use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use flash_plugin_protocol::commands::CommandTrigger;
use flash_plugin_protocol::limits::{BOX_CALL_CPU_MS, BOX_CPU_MS, BOX_CWASM_BYTES, BOX_MEMORY_MIB};
use flash_plugin_protocol::manifest::{Entry, Manifest, SettingKind};
use flash_plugin_protocol::message::{API_VERSION, JsonRpc, Os, Request, StartId, StartParams};

use crate::api::{
    FolderVerdict, HostState, Installed, InstalledKind, Kill, NodeFound, ProbeRun, Reap, SpawnSpec,
    Spawned,
};
use crate::box_code::{
    Blake3Digest, CodeDigest, CompiledKey, box_cache_dir, box_confinement, box_run_spec,
    build_preamble, parse_compile_output, read_verified_cwasm, write_compiled_cache,
};
use crate::once::run_compile_once;
use crate::secrets_gate::{KillCell, SecretsWait};

use super::io::{drain_stderr_to_log, read_loop, write_loop};
use super::pump::{drop_waiting_run, end_proc};
use super::state::{
    After, Item, PendingAction, Phase, Plugin, Proc, Shared, Taken, WriterQueue, lock,
};

pub(super) fn start_prep(shared: &Arc<Shared>, plugin: &Arc<Plugin>) {
    let worker = Arc::clone(shared);
    let target = Arc::clone(plugin);
    if shared
        .spawn_tracked("flash-plugin-prep", move || prep(&worker, &target))
        .is_err()
    {
        let mut slot = lock(&plugin.slot);
        slot.prep = false;
    }
}

pub(super) fn start_discovery_prep(shared: &Arc<Shared>) {
    let worker = Arc::clone(shared);
    if shared
        .spawn_tracked("flash-plugin-prep", move || discover(&worker))
        .is_err()
    {
        lock(&shared.core).discovering = false;
    }
}

pub(super) fn discover(shared: &Arc<Shared>) {
    #[cfg(feature = "test-hooks")]
    shared.hooks.note_blocking_call("discover");
    let probe = HostProbe { shared };
    let found = shared.deps.node.discover(&probe, shared.limits());
    let mut after = After::default();
    {
        let mut core = lock(&shared.core);
        core.discovering = false;
        core.node = Some(found.clone());
        for plugin in &core.plugins {
            let mut slot = lock(&plugin.slot);
            if matches!(slot.state, HostState::NoNode | HostState::OldNode(_)) {
                slot.state = match &found {
                    NodeFound::Found(_) => HostState::Ready,
                    NodeFound::NoNode => HostState::NoNode,
                    NodeFound::OldNode(v) => HostState::OldNode(v.clone()),
                };
                // A wanted text nobody sent yet gets its spawn now that Node is there.
                if slot.state == HostState::Ready
                    && slot
                        .wanted
                        .as_ref()
                        .is_some_and(|w| w.sent_at.is_none() && !w.done)
                {
                    slot.spawn_wanted = true;
                }
                after.states_changed = true;
            }
        }
    }
    shared.fire(after);
    shared.nudge();
}

pub(super) fn data_dir(shared: &Shared, id: &str) -> PathBuf {
    shared
        .config
        .data_root
        .join("plugins")
        .join("data")
        .join(id.replace('/', "_"))
}

/// The blocking spawn steps, on a prep thread: the manifest again, the folder check, Node, the
/// runner file, the spawn; then the hand-over to the supervisor under the host lock.
#[expect(
    clippy::too_many_lines,
    reason = "the spawn steps in their documented order"
)]
pub(super) fn prep(shared: &Arc<Shared>, plugin: &Arc<Plugin>) {
    let (installed, dropped, epoch) = {
        let slot = lock(&plugin.slot);
        (slot.installed.clone(), slot.dropped, slot.epoch)
    };
    let mut after = After::default();
    if dropped {
        {
            let _core = lock(&shared.core);
            let mut slot = lock(&plugin.slot);
            slot.prep = false;
            slot.reaped_fired = true;
        }
        after.reaped.push(plugin.id.clone());
        shared.fire(after);
        shared.nudge();
        return;
    }
    #[cfg(feature = "test-hooks")]
    shared.hooks.note_blocking_call("prep");
    let fail = |state: Option<HostState>, crash: bool| {
        let mut after = After::default();
        {
            let guard = lock(&shared.core);
            let mut slot = lock(&plugin.slot);
            slot.prep = false;
            if slot.epoch != epoch {
                // The user changed the plugin while this prep ran: its finding is stale.
                drop(slot);
                drop(guard);
                shared.nudge();
                return;
            }
            if let Some(state) = state {
                slot.state = state;
                slot.spawn_wanted = false;
                drop_waiting_run(shared, &plugin.id, &mut slot, &mut after);
                after.states_changed = true;
            }
            if crash {
                // A spawn that fails after the folder check counts as a crash.
                let now = shared.now();
                slot.proc = Some(placeholder_proc(slot.generation));
                end_proc(shared, plugin, &mut slot, now, true, &mut after);
            }
        }
        shared.fire(after);
        shared.nudge();
    };
    if installed.kind == InstalledKind::Box {
        prep_box(shared, plugin, &installed, epoch, fail);
        return;
    }
    let manifest = match shared.deps.manifests.read(&installed.folder) {
        Ok(manifest) => Arc::new(manifest),
        Err(why) => return fail(Some(HostState::Invalid(why)), false),
    };
    if *manifest != *installed.manifest {
        after
            .manifests
            .push((plugin.id.clone(), Arc::clone(&manifest)));
    }
    match shared.deps.folders.check(&installed.folder, &installed.pin) {
        FolderVerdict::Matches => {}
        FolderVerdict::Changed => {
            shared.fire(after);
            return fail(Some(HostState::Changed), false);
        }
        FolderVerdict::Invalid(why) => {
            shared.fire(after);
            return fail(Some(HostState::Invalid(why)), false);
        }
    }
    shared.fire(after);
    let (program, args) = match manifest.entry(Os::current()) {
        None => return fail(Some(HostState::NoBuildForOs), false),
        Some(Entry::Exec { program }) => (
            installed.folder.join(program.replace('\\', "/")),
            Vec::new(),
        ),
        Some(Entry::Node { main }) => {
            let node = match node_path(shared) {
                Ok(node) => node,
                Err(state) => return fail(Some(state), false),
            };
            let Some(runner) = runner_path(shared) else {
                return fail(None, true);
            };
            let main = installed.folder.join(main.replace('\\', "/"));
            (node, vec![OsString::from(runner), OsString::from(main)])
        }
    };
    let cwd = data_dir(shared, &plugin.id);
    if std::fs::create_dir_all(&cwd).is_err() {
        return fail(None, true);
    }
    match await_secrets_before_spawn(shared, plugin, &manifest) {
        SecretsWait::Ready => {}
        SecretsWait::NeedsSetup | SecretsWait::Stopped => return,
        SecretsWait::TimedOut => return fail(None, true),
    }
    // Nothing spawns after begin_stop.
    {
        let core = lock(&shared.core);
        if core.stopping {
            lock(&plugin.slot).prep = false;
            return;
        }
    }
    let spec = SpawnSpec {
        program,
        args,
        cwd: cwd.clone(),
    };
    let Ok(spawned) = shared.deps.spawn.spawn(&spec) else {
        return fail(None, true);
    };
    register(shared, plugin, spawned, &manifest, &cwd, epoch, None);
}

pub(super) fn prep_box(
    shared: &Arc<Shared>,
    plugin: &Arc<Plugin>,
    installed: &Installed,
    epoch: u64,
    fail: impl FnOnce(Option<HostState>, bool),
) {
    let mut after = After::default();
    let manifest = match flash_plugin_check::read_box_manifest(&installed.folder) {
        Ok(manifest) => Arc::new(manifest),
        Err(flash_plugin_check::ManifestProblem::Missing) => {
            return fail(Some(HostState::Invalid("no plugin.json".to_owned())), false);
        }
        Err(flash_plugin_check::ManifestProblem::Invalid(why)) => {
            return fail(Some(HostState::Invalid(why)), false);
        }
        Err(flash_plugin_check::ManifestProblem::NeedsNewerFlash(api)) => {
            return fail(Some(HostState::Invalid(format!("plugin API {api}"))), false);
        }
    };
    if *manifest != *installed.manifest {
        after
            .manifests
            .push((plugin.id.clone(), Arc::clone(&manifest)));
    }
    match shared.deps.folders.check(&installed.folder, &installed.pin) {
        FolderVerdict::Matches => {}
        FolderVerdict::Changed => {
            shared.fire(after);
            return fail(Some(HostState::Changed), false);
        }
        FolderVerdict::Invalid(why) => {
            shared.fire(after);
            return fail(Some(HostState::Invalid(why)), false);
        }
    }
    shared.fire(after);
    let Some(helper) = shared.config.box_helper.clone().filter(|p| p.is_file()) else {
        return fail(Some(HostState::NoBox), false);
    };
    let Some((engine_hash, cwasm)) = load_or_compile_box(shared, plugin, installed, &helper, epoch)
    else {
        return fail(None, true);
    };
    let cwd = data_dir(shared, &plugin.id);
    if std::fs::create_dir_all(&cwd).is_err() {
        return fail(None, true);
    }
    match await_secrets_before_spawn(shared, plugin, &manifest) {
        SecretsWait::Ready => {}
        SecretsWait::NeedsSetup | SecretsWait::Stopped => return,
        SecretsWait::TimedOut => return fail(None, true),
    }
    if lock(&shared.core).stopping {
        lock(&plugin.slot).prep = false;
        return;
    }
    let mut spec = box_run_spec(
        &helper,
        BOX_MEMORY_MIB,
        BOX_CPU_MS,
        BOX_CALL_CPU_MS,
        &engine_hash,
    );
    spec.cwd.clone_from(&cwd);
    let Ok(spawned) = shared
        .deps
        .spawn
        .spawn_box(&spec, box_confinement(BOX_MEMORY_MIB))
    else {
        return fail(None, true);
    };
    register(
        shared,
        plugin,
        spawned,
        &manifest,
        &cwd,
        epoch,
        Some(build_preamble(&cwasm)),
    );
}

pub(super) fn load_or_compile_box(
    shared: &Arc<Shared>,
    plugin: &Arc<Plugin>,
    installed: &Installed,
    helper: &Path,
    epoch: u64,
) -> Option<(String, Vec<u8>)> {
    let digest = Blake3Digest;
    let wasm_path = installed.folder.join("plugin.wasm");
    let wasm_bytes = std::fs::read(&wasm_path).ok()?;
    let wasm_blake3 = digest.blake3_hex(&wasm_bytes);
    let helper_blake3 = digest.blake3_file_hex(helper).ok()?;
    let cache_dir = box_cache_dir(&shared.config.data_root, &plugin.id);

    if let Some(hit) = read_verified_cwasm(&cache_dir, &wasm_blake3, &helper_blake3, &digest) {
        return Some(hit);
    }

    {
        let mut slot = lock(&plugin.slot);
        if slot.epoch != epoch || slot.dropped {
            return None;
        }
        slot.state = HostState::Preparing;
    }
    shared.fire(After {
        states_changed: true,
        ..After::default()
    });

    let (tx, rx) = std::sync::mpsc::channel();
    let helper_bg = helper.to_path_buf();
    let cache_bg = cache_dir.clone();
    let timeout = shared.limits().box_compile;
    shared.compile_queue.enqueue(move || {
        let res = run_compile_once(&helper_bg, &wasm_bytes, &cache_bg, timeout, BOX_CWASM_BYTES);
        let _ = tx.send(res);
    });
    let run = rx.recv().ok()?.ok()?;

    {
        let mut slot = lock(&plugin.slot);
        if slot.epoch == epoch && !slot.dropped && slot.state == HostState::Preparing {
            slot.state = HostState::Ready;
        }
    }
    shared.fire(After {
        states_changed: true,
        ..After::default()
    });

    if run.is_timed_out || run.exit_code != Some(0) {
        return None;
    }
    let (engine_hash, cwasm) = parse_compile_output(&run.stdout)?;
    let key = CompiledKey {
        wasm_blake3,
        helper_blake3,
        engine_hash: engine_hash.clone(),
        cwasm_blake3: digest.blake3_hex(&cwasm),
    };
    let _ = write_compiled_cache(&cache_dir, &key, &cwasm);
    Some((engine_hash, cwasm))
}

pub(super) fn await_secrets_before_spawn(
    shared: &Arc<Shared>,
    plugin: &Arc<Plugin>,
    manifest: &Manifest,
) -> SecretsWait {
    if !shared.config.secrets_enabled
        || !manifest
            .settings
            .iter()
            .any(|s| s.kind == SettingKind::Secret)
        || plugin.secrets.is_answered()
    {
        return SecretsWait::Ready;
    }
    if shared.events_on.load(Ordering::Acquire) {
        shared.events.secrets_wanted(&plugin.id);
    }
    let outcome = plugin
        .secrets
        .wait(shared.deps.clock.as_ref(), shared.limits().secrets_wait);
    if matches!(outcome, SecretsWait::NeedsSetup | SecretsWait::Stopped) {
        lock(&plugin.slot).prep = false;
    }
    outcome
}

pub(super) fn placeholder_proc(generation: u64) -> Proc {
    struct NoKill;
    impl Kill for NoKill {
        fn kill(&self) -> std::io::Result<()> {
            Ok(())
        }
    }
    Proc {
        generation,
        phase: Phase::Ready,
        stop_asked: false,
        menu_only: false,
        handles_settings_changed: false,
        sent_input_gen: None,
        writer: Arc::new(WriterQueue {
            items: Mutex::new(VecDeque::new()),
            ready: Condvar::new(),
        }),
        kill: Arc::new(KillCell::new(Box::new(NoKill))),
        query: None,
        action: None,
        submit: None,
        suggest: None,
        menu: None,
        next_action: 0,
        next_submit: 0,
        next_suggest: 0,
        next_menu: 0,
        last_sent: Duration::ZERO,
        in_flight_caps: Arc::new(Mutex::new(HashSet::new())),
    }
}

pub(super) fn node_path(shared: &Arc<Shared>) -> Result<PathBuf, HostState> {
    let cached = lock(&shared.core).node.clone();
    let found = match cached {
        Some(NodeFound::Found(path)) if path.exists() => NodeFound::Found(path),
        _ => {
            let probe = HostProbe { shared };
            let found = shared.deps.node.discover(&probe, shared.limits());
            let mut core = lock(&shared.core);
            core.node = Some(found.clone());
            core.last_probe = Some(shared.now());
            found
        }
    };
    match found {
        NodeFound::Found(path) => Ok(path),
        NodeFound::NoNode => Err(HostState::NoNode),
        NodeFound::OldNode(version) => Err(HostState::OldNode(version)),
    }
}

pub(super) fn runner_path(shared: &Shared) -> Option<PathBuf> {
    if let Some(path) = lock(&shared.core).runner.clone()
        && path.exists()
    {
        return Some(path);
    }
    let dir = shared.config.data_root.join("plugins").join("runner");
    let path = crate::runner::write_runner(&dir).ok()?;
    lock(&shared.core).runner = Some(path.clone());
    Some(path)
}

pub(super) fn build_start_params(
    shared: &Shared,
    installed: &Installed,
    cwd: &Path,
) -> StartParams {
    let data_dir = if installed.kind == InstalledKind::Box {
        String::new()
    } else {
        cwd.to_string_lossy().into_owned()
    };
    StartParams {
        api: API_VERSION.to_owned(),
        flash: shared.config.flash_version.clone(),
        os: Os::current(),
        data_dir,
        settings: (*installed.settings).clone(),
        loading_ms: shared.limits().loading_ms_wire(),
        views: {
            let mut v = crate::submit::advertised_views(
                shared.config.views_enabled,
                shared.config.menu_bar_enabled,
            );
            if shared.config.rich_ui_enabled {
                v.extend(["splitView", "toast", "hud"].into_iter().map(str::to_owned));
            }
            v
        },
        actions: crate::submit::advertised_actions(installed.kind, shared.config.views_enabled),
        env: Some(lock(&shared.env).clone()),
    }
}

/// Starts the three threads, then hands the process to the supervisor; a prep that finds the host
/// stopping or the plugin dropped kills its child, which the reader then reaps.
pub(super) fn register(
    shared: &Arc<Shared>,
    plugin: &Arc<Plugin>,
    spawned: Spawned,
    _manifest: &Manifest,
    cwd: &Path,
    epoch: u64,
    preamble: Option<Vec<u8>>,
) {
    let Spawned {
        stdin,
        stdout,
        stderr,
        kill,
        reap,
    } = spawned;
    let kill = Arc::new(KillCell::new(kill));
    let writer = Arc::new(WriterQueue {
        items: Mutex::new(VecDeque::new()),
        ready: Condvar::new(),
    });
    let generation = {
        let _core = lock(&shared.core);
        let mut slot = lock(&plugin.slot);
        slot.generation += 1;
        slot.unreaped += 1;
        slot.generation
    };
    let started = start_threads(
        shared, plugin, generation, stdin, stdout, stderr, reap, &kill, &writer,
    );
    let now = shared.now();
    let mut after = After::default();
    let start = {
        let mut core = lock(&shared.core);
        let mut slot = lock(&plugin.slot);
        slot.prep = false;
        if !started {
            kill.kill();
            slot.proc = Some(Proc {
                kill: Arc::clone(&kill),
                writer: Arc::clone(&writer),
                ..placeholder_proc(generation)
            });
            end_proc(shared, plugin, &mut slot, now, true, &mut after);
        } else if core.stopping || slot.dropped || !slot.can_run() || slot.epoch != epoch {
            kill.kill();
            writer.push(Item::Close);
        } else {
            slot.spawn_wanted = false;
            if let Some(preamble) = preamble {
                writer.push(Item::Line(preamble));
            }
            let params = build_start_params(shared, &slot.installed, cwd);
            let line = shared.line(&Request::Start {
                jsonrpc: JsonRpc::V2,
                id: StartId::Start,
                params,
            });
            if let Some(line) = line {
                writer.push(Item::Request {
                    request: Taken::Start,
                    line,
                });
            }
            let bg_command_only = matches!(
                slot.action_waiting,
                Some(PendingAction::Command(ref c)) if c.trigger == CommandTrigger::Interval
            );
            let menu_only = (slot.menu_wanted.is_some() || bg_command_only)
                && slot.wanted.as_ref().is_none_or(|w| w.done)
                && (slot.action_waiting.is_none() || bg_command_only)
                && slot.submit_waiting.is_none()
                && slot.suggest_waiting.is_none();
            slot.proc = Some(Proc {
                generation,
                phase: Phase::Starting {
                    deadline: now + shared.limits().start,
                },
                stop_asked: false,
                menu_only,
                handles_settings_changed: false,
                sent_input_gen: None,
                writer: Arc::clone(&writer),
                kill: Arc::clone(&kill),
                query: None,
                action: None,
                submit: None,
                suggest: None,
                menu: None,
                next_action: 0,
                next_submit: 0,
                next_suggest: 0,
                next_menu: 0,
                last_sent: now,
                in_flight_caps: Arc::new(Mutex::new(HashSet::new())),
            });
            after.states_changed = true;
        }
        drop(slot);
        shared.wake_locked(&mut core)
    };
    if start {
        shared.start_supervisor();
    }
    shared.fire(after);
}

#[expect(
    clippy::too_many_arguments,
    reason = "the three pipes, the reap and the two shared cells"
)]
pub(super) fn start_threads(
    shared: &Arc<Shared>,
    plugin: &Arc<Plugin>,
    generation: u64,
    stdin: Box<dyn Write + Send>,
    stdout: Box<dyn Read + Send>,
    stderr: Box<dyn Read + Send>,
    reap: Box<dyn Reap>,
    kill: &Arc<KillCell>,
    writer: &Arc<WriterQueue>,
) -> bool {
    let (s, p, k) = (Arc::clone(shared), Arc::clone(plugin), Arc::clone(kill));
    let reader_ok = shared
        .spawn_tracked("flash-plugin-reader", move || {
            read_loop(&s, &p, generation, stdout, reap, &k);
        })
        .is_ok();
    let (s, p, q) = (Arc::clone(shared), Arc::clone(plugin), Arc::clone(writer));
    let writer_ok = shared
        .spawn_tracked("flash-plugin-writer", move || {
            write_loop(&s, &p, generation, stdin, &q);
        })
        .is_ok();
    let (s, p) = (Arc::clone(shared), Arc::clone(plugin));
    let drain_ok = shared
        .spawn_tracked("flash-plugin-stderr", move || {
            drain_stderr_to_log(&s, &p.log, stderr);
        })
        .is_ok();
    if !reader_ok {
        // Without a reader nobody reaps; the child is killed and left to the OS.
        kill.kill();
        lock(&plugin.slot).unreaped -= 1;
    }
    reader_ok && writer_ok && drain_ok
}

/// Probe children for discovery: run through `program::run` with a `RunStop` registered so
/// `finish_stop` stops them immediately.
pub(super) struct HostProbe<'a> {
    pub(super) shared: &'a Arc<Shared>,
}

impl ProbeRun for HostProbe<'_> {
    fn run(&self, program: &Path, args: &[&str], timeout: Duration, cap: usize) -> Option<String> {
        let shared = self.shared;
        let stop = Arc::new(crate::program::RunStop::new());
        {
            let mut core = lock(&shared.core);
            if core.stopping {
                return None;
            }
            core.probes.push(Arc::clone(&stop));
        }
        let spec = crate::program::RunSpec {
            program: program.to_path_buf(),
            args: args.iter().map(OsString::from).collect(),
            cwd: None,
            env_add: Vec::new(),
            env_secret: Vec::new(),
            env_remove: Vec::new(),
            deadline: timeout,
            capture: Some(crate::program::Capture::plain(cap, true)),
            purpose: "host.probe",
            is_secret: false,
        };
        let result = crate::program::run(&spec, &stop);
        {
            let mut core = lock(&shared.core);
            core.probes.retain(|p| !Arc::ptr_eq(p, &stop));
        }
        shared.nudge();
        match result.outcome {
            crate::program::RunOutcome::Exited(_) | crate::program::RunOutcome::OutputCapped => {
                Some(String::from_utf8_lossy(&result.output).into_owned())
            }
            crate::program::RunOutcome::Signalled(_)
            | crate::program::RunOutcome::TimedOut
            | crate::program::RunOutcome::NotStarted
            | crate::program::RunOutcome::Cancelled => None,
        }
    }
}
