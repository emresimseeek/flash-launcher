//! Per-process stdio writer, reader, streaming updates, capability requests, and stderr drain.

use std::collections::VecDeque;
use std::io::{Read, Write};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use flash_plugin_protocol::capability::ChannelKind;
use flash_plugin_protocol::decode::{self, Broken, Incoming, Line};
use flash_plugin_protocol::frame::{Frame, Framer, encode};
use flash_plugin_protocol::limits::{
    CAP_REPLY_LINE_BYTES, UPDATES_PER_QUERY, UPDATES_PER_QUERY_MEASURE,
};
use flash_plugin_protocol::message::RequestId;

use crate::api::{InstalledKind, PluginRows, PluginToast, Reap};
use crate::plog::{ByteRate, PluginLog};
use crate::secrets_gate::KillCell;

use super::pump::end_proc;
use super::respond::respond;
use super::state::{After, Item, Plugin, Shared, Taken, WriterQueue, lock};

/// The only thread that writes the plugin's stdin. A request's clock starts when it is taken,
/// before the write, so a write that never returns still meets its deadline.
pub(super) fn write_loop(
    shared: &Arc<Shared>,
    plugin: &Plugin,
    generation: u64,
    mut stdin: Box<dyn Write + Send>,
    queue: &WriterQueue,
) {
    loop {
        let line = match queue.pop() {
            Item::Close => return,
            Item::Line(line) => line,
            Item::Request { request, line } => {
                {
                    let now = shared.now();
                    let mut core = lock(&shared.core);
                    {
                        let mut slot = lock(&plugin.slot);
                        if let Some(proc) =
                            slot.proc.as_mut().filter(|p| p.generation == generation)
                        {
                            match request {
                                Taken::Start => {}
                                Taken::Query(id) => {
                                    if let Some(q) = proc.query.as_mut().filter(|q| q.id == id) {
                                        q.taken_at.get_or_insert(now);
                                    }
                                }
                                Taken::Action(id) => {
                                    if let Some(a) = proc.action.as_mut().filter(|a| a.id == id) {
                                        a.taken_at.get_or_insert(now);
                                    }
                                }
                                Taken::Submit(id) => {
                                    if let Some(s) = proc.submit.as_mut().filter(|s| s.id == id) {
                                        s.taken_at.get_or_insert(now);
                                    }
                                }
                                Taken::Suggest(id) => {
                                    if let Some(g) = proc.suggest.as_mut().filter(|g| g.id == id) {
                                        g.taken_at.get_or_insert(now);
                                    }
                                }
                                Taken::Menu(id) => {
                                    if let Some(m) = proc.menu.as_mut().filter(|m| m.id == id) {
                                        m.taken_at.get_or_insert(now);
                                    }
                                }
                            }
                        }
                    }
                    core.wake_pending = true;
                    shared.wake.notify_all();
                }
                line
            }
            #[cfg(feature = "test-hooks")]
            Item::Pad => {
                let chunk = vec![b'\n'; 4096];
                loop {
                    if stdin.write_all(&chunk).is_err() {
                        break;
                    }
                    shared.hooks.padded(&plugin.id, chunk.len());
                }
                continue;
            }
        };
        if stdin.write_all(&line).and_then(|()| stdin.flush()).is_err() {
            // EPIPE: the process is gone.
            let mut after = After::default();
            {
                let _core = lock(&shared.core);
                let mut slot = lock(&plugin.slot);
                if slot
                    .proc
                    .as_ref()
                    .is_some_and(|p| p.generation == generation)
                {
                    let now = shared.now();
                    end_proc(shared, plugin, &mut slot, now, true, &mut after);
                }
            }
            shared.fire(after);
            shared.nudge();
            return;
        }
    }
}

/// Reads stdout: framing, the size and rate caps, decoding; at EOF the process ended, and the
/// reader kills the group once more and reaps it.
pub(super) fn read_loop(
    shared: &Arc<Shared>,
    plugin: &Plugin,
    generation: u64,
    mut stdout: Box<dyn Read + Send>,
    mut reap: Box<dyn Reap>,
    kill: &KillCell,
) {
    let limits = shared.limits().clone();
    let mut framer = Framer::new(limits.message_bytes);
    let mut log_rate = ByteRate::default();
    let mut window: VecDeque<Duration> = VecDeque::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut broken = false;
    'read: loop {
        let n = match stdout.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        framer.push(&buf[..n]);
        while let Some(frame) = framer.next_frame() {
            let now = shared.now();
            window.push_back(now);
            while window
                .front()
                .is_some_and(|t| now.saturating_sub(*t) >= limits.rate_window)
            {
                window.pop_front();
            }
            let line = match frame {
                Frame::TooLong => {
                    broken = true;
                    break 'read;
                }
                Frame::Line(line) => line,
            };
            if window.len() > limits.lines_per_window as usize {
                broken = true;
                break 'read;
            }
            let Ok(text) = std::str::from_utf8(line) else {
                shared.counts.not_json.fetch_add(1, Ordering::Relaxed);
                continue;
            };
            if text.trim().is_empty() {
                continue;
            }
            if handle_line(shared, plugin, generation, text, &mut log_rate).is_err() {
                broken = true;
                break 'read;
            }
        }
    }
    let mut after = After::default();
    {
        let _core = lock(&shared.core);
        let mut slot = lock(&plugin.slot);
        if slot
            .proc
            .as_ref()
            .is_some_and(|p| p.generation == generation)
        {
            let now = shared.now();
            end_proc(shared, plugin, &mut slot, now, true, &mut after);
        }
    }
    let _ = broken;
    shared.fire(after);
    shared.nudge();
    // Kill once more (ESRCH is fine), then reap; no kill follows the reap.
    let handle = kill.take_for_reap();
    let _ = reap.wait();
    drop(handle);
    let mut after = After::default();
    {
        let _core = lock(&shared.core);
        let mut slot = lock(&plugin.slot);
        slot.unreaped = slot.unreaped.saturating_sub(1);
        if slot.dropped && slot.unreaped == 0 && slot.proc.is_none() {
            slot.reaped_fired = true;
        }
    }
    after.reaped.push(plugin.id.clone());
    shared.fire(after);
    shared.poke();
}

/// Applies one line; `Err` is a protocol violation, which crashes the plugin.
pub(super) fn handle_line(
    shared: &Arc<Shared>,
    plugin: &Plugin,
    generation: u64,
    text: &str,
    log_rate: &mut ByteRate,
) -> Result<(), Broken> {
    let message = match decode::decode_line(text)? {
        Line::NotJson => {
            shared.counts.not_json.fetch_add(1, Ordering::Relaxed);
            return Ok(());
        }
        Line::Message(message) => message,
    };
    let clock = shared.deps.clock.as_ref();
    match message {
        Incoming::Log(level, message) => {
            let limits = shared.limits();
            if message.len() <= limits.stderr_line_bytes
                && log_rate.admit(shared.now(), message.len() + 1, limits)
            {
                plugin.log.write(clock, level.name(), &message);
            } else {
                shared.counts.dropped_output.fetch_add(1, Ordering::Relaxed);
            }
            Ok(())
        }
        Incoming::Loading(req_id) => {
            let _core = lock(&shared.core);
            let mut slot = lock(&plugin.slot);
            if let Some(proc) = slot.proc.as_mut().filter(|p| p.generation == generation) {
                match req_id {
                    RequestId::Query(id) => {
                        if let Some(q) = proc
                            .query
                            .as_mut()
                            .filter(|q| q.id == id && q.timed_out_at.is_none())
                        {
                            q.loading = true;
                        }
                    }
                    RequestId::Menu(id) => {
                        if let Some(m) = proc
                            .menu
                            .as_mut()
                            .filter(|m| m.id == id && m.timed_out_at.is_none())
                        {
                            m.loading = true;
                        }
                    }
                    _ => {}
                }
            }
            drop(slot);
            shared.wake.notify_all();
            Ok(())
        }
        Incoming::Update(id, raw) => handle_update(shared, plugin, generation, id, raw),
        Incoming::CancelCap(id) => {
            let caps = Arc::clone(&lock(&shared.capabilities));
            caps.cancel(&plugin.id, id);
            Ok(())
        }
        Incoming::Toast(toast) => {
            if shared.events_on.load(Ordering::Acquire) {
                shared.events.plugin_toast(
                    &plugin.id,
                    PluginToast {
                        id: toast.id.unwrap_or_default(),
                        style: toast.style.as_u32(),
                        is_hud: false,
                        title: toast.title,
                        message: toast.message.unwrap_or_default(),
                        icon: String::new(),
                    },
                );
            }
            Ok(())
        }
        Incoming::Hud(hud) => {
            if shared.events_on.load(Ordering::Acquire) {
                shared.events.plugin_toast(
                    &plugin.id,
                    PluginToast {
                        id: String::new(),
                        style: 0,
                        is_hud: true,
                        title: hud.title,
                        message: String::new(),
                        icon: hud.icon.unwrap_or_default(),
                    },
                );
            }
            Ok(())
        }
        Incoming::CapRequest { id, method, params } => {
            handle_cap_request(shared, plugin, generation, id, method, params)
        }
        Incoming::Response(id, reply) => respond(shared, plugin, generation, id, reply),
    }
}

pub(super) fn handle_update(
    shared: &Arc<Shared>,
    plugin: &Plugin,
    generation: u64,
    id: u64,
    raw: &serde_json::value::RawValue,
) -> Result<(), Broken> {
    let is_box = lock(&plugin.slot).installed.kind == InstalledKind::Box;
    let rows = decode::update_rows_for(raw, is_box)?;
    let now = shared.now();
    let gap = shared.limits().update_gap;
    let publish = {
        let _core = lock(&shared.core);
        let mut slot = lock(&plugin.slot);
        let wanted_matches = slot.wanted.as_ref().is_some_and(|w| w.id == id);
        let mut out = None;
        let max_updates = if slot
            .installed
            .manifest
            .permissions
            .as_ref()
            .is_some_and(|p| p.measure)
        {
            UPDATES_PER_QUERY_MEASURE
        } else {
            UPDATES_PER_QUERY
        };
        if wanted_matches
            && let Some(q) = slot
                .proc
                .as_mut()
                .filter(|p| p.generation == generation)
                .and_then(|p| p.query.as_mut())
                .filter(|q| q.id == id && q.timed_out_at.is_none())
        {
            q.loading = true;
            let gap_ok = q
                .last_update
                .is_none_or(|prev| now.saturating_sub(prev) >= gap);
            if q.updates < max_updates && gap_ok {
                q.updates += 1;
                q.last_update = Some(now);
                out = Some(Arc::new(PluginRows {
                    query_no: id,
                    text: q.text.clone(),
                    rows,
                }));
            }
        }
        out
    };
    if let Some(snapshot) = publish {
        shared.wake.notify_all();
        if shared.events_on.load(Ordering::Acquire) {
            shared.events.update_rows(&plugin.id, snapshot);
        }
    }
    Ok(())
}

pub(super) fn handle_cap_request(
    shared: &Arc<Shared>,
    plugin: &Plugin,
    generation: u64,
    id: flash_plugin_protocol::capability::CapId,
    method: flash_plugin_protocol::capability::CapMethod,
    params: Option<&serde_json::value::RawValue>,
) -> Result<(), Broken> {
    let (channel, writer, in_flight) = {
        let slot = lock(&plugin.slot);
        let ch = match slot.installed.kind {
            InstalledKind::Local => ChannelKind::Local,
            InstalledKind::Box => ChannelKind::Box,
        };
        let found = slot
            .proc
            .as_ref()
            .filter(|p| p.generation == generation)
            .map(|p| (Arc::clone(&p.writer), Arc::clone(&p.in_flight_caps)));
        (
            ch,
            found.as_ref().map(|(w, _)| Arc::clone(w)),
            found.map(|(_, s)| s),
        )
    };
    if !method.allowed_on(channel) {
        return Err(Broken::Request);
    }
    if let (Some(writer), Some(in_flight)) = (writer, in_flight) {
        if !lock(&in_flight).insert(id) {
            return Err(Broken::Request);
        }
        let params_str = params.map(|p| p.get().to_owned());
        let caps = Arc::clone(&lock(&shared.capabilities));
        caps.handle(
            &plugin.id,
            channel,
            id,
            method,
            params_str,
            Box::new(move |resp| {
                lock(&in_flight).remove(&id);
                let mut buf = Vec::new();
                if encode(&resp, CAP_REPLY_LINE_BYTES, &mut buf).is_ok() {
                    writer.push(Item::Line(buf));
                }
            }),
        );
    }
    Ok(())
}

/// Reads stderr: lines over the per-line cap or past the rate are dropped and counted; the rest
/// go to the plugin's own log while developer mode is on.
pub(super) fn drain_stderr_to_log(
    shared: &Arc<Shared>,
    log: &PluginLog,
    mut stderr: Box<dyn Read + Send>,
) {
    let limits = shared.limits().clone();
    let mut pending: Vec<u8> = Vec::new();
    let mut over = false;
    let mut rate = ByteRate::default();
    let mut buf = vec![0u8; 16 * 1024];
    loop {
        let n = match stderr.read(&mut buf) {
            Ok(0) | Err(_) => return,
            Ok(n) => n,
        };
        for &byte in &buf[..n] {
            if byte != b'\n' {
                if pending.len() < limits.stderr_line_bytes {
                    pending.push(byte);
                } else {
                    over = true;
                }
                continue;
            }
            let len = pending.len() + 1;
            if over || !rate.admit(shared.now(), len, &limits) {
                shared.counts.dropped_output.fetch_add(1, Ordering::Relaxed);
            } else {
                let line = match pending.as_slice() {
                    [head @ .., b'\r'] => head,
                    whole => whole,
                };
                let text = String::from_utf8_lossy(line).into_owned();
                let tag = if crate::box_code::parse_sandbox_level(&text).is_some() {
                    "sandbox"
                } else {
                    "stderr"
                };
                log.write(shared.deps.clock.as_ref(), tag, &text);
            }
            pending.clear();
            over = false;
        }
    }
}
