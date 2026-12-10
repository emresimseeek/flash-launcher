//! One-shot script-command lifecycle, deadlines, and worker execution.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::api::{FolderVerdict, Kill, ScriptNotStarted, ScriptOutcome};
use crate::plog::PluginLog;
use crate::script_run::{build_script_spec, classify_spawn_error, read_last_non_empty_line};

use super::io::drain_stderr_to_log;
use super::prep::data_dir;
use super::state::{After, Core, Shared, lock};
use super::supervisor::earliest;

pub(super) struct ActiveScriptRun {
    pub(super) plugin: String,
    pub(super) file: String,
    pub(super) argument: Option<String>,
    pub(super) folder: PathBuf,
    pub(super) pin: String,
    pub(super) deadline: Duration,
    pub(super) kill: Mutex<Option<Box<dyn Kill>>>,
    pub(super) cancelled: AtomicBool,
    pub(super) timed_out: AtomicBool,
    pub(super) done: AtomicBool,
}

impl ActiveScriptRun {
    pub(super) fn kill(&self) {
        if let Some(kill) = lock(&self.kill).as_ref() {
            let _ = kill.kill();
        }
    }
}

pub(super) fn tick_probes_and_scripts(
    core: &mut Core,
    now: Duration,
    next: &mut Option<Duration>,
    after: &mut After,
) -> bool {
    core.script_runs.retain(|run| {
        if run.done.load(Ordering::Acquire) {
            return false;
        }
        if now >= run.deadline {
            run.timed_out.store(true, Ordering::Release);
            run.kill();
        } else {
            earliest(next, run.deadline);
        }
        true
    });
    let mut ready_reaps = Vec::new();
    core.dropped_script_reaps.retain(|id, count| {
        if core.script_runs.iter().any(|r| r.plugin == *id) {
            true
        } else {
            for _ in 0..*count {
                ready_reaps.push(id.clone());
            }
            false
        }
    });
    after.reaped.extend(ready_reaps);
    !core.probes.is_empty() || !core.script_runs.is_empty() || !core.dropped_script_reaps.is_empty()
}

pub(super) fn start_script_prep(shared: &Arc<Shared>, run: &Arc<ActiveScriptRun>) {
    let worker = Arc::clone(shared);
    let target = Arc::clone(run);
    if shared
        .spawn_tracked("flash-script-prep", move || {
            run_script_worker(&worker, &target);
        })
        .is_err()
    {
        run.done.store(true, Ordering::Release);
        shared.exited.notify_all();
        shared.nudge();
        let mut after = After::default();
        after.script_finished.push((
            run.plugin.clone(),
            run.file.clone(),
            ScriptOutcome::NotStarted(ScriptNotStarted::Other),
        ));
        shared.fire(after);
    }
}

pub(super) fn run_script_worker(shared: &Arc<Shared>, run: &Arc<ActiveScriptRun>) {
    let outcome = execute_script(shared, run);
    run.done.store(true, Ordering::Release);
    shared.exited.notify_all();
    shared.nudge();
    let mut after = After::default();
    after
        .script_finished
        .push((run.plugin.clone(), run.file.clone(), outcome));
    shared.fire(after);
}

pub(super) fn execute_script(shared: &Arc<Shared>, run: &Arc<ActiveScriptRun>) -> ScriptOutcome {
    match shared.deps.folders.check(&run.folder, &run.pin) {
        FolderVerdict::Matches => {}
        FolderVerdict::Changed => return ScriptOutcome::Changed,
        FolderVerdict::Invalid(_) => return ScriptOutcome::NotStarted(ScriptNotStarted::Other),
    }
    let script_path = run.folder.join(&run.file);
    let script_mode = match flash_plugin_check::read_script_header(&script_path, &run.file, false) {
        Ok(Some(parsed)) => match parsed.header {
            Some(header) => header.mode,
            None => return ScriptOutcome::NotStarted(ScriptNotStarted::Other),
        },
        Err(e) => return ScriptOutcome::NotStarted(classify_spawn_error(&e)),
        Ok(None) => return ScriptOutcome::NotStarted(ScriptNotStarted::Other),
    };
    if run.cancelled.load(Ordering::Acquire) || run.timed_out.load(Ordering::Acquire) {
        return ScriptOutcome::NotStarted(ScriptNotStarted::Other);
    }
    let cwd = data_dir(shared, &run.plugin);
    if std::fs::create_dir_all(&cwd).is_err() {
        return ScriptOutcome::NotStarted(ScriptNotStarted::Other);
    }
    if run.cancelled.load(Ordering::Acquire) || run.timed_out.load(Ordering::Acquire) {
        return ScriptOutcome::NotStarted(ScriptNotStarted::Other);
    }
    let spec = build_script_spec(&run.folder, &run.file, run.argument.as_deref(), &cwd);
    let mut spawned = match shared.deps.spawn.spawn_script(&spec) {
        Ok(spawned) => spawned,
        Err(e) => return ScriptOutcome::NotStarted(classify_spawn_error(&e)),
    };
    {
        // Always lock `shared.core` before `run.kill` to match `set_scripts`, `begin_stop`,
        // `finish_stop`, and `tick_probes_and_scripts`.
        let core = lock(&shared.core);
        let mut slot = lock(&run.kill);
        let kill_now = core.stopping
            || run.cancelled.load(Ordering::Acquire)
            || run.timed_out.load(Ordering::Acquire);
        *slot = Some(spawned.kill);
        if kill_now && let Some(kill) = slot.as_ref() {
            let _ = kill.kill();
        }
    }
    let log_dir = shared.config.data_root.join("logs").join("plugins");
    let limits = shared.limits();
    let log = Arc::new(PluginLog::new(
        log_dir,
        &run.plugin,
        limits.log_bytes_per_day,
        limits.log_days_kept,
        Arc::clone(&shared.output_on),
    ));
    let stderr = spawned.stderr;
    let drain_shared = Arc::clone(shared);
    let drain_log = Arc::clone(&log);
    let _ = shared.spawn_tracked("flash-script-stderr", move || {
        drain_stderr_to_log(&drain_shared, &drain_log, stderr);
    });
    let last_line = if script_mode == flash_plugin_check::ScriptMode::FullOutput {
        crate::script_run::read_tail_bytes(spawned.stdout, 256 * 1024)
    } else {
        read_last_non_empty_line(spawned.stdout)
    };
    run.kill();
    let code = spawned.reap.wait_code().ok().flatten().unwrap_or(-1);
    if run.timed_out.load(Ordering::Acquire) {
        ScriptOutcome::TimedOut
    } else {
        ScriptOutcome::Exited { code, last_line }
    }
}
