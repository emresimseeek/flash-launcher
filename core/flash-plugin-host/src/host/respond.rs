//! JSON-RPC response classification and per-kind dispatch.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use flash_plugin_protocol::decode::{self, Broken, Reply, ResponseId};
use flash_plugin_protocol::menu::ActionOrigin;
use flash_plugin_protocol::message::error_code;

use crate::api::{ActionEnd, HostState, InstalledKind, PluginRows};
use crate::box_code::{box_cache_dir, remove_compiled_cache};

use super::pump::{
    drop_waiting_run, end_proc, first_line_200, maybe_stop_menu_only, menu_failed, pump,
    wanted_failed,
};
use super::state::{After, Phase, Plugin, Shared, lock};

#[derive(PartialEq, Eq)]
pub(super) enum Kind {
    Start,
    Query { wanted: bool, timely: bool },
    Action { timely: bool, origin: ActionOrigin },
    Submit { timely: bool },
    Suggest { view: String, field: String },
    Menu { timely: bool },
    NotInFlight,
}

#[expect(
    clippy::too_many_lines,
    reason = "one response, decoded by the kind its id names"
)]
pub(super) fn respond(
    shared: &Arc<Shared>,
    plugin: &Plugin,
    generation: u64,
    id: ResponseId,
    reply: Reply<'_>,
) -> Result<(), Broken> {
    let limits = shared.limits();
    let now = shared.now();
    let (kind, is_box) = {
        let slot = lock(&plugin.slot);
        let is_box = slot.installed.kind == InstalledKind::Box;
        let wanted_id = slot.wanted.as_ref().filter(|w| !w.done).map(|w| w.id);
        let kind = match slot.proc.as_ref().filter(|p| p.generation == generation) {
            None => Kind::NotInFlight,
            Some(proc) => match id {
                ResponseId::Start if matches!(proc.phase, Phase::Starting { .. }) => Kind::Start,
                ResponseId::Query(n) => match &proc.query {
                    Some(q) if q.id == n => {
                        let deadline = q.taken_at.map(|t| {
                            t + if q.loading {
                                limits.loading_cap
                            } else {
                                limits.soft
                            }
                        });
                        let timely = q.timed_out_at.is_none() && deadline.is_none_or(|d| now <= d);
                        Kind::Query {
                            wanted: wanted_id == Some(n),
                            timely,
                        }
                    }
                    _ => Kind::NotInFlight,
                },
                ResponseId::Action(a) => match &proc.action {
                    Some(action) if action.id == a => Kind::Action {
                        timely: action.timed_out_at.is_none()
                            && action.taken_at.is_none_or(|t| now <= t + limits.action),
                        origin: action.origin,
                    },
                    _ => Kind::NotInFlight,
                },
                ResponseId::Submit(s) => match &proc.submit {
                    Some(sub) if sub.id == s => Kind::Submit {
                        timely: sub.timed_out_at.is_none()
                            && sub.taken_at.is_none_or(|t| now <= t + limits.submit),
                    },
                    _ => Kind::NotInFlight,
                },
                ResponseId::Suggest(g) => match &proc.suggest {
                    Some(sug) if sug.id == g => Kind::Suggest {
                        view: sug.view.clone(),
                        field: sug.field.clone(),
                    },
                    _ => Kind::NotInFlight,
                },
                ResponseId::Menu(m) => match &proc.menu {
                    Some(menu) if menu.id == m => {
                        let deadline = menu.taken_at.map(|t| {
                            t + if menu.loading {
                                limits.loading_cap
                            } else {
                                limits.soft
                            }
                        });
                        Kind::Menu {
                            timely: menu.timed_out_at.is_none()
                                && deadline.is_none_or(|d| now <= d),
                        }
                    }
                    _ => Kind::NotInFlight,
                },
                _ => Kind::NotInFlight,
            },
        };
        (kind, is_box)
    };
    if kind == Kind::NotInFlight {
        return Ok(());
    }
    #[cfg(feature = "test-hooks")]
    shared.hooks.respond.pass();
    // Decoding runs with no lock held: a 500-row reply takes a while.
    let mut after = After::default();
    match (kind, reply) {
        (Kind::Start, Reply::Error(err)) => {
            if is_box && err.code == error_code::STALE_CODE {
                let should_retry = {
                    let _core = lock(&shared.core);
                    let mut slot = lock(&plugin.slot);
                    let still_starting = slot.proc.as_ref().is_some_and(|p| {
                        p.generation == generation && matches!(p.phase, Phase::Starting { .. })
                    });
                    if still_starting
                        && slot.installed.enabled
                        && !slot.dropped
                        && !slot.stale_retried
                    {
                        slot.stale_retried = true;
                        end_proc(shared, plugin, &mut slot, now, false, &mut after);
                        true
                    } else {
                        false
                    }
                };
                if should_retry {
                    remove_compiled_cache(&box_cache_dir(&shared.config.data_root, &plugin.id));
                    {
                        let _core = lock(&shared.core);
                        let mut slot = lock(&plugin.slot);
                        if slot.installed.enabled && !slot.dropped && slot.proc.is_none() {
                            slot.spawn_wanted = true;
                        }
                    }
                    shared.fire(after);
                    shared.nudge();
                    return Ok(());
                }
            }
            let dev_start_failed = {
                let _core = lock(&shared.core);
                let mut slot = lock(&plugin.slot);
                let still_starting = slot.proc.as_ref().is_some_and(|p| {
                    p.generation == generation && matches!(p.phase, Phase::Starting { .. })
                });
                if still_starting
                    && slot.installed.is_dev
                    && shared.output_on.load(Ordering::Relaxed)
                {
                    slot.spawn_wanted = false;
                    slot.state = HostState::StartFailed(first_line_200(&err.message));
                    drop_waiting_run(shared, &plugin.id, &mut slot, &mut after);
                    end_proc(shared, plugin, &mut slot, now, false, &mut after);
                    true
                } else {
                    false
                }
            };
            if dev_start_failed {
                shared.fire(after);
                shared.nudge();
                return Ok(());
            }
            Err(Broken::ResultShape("start failed".to_owned()))
        }
        (Kind::Start, Reply::Result(raw)) => {
            let start_res = decode::start_result(raw)?;
            {
                let _core = lock(&shared.core);
                let mut slot = lock(&plugin.slot);
                slot.stale_retried = false;
                // Only a process still starting turns Ready: a stop asked meanwhile keeps its phase.
                if let Some(proc) = slot.proc.as_mut().filter(|p| {
                    p.generation == generation && matches!(p.phase, Phase::Starting { .. })
                }) {
                    proc.phase = Phase::Ready;
                    proc.handles_settings_changed = start_res.handles_settings_changed;
                    proc.last_sent = now;
                }
                pump(shared, plugin, &mut slot, now);
            }
            shared.nudge();
            Ok(())
        }
        (Kind::Query { wanted, timely }, reply) => {
            let rows = match reply {
                Reply::Result(raw) => Some(decode::query_result_for(raw, is_box)?),
                Reply::Error(error) => {
                    plugin.log.write(
                        shared.deps.clock.as_ref(),
                        "flash",
                        &format!("query error {}: {}", error.code, error.message),
                    );
                    None
                }
            };
            {
                let _core = lock(&shared.core);
                let mut slot = lock(&plugin.slot);
                let Some(proc) = slot.proc.as_mut().filter(|p| p.generation == generation) else {
                    return Ok(());
                };
                let ResponseId::Query(answered) = id else {
                    return Ok(());
                };
                if proc.query.as_ref().map(|q| q.id) != Some(answered) {
                    return Ok(());
                }
                let taken = proc.query.take();
                let timely = timely && taken.as_ref().is_some_and(|q| q.timed_out_at.is_none());
                let text = taken.map_or_else(String::new, |q| q.text);
                // The slot may have moved on while the reply was decoded without a lock: only rows for
                // the text still wanted are shown.
                let wanted = wanted
                    && slot
                        .wanted
                        .as_ref()
                        .is_some_and(|w| !w.done && w.id == answered);
                if wanted {
                    match rows {
                        Some(rows) if timely => {
                            let dropped = rows.dropped_rows + rows.dropped_actions;
                            if dropped > 0 {
                                shared
                                    .counts
                                    .dropped_elements
                                    .fetch_add(dropped as u64, Ordering::Relaxed);
                            }
                            if let Some(w) = slot.wanted.as_mut() {
                                w.done = true;
                                w.failures = 0;
                                after.rows.push((
                                    plugin.id.clone(),
                                    Arc::new(PluginRows {
                                        query_no: w.id,
                                        text,
                                        rows,
                                    }),
                                ));
                            }
                        }
                        _ => wanted_failed(shared, plugin, &mut slot, now, false, &mut after),
                    }
                }
                pump(shared, plugin, &mut slot, now);
                maybe_stop_menu_only(shared, plugin, &mut slot, now, &mut after);
            }
            shared.fire(after);
            shared.nudge();
            Ok(())
        }
        (Kind::Action { timely, origin }, reply) => {
            let outcome = match reply {
                Reply::Result(raw) => Some(decode::action_result_for(raw, is_box)?),
                Reply::Error(_) => None,
            };
            {
                let _core = lock(&shared.core);
                let mut slot = lock(&plugin.slot);
                if let Some(proc) = slot.proc.as_mut().filter(|p| p.generation == generation) {
                    proc.action = None;
                }
                // A follow-up answered in the grace is never performed.
                if timely && let Some(outcome) = outcome {
                    let then = outcome.then.and_then(Result::ok);
                    if then.is_some() || outcome.refresh {
                        if origin == ActionOrigin::Menu {
                            after
                                .menu_follow_ups
                                .push((plugin.id.clone(), then, outcome.refresh));
                        } else {
                            after
                                .follow_ups
                                .push((plugin.id.clone(), then, outcome.refresh));
                        }
                    }
                    if let Some(msg) = outcome.message {
                        after.action_messages.push((plugin.id.clone(), msg));
                    }
                    if let Some(hud) = outcome.hud {
                        after.toasts.push((
                            plugin.id.clone(),
                            crate::api::PluginToast {
                                id: String::new(),
                                style: 0,
                                is_hud: true,
                                title: hud,
                                message: String::new(),
                                icon: String::new(),
                            },
                        ));
                    }
                    after
                        .action_done
                        .push((plugin.id.clone(), ActionEnd::Replied));
                } else {
                    after
                        .action_done
                        .push((plugin.id.clone(), ActionEnd::Failed));
                }
                pump(shared, plugin, &mut slot, now);
                maybe_stop_menu_only(shared, plugin, &mut slot, now, &mut after);
            }
            shared.fire(after);
            shared.nudge();
            Ok(())
        }
        (Kind::Submit { timely }, reply) => {
            let outcome = match reply {
                Reply::Result(raw) => Some(decode::submit_result_for(raw, is_box)?),
                Reply::Error(_) => None,
            };
            {
                let _core = lock(&shared.core);
                let mut slot = lock(&plugin.slot);
                if let Some(proc) = slot.proc.as_mut().filter(|p| p.generation == generation) {
                    proc.submit = None;
                }
                if timely && let Some(outcome) = outcome {
                    after.submit_done.push((plugin.id.clone(), Ok(outcome)));
                } else {
                    after.submit_done.push((plugin.id.clone(), Err(())));
                }
                pump(shared, plugin, &mut slot, now);
                maybe_stop_menu_only(shared, plugin, &mut slot, now, &mut after);
            }
            shared.fire(after);
            shared.nudge();
            Ok(())
        }
        (Kind::Suggest { view, field }, reply) => {
            let items = match reply {
                Reply::Result(raw) => decode::suggest_result(raw).unwrap_or_default(),
                Reply::Error(_) => Vec::new(),
            };
            {
                let _core = lock(&shared.core);
                let mut slot = lock(&plugin.slot);
                if let Some(proc) = slot.proc.as_mut().filter(|p| p.generation == generation) {
                    proc.suggest = None;
                }
                after
                    .suggest_done
                    .push((plugin.id.clone(), view, field, items));
                pump(shared, plugin, &mut slot, now);
                maybe_stop_menu_only(shared, plugin, &mut slot, now, &mut after);
            }
            shared.fire(after);
            shared.nudge();
            Ok(())
        }
        (Kind::Menu { timely }, reply) => {
            let menu = match reply {
                Reply::Result(raw) => Some(decode::menu_bar_result_for(raw, is_box)?),
                Reply::Error(error) => {
                    plugin.log.write(
                        shared.deps.clock.as_ref(),
                        "flash",
                        &format!("menuBar error {}: {}", error.code, error.message),
                    );
                    None
                }
            };
            {
                let _core = lock(&shared.core);
                let mut slot = lock(&plugin.slot);
                let Some(proc) = slot.proc.as_mut().filter(|p| p.generation == generation) else {
                    return Ok(());
                };
                let ResponseId::Menu(answered) = id else {
                    return Ok(());
                };
                if proc.menu.as_ref().map(|m| m.id) != Some(answered) {
                    return Ok(());
                }
                let taken = proc.menu.take();
                let timely = timely && taken.as_ref().is_some_and(|m| m.timed_out_at.is_none());
                match menu {
                    Some(checked) if timely => {
                        if checked.dropped_items > 0 {
                            shared
                                .counts
                                .dropped_elements
                                .fetch_add(checked.dropped_items as u64, Ordering::Relaxed);
                        }
                        slot.menu_failures = 0;
                        after.menus.push((plugin.id.clone(), Arc::new(checked)));
                        pump(shared, plugin, &mut slot, now);
                        maybe_stop_menu_only(shared, plugin, &mut slot, now, &mut after);
                    }
                    _ => {
                        menu_failed(shared, plugin, &mut slot, now, false, &mut after);
                        pump(shared, plugin, &mut slot, now);
                    }
                }
            }
            shared.fire(after);
            shared.nudge();
            Ok(())
        }
        (Kind::NotInFlight, _) => Ok(()),
    }
}
