//! Reconciles active timers, pomodoro phases, and keep-awake assertions from `Core::timer_list()`.
//! Delivers expiry notifications through `org.freedesktop.Notifications`.

use std::collections::HashMap;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flash_core::Core;
use flash_core::lists::{LIST_HEADER_LEN, LIST_LAYOUT_VERSION, ListKind, TIMER_RECORD_LEN};
use flash_core::plugins::timers::state::{
    TIMER_FLAG_KEEP_DISPLAY, TIMER_KIND_KEEP_AWAKE, TIMER_STATE_RUNNING,
};
use gtk4::glib;

use crate::notifications;

const MAX_WAKE_INTERVAL_MS: i64 = 60_000;

#[derive(Debug, Clone)]
pub struct TimerEntry {
    pub id: u64,
    pub ends_at_ms: i64,
    pub kind: u32,
    pub state: u32,
    pub flags: u32,
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "decoded for diagnostics and tests")
    )]
    pub title: String,
    pub alert_title: String,
    pub alert_body: String,
}

/// Tracks scheduled timer expiry wakes and optional keep-awake inhibitor process.
pub struct TimerReconciler {
    core: Arc<Core>,
    wake_id: Option<glib::SourceId>,
    known_alerts: HashMap<u64, (i64, String, String)>,
    inhibit_child: Option<Child>,
    inhibit_keep_display: bool,
    reconcile_cb: Option<std::rc::Rc<dyn Fn()>>,
}

impl TimerReconciler {
    pub fn new(core: Arc<Core>) -> Self {
        Self {
            core,
            wake_id: None,
            known_alerts: HashMap::new(),
            inhibit_child: None,
            inhibit_keep_display: false,
            reconcile_cb: None,
        }
    }

    pub fn set_reconcile_callback(&mut self, cb: std::rc::Rc<dyn Fn()>) {
        self.reconcile_cb = Some(cb);
    }

    pub fn reconcile(&mut self) {
        let items = self
            .core
            .timer_list()
            .ok()
            .and_then(|bytes| decode_timers_block(bytes.as_bytes()))
            .unwrap_or_default();
        let now = now_epoch_ms();

        // Fire notifications for any previously tracked alert whose deadline has arrived.
        let mut active_alerts: HashMap<u64, (i64, String, String)> = HashMap::new();
        for item in &items {
            if item.state == TIMER_STATE_RUNNING
                && item.kind != TIMER_KIND_KEEP_AWAKE
                && !item.alert_title.is_empty()
                && item.ends_at_ms > now
            {
                active_alerts.insert(
                    item.id,
                    (
                        item.ends_at_ms,
                        item.alert_title.clone(),
                        item.alert_body.clone(),
                    ),
                );
            }
        }
        for (prev_id, (prev_end, alert_title, alert_body)) in &self.known_alerts {
            if now >= *prev_end && !active_alerts.contains_key(prev_id) {
                let body = if alert_body.is_empty() {
                    "Timer finished."
                } else {
                    alert_body.as_str()
                };
                if let Err(e) = notifications::send_notification(
                    0,
                    alert_title,
                    body,
                    notifications::EXPIRE_NEVER,
                ) {
                    eprintln!("flash-linux: timer alert: {e}");
                }
            }
        }
        self.known_alerts = active_alerts;

        // Manage keep-awake inhibitor via systemd-inhibit when a KeepAwake entry is active.
        let keep_awake = items
            .iter()
            .find(|i| i.kind == TIMER_KIND_KEEP_AWAKE && i.state == TIMER_STATE_RUNNING);
        self.sync_keep_awake(keep_awake.map(|i| i.flags & TIMER_FLAG_KEEP_DISPLAY != 0));

        // Schedule the next wake for the soonest running deadline.
        if let Some(id) = self.wake_id.take() {
            id.remove();
        }
        let soonest_ms = items
            .iter()
            .filter(|i| i.state == TIMER_STATE_RUNNING && i.ends_at_ms > now)
            .map(|i| i.ends_at_ms - now)
            .min();
        if let Some(remaining_ms) = soonest_ms
            && let Some(cb) = self.reconcile_cb.clone()
        {
            let delay_ms = remaining_ms.clamp(100, MAX_WAKE_INTERVAL_MS) as u64;
            let source =
                glib::timeout_add_local_once(Duration::from_millis(delay_ms), move || cb());
            self.wake_id = Some(source);
        }
    }

    pub fn reconcile_if_persisted(&mut self) {
        if let Ok(bytes) = self.core.timer_list()
            && let Some(items) = decode_timers_block(bytes.as_bytes())
            && !items.is_empty()
        {
            self.reconcile();
        }
    }

    pub fn shutdown(&mut self) {
        if let Some(id) = self.wake_id.take() {
            id.remove();
        }
        self.sync_keep_awake(None);
    }

    fn sync_keep_awake(&mut self, keep_display: Option<bool>) {
        if let Some(display_on) = keep_display {
            if self.inhibit_child.is_some()
                && self.inhibit_keep_display != display_on
                && let Some(mut child) = self.inhibit_child.take()
            {
                let _ = child.kill();
                let _ = child.wait();
            }
            if self.inhibit_child.is_none() {
                let what = if display_on {
                    "--what=idle:sleep"
                } else {
                    "--what=sleep"
                };
                let child = Command::new("systemd-inhibit")
                    .args([what, "--who=Flash", "--why=Keep Awake", "sleep", "infinity"])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .ok();
                self.inhibit_child = child;
                self.inhibit_keep_display = display_on;
            }
        } else if let Some(mut child) = self.inhibit_child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for TimerReconciler {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn now_epoch_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// Decodes a `FLASH_LIST_KIND_TIMERS` block produced by `flash_core::lists::timers_block`.
pub fn decode_timers_block(data: &[u8]) -> Option<Vec<TimerEntry>> {
    if data.len() < LIST_HEADER_LEN {
        return None;
    }
    let version = read_u32(data, 0)?;
    let count = read_u32(data, 4)? as usize;
    let record_size = read_u32(data, 8)? as usize;
    let list_kind = read_u32(data, 12)?;
    let text_offset = read_u32(data, 16)? as usize;
    let total_len = read_u32(data, 20)? as usize;
    if version != LIST_LAYOUT_VERSION
        || list_kind != ListKind::Timers as u32
        || record_size < TIMER_RECORD_LEN
        || total_len > data.len()
        || text_offset > total_len
    {
        return None;
    }
    let records_end = LIST_HEADER_LEN.checked_add(count.checked_mul(record_size)?)?;
    if records_end > text_offset {
        return None;
    }
    let text_area = &data[text_offset..total_len];
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let base = LIST_HEADER_LEN + i * record_size;
        let id = read_u64(data, base)?;
        let ends_at_ms = read_i64(data, base + 8)?;
        let kind = read_u32(data, base + 24)?;
        let state = read_u32(data, base + 28)?;
        let flags = read_u32(data, base + 40)?;
        // Text refs start at base + 44 (id:8 + ends:8 + rem:8 + 5*u32:20 = 44).
        let title = read_str(text_area, data, base + 44)?;
        let alert_title = read_str(text_area, data, base + 44 + 4 * 8)?;
        let alert_body = read_str(text_area, data, base + 44 + 5 * 8)?;
        out.push(TimerEntry {
            id,
            ends_at_ms,
            kind,
            state,
            flags,
            title,
            alert_title,
            alert_body,
        });
    }
    Some(out)
}

fn read_u32(data: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(off..off + 4)?.try_into().ok()?))
}

fn read_u64(data: &[u8], off: usize) -> Option<u64> {
    Some(u64::from_le_bytes(data.get(off..off + 8)?.try_into().ok()?))
}

fn read_i64(data: &[u8], off: usize) -> Option<i64> {
    Some(i64::from_le_bytes(data.get(off..off + 8)?.try_into().ok()?))
}

fn read_str(text_area: &[u8], data: &[u8], ref_off: usize) -> Option<String> {
    let off = read_u32(data, ref_off)? as usize;
    let len = read_u32(data, ref_off + 4)? as usize;
    if len == 0 {
        return Some(String::new());
    }
    let slice = text_area.get(off..off.checked_add(len)?)?;
    Some(std::str::from_utf8(slice).ok()?.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use flash_core::plugins::timers::state::TimerListItem;

    #[test]
    fn decodes_timers_block_round_trip() {
        let item = TimerListItem {
            id: 7,
            ends_at_ms: 123_456_789,
            remaining_ms: 5_000,
            kind: 1,
            state: TIMER_STATE_RUNNING,
            phase: 0,
            round: 0,
            flags: 0,
            title: "Tea".to_owned(),
            subtitle: "0:05".to_owned(),
            short_text: "0:05".to_owned(),
            icon_key: "timers.show".to_owned(),
            alert_title: "Tea Done".to_owned(),
            alert_body: "Steep complete".to_owned(),
            primary_verb: "Pause".to_owned(),
            stop_verb: "Stop".to_owned(),
            skip_verb: String::new(),
        };
        let bytes = flash_core::lists::timers_block(&[item]).unwrap();
        let decoded = decode_timers_block(bytes.as_bytes()).unwrap();
        assert_eq!(decoded.len(), 1);
        assert_eq!(decoded[0].id, 7);
        assert_eq!(decoded[0].ends_at_ms, 123_456_789);
        assert_eq!(decoded[0].title, "Tea");
        assert_eq!(decoded[0].alert_title, "Tea Done");
        assert_eq!(decoded[0].alert_body, "Steep complete");
    }
}
