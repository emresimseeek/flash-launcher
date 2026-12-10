//! C bridge exports for browser bookmarks supply, Search Tabs feeds, and address-bar parsing.

use std::slice;

use flash_core::Error;
use flash_core::abi::{
    ActionKind, BROWSER_FLAG_CAN_RELOAD, BROWSER_TAB_FLAG_ACTIVE, BROWSER_TAB_FLAG_FRONT_WINDOW,
    BookmarkSource, BrowserTabsState, MAX_APP_STRING_BYTES, MAX_BROWSER_STATES, MAX_TAB_APP_BYTES,
    MAX_TAB_REF_BYTES, MAX_TABS, PluginId, RecordKind, Scope,
};
use flash_core::plugins::browsers::limits::{
    MAX_BOOKMARK_ID_BYTES, MAX_SUPPLIED_BOOKMARKS, MAX_TITLE_BYTES, MAX_URL_BYTES,
};
use flash_core::plugins::browsers::{BrowserStateInput, BrowserTabInput, SuppliedBookmark};
use flash_core::row_actions::RowActionKind;

use crate::boundary::{boundary, boundary_with_reset, check_len, flash_str_arg, str_arg};
use crate::core::core_ref;
use crate::string::{EMPTY_STR, into_owned_str};
use crate::types::{
    FLASH_PLUGIN_BOOKMARKS, FLASH_PLUGIN_BROWSER_HISTORY, FLASH_PLUGIN_BROWSER_TABS,
    FLASH_PLUGIN_BROWSERS_TAIL, FlashActionKind, FlashCore, FlashError, FlashRecordKind,
    FlashRowActionKind, FlashScope, FlashStatus, FlashStr,
};

/// `FlashBrowserTab.flags` bit: the selected tab of its window.
pub const FLASH_BROWSER_TAB_FLAG_ACTIVE: u32 = 1;
/// `FlashBrowserTab.flags` bit: in the browser's frontmost window.
pub const FLASH_BROWSER_TAB_FLAG_FRONT_WINDOW: u32 = 2;
/// `FlashBrowserState.flags` bit: the browser exposes a reload command.
pub const FLASH_BROWSER_FLAG_CAN_RELOAD: u32 = 1;

const TABS_FEED_SIZE: usize = std::mem::size_of::<FlashBrowserTabsFeed>();

const _: () = {
    assert!(FLASH_BROWSER_TAB_FLAG_ACTIVE == BROWSER_TAB_FLAG_ACTIVE);
    assert!(FLASH_BROWSER_TAB_FLAG_FRONT_WINDOW == BROWSER_TAB_FLAG_FRONT_WINDOW);
    assert!(FLASH_BROWSER_FLAG_CAN_RELOAD == BROWSER_FLAG_CAN_RELOAD);
    assert!(FLASH_PLUGIN_BROWSER_HISTORY == PluginId::BROWSER_HISTORY);
    assert!(FLASH_PLUGIN_BOOKMARKS == PluginId::BOOKMARKS);
    assert!(FLASH_PLUGIN_BROWSERS_TAIL == PluginId::BROWSERS_TAIL);
    assert!(FLASH_PLUGIN_BROWSER_TABS == PluginId::BROWSER_TABS);
    assert!(FlashRecordKind::WebPage as u16 == RecordKind::WebPage as u16);
    assert!(FlashRecordKind::Bookmark as u16 == RecordKind::Bookmark as u16);
    assert!(FlashRowActionKind::CopyUrl as u32 == RowActionKind::CopyUrl as u32);
    assert!(FlashActionKind::BrowserTab as u32 == ActionKind::BrowserTab as u32);
    assert!(FlashScope::BrowserHistory as u32 == Scope::BrowserHistory as u32);
    assert!(FlashScope::Bookmarks as u32 == Scope::Bookmarks as u32);
    assert!(FlashScope::BrowserTabs as u32 == Scope::BrowserTabs as u32);
    assert!(std::mem::size_of::<FlashBookmarkRecord>() == 64);
    assert!(std::mem::align_of::<FlashBookmarkRecord>() == 8);
    assert!(std::mem::size_of::<FlashBrowserTab>() == 88);
    assert!(std::mem::align_of::<FlashBrowserTab>() == 8);
    assert!(std::mem::offset_of!(FlashBrowserTab, app) == 0);
    assert!(std::mem::offset_of!(FlashBrowserTab, window) == 16);
    assert!(std::mem::offset_of!(FlashBrowserTab, tab) == 32);
    assert!(std::mem::offset_of!(FlashBrowserTab, title) == 48);
    assert!(std::mem::offset_of!(FlashBrowserTab, url) == 64);
    assert!(std::mem::offset_of!(FlashBrowserTab, flags) == 80);
    assert!(std::mem::offset_of!(FlashBrowserTab, reserved) == 84);
    assert!(std::mem::size_of::<FlashBrowserState>() == 24);
    assert!(std::mem::align_of::<FlashBrowserState>() == 8);
    assert!(std::mem::offset_of!(FlashBrowserState, app) == 0);
    assert!(std::mem::offset_of!(FlashBrowserState, state) == 16);
    assert!(std::mem::offset_of!(FlashBrowserState, flags) == 20);
    assert!(std::mem::size_of::<FlashBrowserTabsFeed>() == 32);
    assert!(std::mem::align_of::<FlashBrowserTabsFeed>() == 8);
    assert!(std::mem::offset_of!(FlashBrowserTabsFeed, struct_size) == 0);
    assert!(std::mem::offset_of!(FlashBrowserTabsFeed, tab_count) == 4);
    assert!(std::mem::offset_of!(FlashBrowserTabsFeed, tabs) == 8);
    assert!(std::mem::offset_of!(FlashBrowserTabsFeed, state_count) == 16);
    assert!(std::mem::offset_of!(FlashBrowserTabsFeed, reserved) == 20);
    assert!(std::mem::offset_of!(FlashBrowserTabsFeed, states) == 24);
};

/// Consent or read status of one running browser in `FLASH_SCOPE_BROWSER_TABS`. 0 is never valid;
/// append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashBrowserTabsState {
    /// Tabs were read and listed (no tail row is shown).
    Listed = 1,
    /// Tabs are still being read (shows the reading placeholder row).
    Reading = 2,
    /// Automation consent has not been asked yet (shows an Allow row).
    NotAsked = 3,
    /// Automation consent was denied (shows a denied row opening App Actions).
    Denied = 4,
    /// macOS did not answer the consent read in time.
    NoAnswer = 5,
    /// The browser failed or timed out while answering tab reads.
    Failed = 6,
}

/// One open browser tab passed inside `FlashBrowserTabsFeed`, 88 bytes, align 8.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashBrowserTab {
    /// Browser bundle identifier; 1-255 bytes, UTF-8, no control chars.
    pub app: FlashStr,
    /// Window identifier from the browser as text; 1-64 bytes, UTF-8, no control chars.
    pub window: FlashStr,
    /// Tab identifier or 1-based tab index as text; 1-64 bytes, UTF-8, no control chars.
    pub tab: FlashStr,
    /// Tab title; at most 1,024 bytes, UTF-8, no control chars.
    pub title: FlashStr,
    /// Tab URL; at most 8,192 bytes, UTF-8, no control chars.
    pub url: FlashStr,
    /// `FLASH_BROWSER_TAB_FLAG_*` bits.
    pub flags: u32,
    /// Reserved for future fields; must be 0.
    pub reserved: u32,
}

/// Consent/read state of one running browser passed inside `FlashBrowserTabsFeed`, 24 bytes, align 8.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashBrowserState {
    /// Browser bundle identifier; 1-255 bytes, UTF-8, no control chars.
    pub app: FlashStr,
    /// One of `FlashBrowserTabsState`.
    pub state: u32,
    /// `FLASH_BROWSER_FLAG_*` bits.
    pub flags: u32,
}

/// Complete snapshot of open browser tabs and browser states passed to `flash_browser_tabs_set`,
/// 32 bytes, align 8.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashBrowserTabsFeed {
    /// `sizeof(FlashBrowserTabsFeed)` (at least 32).
    pub struct_size: u32,
    /// Number of `FlashBrowserTab` entries in `tabs` (`0..=2000`).
    pub tab_count: u32,
    /// Array of `tab_count` `FlashBrowserTab` entries; may be NULL only when `tab_count == 0`.
    pub tabs: *const FlashBrowserTab,
    /// Number of `FlashBrowserState` entries in `states` (`0..=32`).
    pub state_count: u32,
    /// Reserved; must be 0.
    pub reserved: u32,
    /// Array of `state_count` `FlashBrowserState` entries; may be NULL only when `state_count == 0`.
    pub states: *const FlashBrowserState,
}

/// App-supplied bookmark source for `flash_bookmarks_supply`. 0 is never valid; append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashBookmarkSource {
    /// Safari bookmarks and Reading List supplied by the macOS app.
    Safari = 1,
}

/// One bookmark record passed to `flash_bookmarks_supply`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashBookmarkRecord {
    /// The bookmark's own id in its source (`WebBookmarkUUID`); 1-256 bytes, UTF-8, no control chars.
    pub id: FlashStr,
    /// Bookmark title; may be empty, UTF-8, no control chars.
    pub title: FlashStr,
    /// Absolute URL; at most 8,192 bytes, UTF-8, no control chars.
    pub url: FlashStr,
    /// Folder names from the top, joined by LF; empty at the top level.
    pub folder: FlashStr,
}

unsafe fn decode_str(s: FlashStr, max_bytes: usize, what: &'static str) -> Result<String, Error> {
    check_len(s.len, max_bytes, what)?;
    // SAFETY: `s.len <= max_bytes <= isize::MAX`, and the caller guarantees `s.ptr` is readable
    // for `s.len` bytes when non-empty.
    let text = unsafe { flash_str_arg(s, what) }?;
    Ok(text.to_owned())
}

/// Supplies app-read bookmarks for `source` (currently `FLASH_BOOKMARK_SOURCE_SAFARI`).
///
/// Accepts up to 20,000 records; `records` may be NULL only when `count` is 0. While
/// `FLASH_SCOPE_BOOKMARKS` is loading or open, valid records are merged into the scope's RAM-only
/// view and `FLASH_EVENT_KIND_RESULTS_STALE` is posted when already loaded; otherwise they are
/// accepted and dropped. Never written to disk. Thread-safe; must not be called from inside the
/// event callback.
///
/// # Safety
/// `core` must be NULL or a live handle; when `count > 0`, `records` must point to `count`
/// readable `FlashBookmarkRecord` values whose `FlashStr` buffers stay readable for the duration
/// of this call; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_bookmarks_supply(
    core: *const FlashCore,
    source: u32,
    records: *const FlashBookmarkRecord,
    count: u32,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        let source =
            BookmarkSource::from_u32(source).ok_or(Error::InvalidArgument { what: "source" })?;
        let count_usize = usize::try_from(count).map_err(|_| Error::InvalidArgument {
            what: "records.count",
        })?;
        if count_usize > MAX_SUPPLIED_BOOKMARKS {
            return Err(Error::InvalidArgument {
                what: "records.count",
            });
        }
        if count_usize > 0 && records.is_null() {
            return Err(Error::InvalidArgument { what: "records" });
        }
        let raw_slice = if count_usize == 0 {
            &[]
        } else {
            // SAFETY: caller guarantees `records` points to `count_usize` readable records.
            unsafe { slice::from_raw_parts(records, count_usize) }
        };
        let mut owned = Vec::with_capacity(raw_slice.len());
        for rec in raw_slice {
            if rec.id.len == 0 {
                return Err(Error::InvalidArgument { what: "records.id" });
            }
            // SAFETY: forwarded under this function's own contract.
            let id = unsafe { decode_str(rec.id, MAX_BOOKMARK_ID_BYTES, "records.id") }?;
            // SAFETY: forwarded under this function's own contract.
            let title = unsafe { decode_str(rec.title, MAX_APP_STRING_BYTES, "records.title") }?;
            // SAFETY: forwarded under this function's own contract.
            let url = unsafe { decode_str(rec.url, MAX_URL_BYTES, "records.url") }?;
            // SAFETY: forwarded under this function's own contract.
            let folder = unsafe { decode_str(rec.folder, MAX_APP_STRING_BYTES, "records.folder") }?;
            owned.push(SuppliedBookmark {
                id,
                title,
                url,
                folder,
            });
        }
        core.bookmarks_supply(source, &owned)
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

unsafe fn decode_tab_records(
    tabs_ptr: *const FlashBrowserTab,
    tab_count: usize,
) -> Result<Vec<BrowserTabInput>, Error> {
    if tab_count == 0 {
        return Ok(Vec::new());
    }
    if tabs_ptr.is_null() {
        return Err(Error::InvalidArgument { what: "feed.tabs" });
    }
    // SAFETY: caller guarantees `tabs_ptr` points to `tab_count` readable `FlashBrowserTab`s.
    let slice = unsafe { slice::from_raw_parts(tabs_ptr, tab_count) };
    let mut out = Vec::with_capacity(slice.len());
    for rec in slice {
        if rec.reserved != 0 {
            return Err(Error::InvalidArgument {
                what: "tabs.reserved",
            });
        }
        if rec.app.len == 0 {
            return Err(Error::InvalidArgument { what: "tabs.app" });
        }
        if rec.window.len == 0 {
            return Err(Error::InvalidArgument {
                what: "tabs.window",
            });
        }
        if rec.tab.len == 0 {
            return Err(Error::InvalidArgument { what: "tabs.tab" });
        }
        // SAFETY: forwarded under `flash_browser_tabs_set`'s caller safety contract.
        let app = unsafe { decode_str(rec.app, MAX_TAB_APP_BYTES, "tabs.app") }?;
        // SAFETY: forwarded under `flash_browser_tabs_set`'s caller safety contract.
        let window = unsafe { decode_str(rec.window, MAX_TAB_REF_BYTES, "tabs.window") }?;
        // SAFETY: forwarded under `flash_browser_tabs_set`'s caller safety contract.
        let tab = unsafe { decode_str(rec.tab, MAX_TAB_REF_BYTES, "tabs.tab") }?;
        // SAFETY: forwarded under `flash_browser_tabs_set`'s caller safety contract.
        let title = unsafe { decode_str(rec.title, MAX_TITLE_BYTES, "tabs.title") }?;
        // SAFETY: forwarded under `flash_browser_tabs_set`'s caller safety contract.
        let url = unsafe { decode_str(rec.url, MAX_URL_BYTES, "tabs.url") }?;
        out.push(BrowserTabInput {
            app,
            window,
            tab,
            title,
            url,
            flags: rec.flags,
        });
    }
    Ok(out)
}

unsafe fn decode_browser_states(
    states_ptr: *const FlashBrowserState,
    state_count: usize,
) -> Result<Vec<BrowserStateInput>, Error> {
    if state_count == 0 {
        return Ok(Vec::new());
    }
    if states_ptr.is_null() {
        return Err(Error::InvalidArgument {
            what: "feed.states",
        });
    }
    // SAFETY: caller guarantees `states_ptr` points to `state_count` readable `FlashBrowserState`s.
    let slice = unsafe { slice::from_raw_parts(states_ptr, state_count) };
    let mut out = Vec::with_capacity(slice.len());
    for rec in slice {
        if rec.app.len == 0 {
            return Err(Error::InvalidArgument { what: "states.app" });
        }
        let state = BrowserTabsState::from_u32(rec.state).ok_or(Error::InvalidArgument {
            what: "states.state",
        })?;
        // SAFETY: forwarded under `flash_browser_tabs_set`'s caller safety contract.
        let app = unsafe { decode_str(rec.app, MAX_TAB_APP_BYTES, "states.app") }?;
        out.push(BrowserStateInput {
            app,
            state,
            flags: rec.flags,
        });
    }
    Ok(out)
}

/// Replaces the RAM-only open tabs and browser states for `FLASH_SCOPE_BROWSER_TABS`.
///
/// An empty feed (`tab_count == 0 && state_count == 0`) empties any held snapshot when the scope
/// is open. Non-empty feeds outside `FLASH_SCOPE_BROWSER_TABS` or when
/// `FLASH_CONFIG_FLAG_BROWSER_TABS` is unset are validated, accepted, and dropped. Posts
/// `FLASH_EVENT_KIND_RESULTS_STALE` when the open scope changes; invalid feeds leave the held
/// snapshot intact. Never logged or written to disk. Thread-safe; must not be called from inside
/// the event callback.
///
/// # Safety
/// `core` must be NULL or a live handle; `feed` must be NULL or point to at least
/// `feed->struct_size` readable bytes with `tabs` / `states` and all referenced `FlashStr` buffers
/// readable for the duration of this call; `out_err` must be NULL or valid for writing one
/// pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_browser_tabs_set(
    core: *const FlashCore,
    feed: *const FlashBrowserTabsFeed,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        if feed.is_null() {
            return Err(Error::InvalidArgument { what: "feed" });
        }
        // SAFETY: `feed` is non-NULL; leading `u32` is readable.
        let struct_size = unsafe { std::ptr::addr_of!((*feed).struct_size).read_unaligned() };
        if (struct_size as usize) < TABS_FEED_SIZE {
            return Err(Error::InvalidArgument {
                what: "feed.struct_size",
            });
        }
        // SAFETY: `struct_size` covers the 32-byte `FlashBrowserTabsFeed` prefix.
        let raw = unsafe { feed.read_unaligned() };
        if raw.reserved != 0 {
            return Err(Error::InvalidArgument {
                what: "feed.reserved",
            });
        }
        let tab_count = usize::try_from(raw.tab_count)
            .map_err(|_| Error::InvalidArgument { what: "tabs.count" })?;
        if tab_count > MAX_TABS {
            return Err(Error::InvalidArgument { what: "tabs.count" });
        }
        let state_count = usize::try_from(raw.state_count).map_err(|_| Error::InvalidArgument {
            what: "states.count",
        })?;
        if state_count > MAX_BROWSER_STATES {
            return Err(Error::InvalidArgument {
                what: "states.count",
            });
        }
        // SAFETY: forwarded under this function's own contract after count bounds check.
        let tabs = unsafe { decode_tab_records(raw.tabs, tab_count) }?;
        // SAFETY: forwarded under this function's own contract after count bounds check.
        let states = unsafe { decode_browser_states(raw.states, state_count) }?;
        core.set_browser_tabs(tabs, states)
    };
    // SAFETY: caller guarantees `out_err` per contract.
    unsafe { boundary(out_err, body) }
}

/// Parses and normalizes address-bar text from a Windows browser into an HTTP(S) URL written to
/// `*out_url`; the caller frees it with `flash_string_free`.
///
/// `*out_url` is reset to `{NULL, 0}` first and on failure. Inputs over 8,192 bytes, NULL
/// `core` or `out_url`, or NULL `text` with `text_len > 0` return `FLASH_STATUS_INVALID_ARGUMENT`.
/// Text without a web address (`chrome://`, `edge://`, `about:`, `file:`, empty, search terms)
/// returns `FLASH_STATUS_NOT_FOUND`. Pure, RAM only, never logs input or host, allowed inside the
/// event callback. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `text` must be readable for `text_len` bytes when
/// `text_len > 0`; `out_url` must be NULL or valid for writing one `FlashStr`; `out_err` must be
/// NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_address_bar_url(
    core: *const FlashCore,
    text: *const u8,
    text_len: usize,
    out_url: *mut FlashStr,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let reset = || {
        if !out_url.is_null() {
            // SAFETY: non-NULL, and caller guarantees `out_url` is valid for writing one `FlashStr`.
            unsafe { out_url.write(EMPTY_STR) };
        }
    };
    let body = || {
        // SAFETY: caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        if out_url.is_null() {
            return Err(Error::InvalidArgument { what: "out_url" });
        }
        check_len(text_len, MAX_URL_BYTES, "text")?;
        // SAFETY: caller guarantees `text` is readable for `text_len` bytes when non-zero.
        let input = unsafe { str_arg(text, text_len, "text") }?;
        let url = core.address_bar_url(input)?;
        let owned = into_owned_str(url);
        // SAFETY: checked non-NULL above.
        unsafe { out_url.write(owned) };
        Ok(())
    };
    // SAFETY: caller guarantees `out_err` per contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}
