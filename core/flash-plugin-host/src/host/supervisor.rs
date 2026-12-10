//! Lazy supervisor thread and per-plugin deadline table.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Condvar, MutexGuard, PoisonError};
use std::time::Duration;

use flash_plugin_protocol::commands::CommandTrigger;
use flash_plugin_protocol::limits::MENU_REFRESH_SLACK_SECS;
use flash_plugin_protocol::menu::MenuReason;
use flash_plugin_protocol::message::RequestId;

use crate::api::{HostClock, HostState};

use super::prep::{start_discovery_prep, start_prep};
use super::pump::{ask_stop, cancel_line, end_proc, next_command_due, next_menu_due, pump};
use super::scripts::tick_probes_and_scripts;
use super::state::{
    After, Core, Item, PendingAction, Phase, Plugin, Proc, RunCommand, Shared, Slot, lock,
};

pub(super) fn wait_until<'a>(
    condvar: &Condvar,
    guard: MutexGuard<'a, Core>,
    clock: &dyn HostClock,
    until: Option<Duration>,
) -> MutexGuard<'a, Core> {
    match clock.real_wait(until) {
        Some(real) => {
            condvar
                .wait_timeout(guard, real)
                .unwrap_or_else(PoisonError::into_inner)
                .0
        }
        None => condvar.wait(guard).unwrap_or_else(PoisonError::into_inner),
    }
}

pub(super) fn earliest(next: &mut Option<Duration>, at: Duration) {
    *next = Some(next.map_or(at, |n| n.min(at)));
}

/// The supervisor: applies every deadline, starts prep threads, and exits once nothing is alive or
/// pending. It never blocks on I/O.
#[expect(
    clippy::too_many_lines,
    reason = "single-lock supervisor scan dispatching menu, command interval, probe, and prep work"
)]
pub(super) fn supervise(shared: &Arc<Shared>) {
    #[cfg(feature = "test-hooks")]
    shared
        .hooks
        .active_supervisors
        .fetch_add(1, Ordering::AcqRel);
    let clock = Arc::clone(&shared.deps.clock);
    let mut core = lock(&shared.core);
    loop {
        core.wake_pending = false;
        let now = clock.now();
        let mut next: Option<Duration> = None;
        let mut after = After::default();
        let mut pending = core.discovering || !core.probes.is_empty();
        let stopping = core.stopping;
        let mut start_discovery = false;
        let mut menu_group_due = false;
        let mut cmd_group_due = false;
        for plugin in &core.plugins {
            let mut slot = lock(&plugin.slot);
            if !stopping
                && shared.config.menu_bar_enabled
                && slot.can_run()
                && slot.installed.menu_bar_on
                && slot.menu_due_at.is_some_and(|due| now >= due)
            {
                menu_group_due = true;
            }
            if !stopping
                && shared.config.commands_enabled
                && slot.can_run()
                && slot.command_due.iter().any(|(_, due)| now >= *due)
            {
                cmd_group_due = true;
            }
            pending |= tick(
                shared, plugin, &mut slot, now, stopping, &mut next, &mut after,
            );
            if !stopping
                && !slot.prep
                && slot.reprobe
                && matches!(slot.state, HostState::NoNode | HostState::OldNode(_))
            {
                let due = core.last_probe.map_or(now, |t| t + shared.limits().reprobe);
                if core.discovering {
                    pending = true;
                } else if now >= due {
                    start_discovery = true;
                    slot.reprobe = false;
                } else {
                    pending = true;
                    earliest(&mut next, due);
                }
            }
        }
        if menu_group_due && !stopping && shared.config.menu_bar_enabled {
            pending |= trigger_due_menu_group(shared, &core, now, &mut next, &mut after);
        }
        if cmd_group_due && !stopping && shared.config.commands_enabled {
            pending |= trigger_due_command_group(shared, &core, now, &mut next, &mut after);
        }
        pending |= tick_probes_and_scripts(&mut core, now, &mut next, &mut after);
        if start_discovery {
            core.discovering = true;
            core.node = None;
            core.last_probe = Some(now);
            pending = true;
        }
        core.plugins.retain(|p| {
            let slot = lock(&p.slot);
            !(slot.dropped
                && slot.proc.is_none()
                && !slot.prep
                && slot.unreaped == 0
                && slot.reaped_fired)
        });
        if !pending && after.preps.is_empty() && !start_discovery && !core.wake_pending {
            core.supervisor_running = false;
            #[cfg(feature = "test-hooks")]
            shared
                .hooks
                .active_supervisors
                .fetch_sub(1, Ordering::AcqRel);
            shared.exited.notify_all();
            drop(core);
            #[cfg(feature = "test-hooks")]
            shared.hooks.supervisor_exit.pass();
            shared.fire(after);
            return;
        }
        let preps = std::mem::take(&mut after.preps);
        if !preps.is_empty() || start_discovery || after.has_events() {
            drop(core);
            for plugin in preps {
                start_prep(shared, &plugin);
            }
            if start_discovery {
                start_discovery_prep(shared);
            }
            shared.fire(after);
            core = lock(&shared.core);
            continue;
        }
        if core.wake_pending {
            continue;
        }
        core = wait_until(&shared.wake, core, clock.as_ref(), next);
    }
}

pub(super) fn trigger_due_menu_group(
    shared: &Shared,
    core: &Core,
    now: Duration,
    next: &mut Option<Duration>,
    after: &mut After,
) -> bool {
    let mut any = false;
    let slack_cutoff = now + Duration::from_secs(MENU_REFRESH_SLACK_SECS);
    for plugin in &core.plugins {
        let mut slot = lock(&plugin.slot);
        if slot.can_run()
            && slot.installed.menu_bar_on
            && slot.menu_due_at.is_some_and(|due| due <= slack_cutoff)
        {
            slot.menu_due_at = next_menu_due(&slot.installed, true, now);
            if let Some(next_due) = slot.menu_due_at {
                earliest(next, next_due);
            }
            if slot.proc.as_ref().is_none_or(|p| p.menu.is_none()) {
                slot.menu_wanted.get_or_insert(MenuReason::Interval);
                if slot.proc.as_ref().is_none_or(|p| p.stop_asked) {
                    slot.spawn_wanted = true;
                }
                pump(shared, plugin, &mut slot, now);
            }
            if slot.proc.is_none()
                && slot.spawn_wanted
                && !slot.held
                && !slot.prep
                && now >= slot.respawn_at
            {
                slot.prep = true;
                after.preps.push(Arc::clone(plugin));
            }
            any = true;
        }
    }
    any
}

pub(super) fn trigger_due_command_group(
    shared: &Shared,
    core: &Core,
    now: Duration,
    next: &mut Option<Duration>,
    after: &mut After,
) -> bool {
    let mut any = false;
    let slack_cutoff = now + Duration::from_secs(MENU_REFRESH_SLACK_SECS);
    for plugin in &core.plugins {
        let mut slot = lock(&plugin.slot);
        if !slot.can_run() {
            continue;
        }
        let mut triggered_cmd: Option<String> = None;
        {
            let Slot {
                installed,
                command_due,
                ..
            } = &mut *slot;
            for (cmd_id, due) in command_due {
                if *due <= slack_cutoff {
                    if triggered_cmd.is_none() {
                        triggered_cmd = Some(cmd_id.clone());
                    }
                    if let Some(next_at) = next_command_due(installed, cmd_id, now) {
                        *due = next_at;
                        earliest(next, next_at);
                    }
                }
            }
        }
        if let Some(cmd_id) = triggered_cmd {
            if slot.action_waiting.is_none()
                && slot.proc.as_ref().is_none_or(|p| p.action.is_none())
            {
                slot.action_waiting = Some(PendingAction::Command(RunCommand {
                    command: cmd_id,
                    args: Vec::new(),
                    trigger: CommandTrigger::Interval,
                }));
                if slot.proc.as_ref().is_none_or(|p| p.stop_asked) {
                    slot.spawn_wanted = true;
                }
                pump(shared, plugin, &mut slot, now);
            }
            if slot.proc.is_none()
                && slot.spawn_wanted
                && !slot.held
                && !slot.prep
                && now >= slot.respawn_at
            {
                slot.prep = true;
                after.preps.push(Arc::clone(plugin));
            }
            any = true;
        }
    }
    any
}

/// One plugin's deadlines. Returns whether anything keeps the supervisor needed.
#[expect(
    clippy::too_many_lines,
    reason = "one pass over the deadline table reads best in one place"
)]
pub(super) fn tick(
    shared: &Shared,
    plugin: &Arc<Plugin>,
    slot: &mut Slot,
    now: Duration,
    stopping: bool,
    next: &mut Option<Duration>,
    after: &mut After,
) -> bool {
    let limits = shared.limits().clone();
    let mut pending = slot.prep;
    if slot.dropped && slot.proc.is_none() && !slot.prep && slot.unreaped == 0 && !slot.reaped_fired
    {
        // A dropped plugin with no process: a prep thread fires `reaped` off the supervisor.
        slot.prep = true;
        after.preps.push(Arc::clone(plugin));
        return true;
    }
    let mut crash = false;
    let mut kill_only = false;
    let mut failed_wanted = false;
    if let Some(proc) = slot.proc.as_mut() {
        pending = true;
        match proc.phase {
            Phase::Starting { deadline } => {
                if now >= deadline {
                    crash = true;
                } else {
                    earliest(next, deadline);
                }
            }
            Phase::Stopping { kill_at } => {
                if now >= kill_at {
                    kill_only = true;
                } else {
                    earliest(next, kill_at);
                }
            }
            Phase::Ready => {}
        }
        if let Some(query) = proc.query.as_mut()
            && let Some(taken) = query.taken_at
        {
            match query.timed_out_at {
                Some(at) if now >= at + limits.grace => crash = true,
                Some(at) => earliest(next, at + limits.grace),
                None if !query.loading => {
                    let deadline = taken + limits.soft;
                    if now >= deadline {
                        shared.counts.timeouts.fetch_add(1, Ordering::Relaxed);
                        crash = true;
                    } else {
                        earliest(next, deadline);
                    }
                }
                None => {
                    let deadline = taken + limits.loading_cap;
                    if now >= deadline {
                        query.timed_out_at = Some(now);
                        shared.counts.timeouts.fetch_add(1, Ordering::Relaxed);
                        if !query.cancel_sent
                            && let Some(line) = cancel_line(shared, RequestId::Query(query.id))
                        {
                            query.cancel_sent = true;
                            proc.writer.push(Item::Line(line));
                        }
                        earliest(next, now + limits.grace);
                    } else {
                        earliest(next, deadline);
                    }
                }
            }
        }
        if let Some(action) = proc.action.as_mut()
            && let Some(taken) = action.taken_at
        {
            match action.timed_out_at {
                Some(at) if now >= at + limits.grace => crash = true,
                Some(at) => earliest(next, at + limits.grace),
                None => {
                    let deadline = taken + limits.action;
                    if now >= deadline {
                        action.timed_out_at = Some(now);
                        shared.counts.timeouts.fetch_add(1, Ordering::Relaxed);
                        if let Some(line) = cancel_line(shared, RequestId::Action(action.id)) {
                            proc.writer.push(Item::Line(line));
                        }
                        earliest(next, now + limits.grace);
                    } else {
                        earliest(next, deadline);
                    }
                }
            }
        }
        if let Some(menu) = proc.menu.as_mut()
            && let Some(taken) = menu.taken_at
        {
            match menu.timed_out_at {
                Some(at) if now >= at + limits.grace => crash = true,
                Some(at) => earliest(next, at + limits.grace),
                None if !menu.loading => {
                    let deadline = taken + limits.soft;
                    if now >= deadline {
                        shared.counts.timeouts.fetch_add(1, Ordering::Relaxed);
                        crash = true;
                    } else {
                        earliest(next, deadline);
                    }
                }
                None => {
                    let deadline = taken + limits.loading_cap;
                    if now >= deadline {
                        menu.timed_out_at = Some(now);
                        shared.counts.timeouts.fetch_add(1, Ordering::Relaxed);
                        if !menu.cancel_sent
                            && let Some(line) = cancel_line(shared, RequestId::Menu(menu.id))
                        {
                            menu.cancel_sent = true;
                            proc.writer.push(Item::Line(line));
                        }
                        earliest(next, now + limits.grace);
                    } else {
                        earliest(next, deadline);
                    }
                }
            }
        }
        if proc.phase == Phase::Ready
            && proc.query.is_none()
            && proc.action.is_none()
            && proc.submit.is_none()
            && proc.suggest.is_none()
            && proc.menu.is_none()
            && slot.action_waiting.is_none()
            && slot.submit_waiting.is_none()
            && slot.suggest_waiting.is_none()
            && slot.menu_wanted.is_none()
            && slot.menu_retry_at.is_none()
            && slot.retry_at.is_none()
            && !slot
                .wanted
                .as_ref()
                .is_some_and(|w| w.sent_at.is_none() && !w.done)
        {
            let idle_at = if proc.menu_only {
                now
            } else {
                proc.last_sent + limits.idle
            };
            if now >= idle_at {
                ask_stop(shared, &plugin.id, slot, now, after);
                if let Some(Proc {
                    phase: Phase::Stopping { kill_at },
                    ..
                }) = slot.proc.as_ref()
                {
                    earliest(next, *kill_at);
                }
            } else {
                earliest(next, idle_at);
            }
        }
    }
    if crash {
        end_proc(shared, plugin, slot, now, true, after);
    } else if kill_only {
        end_proc(shared, plugin, slot, now, false, after);
    }
    if let Some(at) = slot.retry_at {
        pending = true;
        if now >= at {
            slot.retry_at = None;
            failed_wanted = true;
        } else {
            earliest(next, at);
        }
    }
    if failed_wanted {
        if slot.proc.is_none() {
            slot.spawn_wanted = true;
        }
        pump(shared, plugin, slot, now);
    }
    if let Some(at) = slot.menu_retry_at {
        pending = true;
        if now >= at {
            slot.menu_retry_at = None;
            slot.menu_wanted = Some(MenuReason::Retry);
            if slot.proc.is_none() {
                slot.spawn_wanted = true;
            }
            pump(shared, plugin, slot, now);
        } else {
            earliest(next, at);
        }
    }
    if !stopping
        && shared.config.menu_bar_enabled
        && slot.can_run()
        && slot.installed.menu_bar_on
        && let Some(due) = slot.menu_due_at
    {
        pending = true;
        if now < due {
            earliest(next, due);
        }
    }
    if !stopping && shared.config.commands_enabled && slot.can_run() && !slot.command_due.is_empty()
    {
        pending = true;
        for (_, due) in &slot.command_due {
            if now < *due {
                earliest(next, *due);
            }
        }
    }
    if slot.proc.is_none()
        && slot.spawn_wanted
        && slot.can_run()
        && !slot.held
        && !slot.prep
        && !stopping
    {
        pending = true;
        if now >= slot.respawn_at {
            slot.prep = true;
            after.preps.push(Arc::clone(plugin));
        } else {
            earliest(next, slot.respawn_at);
        }
    }
    pending
}
