//! The C callback of the Rust player: every event copied in order, every result
//! block checked, copied and freed at once, and the `on_next_event` hook run on the core
//! thread inside the callback.
#![expect(
    clippy::unwrap_used,
    reason = "player helpers fail the scenario loudly on bad library output"
)]

use std::collections::VecDeque;
use std::ffi::c_void;
use std::sync::atomic::{AtomicPtr, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use flash_ffi::{
    FlashCore, FlashError, FlashEventKind, FlashIndexStatus, FlashResultHeader, FlashResultRecord,
    FlashShortcutsDangling, FlashStatus, FlashStr, FlashTextRef,
};

use super::bridge::{self, BLOCKS, read_str};

/// One recorded event with its payload copy.
#[derive(Debug, Clone, Default)]
pub struct Ev {
    pub kind: &'static str,
    pub section: String,
    pub status: u32,
    pub message: String,
    pub details: String,
    pub state: u32,
    pub flags: u32,
    pub aliases: u32,
    pub hotkeys: u32,
    pub claimed: bool,
}

#[derive(Debug, Clone)]
pub struct Row {
    pub title: String,
    pub subtitle: String,
    pub kind: u16,
    pub plugin: u16,
    pub accessory: String,
    pub icon_key: String,
    pub matches: Vec<[u16; 2]>,
}

#[derive(Debug, Clone)]
pub struct Block {
    pub query_no: u64,
    pub block_no: u64,
    pub rows: Vec<Row>,
    // Arrival order across every query of this core label, stamped when the block is queued, so
    // "never after the newer query's block" can be checked after blocks were taken out of order.
    pub seq: u64,
}

/// A call the hook makes, resolved before it is armed.
#[derive(Debug, Clone)]
pub enum HookCall {
    Search(Vec<u8>),
    ActivateRow0,
    SettingGet(Vec<u8>),
    SettingSet(Vec<u8>, Vec<u8>),
    Flush(u32),
    Key(u32, u32),
    Dangling,
    IndexStatus,
    IndexScan,
    ClipGet(Vec<u8>),
    PollUntilCancelled,
}

pub struct Hook {
    pub kind: u32,
    pub calls: Vec<HookCall>,
}

#[derive(Default)]
pub struct State {
    pub events: Vec<Ev>,
    pub blocks: VecDeque<Block>,
    pub next_seq: u64,
    pub problems: Vec<String>,
    pub hook: Option<Hook>,
    pub hook_started: bool,
    pub hook_statuses: Option<Vec<String>>,
}

/// The callback context of one core label; lives until the scenario ends, across restarts.
pub struct Recorder {
    pub state: Mutex<State>,
    pub cv: Condvar,
    pub callbacks: AtomicU64,
    pub core: AtomicPtr<FlashCore>,
}

impl Recorder {
    pub fn new() -> Arc<Recorder> {
        Arc::new(Recorder {
            state: Mutex::new(State::default()),
            cv: Condvar::new(),
            callbacks: AtomicU64::new(0),
            core: AtomicPtr::new(std::ptr::null_mut()),
        })
    }

    /// Waits until `ready` holds for the state, at most `timeout`.
    pub fn wait<T>(
        &self,
        timeout: Duration,
        mut ready: impl FnMut(&mut State) -> Option<T>,
    ) -> Option<T> {
        let deadline = Instant::now() + timeout;
        let mut st = self.state.lock().unwrap();
        loop {
            if let Some(v) = ready(&mut st) {
                return Some(v);
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return None;
            }
            st = self.cv.wait_timeout(st, left).unwrap().0;
        }
    }
}

fn text_at(bytes: &[u8], text_offset: usize, r: FlashTextRef) -> Result<&[u8], String> {
    let start = text_offset + r.offset as usize;
    let end = start + r.len as usize;
    if end > bytes.len() {
        return Err("a result text ref runs past total_len".into());
    }
    Ok(&bytes[start..end])
}

fn utf8(bytes: &[u8]) -> Result<String, String> {
    String::from_utf8(bytes.to_vec()).map_err(|_| "a result text is not UTF-8".to_owned())
}

/// Upper bound on polling for `CANCELLED` inside a callback during `flash_core_free`: matches
/// the core's 2 s shutdown flush cap.
const POLL_CANCEL_CAP: Duration = Duration::from_secs(2);

/// Copies and checks one owned block, then frees it.
pub fn take_block(payload: *const c_void) -> Result<Block, String> {
    BLOCKS.fetch_add(1, Ordering::Relaxed);
    let block = payload.cast::<FlashResultHeader>().cast_mut();
    // SAFETY: a RESULTS payload is a live block whose ownership moved to the app.
    let (header, bytes) = unsafe {
        let h = *block;
        (
            h,
            std::slice::from_raw_parts(block.cast::<u8>(), h.total_len as usize).to_vec(),
        )
    };
    // SAFETY: owned by us, freed exactly once.
    unsafe { flash_ffi::flash_results_free(block) };
    BLOCKS.fetch_sub(1, Ordering::Relaxed);
    if header.layout_version != flash_core::abi::LAYOUT_VERSION {
        return Err(format!("block layout_version {}", header.layout_version));
    }
    let rec = size_of::<FlashResultRecord>();
    let end = flash_core::abi::HEADER_LEN + rec * header.item_count as usize;
    let text_offset = header.text_offset as usize;
    if end > bytes.len() || text_offset < end {
        return Err("block records run past the text area".into());
    }
    let mut rows = Vec::new();
    for i in 0..header.item_count as usize {
        // SAFETY: inside the copied bytes; read unaligned.
        let r: FlashResultRecord = unsafe {
            std::ptr::read_unaligned(
                bytes[flash_core::abi::HEADER_LEN + i * rec..]
                    .as_ptr()
                    .cast(),
            )
        };
        let title = utf8(text_at(&bytes, text_offset, r.title)?)?;
        let m = text_at(&bytes, text_offset, r.matches)?;
        let matches: Vec<[u16; 2]> = m
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| {
                [
                    u16::from_le_bytes([c[0], c[1]]),
                    u16::from_le_bytes([c[2], c[3]]),
                ]
            })
            .collect();
        let units = u32::try_from(title.encode_utf16().count()).unwrap();
        let mut last_end = 0_u32;
        for [s, l] in &matches {
            let (s, l) = (u32::from(*s), u32::from(*l));
            if s < last_end || s + l > units {
                return Err(format!(
                    "match range [{s},{l}] of {title:?} is outside or overlaps"
                ));
            }
            last_end = s + l;
        }
        rows.push(Row {
            title,
            subtitle: utf8(text_at(&bytes, text_offset, r.subtitle)?)?,
            kind: r.kind,
            plugin: r.plugin,
            accessory: utf8(text_at(&bytes, text_offset, r.accessory)?)?,
            icon_key: utf8(text_at(&bytes, text_offset, r.icon_key)?)?,
            matches,
        });
    }
    Ok(Block {
        query_no: header.query_no,
        block_no: header.block_no,
        rows,
        seq: 0,
    })
}

fn outcome<T>(r: bridge::Res<T>) -> String {
    match r {
        Ok((c, _)) => bridge::status_name(c.status).to_owned(),
        Err(e) => format!("error: {e}"),
    }
}

fn run_hook(core: *const FlashCore, calls: &[HookCall], block: Option<&Block>) -> Vec<String> {
    let mut out = Vec::new();
    for call in calls {
        let s = match call {
            HookCall::Search(t) => outcome(bridge::search(core, t, 0, 0, 0)),
            HookCall::ActivateRow0 => match block {
                Some(b) => outcome(bridge::activate(core, b.query_no, b.block_no, 0, 0)),
                None => "error: no block to activate".to_owned(),
            },
            HookCall::SettingGet(k) => outcome(bridge::setting_get(core, k)),
            HookCall::SettingSet(k, v) => outcome(bridge::setting_set(core, k, v)),
            HookCall::Flush(ms) => outcome(bridge::flush(core, *ms)),
            HookCall::Key(kind, ch) => outcome(bridge::key_typed(core, *kind, *ch)),
            HookCall::Dangling => outcome(bridge::shortcuts_dangling(core)),
            HookCall::IndexStatus => outcome(bridge::index_status(core)),
            HookCall::IndexScan => outcome(bridge::index_scan(core)),
            HookCall::ClipGet(id) => outcome(bridge::clip_get(core, id)),
            HookCall::PollUntilCancelled => {
                // flash.h: once free has started, calls are CANCELLED; free waits for this
                // callback, so the loop ends within POLL_CANCEL_CAP.
                let deadline = Instant::now() + POLL_CANCEL_CAP;
                let mut last = "timeout".to_owned();
                while Instant::now() < deadline {
                    match bridge::search(core, b"a", 0, 0, 0) {
                        Ok((c, _)) if c.status == FlashStatus::Cancelled => {
                            last = "cancelled".to_owned();
                            break;
                        }
                        Ok(_) => std::thread::yield_now(),
                        Err(e) => {
                            last = e;
                            break;
                        }
                    }
                }
                last
            }
        };
        out.push(s);
    }
    out
}

/// The `FlashEventCallback` of every player core; `ctx` is a `Recorder` kept alive by the player.
pub unsafe extern "C" fn callback(ctx: *mut c_void, kind: u32, payload: *const c_void) {
    let _ = std::panic::catch_unwind(|| {
        // SAFETY: ctx is the player's Recorder, alive until the scenario ends (after free).
        let rec = unsafe { &*ctx.cast::<Recorder>() };
        rec.callbacks.fetch_add(1, Ordering::SeqCst);
        let mut ev = Ev::default();
        let mut block = None;
        match kind {
            k if k == FlashEventKind::Results as u32 => match take_block(payload) {
                Ok(b) => block = Some(b),
                Err(e) => rec.state.lock().unwrap().problems.push(e),
            },
            k if k == FlashEventKind::ResultsStale as u32 => ev.kind = "results_stale",
            k if k == FlashEventKind::SettingsChanged as u32 => {
                ev.kind = "settings_changed";
                // SAFETY: a borrowed FlashStr for this call only.
                ev.section = read_str(unsafe { *payload.cast::<FlashStr>() }).unwrap_or_default();
            }
            k if k == FlashEventKind::Error as u32 => {
                ev.kind = "error";
                // SAFETY: a borrowed FlashError for this call only; never freed here.
                let e = unsafe { &*payload.cast::<FlashError>() };
                ev.status = e.kind;
                ev.message = read_str(e.message).unwrap_or_default();
                ev.details = read_str(e.details).unwrap_or_default();
            }
            k if k == FlashEventKind::IndexProgress as u32 => {
                ev.kind = "index_progress";
                // SAFETY: a borrowed status for this call only.
                let s = unsafe { *payload.cast::<FlashIndexStatus>() };
                ev.state = s.state;
                ev.flags = s.flags;
            }
            k if k == FlashEventKind::ShortcutsDanglingChanged as u32 => {
                ev.kind = "shortcuts_dangling_changed";
                // SAFETY: a borrowed pair for this call only.
                let d = unsafe { *payload.cast::<FlashShortcutsDangling>() };
                ev.aliases = d.aliases;
                ev.hotkeys = d.hotkeys;
            }
            k if k == FlashEventKind::AccountChanged as u32 => {
                ev.kind = "account_changed";
            }
            // An unknown kind's payload has an unknown owner: neither read nor freed.
            _ => return,
        }
        let hook = {
            let mut st = rec.state.lock().unwrap();
            let fire = st.hook.as_ref().is_some_and(|h| h.kind == kind);
            if fire {
                st.hook_started = true;
                rec.cv.notify_all();
                st.hook.take()
            } else {
                None
            }
        };
        if let Some(hook) = hook {
            let core = rec.core.load(Ordering::SeqCst);
            let statuses = run_hook(core, &hook.calls, block.as_ref());
            rec.state.lock().unwrap().hook_statuses = Some(statuses);
        }
        let mut st = rec.state.lock().unwrap();
        if let Some(mut b) = block {
            st.next_seq += 1;
            b.seq = st.next_seq;
            st.blocks.push_back(b);
        } else {
            st.events.push(ev);
        }
        rec.cv.notify_all();
    });
}

/// The first queued block of a query older than `query_no` that arrived after `first_seq`, the
/// arrival of that query's first block: an older query must never deliver after a newer one.
pub fn late_older_block<'a>(
    blocks: impl IntoIterator<Item = &'a Block>,
    query_no: u64,
    first_seq: u64,
) -> Option<&'a Block> {
    blocks
        .into_iter()
        .find(|b| b.query_no < query_no && b.seq > first_seq)
}

#[cfg(test)]
mod tests {
    use super::{Block, late_older_block};

    fn block(query_no: u64, seq: u64) -> Block {
        Block {
            query_no,
            block_no: 1,
            rows: Vec::new(),
            seq,
        }
    }

    #[test]
    fn an_older_block_that_arrived_after_the_newer_first_block_is_caught() {
        // Query 1's block arrived (seq 3) after query 2's first block (seq 2), and sits behind it.
        let queued = [block(1, 1), block(1, 3)];
        let late = late_older_block(&queued, 2, 2).map(|b| b.seq);
        assert_eq!(late, Some(3));
    }

    #[test]
    fn older_blocks_that_arrived_first_and_the_query_s_own_are_allowed() {
        let queued = [block(1, 1), block(2, 4), block(3, 5)];
        assert!(late_older_block(&queued, 2, 2).is_none());
    }
}
