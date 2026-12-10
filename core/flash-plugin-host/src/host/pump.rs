//! Request pumping, retries, crash/backoff accounting, and graceful process stop.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use flash_plugin_protocol::commands::{CommandMode, CommandRunParams, CommandTrigger};
use flash_plugin_protocol::limits::MENU_LAUNCH_DELAY_SECS;
use flash_plugin_protocol::menu::{ActionOrigin, InputParams, MenuBarParams, MenuId, MenuReason};
use flash_plugin_protocol::message::{
    ActionId, ActionParams, CancelParams, EmptyParams, FlashNotification, JsonRpc, QueryParams,
    Request, RequestId, SubmitId, SubmitParams, SuggestId, SuggestParams,
};
use flash_plugin_protocol::row::{Rows, cut};

use crate::api::{ActionEnd, HostState, Installed, PluginRows};

use super::state::{
    After, InFlight, InFlightAction, InFlightMenu, InFlightSubmit, InFlightSuggest, Item,
    PendingAction, Phase, Plugin, Shared, Slot, Taken,
};

pub(super) fn sync_input_to_proc(shared: &Shared, slot: &mut Slot) {
    let Some(proc) = slot.proc.as_mut() else {
        return;
    };
    if proc.phase != Phase::Ready {
        return;
    }
    match &slot.input {
        Some(input) if proc.sent_input_gen != Some(input.generation) => {
            let notif = FlashNotification::Input {
                jsonrpc: JsonRpc::V2,
                params: InputParams {
                    source: Some(input.source),
                    text: Some(input.text.to_string()),
                    editable: input.not_editable.then_some(false),
                },
            };
            if let Some(line) = shared.line(&notif) {
                proc.writer.push(Item::Line(line));
                proc.sent_input_gen = Some(input.generation);
            }
        }
        None if proc.sent_input_gen.is_some() => {
            let notif = FlashNotification::Input {
                jsonrpc: JsonRpc::V2,
                params: InputParams::default(),
            };
            if let Some(line) = shared.line(&notif) {
                proc.writer.push(Item::Line(line));
                proc.sent_input_gen = None;
            }
        }
        _ => {}
    }
}

pub(super) fn initial_menu_due(
    installed: &Installed,
    menu_bar_enabled: bool,
    now: Duration,
) -> Option<Duration> {
    if !menu_bar_enabled || !installed.enabled || !installed.menu_bar_on {
        return None;
    }
    installed
        .manifest
        .menu_bar
        .as_ref()
        .and_then(|m| m.interval_minutes)
        .map(|_| now + Duration::from_secs(MENU_LAUNCH_DELAY_SECS))
}

pub(super) fn sync_menu_due(
    slot: &mut Slot,
    new: &Installed,
    menu_bar_enabled: bool,
    now: Duration,
) -> bool {
    let has_interval = new
        .manifest
        .menu_bar
        .as_ref()
        .and_then(|m| m.interval_minutes)
        .is_some();
    if menu_bar_enabled && new.enabled && new.menu_bar_on && has_interval {
        if slot.menu_due_at.is_none() {
            slot.menu_due_at = next_menu_due(new, true, now);
            return true;
        }
    } else {
        slot.menu_due_at = None;
        if !new.menu_bar_on {
            slot.menu_wanted = None;
            slot.menu_retry_at = None;
        }
    }
    false
}

pub(super) fn next_menu_due(
    installed: &Installed,
    menu_bar_enabled: bool,
    now: Duration,
) -> Option<Duration> {
    if !menu_bar_enabled || !installed.enabled || !installed.menu_bar_on {
        return None;
    }
    installed
        .manifest
        .menu_bar
        .as_ref()
        .and_then(|m| m.interval_minutes)
        .map(|minutes| now + Duration::from_secs(u64::from(minutes) * 60))
}

pub(super) fn initial_command_due(
    installed: &Installed,
    commands_enabled: bool,
    now: Duration,
) -> Vec<(String, Duration)> {
    if !commands_enabled || !installed.enabled {
        return Vec::new();
    }
    installed
        .manifest
        .commands
        .iter()
        .filter(|c| c.mode == CommandMode::NoView && c.interval_minutes.is_some())
        .map(|c| {
            (
                c.id.clone(),
                now + Duration::from_secs(MENU_LAUNCH_DELAY_SECS),
            )
        })
        .collect()
}

pub(super) fn sync_command_due(
    slot: &mut Slot,
    new: &Installed,
    commands_enabled: bool,
    now: Duration,
) -> bool {
    if !commands_enabled || !new.enabled {
        slot.command_due.clear();
        return false;
    }
    let mut updated = Vec::new();
    let mut added = false;
    for cmd in &new.manifest.commands {
        if cmd.mode == CommandMode::NoView
            && let Some(mins) = cmd.interval_minutes
        {
            if let Some((_, existing)) = slot.command_due.iter().find(|(id, _)| id == &cmd.id) {
                updated.push((cmd.id.clone(), *existing));
            } else {
                updated.push((
                    cmd.id.clone(),
                    now + Duration::from_secs(u64::from(mins) * 60),
                ));
                added = true;
            }
        }
    }
    slot.command_due = updated;
    added
}

pub(super) fn next_command_due(
    installed: &Installed,
    command_id: &str,
    now: Duration,
) -> Option<Duration> {
    if !installed.enabled {
        return None;
    }
    installed
        .manifest
        .commands
        .iter()
        .find(|c| c.id == command_id && c.mode == CommandMode::NoView)
        .and_then(|c| c.interval_minutes)
        .map(|mins| now + Duration::from_secs(u64::from(mins) * 60))
}

/// Sends what the slot allows: the wanted query when nothing is in flight, the waiting action when
/// no action is in flight. Called with the slot locked.
pub(super) fn pump(shared: &Shared, plugin: &Plugin, slot: &mut Slot, now: Duration) {
    let Some(proc) = slot.proc.as_mut() else {
        return;
    };
    if proc.phase != Phase::Ready {
        return;
    }
    if proc.query.is_none()
        && slot.retry_at.is_none()
        && let Some(wanted) = slot.wanted.as_mut()
        && wanted.sent_at.is_none()
        && !wanted.done
    {
        sync_input_to_proc(shared, slot);
        let Some(proc) = slot.proc.as_mut() else {
            return;
        };
        let Some(wanted) = slot.wanted.as_mut() else {
            return;
        };
        let request = Request::Query {
            jsonrpc: JsonRpc::V2,
            id: wanted.id,
            params: QueryParams {
                text: wanted.text.clone(),
                command: wanted.command.clone(),
                args: wanted.args.clone(),
                filter: wanted.filter.clone(),
                cursor: wanted.cursor.clone(),
                view: wanted.view.clone(),
            },
        };
        if let Some(line) = shared.line(&request) {
            wanted.sent_at = Some(now);
            proc.last_sent = now;
            proc.menu_only = false;
            proc.query = Some(InFlight {
                id: wanted.id,
                text: wanted.text.clone(),
                taken_at: None,
                loading: false,
                cancel_sent: false,
                timed_out_at: None,
                updates: 0,
                last_update: None,
            });
            proc.writer.push(Item::Request {
                request: Taken::Query(wanted.id),
                line,
            });
        }
    }
    pump_action(shared, slot, now);
    pump_menu(shared, slot, now);
    pump_submit_and_suggest(shared, slot, now);
    let _ = plugin;
}

fn pump_action(shared: &Shared, slot: &mut Slot, now: Duration) {
    if slot.proc.as_ref().is_none_or(|p| p.action.is_some()) {
        return;
    }
    let Some(pending) = slot.action_waiting.take() else {
        return;
    };
    match pending {
        PendingAction::Action(run) => {
            if run.origin == ActionOrigin::Scope {
                sync_input_to_proc(shared, slot);
            }
            let Some(proc) = slot.proc.as_mut() else {
                return;
            };
            proc.next_action += 1;
            let id = ActionId(proc.next_action);
            let request = Request::Action {
                jsonrpc: JsonRpc::V2,
                id,
                params: ActionParams {
                    origin: (run.origin == ActionOrigin::Menu).then_some(ActionOrigin::Menu),
                    command: run.command,
                    row: run.row,
                    view: run.view,
                    action: run.action,
                    data: run.data,
                },
            };
            if let Some(line) = shared.line(&request) {
                proc.last_sent = now;
                proc.menu_only = false;
                proc.action = Some(InFlightAction {
                    id,
                    origin: run.origin,
                    interactive: true,
                    taken_at: None,
                    timed_out_at: None,
                });
                proc.writer.push(Item::Request {
                    request: Taken::Action(id),
                    line,
                });
            }
        }
        PendingAction::Command(cmd) => {
            let interactive = cmd.trigger != CommandTrigger::Interval;
            if interactive {
                sync_input_to_proc(shared, slot);
            }
            let Some(proc) = slot.proc.as_mut() else {
                return;
            };
            proc.next_action += 1;
            let id = ActionId(proc.next_action);
            let request = Request::Command {
                jsonrpc: JsonRpc::V2,
                id,
                params: CommandRunParams {
                    command: cmd.command,
                    args: cmd.args,
                    trigger: cmd.trigger,
                },
            };
            if let Some(line) = shared.line(&request) {
                proc.last_sent = now;
                if interactive {
                    proc.menu_only = false;
                }
                proc.action = Some(InFlightAction {
                    id,
                    origin: ActionOrigin::Scope,
                    interactive,
                    taken_at: None,
                    timed_out_at: None,
                });
                proc.writer.push(Item::Request {
                    request: Taken::Action(id),
                    line,
                });
            }
        }
    }
}

pub(super) fn pump_menu(shared: &Shared, slot: &mut Slot, now: Duration) {
    let Some(proc) = slot.proc.as_mut() else {
        return;
    };
    if proc.menu.is_none()
        && slot.menu_retry_at.is_none()
        && let Some(reason) = slot.menu_wanted.take()
    {
        proc.next_menu += 1;
        let id = MenuId(proc.next_menu);
        let request = Request::MenuBar {
            jsonrpc: JsonRpc::V2,
            id,
            params: MenuBarParams { reason },
        };
        if let Some(line) = shared.line(&request) {
            proc.last_sent = now;
            proc.menu = Some(InFlightMenu {
                id,
                taken_at: None,
                loading: false,
                cancel_sent: false,
                timed_out_at: None,
            });
            proc.writer.push(Item::Request {
                request: Taken::Menu(id),
                line,
            });
        }
    }
}

pub(super) fn pump_submit_and_suggest(shared: &Shared, slot: &mut Slot, now: Duration) {
    let Some(proc) = slot.proc.as_mut() else {
        return;
    };
    if proc.submit.is_none()
        && let Some(sub) = slot.submit_waiting.take()
    {
        proc.next_submit += 1;
        let id = SubmitId(proc.next_submit);
        let request = Request::Submit {
            jsonrpc: JsonRpc::V2,
            id,
            params: SubmitParams {
                view: sub.view,
                values: sub.values,
            },
        };
        if let Some(line) = shared.line(&request) {
            proc.last_sent = now;
            proc.submit = Some(InFlightSubmit {
                id,
                taken_at: None,
                timed_out_at: None,
            });
            proc.writer.push(Item::Request {
                request: Taken::Submit(id),
                line,
            });
        }
    }
    if proc.suggest.is_none()
        && let Some(sug) = slot.suggest_waiting.take()
    {
        proc.next_suggest += 1;
        let id = SuggestId(proc.next_suggest);
        let request = Request::Suggest {
            jsonrpc: JsonRpc::V2,
            id,
            params: SuggestParams {
                view: sug.view.clone(),
                field: sug.field.clone(),
                text: sug.text,
            },
        };
        if let Some(line) = shared.line(&request) {
            proc.last_sent = now;
            proc.suggest = Some(InFlightSuggest {
                id,
                view: sug.view,
                field: sug.field,
                taken_at: None,
            });
            proc.writer.push(Item::Request {
                request: Taken::Suggest(id),
                line,
            });
        }
    }
}

pub(super) fn cancel_line(shared: &Shared, id: RequestId) -> Option<Vec<u8>> {
    shared.line(&FlashNotification::Cancel {
        jsonrpc: JsonRpc::V2,
        params: CancelParams { id },
    })
}

/// A failure of the wanted text: one quiet retry, then an empty snapshot.
pub(super) fn wanted_failed(
    shared: &Shared,
    plugin: &Plugin,
    slot: &mut Slot,
    now: Duration,
    crash: bool,
    after: &mut After,
) {
    let Some(wanted) = slot.wanted.as_mut() else {
        return;
    };
    if wanted.done {
        return;
    }
    wanted.failures += 1;
    if wanted.failures >= 2 {
        wanted.done = true;
        // The same-text interval counts from the empty snapshot.
        wanted.sent_at.get_or_insert(now);
        after.query_failed.push((plugin.id.clone(), wanted.id));
        after.rows.push((
            plugin.id.clone(),
            Arc::new(PluginRows {
                query_no: wanted.id,
                text: wanted.text.clone(),
                rows: Rows::default(),
            }),
        ));
        return;
    }
    wanted.sent_at = None;
    if crash {
        slot.spawn_wanted = true;
    } else {
        slot.retry_at = Some(now + shared.limits().retry);
    }
}

/// The process ended: by its own exit (`crash`), or because a stop was asked for. Clears RUNNING;
/// the reader still reaps it.
pub(super) fn end_proc(
    shared: &Shared,
    plugin: &Plugin,
    slot: &mut Slot,
    now: Duration,
    crash: bool,
    after: &mut After,
) {
    let Some(proc) = slot.proc.take() else {
        return;
    };
    if proc.action.is_some() {
        after
            .action_done
            .push((plugin.id.clone(), ActionEnd::Failed));
    }
    if proc.submit.is_some() {
        after.submit_done.push((plugin.id.clone(), Err(())));
    }
    let was_starting = matches!(proc.phase, Phase::Starting { .. });
    let had_menu = proc.menu.is_some();
    proc.kill.kill();
    proc.writer.push(Item::Close);
    after.stop_caps.push(plugin.id.clone());
    after.states_changed = true;
    if proc.stop_asked || !crash {
        return;
    }
    if was_starting && slot.installed.is_dev && shared.output_on.load(Ordering::Relaxed) {
        slot.spawn_wanted = false;
        slot.state = HostState::StartFailed(
            "The plugin quit while starting. Its log has the error.".to_owned(),
        );
        drop_waiting_run(shared, &plugin.id, slot, after);
        return;
    }
    shared.counts.crashes.fetch_add(1, Ordering::Relaxed);
    let limits = shared.limits();
    slot.crashes.push_back(now);
    while slot
        .crashes
        .front()
        .is_some_and(|t| now.saturating_sub(*t) >= limits.crash_window)
    {
        slot.crashes.pop_front();
    }
    let pending = slot.wanted.as_ref().is_some_and(|w| !w.done)
        && (proc
            .query
            .as_ref()
            .is_some_and(|q| Some(q.id) == slot.wanted.as_ref().map(|w| w.id))
            || slot.wanted.as_ref().is_some_and(|w| w.sent_at.is_none()));
    slot.spawn_wanted = false;
    if slot.crashes.len() >= limits.crashes_to_disable as usize {
        slot.state = HostState::Crashed;
        drop_waiting_run(shared, &plugin.id, slot, after);
        if had_menu {
            slot.menu_wanted = None;
            slot.menu_retry_at = None;
            after.menu_failed.push(plugin.id.clone());
        }
        return;
    }
    slot.respawn_at = now
        + if slot.crashes.len() <= 1 {
            limits.backoff_first
        } else {
            limits.backoff_second
        };
    if pending {
        wanted_failed(shared, plugin, slot, now, true, after);
    }
    if had_menu {
        menu_failed(shared, plugin, slot, now, true, after);
    }
}

pub(super) fn first_line_200(message: &str) -> String {
    let line = message.lines().next().unwrap_or("").trim();
    let mut text = if line.is_empty() {
        "The plugin failed to start.".to_owned()
    } else {
        line.to_owned()
    };
    cut(&mut text, 200);
    text
}

pub(super) fn menu_failed(
    shared: &Shared,
    plugin: &Plugin,
    slot: &mut Slot,
    now: Duration,
    crash: bool,
    after: &mut After,
) {
    slot.menu_failures = slot.menu_failures.saturating_add(1);
    if slot.menu_failures >= 2 {
        slot.menu_failures = 0;
        slot.menu_wanted = None;
        slot.menu_retry_at = None;
        after.menu_failed.push(plugin.id.clone());
        maybe_stop_menu_only(shared, plugin, slot, now, after);
        return;
    }
    if crash {
        slot.menu_wanted = Some(MenuReason::Retry);
        slot.spawn_wanted = true;
    } else {
        slot.menu_retry_at = Some(now + shared.limits().retry);
    }
}

pub(super) fn maybe_stop_menu_only(
    shared: &Shared,
    plugin: &Plugin,
    slot: &mut Slot,
    now: Duration,
    after: &mut After,
) {
    let should_stop = slot.proc.as_ref().is_some_and(|proc| {
        proc.menu_only
            && proc.phase == Phase::Ready
            && proc.menu.is_none()
            && slot.menu_wanted.is_none()
            && slot.menu_retry_at.is_none()
            && proc.query.is_none()
            && proc.action.is_none()
            && proc.submit.is_none()
            && proc.suggest.is_none()
            && slot.action_waiting.is_none()
            && slot.submit_waiting.is_none()
            && slot.suggest_waiting.is_none()
            && slot.wanted.as_ref().is_none_or(|w| w.done)
    });
    if should_stop {
        ask_stop(shared, &plugin.id, slot, now, after);
    }
}

/// A `run` the user pressed never reaches a later, unrelated process.
pub(super) fn drop_waiting_run(
    shared: &Shared,
    plugin_id: &str,
    slot: &mut Slot,
    after: &mut After,
) {
    if slot.action_waiting.take().is_some() {
        shared.counts.dropped_runs.fetch_add(1, Ordering::Relaxed);
        after
            .action_done
            .push((plugin_id.to_owned(), ActionEnd::Failed));
    }
    if slot.submit_waiting.take().is_some() {
        after.submit_done.push((plugin_id.to_owned(), Err(())));
    }
    slot.suggest_waiting = None;
}

/// A stop the host asked for: `shutdown`, stdin closed, the tree kill after the grace, no crash.
pub(super) fn ask_stop(
    shared: &Shared,
    plugin_id: &str,
    slot: &mut Slot,
    now: Duration,
    after: &mut After,
) {
    slot.wanted = None;
    slot.retry_at = None;
    slot.spawn_wanted = false;
    drop_waiting_run(shared, plugin_id, slot, after);
    let Some(proc) = slot.proc.as_mut() else {
        return;
    };
    if proc.stop_asked {
        return;
    }
    proc.stop_asked = true;
    proc.phase = Phase::Stopping {
        kill_at: now + shared.limits().shutdown,
    };
    if let Some(line) = shared.line(&FlashNotification::Shutdown {
        jsonrpc: JsonRpc::V2,
        params: EmptyParams {},
    }) {
        proc.writer.push(Item::Line(line));
    }
    proc.writer.push(Item::Close);
}
