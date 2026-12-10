//! Unified async Core -> App -> Core OS RPC channel (`Event::PluginHostCall` +
//! `flash_plugin_host_reply`) and per-plugin notification rate limiter.
//!
//! Keeps UI threads completely free of synchronous deadlocks: a capability worker thread posts a
//! `Notice::PluginHostCall` and waits on a bounded oneshot channel until the app answers via
//! `flash_plugin_host_reply`, the timeout expires, the plugin stops, or `Core::shutdown` cancels
//! all pending calls.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::time::Duration;

use flash_plugin_capabilities::CapError;

use crate::clock::CoreClock;
use crate::notice::Notice;
use crate::search::Shared;

/// Default timeout for OS RPC calls (`10 s`).
pub(crate) const HOST_RPC_DEFAULT_TIMEOUT: Duration = Duration::from_secs(10);
/// Extended timeout for interactive OS file pickers (`120 s`).
pub(crate) const HOST_RPC_PICKER_TIMEOUT: Duration = Duration::from_secs(120);
/// Maximum reply payload bytes accepted from the app (`2 MiB`).
pub const MAX_HOST_REPLY_BYTES: usize = 2 * 1024 * 1024;
/// Maximum notifications one plugin may send in a rolling 60-second window.
const NOTIFY_MAX_PER_MIN: usize = 3;
const NOTIFY_WINDOW_MS: i64 = 60_000;

/// Operation code carried by [`PluginHostCallRequest`] (`FLASH_EVENT_KIND_PLUGIN_HOST_CALL`).
/// Append-only numbers matching `FlashPluginHostOp` in `flash-ffi`.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PluginHostOp {
    /// Read frontmost application info (`context.frontApp`).
    FrontApp = 1,
    /// Read active browser tab (`context.frontTab`).
    FrontTab = 2,
    /// Read Finder / Explorer selected file paths (`context.fileSelection`).
    FileSelection = 3,
    /// Export current clipboard image to a temp PNG path (`context.clipboardImage`).
    ClipboardImage = 4,
    /// List open tabs across allowed browsers (`browsers.tabs`).
    BrowserTabs = 5,
    /// Search bookmarks across allowed browsers (`browsers.bookmarks`).
    BrowserBookmarks = 6,
    /// List open desktop windows (`windows.list`).
    WindowsList = 7,
    /// Move/resize a window (`windows.place`).
    WindowsPlace = 8,
    /// Focus a window (`windows.focus`).
    WindowsFocus = 9,
    /// Read currently playing media info (`nowPlaying.get`).
    NowPlayingGet = 10,
    /// Send a media playback command (`nowPlaying.command`).
    NowPlayingCommand = 11,
    /// List audio input/output devices (`audio.list`).
    AudioList = 12,
    /// Switch default audio device (`audio.set`).
    AudioSet = 13,
    /// Show OS file picker (`files.pick`).
    FilesPick = 14,
    /// Move a verified host path to Trash / Recycle Bin (`files.trash`).
    FilesTrash = 15,
    /// Open a verified target path or URL in a specific app (`apps.openWith`).
    AppsOpenWith = 16,
    /// Show a local desktop notification (`notify.send`).
    NotifySend = 17,
    /// List OS reminders (`reminders.list`, requires `[reminders] enabled`).
    RemindersList = 18,
    /// Create an OS reminder (`reminders.create`, requires `[reminders] enabled`).
    RemindersCreate = 19,
    /// Search OS contacts (`contacts.search`, requires `[contacts] enabled`).
    ContactsSearch = 20,
    /// Translate text via OS translation / lookup service (`util.translate`).
    Translate = 21,
    /// Look up word definition via OS dictionary (`util.define`).
    DefineWord = 22,
}

impl PluginHostOp {
    /// Converts a raw ABI `u32` into [`PluginHostOp`].
    #[must_use]
    pub const fn from_u32(raw: u32) -> Option<Self> {
        match raw {
            1 => Some(Self::FrontApp),
            2 => Some(Self::FrontTab),
            3 => Some(Self::FileSelection),
            4 => Some(Self::ClipboardImage),
            5 => Some(Self::BrowserTabs),
            6 => Some(Self::BrowserBookmarks),
            7 => Some(Self::WindowsList),
            8 => Some(Self::WindowsPlace),
            9 => Some(Self::WindowsFocus),
            10 => Some(Self::NowPlayingGet),
            11 => Some(Self::NowPlayingCommand),
            12 => Some(Self::AudioList),
            13 => Some(Self::AudioSet),
            14 => Some(Self::FilesPick),
            15 => Some(Self::FilesTrash),
            16 => Some(Self::AppsOpenWith),
            17 => Some(Self::NotifySend),
            18 => Some(Self::RemindersList),
            19 => Some(Self::RemindersCreate),
            20 => Some(Self::ContactsSearch),
            21 => Some(Self::Translate),
            22 => Some(Self::DefineWord),
            _ => None,
        }
    }
}

/// Reply status passed by the app to `flash_plugin_host_reply`.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PluginHostReplyStatus {
    /// Succeeded; `payload` holds UTF-8 JSON result.
    Ok = 0,
    /// Denied by OS permission or policy.
    Denied = 1,
    /// Target or OS service unavailable / not found.
    Unavailable = 2,
    /// Cancelled (for example user dismissed picker or shutdown).
    Cancelled = 3,
    /// Internal OS/app error.
    Error = 4,
}

impl PluginHostReplyStatus {
    /// Converts a raw ABI `u32` into [`PluginHostReplyStatus`].
    #[must_use]
    pub const fn from_u32(raw: u32) -> Option<Self> {
        match raw {
            0 => Some(Self::Ok),
            1 => Some(Self::Denied),
            2 => Some(Self::Unavailable),
            3 => Some(Self::Cancelled),
            4 => Some(Self::Error),
            _ => None,
        }
    }
}

/// Payload delivered with [`crate::Event::PluginHostCall`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginHostCallRequest {
    /// Unique monotonic request id echoed back in `flash_plugin_host_reply`.
    pub req_id: u64,
    /// Operation code (`PluginHostOp`).
    pub op: PluginHostOp,
    /// Calling plugin id (`author/name`).
    pub plugin_id: String,
    /// UTF-8 JSON arguments (`"{}"` when empty).
    pub payload: String,
}

struct PendingCall {
    plugin_id: String,
    tx: mpsc::Sender<(PluginHostReplyStatus, String)>,
}

/// Pending async OS RPC table and notification rate limiter.
pub(crate) struct PluginHostRpc {
    search: Arc<Shared>,
    clock: Arc<CoreClock>,
    next_id: AtomicU64,
    pending: Mutex<HashMap<u64, PendingCall>>,
    notify_stamps: Mutex<HashMap<String, VecDeque<i64>>>,
}

impl PluginHostRpc {
    #[must_use]
    pub(crate) fn new(search: Arc<Shared>, clock: Arc<CoreClock>) -> Self {
        Self {
            search,
            clock,
            next_id: AtomicU64::new(1),
            pending: Mutex::new(HashMap::new()),
            notify_stamps: Mutex::new(HashMap::new()),
        }
    }

    /// Sends an async OS RPC request to the app and waits up to `timeout` for its reply.
    pub(crate) fn call(
        &self,
        plugin_id: &str,
        op: PluginHostOp,
        payload: String,
        timeout: Duration,
    ) -> Result<String, CapError> {
        let req_id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = mpsc::channel();
        {
            let mut guard = self.pending.lock().unwrap_or_else(PoisonError::into_inner);
            guard.insert(
                req_id,
                PendingCall {
                    plugin_id: plugin_id.to_owned(),
                    tx,
                },
            );
        }
        self.search
            .post(Notice::PluginHostCall(PluginHostCallRequest {
                req_id,
                op,
                plugin_id: plugin_id.to_owned(),
                payload,
            }));

        match rx.recv_timeout(timeout) {
            Ok((PluginHostReplyStatus::Ok, body)) => Ok(body),
            Ok((PluginHostReplyStatus::Denied, _)) => Err(CapError::denied("denied by host")),
            Ok((PluginHostReplyStatus::Unavailable, _)) => {
                Err(CapError::not_found("host capability unavailable"))
            }
            Ok((PluginHostReplyStatus::Cancelled, _))
            | Err(mpsc::RecvTimeoutError::Disconnected) => {
                Err(CapError::denied("request cancelled"))
            }
            Ok((PluginHostReplyStatus::Error, _)) => Err(CapError::internal("host call failed")),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let mut guard = self.pending.lock().unwrap_or_else(PoisonError::into_inner);
                guard.remove(&req_id);
                Err(CapError::network("host request timed out"))
            }
        }
    }

    /// Delivers an app reply for `req_id`. Unknown or already-timed-out ids are ignored cleanly.
    pub(crate) fn reply(&self, req_id: u64, status: PluginHostReplyStatus, payload: String) {
        let entry = self
            .pending
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&req_id);
        if let Some(pending) = entry {
            let _ = pending.tx.send((status, payload));
        }
    }

    /// Cancels every pending OS RPC call belonging to `plugin_id`.
    pub(crate) fn cancel_plugin(&self, plugin_id: &str) {
        let mut guard = self.pending.lock().unwrap_or_else(PoisonError::into_inner);
        let ids: Vec<u64> = guard
            .iter()
            .filter_map(|(&id, call)| (call.plugin_id == plugin_id).then_some(id))
            .collect();
        for id in ids {
            if let Some(call) = guard.remove(&id) {
                let _ = call
                    .tx
                    .send((PluginHostReplyStatus::Cancelled, String::new()));
            }
        }
    }

    /// Cancels all pending OS RPC calls (called during `Core::shutdown`).
    pub(crate) fn cancel_all(&self) {
        let drained: Vec<PendingCall> = self
            .pending
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .drain()
            .map(|(_, v)| v)
            .collect();
        for call in drained {
            let _ = call
                .tx
                .send((PluginHostReplyStatus::Cancelled, String::new()));
        }
    }

    /// Enforces a rolling 3-per-minute notification cap per plugin.
    pub(crate) fn try_charge_notify(&self, plugin_id: &str) -> Result<(), CapError> {
        let now = self.clock.now_ms();
        let mut guard = self
            .notify_stamps
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let stamps = guard.entry(plugin_id.to_owned()).or_default();
        while stamps
            .front()
            .is_some_and(|&t| now.saturating_sub(t) >= NOTIFY_WINDOW_MS)
        {
            stamps.pop_front();
        }
        if stamps.len() >= NOTIFY_MAX_PER_MIN {
            return Err(CapError::busy("notification rate limit exceeded"));
        }
        stamps.push_back(now);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::thread;
    use std::time::Duration;

    use super::*;

    #[test]
    fn rpc_round_trips_reply_and_cancels_cleanly() {
        let search = Shared::new();
        let clock = Arc::new(CoreClock::fixed(10_000));
        let rpc = Arc::new(PluginHostRpc::new(Arc::clone(&search), Arc::clone(&clock)));

        // 1. Round-trip OK reply.
        let rpc_bg = Arc::clone(&rpc);
        let handle = thread::spawn(move || {
            rpc_bg.call(
                "me/demo",
                PluginHostOp::FrontApp,
                "{}".to_owned(),
                Duration::from_secs(2),
            )
        });
        thread::sleep(Duration::from_millis(20));
        rpc.reply(
            1,
            PluginHostReplyStatus::Ok,
            r#"{"app":{"id":"com.apple.Safari","name":"Safari","pid":42}}"#.to_owned(),
        );
        let out = handle.join().unwrap().unwrap();
        assert!(out.contains("Safari"));

        // 2. Cancel unblocks pending waiter immediately.
        let rpc_bg2 = Arc::clone(&rpc);
        let handle2 = thread::spawn(move || {
            rpc_bg2.call(
                "me/demo",
                PluginHostOp::FilesPick,
                "{}".to_owned(),
                Duration::from_secs(10),
            )
        });
        thread::sleep(Duration::from_millis(20));
        rpc.cancel_plugin("me/demo");
        assert!(handle2.join().unwrap().is_err());

        // 3. Notify rate limiter allows 3/min and rejects 4th until window passes.
        assert!(rpc.try_charge_notify("me/demo").is_ok());
        assert!(rpc.try_charge_notify("me/demo").is_ok());
        assert!(rpc.try_charge_notify("me/demo").is_ok());
        assert_eq!(
            rpc.try_charge_notify("me/demo").unwrap_err().code,
            flash_plugin_protocol::message::error_code::BUSY
        );
    }
}
