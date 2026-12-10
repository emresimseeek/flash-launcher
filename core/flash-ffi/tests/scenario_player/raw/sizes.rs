//! Struct-size, record-size and `FlashConfig` version misuse cases.

use std::mem::offset_of;
use std::ptr;

use flash_ffi::{
    FLASH_FILE_BATCH_V1_SIZE, FLASH_INDEX_STATUS_V1_SIZE, FlashAppRecord, FlashClipItem,
    FlashConfig, FlashCore, FlashFileBatch, FlashFileChange, FlashFileChangeKind, FlashIndexStatus,
    FlashSearchRequest, FlashSettingInfo, FlashStatus,
};

use super::super::bridge::{self, CoreStart, fs};
use super::super::player::{Out, Player};
use super::{
    Case, INVALID, OK, app, batch, calc_title, change, clip_item, drop_err, empty_str, padded,
    request,
};

const FLUSH_MS: u32 = 5_000;

pub(super) fn dummy_config() -> FlashConfig {
    FlashConfig {
        struct_size: u32::try_from(size_of::<FlashConfig>()).unwrap(),
        data_dir: fs(b"x"),
        callback: None,
        ctx: ptr::null_mut(),
        decimal_separator: 0,
        flags: 0,
        box_helper: fs(b""),
        random_key: [0u8; 32],
        host_services: ptr::null(),
        flags2: 0,
    }
}

fn config_v1_size() -> u32 {
    u32::try_from(offset_of!(FlashConfig, decimal_separator)).unwrap()
}

fn config_v2_size() -> u32 {
    u32::try_from(offset_of!(FlashConfig, flags)).unwrap()
}

pub(super) fn struct_sizes(c: &mut Case, core: *mut FlashCore, p: &Player<'_>) {
    let full = u32::try_from(size_of::<FlashSearchRequest>()).unwrap();
    let v1_req = u32::try_from(offset_of!(FlashSearchRequest, plugin)).unwrap();
    // 39 is below the first request's 40 bytes; 40 to 55 is an older app's request and passes.
    for (size, want) in [(v1_req - 1, INVALID), (full + 64, OK)] {
        let buf = padded(&request(b"sa", size), size as usize + 64);
        let mut q = 0;
        let mut e = ptr::null_mut();
        // SAFETY: `buf` holds at least `size` readable bytes.
        let st =
            unsafe { flash_ffi::flash_search(core, buf.as_ptr().cast(), &raw mut q, &raw mut e) };
        drop_err(e);
        c.want(&format!("FlashSearchRequest size {size}"), st, want);
    }
    let full = u32::try_from(size_of::<FlashClipItem>()).unwrap();
    for (size, want) in [(full - 1, INVALID), (full + 64, OK)] {
        let text = format!("padded clip {size}");
        let mut item = clip_item(text.as_bytes());
        item.struct_size = size;
        item.text = fs(text.as_bytes());
        let buf = padded(&item, size_of::<FlashClipItem>() + 64);
        let mut e = ptr::null_mut();
        // SAFETY: `buf` holds at least `size` readable bytes.
        let st =
            unsafe { flash_ffi::flash_clipboard_changed(core, buf.as_ptr().cast(), &raw mut e) };
        drop_err(e);
        c.want(&format!("FlashClipItem size {size}"), st, want);
    }
    let rec = change(FlashFileChangeKind::RescanAll as u8, 0, (0, 0), (0, 0));
    for (size, want) in [
        (FLASH_FILE_BATCH_V1_SIZE - 1, INVALID),
        (FLASH_FILE_BATCH_V1_SIZE + 64, OK),
    ] {
        let mut b = batch(std::slice::from_ref(&rec), b"");
        b.struct_size = size;
        let buf = padded(&b, size_of::<FlashFileBatch>() + 64);
        let mut skipped = 0;
        let mut e = ptr::null_mut();
        // SAFETY: `buf` holds at least `size` readable bytes.
        let st = unsafe {
            flash_ffi::flash_files_changed(core, buf.as_ptr().cast(), &raw mut skipped, &raw mut e)
        };
        drop_err(e);
        c.want(&format!("FlashFileBatch size {size}"), st, want);
    }
    let dir = p
        .scratch_dir()
        .join("config-size")
        .to_string_lossy()
        .into_owned();
    c.check(
        "FlashConfig size 39",
        bridge::core_new(&CoreStart::new(config_v1_size() - 1, dir.as_bytes())),
        INVALID,
    );
    match bridge::core_new(&CoreStart::new(config_v2_size() + 80, dir.as_bytes())) {
        Ok((called, made)) => {
            c.want("FlashConfig size 128", called.status, OK);
            if !made.is_null() {
                bridge::core_free(made);
            }
        }
        Err(e) => c.failures.push(e),
    }
    let mut status = FlashIndexStatus::default();
    let mut e = ptr::null_mut();
    // SAFETY: valid outs.
    let st = unsafe {
        flash_ffi::flash_index_status(
            core,
            &raw mut status,
            FLASH_INDEX_STATUS_V1_SIZE - 1,
            &raw mut e,
        )
    };
    drop_err(e);
    c.want("flash_index_status out_size - 1", st, INVALID);
}

pub(super) fn config_and_core_new(c: &mut Case, p: &Player<'_>) -> Out {
    let base = p.scratch_dir().join("core-new");
    std::fs::create_dir_all(&base).map_err(|e| e.to_string())?;
    let comma = u32::from(b',');
    for (size, sep, want) in [
        (config_v1_size(), comma, "4.5"),
        (config_v1_size() + 1, comma, "4.5"),
        (config_v1_size() + 2, comma, "4.5"),
        (config_v1_size() + 3, comma, "4.5"),
        (config_v1_size() + 4, comma, "4,5"),
    ] {
        let dir = base
            .join(format!("size-{size}"))
            .to_string_lossy()
            .into_owned();
        // The config buffer is always 48 bytes, so bytes 40..44 hold the separator whatever
        // struct_size says; a core that reads it below 44 shows "4,5" here.
        match calc_title(size, &dir, sep) {
            Ok((st, title)) => {
                c.want(&format!("FlashConfig size {size}"), st, OK);
                if title.as_deref() != Some(want) {
                    c.failures.push(format!(
                        "size {size}: \"9/2\" shows {title:?}, expected {want:?}"
                    ));
                }
            }
            Err(e) => c.failures.push(format!("size {size}: {e}")),
        }
    }
    let dir = base.join("sep").to_string_lossy().into_owned();
    c.check(
        "decimal_separator ';'",
        bridge::core_new(&CoreStart {
            separator: u32::from(b';'),
            ..CoreStart::new(config_v2_size(), dir.as_bytes())
        }),
        INVALID,
    );
    c.check(
        "empty data_dir",
        bridge::core_new(&CoreStart::new(config_v2_size(), b"")),
        INVALID,
    );
    let file = base.join("plain-file");
    std::fs::write(&file, b"x").map_err(|e| e.to_string())?;
    c.check(
        "data_dir is a file",
        bridge::core_new(&CoreStart::new(
            config_v2_size(),
            file.to_string_lossy().as_bytes(),
        )),
        FlashStatus::Io,
    );
    // A NULL callback drops events; calls still work.
    let dir = base.join("no-callback").to_string_lossy().into_owned();
    let (called, made) = bridge::core_new(&CoreStart::new(config_v2_size(), dir.as_bytes()))?;
    c.want("NULL callback", called.status, OK);
    if !made.is_null() {
        c.check(
            "search without a callback",
            bridge::search(made, b"sa", 0, 0, 0),
            OK,
        );
        let apps = [app(b"com.x", b"X")];
        c.check(
            "apps_sync without a callback",
            bridge::apps_sync_at(made, &apps, size_of::<FlashAppRecord>()),
            OK,
        );
        c.check(
            "flush without a callback",
            bridge::flush(made, FLUSH_MS),
            OK,
        );
        bridge::core_free(made);
    }
    Ok(())
}

pub(super) fn record_sizes(c: &mut Case, core: *mut FlashCore) {
    let full = size_of::<FlashAppRecord>();
    let one = app(b"com.size", b"Sized");
    let buf = padded(&one, full + 16);
    let sync = |size: usize, recs: *const FlashAppRecord| {
        let mut e = ptr::null_mut();
        // SAFETY: `recs` holds one record of `size` bytes (or fewer bytes are read and refused).
        let st = unsafe { flash_ffi::flash_apps_sync(core, recs, 1, size, &raw mut e) };
        drop_err(e);
        st
    };
    c.want(
        "apps_sync record_size - 1",
        sync(full - 1, &raw const one),
        INVALID,
    );
    c.want(
        "apps_sync record_size + 16",
        sync(full + 16, buf.as_ptr().cast()),
        OK,
    );
    let changed = |size: usize, recs: *const FlashAppRecord| {
        let mut e = ptr::null_mut();
        // SAFETY: as above.
        let st = unsafe {
            flash_ffi::flash_apps_changed(core, recs, 1, size, ptr::null(), 0, &raw mut e)
        };
        drop_err(e);
        st
    };
    c.want(
        "apps_changed record_size - 1",
        changed(full - 1, &raw const one),
        INVALID,
    );
    c.want(
        "apps_changed record_size + 16",
        changed(full + 16, buf.as_ptr().cast()),
        OK,
    );
    let rec = change(FlashFileChangeKind::RescanAll as u8, 0, (0, 0), (0, 0));
    let mut b = batch(std::slice::from_ref(&rec), b"");
    b.record_size = u32::try_from(size_of::<FlashFileChange>() - 1).unwrap();
    c.check(
        "FlashFileBatch record_size - 1",
        bridge::files_changed(core, &b),
        INVALID,
    );
    let wide_size = size_of::<FlashFileChange>() + 8;
    let wide = padded(&rec, wide_size);
    let mut b = batch(&[], b"");
    b.records = wide.as_ptr().cast();
    b.count = 1;
    b.record_size = u32::try_from(wide_size).unwrap();
    c.check(
        "FlashFileBatch record_size + 8",
        bridge::files_changed(core, &b),
        OK,
    );
    let mut info = FlashSettingInfo {
        key: empty_str(),
        kind: 0,
        default_value: empty_str(),
        doc: empty_str(),
    };
    let mut e = ptr::null_mut();
    // SAFETY: valid outs.
    let st = unsafe {
        flash_ffi::flash_setting_describe(
            core,
            0,
            &raw mut info,
            size_of::<FlashSettingInfo>() - 1,
            &raw mut e,
        )
    };
    drop_err(e);
    c.want("setting_describe info_size - 1", st, INVALID);
}
