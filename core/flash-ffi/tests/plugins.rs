//! Installed local plugins through the C ABI: the four exports, the plugin list block, the
//! 40- and 56-byte search requests, and one real TypeScript plugin end to end on Node.
#![expect(
    clippy::unwrap_used,
    reason = "test binaries fail loudly on bad library output"
)]
use crate::common;

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use common::{Ev, events_core, fs, new_core, take_error, temp_dir};
use flash_ffi::{
    FlashActionKind, FlashCore, FlashListHeader, FlashListKind, FlashPluginState, FlashScope,
    FlashSearchRequest, FlashStatus, FlashStr, FlashTextRef, flash_core_free, flash_list_free,
    flash_plugin_install, flash_plugin_list, flash_plugin_remove, flash_plugin_set_enabled,
    flash_search, flash_test_fire_event,
};

const SENTINEL: usize = 0xAAAA_AAAA_AAAA_AAAA;

fn install(core: *const FlashCore, folder: &str) -> (FlashStatus, u32, String) {
    let mut err = ptr::null_mut();
    // SAFETY: a live core; `folder` outlives the call.
    let s = unsafe { flash_plugin_install(core, folder.as_ptr(), folder.len(), &raw mut err) };
    let (kind, message, _) = take_error(err);
    (s, kind, message)
}

fn by_id(
    core: *const FlashCore,
    id: &str,
    call: unsafe extern "C" fn(
        *const FlashCore,
        *const u8,
        usize,
        *mut *mut flash_ffi::FlashError,
    ) -> FlashStatus,
) -> FlashStatus {
    let mut err = ptr::null_mut();
    // SAFETY: a live core; `id` outlives the call.
    let s = unsafe { call(core, id.as_ptr(), id.len(), &raw mut err) };
    let _ = take_error(err);
    s
}

fn set_enabled(core: *const FlashCore, id: &str, enabled: u32) -> FlashStatus {
    let mut err = ptr::null_mut();
    // SAFETY: a live core; `id` outlives the call.
    let s = unsafe { flash_plugin_set_enabled(core, id.as_ptr(), id.len(), enabled, &raw mut err) };
    let _ = take_error(err);
    s
}

fn list_raw(core: *const FlashCore) -> (FlashStatus, *mut FlashListHeader) {
    let mut list = SENTINEL as *mut FlashListHeader;
    let mut err = ptr::null_mut();
    // SAFETY: valid locals; the core is NULL or live.
    let s = unsafe { flash_plugin_list(core, &raw mut list, &raw mut err) };
    let _ = take_error(err);
    (s, list)
}

/// `(state, flags, id, name, keyword, folder, detail)` per record; frees the block.
fn list(core: *const FlashCore) -> Vec<(u32, u32, String, String, String, String, String)> {
    let (s, block) = list_raw(core);
    assert_eq!(s, FlashStatus::Ok);
    // SAFETY: a live list block, read in place and freed once below.
    let out = unsafe {
        let h = *block;
        assert_eq!(h.list_kind, FlashListKind::Plugins as u32);
        assert_eq!(h.record_size, 88);
        let base = block.cast::<u8>().cast_const();
        let text = |r: FlashTextRef| {
            let bytes = std::slice::from_raw_parts(
                base.add((h.text_offset + r.offset) as usize),
                r.len as usize,
            );
            String::from_utf8(bytes.to_vec()).unwrap()
        };
        (0..h.item_count as usize)
            .map(|i| {
                let rec = base
                    .add(24 + h.record_size as usize * i)
                    .cast::<flash_ffi::FlashPluginRecord>()
                    .read_unaligned();
                (
                    rec.state,
                    rec.flags,
                    text(rec.id),
                    text(rec.name),
                    text(rec.keyword),
                    text(rec.folder),
                    text(rec.detail),
                )
            })
            .collect()
    };
    // SAFETY: freed once.
    unsafe { flash_list_free(block) };
    out
}

fn plugin_folder(root: &Path, name: &str, manifest: &str) -> PathBuf {
    let folder = root.join(name);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("plugin.json"), manifest).unwrap();
    std::fs::write(folder.join("main.mts"), "export default {};\n").unwrap();
    folder
}

fn manifest(id: &str, keyword: &str) -> String {
    format!(
        r#"{{"id":"{id}","name":"Echo","version":"1.0.0","description":"Echoes","api":"1.0","keyword":"{keyword}","runtime":"node","main":"main.mts"}}"#
    )
}

fn free(core: *mut FlashCore, events: Box<common::Events>) {
    // SAFETY: freed once, before the callback context.
    unsafe { flash_core_free(core) };
    drop(events);
}

#[test]
fn install_lists_the_plugin_and_fires_plugins_changed() {
    let (core, events, rx) = events_core("ffi-plugins-install");
    assert_eq!(list(core), Vec::new());
    let root = temp_dir("ffi-plugins-install-folders");
    let folder = plugin_folder(&root, "echo", &manifest("me/echo", "echo"));
    let folder = folder.to_str().unwrap();
    assert_eq!(install(core, folder).0, FlashStatus::Ok);
    let got = list(core);
    assert_eq!(
        got,
        [(
            FlashPluginState::Ready as u32,
            0,
            "me/echo".to_owned(),
            "Echo".to_owned(),
            "echo".to_owned(),
            folder.to_owned(),
            String::new()
        )]
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(Ev::PluginsChanged { payload_null }) => {
                assert!(payload_null);
                break;
            }
            Ok(_) => {}
            Err(e) => panic!("no PLUGINS_CHANGED: {e}"),
        }
    }
    assert_eq!(set_enabled(core, "me/echo", 0), FlashStatus::Ok);
    assert_eq!(list(core)[0].0, FlashPluginState::Off as u32);
    assert_eq!(list(core)[0].6, "Turned off");
    assert_eq!(
        set_enabled(core, "me/echo", 2),
        FlashStatus::InvalidArgument
    );
    assert_eq!(set_enabled(core, "me/none", 1), FlashStatus::NotFound);
    assert_eq!(by_id(core, "me/echo", flash_plugin_remove), FlashStatus::Ok);
    assert_eq!(list(core), Vec::new());
    assert_eq!(
        by_id(core, "me/echo", flash_plugin_remove),
        FlashStatus::NotFound
    );
    free(core, events);
}

#[test]
fn install_errors_name_the_field_never_the_path() {
    let (core, events, _rx) = events_core("ffi-plugins-errors");
    let root = temp_dir("ffi-plugins-errors-folders");
    let empty = root.join("empty");
    std::fs::create_dir_all(&empty).unwrap();
    assert_eq!(
        install(core, empty.to_str().unwrap()).0,
        FlashStatus::NotFound
    );
    let bad = plugin_folder(&root, "bad", &manifest("Not An Id", "x"));
    let (s, _, message) = install(core, bad.to_str().unwrap());
    assert_eq!(s, FlashStatus::InvalidArgument);
    assert!(message.contains("id"), "{message}");
    assert!(!message.contains(bad.to_str().unwrap()), "{message}");
    assert_eq!(install(core, "relative").0, FlashStatus::InvalidArgument);
    let mut err = ptr::null_mut();
    // SAFETY: a NULL pointer with a length, on purpose.
    let s = unsafe { flash_plugin_install(core, ptr::null(), 3, &raw mut err) };
    assert_eq!((s, take_error(err).0), (FlashStatus::InvalidArgument, 1));
    free(core, events);
}

#[test]
fn null_arguments_are_refused_and_the_list_out_is_reset() {
    let (s, list) = list_raw(ptr::null());
    assert_eq!(s, FlashStatus::InvalidArgument);
    assert!(list.is_null(), "out_list reset");
    let (core, events, _rx) = events_core("ffi-plugins-null");
    let mut err = ptr::null_mut();
    // SAFETY: a NULL out on purpose.
    let s = unsafe { flash_plugin_list(core, ptr::null_mut(), &raw mut err) };
    assert_eq!((s, take_error(err).0), (FlashStatus::InvalidArgument, 1));
    assert_eq!(
        by_id(ptr::null(), "me/x", flash_plugin_remove),
        FlashStatus::InvalidArgument
    );
    assert_eq!(
        set_enabled(ptr::null(), "me/x", 1),
        FlashStatus::InvalidArgument
    );
    free(core, events);
}

fn search_sized(
    core: *const FlashCore,
    size: u32,
    scope: FlashScope,
    plugin: &str,
) -> (FlashStatus, u64) {
    let req = FlashSearchRequest {
        struct_size: size,
        text: fs("x"),
        scope: scope as u32,
        limit: 0,
        offset: 0,
        plugin: fs(plugin),
        clip_kinds: 0,
        reserved: 0,
        tag: FlashStr {
            ptr: std::ptr::null(),
            len: 0,
        },
        filter: FlashStr {
            ptr: std::ptr::null(),
            len: 0,
        },
        cursor: FlashStr {
            ptr: std::ptr::null(),
            len: 0,
        },
    };
    let mut q = SENTINEL as u64;
    let mut err = ptr::null_mut();
    // SAFETY: `req` is 56 readable bytes, more than any size passed here.
    let s = unsafe { flash_search(core, &raw const req, &raw mut q, &raw mut err) };
    let _ = take_error(err);
    (s, q)
}

#[test]
fn a_request_of_40_to_55_bytes_is_read_without_plugin_and_56_reads_it() {
    let (core, events, _rx) = events_core("ffi-plugins-request");
    assert_eq!(
        search_sized(core, 40, FlashScope::Root, "").0,
        FlashStatus::Ok
    );
    assert_eq!(
        search_sized(core, 48, FlashScope::Root, "ignored").0,
        FlashStatus::Ok
    );
    let (s, q) = search_sized(core, 48, FlashScope::Plugin, "me/echo");
    assert_eq!((s, q), (FlashStatus::InvalidArgument, 0));
    assert_eq!(
        search_sized(core, 56, FlashScope::Plugin, "").0,
        FlashStatus::InvalidArgument
    );
    assert_eq!(
        search_sized(core, 56, FlashScope::Plugin, "me/none").0,
        FlashStatus::Ok
    );
    assert_eq!(
        search_sized(core, 39, FlashScope::Root, "").0,
        FlashStatus::InvalidArgument
    );
    free(core, events);
}

struct FreeProbe {
    core: AtomicPtr<FlashCore>,
    freeing: AtomicBool,
    statuses: Mutex<Vec<FlashStatus>>,
}

unsafe extern "C" fn plugins_while_freed(ctx: *mut c_void, kind: u32, payload: *const c_void) {
    // SAFETY: the test keeps the probe alive until the core is freed.
    let probe = unsafe { &*ctx.cast::<FreeProbe>() };
    if kind != flash_ffi::FlashEventKind::Results as u32 || payload.is_null() {
        return;
    }
    // SAFETY: a RESULTS payload is owned by the callback and freed once.
    unsafe {
        flash_ffi::flash_results_free(payload.cast::<flash_ffi::FlashResultHeader>().cast_mut());
    };
    if !probe.statuses.lock().unwrap().is_empty() {
        return;
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    while !probe.freeing.load(Ordering::SeqCst) && Instant::now() < deadline {
        std::thread::yield_now();
    }
    // Free sets its closing flag before it joins this thread; wait until calls are refused.
    let core = probe.core.load(Ordering::SeqCst).cast_const();
    while list_raw(core).0 != FlashStatus::Cancelled && Instant::now() < deadline {
        std::thread::yield_now();
    }
    let (s, out) = list_raw(core);
    assert!(out.is_null(), "out_list not reset");
    let mut statuses = vec![s];
    statuses.push(install(core, "/x").0);
    statuses.push(by_id(core, "me/x", flash_plugin_remove));
    statuses.push(set_enabled(core, "me/x", 1));
    *probe.statuses.lock().unwrap() = statuses;
}

#[test]
fn every_plugin_call_after_free_started_is_cancelled() {
    let probe = FreeProbe {
        core: AtomicPtr::new(ptr::null_mut()),
        freeing: AtomicBool::new(false),
        statuses: Mutex::new(Vec::new()),
    };
    let core = new_core(
        temp_dir("ffi-plugins-cancelled").to_str().unwrap(),
        Some(plugins_while_freed),
        (&raw const probe).cast_mut().cast(),
    );
    probe.core.store(core, Ordering::SeqCst);
    // SAFETY: live core.
    let fired = unsafe { flash_test_fire_event(core, ptr::null_mut()) };
    assert_eq!(fired, FlashStatus::Ok);
    probe.freeing.store(true, Ordering::SeqCst);
    // SAFETY: freed once; the callback calls the exports while this waits for it.
    unsafe { flash_core_free(core) };
    assert_eq!(*probe.statuses.lock().unwrap(), [FlashStatus::Cancelled; 4]);
}

/// The absolute Node.js the gate resolved; a missing or relative one fails the test.
fn flash_node() -> String {
    let node = std::env::var("FLASH_NODE").unwrap_or_default();
    assert!(
        Path::new(&node).is_absolute(),
        "FLASH_NODE must be an absolute Node.js 24.12 or newer: {node:?}"
    );
    node
}

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            if entry.file_name() != "node_modules" {
                copy_tree(&entry.path(), &target);
            }
        } else {
            std::fs::copy(entry.path(), &target).unwrap();
        }
    }
}

/// A copy of `tests/fixtures/plugins/uuid` whose main also writes its pid into its working directory.
fn uuid_copy(name: &str) -> PathBuf {
    let shipped = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/plugins/uuid");
    let copy = temp_dir(name).join("uuid");
    copy_tree(&shipped, &copy);
    let main = copy.join("main.ts");
    let mut text = std::fs::read_to_string(&main).unwrap();
    text.push_str(
        "\nimport { writeFileSync } from \"node:fs\";\nwriteFileSync(\"pid\", String(process.pid));\n",
    );
    std::fs::write(&main, text).unwrap();
    copy
}

fn wait_stale(rx: &Receiver<Ev>) {
    common::wait_stale(rx);
}

fn search_plugin(core: *const FlashCore, rx: &Receiver<Ev>, plugin: &str) -> (u64, Ev) {
    let (s, q) = {
        let req = FlashSearchRequest {
            struct_size: 56,
            text: fs(""),
            scope: FlashScope::Plugin as u32,
            limit: 0,
            offset: 0,
            plugin: fs(plugin),
            clip_kinds: 0,
            reserved: 0,
            tag: FlashStr {
                ptr: std::ptr::null(),
                len: 0,
            },
            filter: FlashStr {
                ptr: std::ptr::null(),
                len: 0,
            },
            cursor: FlashStr {
                ptr: std::ptr::null(),
                len: 0,
            },
        };
        let mut q = 0;
        let mut err = ptr::null_mut();
        // SAFETY: a valid 56-byte request.
        let s = unsafe { flash_search(core, &raw const req, &raw mut q, &raw mut err) };
        let _ = take_error(err);
        (s, q)
    };
    assert_eq!(s, FlashStatus::Ok);
    (q, common::wait_results(rx, q))
}

#[cfg(unix)]
fn pid_gone(pid: i32) {
    unsafe extern "C" {
        fn kill(pid: i32, sig: i32) -> i32;
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        // SAFETY: signal 0 only checks that the process exists.
        let alive = unsafe { kill(pid, 0) } == 0
            || std::io::Error::last_os_error().raw_os_error() != Some(3);
        if !alive {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "plugin process {pid} outlived free"
        );
        std::thread::yield_now();
    }
}

#[test]
fn node_the_uuid_plugin_answers_its_scope_and_copies_a_uuid() {
    let node = flash_node();
    let (core, events, rx) = events_core("ffi-plugins-uuid");
    let value = format!("{node:?}");
    let key = "plugins.node";
    let mut err = ptr::null_mut();
    // SAFETY: a live core; the key and value outlive the call.
    let s = unsafe {
        flash_ffi::flash_setting_set(
            core,
            key.as_ptr(),
            key.len(),
            value.as_ptr(),
            value.len(),
            &raw mut err,
        )
    };
    assert_eq!((s, take_error(err).0), (FlashStatus::Ok, 0));
    let folder = uuid_copy("ffi-plugins-uuid-folder");
    assert_eq!(install(core, folder.to_str().unwrap()).0, FlashStatus::Ok);
    let (_, first) = search_plugin(core, &rx, "flash/uuid");
    assert!(
        common::titles(&first).is_empty(),
        "the plugin had not answered yet"
    );
    wait_stale(&rx);
    let (q, block) = search_plugin(core, &rx, "flash/uuid");
    assert_eq!(common::titles(&block), ["New UUID", "New ULID-style id"]);
    let mut action = flash_ffi::FlashAction {
        kind: 0,
        arg: FlashStr {
            ptr: ptr::null(),
            len: 0,
        },
    };
    let mut err = ptr::null_mut();
    // SAFETY: a delivered block and valid locals.
    let s = unsafe {
        flash_ffi::flash_activate(
            core,
            q,
            common::block_no(&block),
            0,
            0,
            &raw mut action,
            &raw mut err,
        )
    };
    assert_eq!((s, take_error(err).0), (FlashStatus::Ok, 0));
    assert_eq!(action.kind, FlashActionKind::CopyText as u32);
    let uuid = common::flash_str(action.arg);
    // SAFETY: the arg is owned by the caller and freed once.
    unsafe { flash_ffi::flash_string_free(action.arg) };
    let shape: Vec<usize> = uuid.split('-').map(str::len).collect();
    assert_eq!(shape, [8, 4, 4, 4, 12], "{uuid}");
    let pid_file = common::temp_path("ffi-plugins-uuid")
        .join("plugins")
        .join("data")
        .join("flash_uuid")
        .join("pid");
    let pid: i32 = std::fs::read_to_string(pid_file)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    free(core, events);
    #[cfg(unix)]
    pid_gone(pid);
    #[cfg(not(unix))]
    let _ = pid;
}
