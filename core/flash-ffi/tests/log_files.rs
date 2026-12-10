//! No file path, name, root or skip entry reaches the log, even at
//! TRACE, through scan, search, activate, rename and remove. Its own binary, because the log
//! subscriber is one per process.
#![expect(
    clippy::unwrap_used,
    reason = "test binaries fail loudly on bad library output"
)]
#![expect(
    dead_code,
    reason = "each test binary uses only part of the shared helpers"
)]
mod common;

use std::ptr;

use common::{
    Events, block_no, collect_events, flash_str, log_init, log_line, new_core, search_req,
    take_error, temp_dir, wait_for_logs, wait_results,
};
use flash_ffi::{
    FLASH_FILE_BATCH_V1_SIZE, FlashAction, FlashFileBatch, FlashFileChange, FlashFileChangeKind,
    FlashStatus, FlashStr, FlashTextRef, flash_activate, flash_core_flush, flash_core_free,
    flash_files_changed, flash_index_scan, flash_setting_set, flash_string_free,
};

const TRACE: u32 = flash_ffi::FlashLogLevel::Trace as u32;
const WARN: u32 = flash_ffi::FlashLogLevel::Warn as u32;
const CORE: u32 = flash_ffi::FlashLogSource::Core as u32;

fn change(core: *const flash_ffi::FlashCore, kind: FlashFileChangeKind, path: &str, old: &str) {
    let text = format!("{path}{old}");
    let rec = FlashFileChange {
        kind: kind as u8,
        is_dir: 0,
        reserved: 0,
        path: FlashTextRef {
            offset: 0,
            len: u32::try_from(path.len()).unwrap(),
        },
        old_path: FlashTextRef {
            offset: u32::try_from(path.len()).unwrap(),
            len: u32::try_from(old.len()).unwrap(),
        },
    };
    let batch = FlashFileBatch {
        struct_size: FLASH_FILE_BATCH_V1_SIZE,
        record_size: 20,
        records: &raw const rec,
        count: 1,
        text: text.as_ptr(),
        text_len: text.len(),
        cursor: 41,
    };
    let mut skipped = 0;
    let mut err = ptr::null_mut();
    // SAFETY: live core; the batch, its record and text outlive the call.
    let s = unsafe { flash_files_changed(core, &raw const batch, &raw mut skipped, &raw mut err) };
    assert_eq!(s, FlashStatus::Ok, "{}", take_error(err).1);
}

fn flush(core: *const flash_ffi::FlashCore) {
    let mut err = ptr::null_mut();
    // SAFETY: live core.
    let s = unsafe { flash_core_flush(core, 60_000, &raw mut err) };
    assert_eq!(s, FlashStatus::Ok, "{}", take_error(err).1);
}

#[test]
fn file_paths_and_names_never_reach_the_log() {
    let logs = temp_dir("files-log-logs");
    assert_eq!(log_init(logs.to_str().unwrap(), TRACE), FlashStatus::Ok);
    let base = temp_dir("files-log-data");
    let tree = base.join("rootmarker");
    let file = tree.join("dirmarker").join("namemarker-plan.txt");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, b"").unwrap();
    let data = base.join("data");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(
        data.join("config.toml"),
        format!(
            "[files]\nroots = [{:?}]\nskip = [\"skipmarker\"]\n",
            tree.to_str().unwrap()
        ),
    )
    .unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let events = Box::new(Events {
        tx: std::sync::Mutex::new(tx),
    });
    let core = new_core(
        data.to_str().unwrap(),
        Some(collect_events),
        (&raw const *events).cast_mut().cast(),
    );
    let (key, value) = ("core.developer_mode", "true");
    // SAFETY: live core; both strings outlive the call.
    let s = unsafe {
        flash_setting_set(
            core,
            key.as_ptr(),
            key.len(),
            value.as_ptr(),
            value.len(),
            ptr::null_mut(),
        )
    };
    assert_eq!(s, FlashStatus::Ok);
    let mut err = ptr::null_mut();
    // SAFETY: live core.
    let scanned = unsafe { flash_index_scan(core, &raw mut err) };
    assert_eq!(scanned, FlashStatus::Ok);
    flush(core);
    let mut req = common::request("namemarker");
    req.scope = flash_ffi::FlashScope::Files as u32;
    let n = search_req(core, &req).unwrap();
    let ev = wait_results(&rx, n);
    let mut action = FlashAction {
        kind: 0,
        arg: FlashStr {
            ptr: ptr::null(),
            len: 0,
        },
    };
    // SAFETY: live core and a writable action.
    let s = unsafe { flash_activate(core, n, block_no(&ev), 0, 0, &raw mut action, &raw mut err) };
    assert_eq!(s, FlashStatus::Ok, "{}", take_error(err).1);
    assert!(flash_str(action.arg).ends_with("namemarker-plan.txt"));
    // SAFETY: the library allocated the arg for us.
    unsafe { flash_string_free(action.arg) };
    let moved = tree.join("dirmarker").join("namemarker-moved.txt");
    std::fs::rename(&file, &moved).unwrap();
    change(
        core,
        FlashFileChangeKind::Renamed,
        moved.to_str().unwrap(),
        file.to_str().unwrap(),
    );
    std::fs::remove_file(&moved).unwrap();
    change(
        core,
        FlashFileChangeKind::Removed,
        moved.to_str().unwrap(),
        "",
    );
    flush(core);
    // SAFETY: freed once.
    unsafe { flash_core_free(core) };
    log_line(WARN, CORE, "end of the files log probe");
    let text = wait_for_logs(&logs, |t| t.contains("end of the files log probe"));
    assert!(
        text.contains("file scan finished"),
        "scans are logged by count: {text}"
    );
    let lower = text.to_lowercase();
    for marker in [
        "rootmarker",
        "dirmarker",
        "namemarker",
        "skipmarker",
        "plan.txt",
        "moved.txt",
    ] {
        assert!(!lower.contains(marker), "{marker} in the log:\n{text}");
    }
}
