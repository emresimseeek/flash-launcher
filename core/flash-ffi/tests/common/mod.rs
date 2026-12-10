//! Helpers shared by the integration test binaries.
#![expect(
    clippy::unwrap_used,
    reason = "helpers fail the calling test on bad library output"
)]

pub mod read;

#[expect(
    unused_imports,
    reason = "re-exported for integration test binaries that use only a subset"
)]
pub use read::{BlockView, flash_str, fs, now_ms, request, request_in, view};

use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use flash_ffi::{
    FlashAction, FlashActionKind, FlashBytes, FlashClipItem, FlashClipKind, FlashConfig, FlashCore,
    FlashError, FlashEventCallback, FlashListHeader, FlashListKind, FlashPick, FlashResultHeader,
    FlashStatus, FlashStr, FlashTextRef, flash_activate, flash_alias_add, flash_core_flush,
    flash_core_free, flash_core_new, flash_error_free, flash_quicklink_add, flash_setting_set,
    flash_string_free,
};

/// Upper bound on waiting for an event, log file or free race in tests: generous enough for a
/// loaded CI runner while failing promptly when a core stalls.
pub const WAIT: Duration = Duration::from_secs(5);
/// Flush timeout shared by integration tests, matching [`WAIT`].
pub const FLUSH_TIMEOUT_MS: u32 = 5_000;
/// `(InvalidArgument, 1)` pair asserted by argument-validation tests.
pub const INVALID: (FlashStatus, u32) = (FlashStatus::InvalidArgument, 1);
/// Two-byte sequence that is never valid UTF-8.
pub const BAD_UTF8: [u8; 2] = [0xff, 0xfe];
/// Non-zero sentinel written into out slots before a call to prove the bridge resets them.
pub const SENTINEL: usize = 0xAA;

/// The folder `temp_dir(name)` last gave this test (for a core already running there), or a new one.
pub fn temp_path(name: &str) -> PathBuf {
    flash_testkit::held_path("flash-ffi", name)
        .unwrap_or_else(|| flash_testkit::held("flash-ffi", name))
}

/// A fresh folder, removed when the test ends.
pub fn temp_dir(name: &str) -> PathBuf {
    flash_testkit::held("flash-ffi", name)
}

/// An empty `{NULL, 0}` `FlashStr`.
pub fn empty_str() -> FlashStr {
    FlashStr {
        ptr: ptr::null(),
        len: 0,
    }
}

/// An empty `{NONE, {NULL, 0}}` `FlashAction`.
pub fn empty_action() -> FlashAction {
    FlashAction {
        kind: FlashActionKind::None as u32,
        arg: empty_str(),
    }
}

/// A core without a callback, freed when the test is done with it.
pub struct Plain(pub *mut FlashCore);

impl Plain {
    pub fn new(name: &str) -> Plain {
        let dir = temp_dir(name);
        let dir = dir
            .to_str()
            .unwrap_or_else(|| panic!("non-UTF-8 test folder"));
        Plain(new_core(dir, None, ptr::null_mut()))
    }
}

impl Drop for Plain {
    fn drop(&mut self) {
        // SAFETY: the handle from `new_core`, freed exactly once here.
        unsafe { flash_core_free(self.0) };
    }
}

pub fn config(dir: &str, callback: FlashEventCallback, ctx: *mut std::ffi::c_void) -> FlashConfig {
    FlashConfig {
        struct_size: u32::try_from(size_of::<FlashConfig>()).unwrap(),
        data_dir: fs(dir),
        callback,
        ctx,
        decimal_separator: u32::from(b'.'),
        flags: 0,
        box_helper: FlashStr {
            ptr: std::ptr::null(),
            len: 0,
        },
        random_key: [0u8; 32],
        host_services: ptr::null(),
        flags2: 0,
    }
}

/// Creates a core or panics with the error message.
pub fn new_core(
    dir: &str,
    callback: FlashEventCallback,
    ctx: *mut std::ffi::c_void,
) -> *mut FlashCore {
    let cfg = config(dir, callback, ctx);
    let mut core = ptr::null_mut();
    let mut err = ptr::null_mut();
    // SAFETY: every pointer is valid for the call, `dir` outlives it.
    let status = unsafe { flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok, "{}", take_error(err).1);
    core
}

/// Copies an error object's kind and texts, then frees it. NULL gives (0, "", "").
pub fn take_error(err: *mut FlashError) -> (u32, String, String) {
    if err.is_null() {
        return (0, String::new(), String::new());
    }
    // SAFETY: a non-NULL error from the library is valid until freed below.
    let out = unsafe {
        let e = &*err;
        (e.kind, flash_str(e.message), flash_str(e.details))
    };
    // SAFETY: freed exactly once, here.
    unsafe { flash_error_free(err) };
    out
}

/// Read-only view of a list block for assertions, checking layout version, kind and record stride.
pub struct ListView<'a> {
    pub header: &'a FlashListHeader,
    pub bytes: &'a [u8],
}

impl<'a> ListView<'a> {
    /// Checks the list header against `kind` and `expected_record_size`, and returns a view.
    ///
    /// # Safety
    /// `list` must be a live list block from the library.
    pub unsafe fn new(
        list: *const FlashListHeader,
        kind: FlashListKind,
        expected_record_size: usize,
    ) -> ListView<'a> {
        assert!(!list.is_null(), "list block must not be NULL");
        // SAFETY: the caller guarantees a live list block; its header is aligned and initialised.
        let header = unsafe { &*list };
        assert_eq!(
            header.layout_version,
            flash_core::lists::LIST_LAYOUT_VERSION
        );
        assert_eq!(header.list_kind, kind as u32);
        assert_eq!(header.record_size as usize, expected_record_size);
        let expected_text =
            size_of::<FlashListHeader>() + header.item_count as usize * header.record_size as usize;
        assert_eq!(header.text_offset as usize, expected_text);
        assert!(header.total_len as usize >= expected_text);
        // SAFETY: the block is `total_len` readable bytes starting at `list`.
        let bytes =
            unsafe { std::slice::from_raw_parts(list.cast::<u8>(), header.total_len as usize) };
        ListView { header, bytes }
    }

    pub fn len(&self) -> usize {
        self.header.item_count as usize
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Reads record `index` by unaligned copy at `header.record_size` stride.
    pub fn record<T: Copy>(&self, index: usize) -> T {
        assert!(index < self.len(), "record index {index} out of bounds");
        let stride = self.header.record_size as usize;
        assert!(stride >= size_of::<T>());
        let offset = size_of::<FlashListHeader>() + index * stride;
        // SAFETY: `offset + size_of::<T>() <= text_offset <= bytes.len()`.
        unsafe { self.bytes.as_ptr().add(offset).cast::<T>().read_unaligned() }
    }

    pub fn text(&self, r: FlashTextRef) -> &str {
        let start = self.header.text_offset as usize + r.offset as usize;
        std::str::from_utf8(&self.bytes[start..start + r.len as usize]).unwrap()
    }
}

/// Concatenated contents of every `flash.*.log` in `dir`.
pub fn read_logs(dir: &Path) -> String {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return String::new();
    };
    let mut names: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("flash."))
                && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("log"))
        })
        .collect();
    names.sort();
    names
        .iter()
        .filter_map(|p| std::fs::read_to_string(p).ok())
        .collect()
}

/// Polls the log folder for up to [`WAIT`] until `done` accepts its contents.
pub fn wait_for_logs(dir: &Path, done: impl Fn(&str) -> bool) -> String {
    let deadline = Instant::now() + WAIT;
    loop {
        let text = read_logs(dir);
        if done(&text) || Instant::now() > deadline {
            return text;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// `flash_log_init` on `dir` at `level`.
pub fn log_init(dir: &str, level: u32) -> FlashStatus {
    // SAFETY: `dir` is valid for the call; NULL out_err is allowed.
    unsafe { flash_ffi::flash_log_init(dir.as_ptr(), dir.len(), level, ptr::null_mut()) }
}

/// `flash_log` with a Rust string.
pub fn log_line(level: u32, source: u32, msg: &str) -> FlashStatus {
    // SAFETY: `msg` is valid for the call; NULL out_err is allowed.
    unsafe { flash_ffi::flash_log(level, source, msg.as_ptr(), msg.len(), ptr::null_mut()) }
}

/// What a test sees of one event (search and apps tests).
#[derive(Debug, Clone)]
pub enum Ev {
    Results {
        query_no: u64,
        block_no: u64,
        titles: Vec<String>,
        matches: Vec<Vec<(u16, u16)>>,
        kinds: Vec<u16>,
        plugins: Vec<u16>,
        icons: Vec<String>,
        thread: String,
    },
    Stale {
        payload_null: bool,
        thread: String,
    },
    /// A copied `SETTINGS_CHANGED` payload.
    Settings {
        section: String,
        thread: String,
    },
    /// A copied `ERROR` payload.
    Error {
        kind: u32,
        message: String,
        details: String,
    },
    /// A copied `PLUGIN_ACTION` payload.
    PluginAction {
        struct_size: u32,
        plugin: String,
        kind: u32,
        arg: String,
    },
    /// `PLUGINS_CHANGED`, whose payload is NULL.
    PluginsChanged {
        payload_null: bool,
    },
}

/// The callback context of `collect_events`; keep it boxed and alive until the core is freed.
pub struct Events {
    pub tx: Mutex<std::sync::mpsc::Sender<Ev>>,
}

/// Copies every event into an `Ev`, frees result blocks, and never unwinds into the caller.
pub unsafe extern "C" fn collect_events(
    ctx: *mut std::ffi::c_void,
    kind: u32,
    payload: *const std::ffi::c_void,
) {
    let thread = std::thread::current().name().unwrap_or("").to_owned();
    let ev = std::panic::catch_unwind(|| {
        if kind == flash_ffi::FlashEventKind::ResultsStale as u32 {
            return Some(Ev::Stale {
                payload_null: payload.is_null(),
                thread: thread.clone(),
            });
        }
        if kind == flash_ffi::FlashEventKind::PluginsChanged as u32 {
            return Some(Ev::PluginsChanged {
                payload_null: payload.is_null(),
            });
        }
        if payload.is_null() {
            return None;
        }
        if kind == flash_ffi::FlashEventKind::PluginAction as u32 {
            // SAFETY: a borrowed FlashPluginActionEvent, valid until this callback returns; copied
            // here.
            let e = unsafe { &*payload.cast::<flash_ffi::FlashPluginActionEvent>() };
            return Some(Ev::PluginAction {
                struct_size: e.struct_size,
                plugin: flash_str(e.plugin),
                kind: e.action.kind,
                arg: flash_str(e.action.arg),
            });
        }
        if kind == flash_ffi::FlashEventKind::SettingsChanged as u32 {
            // SAFETY: a borrowed FlashStr, valid until this callback returns; copied here.
            let section = flash_str(unsafe { *payload.cast::<FlashStr>() });
            return Some(Ev::Settings {
                section,
                thread: thread.clone(),
            });
        }
        if kind == flash_ffi::FlashEventKind::Error as u32 {
            // SAFETY: a borrowed FlashError, valid until this callback returns; never freed here.
            let e = unsafe { &*payload.cast::<FlashError>() };
            return Some(Ev::Error {
                kind: e.kind,
                message: flash_str(e.message),
                details: flash_str(e.details),
            });
        }
        if kind != flash_ffi::FlashEventKind::Results as u32 {
            return None;
        }
        // SAFETY: a RESULTS payload is a live block whose ownership moved to us.
        let v = unsafe { view(payload.cast::<FlashResultHeader>()) };
        Some(Ev::Results {
            query_no: v.header.query_no,
            block_no: v.header.block_no,
            titles: v
                .records
                .iter()
                .map(|r| v.text(r.title).to_owned())
                .collect(),
            matches: v.records.iter().map(|r| v.matches(r.matches)).collect(),
            kinds: v.records.iter().map(|r| r.kind).collect(),
            plugins: v.records.iter().map(|r| r.plugin).collect(),
            icons: v
                .records
                .iter()
                .map(|r| v.text(r.icon_key).to_owned())
                .collect(),
            thread: thread.clone(),
        })
    })
    .ok()
    .flatten();
    // Only a RESULTS payload is owned; settings and error payloads are borrowed.
    if kind == flash_ffi::FlashEventKind::Results as u32 && !payload.is_null() {
        // SAFETY: we own the block and free it once.
        unsafe { flash_ffi::flash_results_free(payload.cast_mut().cast()) };
    }
    // SAFETY: ctx is the boxed Events the test keeps alive until the core is freed.
    let events = unsafe { &*ctx.cast::<Events>() };
    if let (Some(ev), Ok(tx)) = (ev, events.tx.lock()) {
        let _ = tx.send(ev);
    }
}

/// A core at `dir` whose events land in the returned receiver. Free the core before dropping the box.
pub fn events_core_at(dir: &Path) -> (*mut FlashCore, Box<Events>, Receiver<Ev>) {
    let (tx, rx) = std::sync::mpsc::channel();
    let events = Box::new(Events { tx: Mutex::new(tx) });
    let core = new_core(
        dir.to_str().unwrap(),
        Some(collect_events),
        (&raw const *events).cast_mut().cast(),
    );
    (core, events, rx)
}

/// A core in a fresh temp dir whose events land in the returned receiver.
pub fn events_core(name: &str) -> (*mut FlashCore, Box<Events>, Receiver<Ev>) {
    events_core_at(&temp_dir(name))
}

/// Context for tests that call back into the core from the event callback.
pub struct CallbackProbe {
    pub core: AtomicPtr<FlashCore>,
    pub statuses: Mutex<Vec<FlashStatus>>,
    claimed: AtomicBool,
}

impl CallbackProbe {
    #[expect(
        clippy::unnecessary_box_returns,
        reason = "stable heap address passed as C callback ctx"
    )]
    pub fn new() -> Box<CallbackProbe> {
        Box::new(CallbackProbe {
            core: AtomicPtr::new(ptr::null_mut()),
            statuses: Mutex::new(Vec::new()),
            claimed: AtomicBool::new(false),
        })
    }

    /// Returns true for exactly one caller. Callbacks run on more than one core thread (the test
    /// event has its own), so checking `statuses` and pushing later lets two callbacks both act.
    pub fn claim(&self) -> bool {
        !self.claimed.swap(true, Ordering::SeqCst)
    }
}

/// Context for tests that race an export from the event callback against `flash_core_free`.
pub struct FreeProbe<T> {
    pub core: AtomicPtr<FlashCore>,
    pub freeing: AtomicBool,
    pub observed: Mutex<T>,
}

impl<T> FreeProbe<T> {
    pub fn new(initial: T) -> Box<FreeProbe<T>> {
        Box::new(FreeProbe {
            core: AtomicPtr::new(ptr::null_mut()),
            freeing: AtomicBool::new(false),
            observed: Mutex::new(initial),
        })
    }

    /// Waits up to [`WAIT`] for the test thread to signal that `flash_core_free` is about to start.
    pub fn wait_until_freeing(&self) {
        let deadline = Instant::now() + WAIT;
        while !self.freeing.load(Ordering::SeqCst) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

/// Retries `call` until it returns `FlashStatus::Cancelled` or [`WAIT`] expires, replacing fixed
/// sleeps after `freeing` is set.
pub fn wait_until_cancelled(mut call: impl FnMut() -> FlashStatus) -> FlashStatus {
    let deadline = Instant::now() + WAIT;
    loop {
        let s = call();
        if s == FlashStatus::Cancelled || Instant::now() >= deadline {
            return s;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// An app record whose strings the test owns.
#[derive(Clone)]
pub struct OwnedApp {
    pub id: String,
    pub name: String,
    pub alts: Vec<String>,
    pub launch: String,
    pub icon: String,
}

pub fn owned_app(id: &str, name: &str) -> OwnedApp {
    OwnedApp {
        id: id.to_owned(),
        name: name.to_owned(),
        alts: Vec::new(),
        launch: format!("/Applications/{name}.app"),
        icon: format!("icon:{id}"),
    }
}

/// The C records for `apps`; the alt arrays live in the second value, keep both alive.
pub fn records(apps: &[OwnedApp]) -> (Vec<flash_ffi::FlashAppRecord>, Vec<Vec<FlashStr>>) {
    let alts: Vec<Vec<FlashStr>> = apps
        .iter()
        .map(|a| a.alts.iter().map(|s| fs(s)).collect())
        .collect();
    let recs = apps
        .iter()
        .zip(&alts)
        .map(|(a, alt)| flash_ffi::FlashAppRecord {
            stable_id: fs(&a.id),
            name: fs(&a.name),
            alt_names: if alt.is_empty() {
                ptr::null()
            } else {
                alt.as_ptr()
            },
            alt_count: alt.len(),
            launch: fs(&a.launch),
            icon_key: fs(&a.icon),
            modified_ms: 7,
        })
        .collect();
    (recs, alts)
}

/// `records` as second-version records whose reveal path is the launch path, as the Mac app
/// sends every app; keep the alt arrays alive with them.
pub fn records_v2(apps: &[OwnedApp]) -> (Vec<flash_ffi::FlashAppRecordV2>, Vec<Vec<FlashStr>>) {
    let (recs, alts) = records(apps);
    let v2 = recs
        .into_iter()
        .zip(apps)
        .map(|(v1, a)| flash_ffi::FlashAppRecordV2 {
            v1,
            reveal_path: fs(&a.launch),
        })
        .collect();
    (v2, alts)
}

/// `flash_apps_sync` over pre-built `FlashAppRecordV2` records.
pub fn sync_records_v2(
    core: *const FlashCore,
    recs: &[flash_ffi::FlashAppRecordV2],
) -> (FlashStatus, u32) {
    let mut err = ptr::null_mut();
    // SAFETY: live core; records and their strings outlive the call, and each record starts with
    // the `FlashAppRecord` the signature names.
    let s = unsafe {
        flash_ffi::flash_apps_sync(
            core,
            recs.as_ptr().cast(),
            recs.len(),
            size_of::<flash_ffi::FlashAppRecordV2>(),
            &raw mut err,
        )
    };
    status(s, err)
}

/// `flash_apps_sync` with the second-version stride, every app revealing its launch path; returns
/// the status and error kind.
pub fn sync(core: *const FlashCore, apps: &[OwnedApp]) -> (FlashStatus, u32) {
    let (recs, _alts) = records_v2(apps);
    sync_records_v2(core, &recs)
}

/// `flash_search`; Ok(query number) or the failing status.
pub fn search_req(
    core: *const FlashCore,
    req: &flash_ffi::FlashSearchRequest,
) -> Result<u64, FlashStatus> {
    let mut no = 0_u64;
    let mut err = ptr::null_mut();
    // SAFETY: live core; the request and its text outlive the call.
    let status = unsafe { flash_ffi::flash_search(core, req, &raw mut no, &raw mut err) };
    take_error(err);
    if status == FlashStatus::Ok {
        Ok(no)
    } else {
        Err(status)
    }
}

pub fn search(core: *const FlashCore, text: &str) -> Result<u64, FlashStatus> {
    search_req(core, &request(text))
}

/// Waits up to [`WAIT`] for an event matching `pred`, skipping others.
pub fn wait_event(rx: &Receiver<Ev>, what: &str, pred: impl Fn(&Ev) -> bool) -> Ev {
    let deadline = Instant::now() + WAIT;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match rx.recv_timeout(left) {
            Ok(ev) if pred(&ev) => return ev,
            Ok(_) => {}
            Err(e) => panic!("no {what}: {e}"),
        }
    }
}

/// Waits up to [`WAIT`] for the results of `query_no`, skipping other events.
pub fn wait_results(rx: &Receiver<Ev>, query_no: u64) -> Ev {
    // Static label so the happy path allocates nothing inside allocation-counting windows.
    wait_event(
        rx,
        "results for query",
        |ev| matches!(ev, Ev::Results { query_no: n, .. } if *n == query_no),
    )
}

/// Waits up to [`WAIT`] for a stale event and returns it.
pub fn wait_stale(rx: &Receiver<Ev>) -> Ev {
    wait_event(rx, "stale event", |ev| matches!(ev, Ev::Stale { .. }))
}

pub fn titles(ev: &Ev) -> Vec<String> {
    match ev {
        Ev::Results { titles, .. } => titles.clone(),
        Ev::Stale { .. }
        | Ev::Settings { .. }
        | Ev::Error { .. }
        | Ev::PluginAction { .. }
        | Ev::PluginsChanged { .. } => Vec::new(),
    }
}

/// The block number of a results event, which `flash_activate` takes back; 0 otherwise.
pub fn block_no(ev: &Ev) -> u64 {
    match ev {
        Ev::Results { block_no, .. } => *block_no,
        Ev::Stale { .. }
        | Ev::Settings { .. }
        | Ev::Error { .. }
        | Ev::PluginAction { .. }
        | Ev::PluginsChanged { .. } => 0,
    }
}

/// Calls `flash_activate` and returns `(action_kind, arg)`, freeing `arg`.
pub fn activate(
    core: *const FlashCore,
    query_no: u64,
    block_no: u64,
    row: u32,
    pick: FlashPick,
) -> (u32, String) {
    let mut action = empty_action();
    let mut err = ptr::null_mut();
    // SAFETY: live core; locals are valid for writes.
    let s = unsafe {
        flash_activate(
            core,
            query_no,
            block_no,
            row,
            pick as u32,
            &raw mut action,
            &raw mut err,
        )
    };
    assert_eq!(s, FlashStatus::Ok, "{}", take_error(err).1);
    let arg = flash_str(action.arg);
    // SAFETY: app-owned string from `flash_activate`, freed once here.
    unsafe { flash_string_free(action.arg) };
    (action.kind, arg)
}

/// Builds a minimal `FlashClipItem` for `kind` and `text`; callers edit extra fields as needed.
pub fn clip_item(kind: FlashClipKind, text: &str) -> FlashClipItem {
    let empty_bytes = FlashBytes {
        ptr: ptr::null(),
        len: 0,
    };
    FlashClipItem {
        struct_size: u32::try_from(size_of::<FlashClipItem>()).unwrap(),
        kind: kind as u32,
        text: if text.is_empty() {
            empty_str()
        } else {
            fs(text)
        },
        html: empty_bytes,
        rtf: empty_bytes,
        png: empty_bytes,
        paths: ptr::null(),
        path_count: 0,
        source_app: empty_str(),
    }
}

/// Calls `flash_core_flush` with [`FLUSH_TIMEOUT_MS`], panicking on failure.
pub fn flush(core: *const FlashCore) {
    let mut err = ptr::null_mut();
    // SAFETY: live core; `err` is a valid local.
    let s = unsafe { flash_core_flush(core, FLUSH_TIMEOUT_MS, &raw mut err) };
    assert_eq!(s, FlashStatus::Ok, "{}", take_error(err).1);
}

/// Calls `flash_setting_set`; returns `Ok(())` or `Err(error_kind)`.
pub fn setting_set(core: *const FlashCore, key: &str, value: &str) -> Result<(), u32> {
    let mut err = ptr::null_mut();
    // SAFETY: live core; `key` and `value` outlive the call.
    let s = unsafe {
        flash_setting_set(
            core,
            key.as_ptr(),
            key.len(),
            value.as_ptr(),
            value.len(),
            &raw mut err,
        )
    };
    let (kind, _, _) = take_error(err);
    if s == FlashStatus::Ok {
        Ok(())
    } else {
        Err(kind)
    }
}

/// Adds an alias across the bridge; panics on failure.
pub fn add_alias(core: *const FlashCore, item_key: &str, alias: &str) {
    let mut err = ptr::null_mut();
    // SAFETY: live core; strings outlive the call.
    let s = unsafe {
        flash_alias_add(
            core,
            item_key.as_ptr(),
            item_key.len(),
            alias.as_ptr(),
            alias.len(),
            &raw mut err,
        )
    };
    assert_eq!(s, FlashStatus::Ok, "{}", take_error(err).1);
}

/// Adds a snippet through the bridge and returns its id, panicking with the error otherwise.
pub fn snippet_add(core: *const FlashCore, name: &str, keyword: &str, text: &str) -> i64 {
    let mut id = 0;
    let mut err = ptr::null_mut();
    // SAFETY: live core; the strings outlive the call; `id` and `err` are valid locals.
    let s = unsafe {
        flash_ffi::flash_snippet_add(
            core,
            name.as_ptr(),
            name.len(),
            keyword.as_ptr(),
            keyword.len(),
            text.as_ptr(),
            text.len(),
            &raw mut id,
            &raw mut err,
        )
    };
    assert_eq!(s, FlashStatus::Ok, "{}", take_error(err).1);
    id
}

/// One key through `flash_key_typed`; panics on any status but Ok.
pub fn key_typed(core: *const FlashCore, kind: u32, ch: u32) -> flash_ffi::FlashKeyDecision {
    let mut d = flash_ffi::FlashKeyDecision {
        kind: 9,
        erase: 0,
        cursor_back: 0,
        mode: 0,
        text: empty_str(),
    };
    let mut err = ptr::null_mut();
    // SAFETY: live core; `d` and `err` are valid locals.
    let s = unsafe { flash_ffi::flash_key_typed(core, kind, ch, &raw mut d, &raw mut err) };
    assert_eq!(s, FlashStatus::Ok, "{}", take_error(err).1);
    d
}

/// Types `text` as CHAR keys; returns every EXPAND decision with its text copied out.
pub fn type_text(core: *const FlashCore, text: &str) -> Vec<(u32, String, u32)> {
    text.chars()
        .filter_map(|c| {
            let d = key_typed(core, flash_ffi::FlashKeyKind::Char as u32, u32::from(c));
            (d.kind == flash_ffi::FlashDecisionKind::Expand as u32)
                .then(|| (d.erase, flash_str(d.text), d.mode))
        })
        .collect()
}

/// A call's status with the error kind it left (`0` for none), freeing the error.
pub fn status(s: FlashStatus, err: *mut FlashError) -> (FlashStatus, u32) {
    (s, take_error(err).0)
}

/// Adds a quicklink across the bridge: its id, or the failed status with its error kind.
pub fn add_quicklink(
    core: *const FlashCore,
    name: &str,
    url: &str,
) -> Result<i64, (FlashStatus, u32)> {
    let mut id = -1;
    let mut err = ptr::null_mut();
    // SAFETY: a live core; the strings and `id` are valid locals.
    let s = unsafe {
        flash_quicklink_add(
            core,
            name.as_ptr(),
            name.len(),
            url.as_ptr(),
            url.len(),
            &raw mut id,
            &raw mut err,
        )
    };
    if s == FlashStatus::Ok {
        take_error(err);
        Ok(id)
    } else {
        assert_eq!(id, 0, "out_id is reset on failure");
        Err(status(s, err))
    }
}
