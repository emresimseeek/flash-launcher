//! [`ProcessHost`] implementation for [`ThreadHost`].

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use flash_plugin_protocol::commands::CommandTrigger;
use flash_plugin_protocol::menu::{ActionOrigin, MenuReason};
use flash_plugin_protocol::message::{FlashNotification, JsonRpc, RequestId};
use flash_plugin_protocol::pages::FormValues;
use flash_plugin_protocol::row::cut_query_text;
use serde_json::{Map, Value};

use crate::api::{
    ActionEnd, HostState, Installed, InstalledKind, InstalledScripts, PluginInput, PluginStatus,
    ProcessHost, ScriptNotStarted, ScriptOutcome,
};
use crate::plog::PluginLog;
use crate::script_run::MAX_SCRIPT_RUNS;
use crate::secrets_gate::SecretsGate;

use super::ThreadHost;
use super::pump::{
    ask_stop, cancel_line, end_proc, pump, sync_command_due, sync_input_to_proc, sync_menu_due,
};
use super::scripts::{ActiveScriptRun, start_script_prep};
use super::state::{
    After, Item, PendingAction, Phase, Plugin, RunAction, RunCommand, Slot, WaitingSubmit,
    WaitingSuggest, Wanted, has_box_helper, lock,
};
use super::supervisor::wait_until;

impl ProcessHost for ThreadHost {
    fn set_installed(&self, installed: Vec<Installed>) {
        let shared = &self.shared;
        let mut after = After::default();
        let start = {
            let mut core = lock(&shared.core);
            let now = shared.now();
            let mut wake = false;
            for plugin in &core.plugins {
                let mut slot = lock(&plugin.slot);
                if slot.dropped {
                    continue;
                }
                if let Some(index) = installed.iter().position(|i| i.id == plugin.id) {
                    let new = &installed[index];
                    slot.index = index;
                    let repinned =
                        new.folder != slot.installed.folder || new.pin != slot.installed.pin;
                    let turned_on = new.enabled && !slot.installed.enabled;
                    if new.enabled != slot.installed.enabled || repinned {
                        slot.epoch += 1;
                    }
                    if !new.enabled && slot.installed.enabled || repinned {
                        ask_stop(shared, &plugin.id, &mut slot, now, &mut after);
                    }
                    if !new.enabled {
                        slot.state = HostState::Off;
                    } else if turned_on || repinned {
                        slot.state =
                            if new.kind == InstalledKind::Box && !has_box_helper(&shared.config) {
                                HostState::NoBox
                            } else {
                                HostState::Ready
                            };
                        slot.stale_retried = false;
                        slot.crashes.clear();
                    }
                    slot.installed = new.clone();
                    if sync_menu_due(&mut slot, new, shared.config.menu_bar_enabled, now) {
                        wake = true;
                    }
                    if sync_command_due(&mut slot, new, shared.config.commands_enabled, now) {
                        wake = true;
                    }
                    after.states_changed = true;
                } else {
                    slot.dropped = true;
                    slot.epoch += 1;
                    ask_stop(shared, &plugin.id, &mut slot, now, &mut after);
                    wake = true;
                    after.states_changed = true;
                }
            }
            for (index, new) in installed.iter().enumerate() {
                let known = core
                    .plugins
                    .iter()
                    .any(|p| p.id == new.id && !lock(&p.slot).dropped);
                if !known {
                    let log_dir = shared.config.data_root.join("logs").join("plugins");
                    let limits = shared.limits();
                    let slot = Slot::new(
                        index,
                        new.clone(),
                        has_box_helper(&shared.config),
                        shared.config.menu_bar_enabled,
                        shared.config.commands_enabled,
                        now,
                    );
                    if slot.menu_due_at.is_some() || !slot.command_due.is_empty() {
                        wake = true;
                    }
                    core.plugins.push(Arc::new(Plugin {
                        id: new.id.clone(),
                        slot: Mutex::new(slot),
                        log: PluginLog::new(
                            log_dir,
                            &new.id,
                            limits.log_bytes_per_day,
                            limits.log_days_kept,
                            Arc::clone(&shared.output_on),
                        ),
                        secrets: Arc::new(SecretsGate::default()),
                    }));
                    after.states_changed = true;
                }
            }
            wake && shared.wake_locked(&mut core)
        };
        if start {
            shared.start_supervisor();
        }
        shared.fire(after);
    }

    fn set_scripts(&self, scripts: Vec<InstalledScripts>) {
        let shared = &self.shared;
        let start = {
            let mut core = lock(&shared.core);
            core.script_runs.retain(|r| !r.done.load(Ordering::Acquire));
            for run in &core.script_runs {
                let keep = scripts.iter().any(|s| {
                    s.id == run.plugin && s.enabled && s.folder == run.folder && s.pin == run.pin
                });
                if !keep {
                    run.cancelled.store(true, Ordering::Release);
                    run.kill();
                }
            }
            let mut wake = false;
            let prev = std::mem::replace(&mut core.scripts, scripts);
            for old in prev {
                if !core.scripts.iter().any(|new| new.id == old.id) {
                    *core.dropped_script_reaps.entry(old.id).or_default() += 1;
                    wake = true;
                }
            }
            wake && shared.wake_locked(&mut core)
        };
        if start {
            shared.start_supervisor();
        }
    }

    fn run_script(&self, plugin: &str, file: &str, argument: Option<&str>) {
        let args: Vec<String> = argument.map(str::to_owned).into_iter().collect();
        self.run_script_args(plugin, file, &args);
    }

    fn run_script_args(&self, plugin: &str, file: &str, arguments: &[String]) {
        let shared = &self.shared;
        let mut after = After::default();
        let queued = {
            let mut core = lock(&shared.core);
            if core.stopping {
                return;
            }
            core.script_runs.retain(|r| !r.done.load(Ordering::Acquire));
            let installed = core.scripts.iter().find(|s| s.id == plugin).cloned();
            if let Some(installed) = installed {
                let same_running = core
                    .script_runs
                    .iter()
                    .any(|r| r.plugin == plugin && r.file == file);
                if !installed.enabled {
                    after.script_finished.push((
                        plugin.to_owned(),
                        file.to_owned(),
                        ScriptOutcome::NotStarted(ScriptNotStarted::Other),
                    ));
                    None
                } else if same_running || core.script_runs.len() >= MAX_SCRIPT_RUNS {
                    after.script_finished.push((
                        plugin.to_owned(),
                        file.to_owned(),
                        ScriptOutcome::Busy,
                    ));
                    None
                } else {
                    let run = Arc::new(ActiveScriptRun {
                        plugin: plugin.to_owned(),
                        file: file.to_owned(),
                        arguments: arguments.to_vec(),
                        folder: installed.folder,
                        pin: installed.pin,
                        deadline: shared.now() + shared.limits().script_run,
                        kill: Mutex::new(None),
                        cancelled: AtomicBool::new(false),
                        timed_out: AtomicBool::new(false),
                        done: AtomicBool::new(false),
                    });
                    core.script_runs.push(Arc::clone(&run));
                    let start = shared.wake_locked(&mut core);
                    Some((run, start))
                }
            } else {
                after.script_finished.push((
                    plugin.to_owned(),
                    file.to_owned(),
                    ScriptOutcome::NotStarted(ScriptNotStarted::Other),
                ));
                None
            }
        };
        if let Some((run, start)) = queued {
            if start {
                shared.start_supervisor();
            }
            start_script_prep(shared, &run);
        }
        shared.fire(after);
    }

    fn want(&self, plugin: &str, query_no: u64, text: &str) {
        self.want_command(plugin, None, query_no, text, Vec::new());
    }

    fn want_command(
        &self,
        plugin: &str,
        command: Option<&str>,
        query_no: u64,
        text: &str,
        args: Vec<String>,
    ) {
        self.want_rich(
            plugin,
            query_no,
            text,
            crate::api::RichQuery {
                command,
                args,
                filter: None,
                cursor: None,
                view: None,
                multiline: false,
            },
        );
    }

    fn want_rich(&self, plugin: &str, query_no: u64, text: &str, opts: crate::api::RichQuery<'_>) {
        let text = cut_query_text(text, opts.multiline);
        let command_owned = opts.command.map(ToOwned::to_owned);
        let filter_owned = opts.filter.filter(|s| !s.is_empty()).map(ToOwned::to_owned);
        let cursor_owned = opts.cursor.filter(|s| !s.is_empty()).map(ToOwned::to_owned);
        let view_owned = opts.view.filter(|s| !s.is_empty()).map(ToOwned::to_owned);
        let args = opts.args;
        self.with_slot(plugin, |shared, plugin, slot, now, _after| {
            if matches!(slot.state, HostState::NoNode | HostState::OldNode(_)) {
                slot.reprobe = true;
                return true;
            }
            if !slot.can_run() {
                return false;
            }
            let same_text = shared.limits().same_text;
            let current_input_gen = slot.input.as_ref().map(|i| i.generation);
            if cursor_owned.is_none()
                && let Some(wanted) = &slot.wanted
                && wanted.text == text
                && wanted.command == command_owned
                && wanted.args == args
                && wanted.filter == filter_owned
                && wanted.view == view_owned
                && wanted.cursor.is_none()
                && wanted.input_gen == current_input_gen
                && wanted
                    .sent_at
                    .is_none_or(|sent| now.saturating_sub(sent) < same_text)
            {
                // Unsent and nothing left to send it: the query stays a no-op, the spawn is armed again.
                let unsent = wanted.sent_at.is_none() && !wanted.done;
                if unsent && slot.proc.as_ref().is_none_or(|p| p.stop_asked) && !slot.prep {
                    slot.spawn_wanted = true;
                    return true;
                }
                return false;
            }
            slot.wanted = Some(Wanted {
                id: query_no,
                text: text.to_owned(),
                command: command_owned,
                args,
                filter: filter_owned,
                cursor: cursor_owned,
                view: view_owned,
                input_gen: current_input_gen,
                sent_at: None,
                failures: 0,
                done: false,
            });
            slot.retry_at = None;
            if let Some(proc) = slot.proc.as_mut()
                && let Some(query) = proc.query.as_mut()
                && !query.cancel_sent
                && let Some(line) = cancel_line(shared, RequestId::Query(query.id))
            {
                query.cancel_sent = true;
                proc.writer.push(Item::Line(line));
            }
            // A process that is stopping counts as gone: the next one sends what waits.
            if slot.proc.as_ref().is_none_or(|p| p.stop_asked) {
                slot.spawn_wanted = true;
            }
            pump(shared, plugin, slot, now);
            true
        });
    }

    fn prewarm(&self, plugin: &str) {
        self.with_slot(plugin, |_shared, _plugin, slot, _now, _after| {
            if matches!(slot.state, HostState::NoNode | HostState::OldNode(_)) {
                slot.reprobe = true;
                return true;
            }
            if !slot.can_run() || slot.proc.as_ref().is_some_and(|p| !p.stop_asked) {
                return false;
            }
            slot.spawn_wanted = true;
            true
        });
    }

    fn run(&self, plugin: &str, row: &str, action: &str, data: Option<Value>) {
        self.run_in_view(plugin, None, row, action, data);
    }

    fn run_in_view(
        &self,
        plugin: &str,
        view: Option<&str>,
        row: &str,
        action: &str,
        data: Option<Value>,
    ) {
        self.run_in_command(plugin, None, view, row, action, data);
    }

    fn run_in_command(
        &self,
        plugin: &str,
        command: Option<&str>,
        view: Option<&str>,
        row: &str,
        action: &str,
        data: Option<Value>,
    ) {
        let run = PendingAction::Action(RunAction {
            origin: ActionOrigin::Scope,
            command: command.map(ToOwned::to_owned),
            row: row.to_owned(),
            view: view.map(ToOwned::to_owned),
            action: action.to_owned(),
            data,
        });
        self.with_slot(plugin, |shared, plugin, slot, now, after| {
            if !slot.can_run() {
                return false;
            }
            if slot.action_waiting.replace(run).is_some() {
                shared.counts.dropped_runs.fetch_add(1, Ordering::Relaxed);
                after
                    .action_done
                    .push((plugin.id.clone(), ActionEnd::Failed));
            }
            // A process that is stopping counts as gone: the next one sends what waits.
            if slot.proc.as_ref().is_none_or(|p| p.stop_asked) {
                slot.spawn_wanted = true;
            }
            pump(shared, plugin, slot, now);
            true
        });
    }

    fn run_command(&self, plugin: &str, command: &str, args: Vec<String>, trigger: CommandTrigger) {
        let pending = PendingAction::Command(RunCommand {
            command: command.to_owned(),
            args,
            trigger,
        });
        self.with_slot(plugin, |shared, plugin, slot, now, after| {
            if !slot.can_run() {
                return false;
            }
            if trigger == CommandTrigger::Interval
                && (slot.action_waiting.is_some()
                    || slot.proc.as_ref().is_some_and(|p| p.action.is_some()))
            {
                return false;
            }
            if slot.action_waiting.replace(pending).is_some() {
                shared.counts.dropped_runs.fetch_add(1, Ordering::Relaxed);
                after
                    .action_done
                    .push((plugin.id.clone(), ActionEnd::Failed));
            }
            if slot.proc.as_ref().is_none_or(|p| p.stop_asked) {
                slot.spawn_wanted = true;
            }
            pump(shared, plugin, slot, now);
            true
        });
    }

    fn submit(&self, plugin: &str, view: &str, values: FormValues) {
        let sub = WaitingSubmit {
            view: view.to_owned(),
            values,
        };
        self.with_slot(plugin, |shared, plugin, slot, now, after| {
            if !slot.can_run() {
                after.submit_done.push((plugin.id.clone(), Err(())));
                return true;
            }
            if slot.submit_waiting.replace(sub).is_some() {
                after.submit_done.push((plugin.id.clone(), Err(())));
            }
            if slot.proc.as_ref().is_none_or(|p| p.stop_asked) {
                slot.spawn_wanted = true;
            }
            pump(shared, plugin, slot, now);
            true
        });
    }

    fn suggest(&self, plugin: &str, view: &str, field: &str, text: &str) {
        let sug = WaitingSuggest {
            view: view.to_owned(),
            field: field.to_owned(),
            text: text.to_owned(),
        };
        self.with_slot(plugin, |shared, plugin, slot, now, _after| {
            if !slot.can_run() {
                return false;
            }
            slot.suggest_waiting = Some(sug);
            if slot.proc.as_ref().is_none_or(|p| p.stop_asked) {
                slot.spawn_wanted = true;
            }
            pump(shared, plugin, slot, now);
            true
        });
    }

    fn refresh(&self, plugin: &str, query_no: u64) {
        self.with_slot(plugin, |shared, plugin, slot, now, _after| {
            if !slot.can_run() {
                return false;
            }
            let Some((text, command, args, filter, cursor, view)) = slot.wanted.as_ref().map(|w| {
                (
                    w.text.clone(),
                    w.command.clone(),
                    w.args.clone(),
                    w.filter.clone(),
                    w.cursor.clone(),
                    w.view.clone(),
                )
            }) else {
                return false;
            };
            slot.wanted = Some(Wanted {
                id: query_no,
                text,
                command,
                args,
                filter,
                cursor,
                view,
                input_gen: slot.input.as_ref().map(|i| i.generation),
                sent_at: None,
                failures: 0,
                done: false,
            });
            slot.retry_at = None;
            if let Some(proc) = slot.proc.as_mut()
                && let Some(query) = proc.query.as_mut()
                && !query.cancel_sent
                && let Some(line) = cancel_line(shared, RequestId::Query(query.id))
            {
                query.cancel_sent = true;
                proc.writer.push(Item::Line(line));
            }
            // A process that is stopping counts as gone: the next one sends what waits.
            if slot.proc.as_ref().is_none_or(|p| p.stop_asked) {
                slot.spawn_wanted = true;
            }
            pump(shared, plugin, slot, now);
            true
        });
    }

    fn set_enabled(&self, plugin: &str, enabled: bool) {
        self.with_slot(plugin, |shared, plugin, slot, now, after| {
            slot.installed.enabled = enabled;
            slot.epoch += 1;
            if enabled {
                if matches!(
                    slot.state,
                    HostState::Off | HostState::Crashed | HostState::StartFailed(_)
                ) {
                    slot.state = if slot.installed.kind == InstalledKind::Box
                        && !has_box_helper(&shared.config)
                    {
                        HostState::NoBox
                    } else {
                        HostState::Ready
                    };
                }
                slot.stale_retried = false;
                slot.crashes.clear();
            } else {
                ask_stop(shared, &plugin.id, slot, now, after);
                slot.state = HostState::Off;
            }
            after.states_changed = true;
            true
        });
    }

    fn set_plugin_output(&self, on: bool) {
        self.shared.output_on.store(on, Ordering::Relaxed);
    }

    fn mask_log_token(&self, plugin_id: &str, token: &str) {
        let core = lock(&self.shared.core);
        if let Some(plugin) = core
            .plugins
            .iter()
            .find(|p| p.id == plugin_id && !lock(&p.slot).dropped)
        {
            plugin.log.add_masked_token(token);
        }
    }

    fn settings_changed(
        &self,
        plugin_id: &str,
        settings: Arc<Map<String, Value>>,
        secret_values: Vec<String>,
    ) {
        self.apply_settings_change(plugin_id, settings, secret_values, None);
    }

    fn secrets_provided(
        &self,
        plugin_id: &str,
        settings: Arc<Map<String, Value>>,
        secret_values: Vec<String>,
        needs_setup: bool,
    ) {
        self.apply_settings_change(plugin_id, settings, secret_values, Some(needs_setup));
    }

    fn menu_refresh(&self, plugin: &str, reason: MenuReason) {
        if !self.shared.config.menu_bar_enabled {
            return;
        }
        self.with_slot(plugin, |shared, plugin, slot, now, _after| {
            if !slot.can_run() || !slot.installed.menu_bar_on {
                return false;
            }
            if slot.proc.as_ref().is_some_and(|p| p.menu.is_some()) {
                return false;
            }
            if slot.menu_wanted.is_none() {
                slot.menu_wanted = Some(reason);
            }
            slot.menu_retry_at = None;
            if slot.proc.as_ref().is_none_or(|p| p.stop_asked) {
                slot.spawn_wanted = true;
            }
            pump(shared, plugin, slot, now);
            true
        });
    }

    fn run_menu_action(&self, plugin: &str, action: &str, data: Option<Value>) {
        if !self.shared.config.menu_bar_enabled {
            return;
        }
        let run = PendingAction::Action(RunAction {
            origin: ActionOrigin::Menu,
            command: None,
            row: String::new(),
            view: None,
            action: action.to_owned(),
            data,
        });
        self.with_slot(plugin, |shared, plugin, slot, now, after| {
            if !slot.can_run() {
                return false;
            }
            if slot.action_waiting.replace(run).is_some() {
                shared.counts.dropped_runs.fetch_add(1, Ordering::Relaxed);
                after
                    .action_done
                    .push((plugin.id.clone(), ActionEnd::Failed));
            }
            if slot.proc.as_ref().is_none_or(|p| p.stop_asked) {
                slot.spawn_wanted = true;
            }
            pump(shared, plugin, slot, now);
            true
        });
    }

    fn set_input(&self, plugin: &str, input: Option<Arc<PluginInput>>) {
        let is_clear = input.is_none();
        self.with_slot(plugin, |shared, _plugin, slot, _now, _after| {
            slot.input = input;
            if is_clear {
                sync_input_to_proc(shared, slot);
            }
            false
        });
    }

    fn hold(&self, plugin: &str, held: bool) {
        self.with_slot(plugin, |_shared, _plugin, slot, _now, _after| {
            slot.held = held;
            !held && slot.spawn_wanted && slot.can_run() && slot.proc.is_none()
        });
    }

    fn reset_crashes(&self, plugin: &str) {
        self.with_slot(plugin, |shared, _plugin, slot, _now, after| {
            slot.crashes.clear();
            slot.respawn_at = Duration::ZERO;
            if matches!(slot.state, HostState::Crashed | HostState::StartFailed(_))
                && slot.installed.enabled
            {
                slot.state = if slot.installed.kind == InstalledKind::Box
                    && !has_box_helper(&shared.config)
                {
                    HostState::NoBox
                } else {
                    HostState::Ready
                };
                after.states_changed = true;
            }
            false
        });
    }

    fn states(&self) -> Vec<PluginStatus> {
        let core = lock(&self.shared.core);
        let mut out: Vec<(usize, PluginStatus)> = core
            .plugins
            .iter()
            .filter_map(|plugin| {
                let slot = lock(&plugin.slot);
                (!slot.dropped).then(|| {
                    (
                        slot.index,
                        PluginStatus {
                            id: plugin.id.clone(),
                            state: slot.state.clone(),
                            running: slot.running(),
                        },
                    )
                })
            })
            .collect();
        out.sort_by_key(|(index, _)| *index);
        out.into_iter().map(|(_, status)| status).collect()
    }

    fn begin_stop(&self) {
        let shared = &self.shared;
        let mut core = lock(&shared.core);
        core.stopping = true;
        shared.events_on.store(false, Ordering::Release);
        let now = shared.now();
        let mut after = After::default();
        for plugin in &core.plugins {
            plugin.secrets.stop();
            let mut slot = lock(&plugin.slot);
            ask_stop(shared, &plugin.id, &mut slot, now, &mut after);
        }
        for run in &core.script_runs {
            run.cancelled.store(true, Ordering::Release);
            run.kill();
        }
        // Only wake a supervisor that is already running; idle shutdown spawns no new thread.
        if core.supervisor_running {
            let _ = shared.wake_locked(&mut core);
        }
    }

    fn finish_stop(&self, within: Duration) {
        let shared = &self.shared;
        let clock = &shared.deps.clock;
        let deadline = clock.now() + within;
        let kill_at = deadline.saturating_sub(shared.limits().quit_margin);
        let mut core = lock(&shared.core);
        // Every plugin reaped, or the kill margin reached.
        loop {
            let busy = core.plugins.iter().any(|p| {
                let slot = lock(&p.slot);
                slot.proc.is_some() || slot.unreaped > 0
            }) || core
                .script_runs
                .iter()
                .any(|r| !r.done.load(Ordering::Acquire));
            if !busy || clock.now() >= kill_at {
                break;
            }
            core = wait_until(&shared.exited, core, clock.as_ref(), Some(kill_at));
        }
        let now = clock.now();
        let mut after = After::default();
        for plugin in &core.plugins {
            let mut slot = lock(&plugin.slot);
            if let Some(proc) = slot.proc.as_mut() {
                proc.stop_asked = true;
            }
            end_proc(shared, plugin, &mut slot, now, false, &mut after);
        }
        for run in &core.script_runs {
            run.cancelled.store(true, Ordering::Release);
            run.kill();
        }
        for probe in &core.probes {
            probe.stop();
        }
        // Each host thread's done flag, never past the deadline; the rest are detached.
        loop {
            let all_done = core.threads.iter().all(|t| t.done.load(Ordering::Acquire))
                && !core.supervisor_running;
            if all_done || clock.now() >= deadline {
                break;
            }
            core = wait_until(&shared.exited, core, clock.as_ref(), Some(deadline));
        }
        let threads = std::mem::take(&mut core.threads);
        let supervisor = if core.supervisor_running {
            None
        } else {
            core.supervisor.take()
        };
        drop(core);
        for tracked in threads {
            if tracked.done.load(Ordering::Acquire) {
                let _ = tracked.handle.join();
            }
        }
        if let Some(handle) = supervisor {
            let _ = handle.join();
        }
    }

    fn set_env(&self, env: flash_plugin_protocol::system_caps::EnvInfo) {
        let shared = &self.shared;
        {
            let mut slot = lock(&shared.env);
            if *slot == env {
                return;
            }
            *slot = env.clone();
        }
        let Some(line) = shared.line(&FlashNotification::EnvChanged {
            jsonrpc: JsonRpc::V2,
            params: env,
        }) else {
            return;
        };
        let core = lock(&shared.core);
        for plugin in &core.plugins {
            let slot = lock(&plugin.slot);
            if !slot.dropped
                && let Some(proc) = slot.proc.as_ref()
                && matches!(proc.phase, Phase::Ready)
                && !proc.stop_asked
            {
                proc.writer.push(Item::Line(line.clone()));
            }
        }
    }

    fn is_interactive(&self, plugin_id: &str) -> bool {
        let core = lock(&self.shared.core);
        let Some(plugin) = core.plugins.iter().find(|p| p.id == plugin_id) else {
            return false;
        };
        let slot = lock(&plugin.slot);
        if slot.dropped {
            return false;
        }
        let Some(proc) = slot.proc.as_ref() else {
            let interactive_waiting = match &slot.action_waiting {
                Some(PendingAction::Action(_)) => true,
                Some(PendingAction::Command(c)) => c.trigger != CommandTrigger::Interval,
                None => false,
            };
            return slot.wanted.is_some() || interactive_waiting || slot.submit_waiting.is_some();
        };
        if proc.action.as_ref().is_some_and(|a| a.interactive)
            || proc.submit.is_some()
            || proc.query.is_some()
        {
            return true;
        }
        !proc.menu_only
    }
}
