//! C bridge contract tests for `flash_front_app_set` and `flash_file_selection_set`.
use crate::common;

use std::ptr;

use common::{Plain, fs};
use flash_ffi::{
    FLASH_FILE_SELECTION_FLAG_CURRENT_FOLDER, FLASH_FILE_SELECTION_FLAG_DIR,
    FLASH_NOW_PLAYING_MAX_TRACKS, FLASH_TAB_FLAG_CAN_READING_LIST, FLASH_TRACK_FLAG_CAN_FAVORITE,
    FLASH_TRACK_FLAG_PLAYING, FlashFileSelectionRecord, FlashStatus, FlashTabRecord,
    FlashTrackRecord, flash_error_free, flash_file_selection_set, flash_front_app_set,
    flash_front_tab_set, flash_now_playing_set,
};

#[repr(C)]
struct PaddedRecord {
    rec: FlashFileSelectionRecord,
    extra: [u64; 2],
}

#[repr(C)]
struct PaddedTabRecord {
    rec: FlashTabRecord,
    extra: [u64; 2],
}

#[repr(C)]
struct PaddedTrackRecord {
    rec: FlashTrackRecord,
    extra: [u64; 2],
}

fn os_path(name: &str) -> String {
    if cfg!(windows) {
        format!("C:\\work\\{name}")
    } else {
        format!("/work/{name}")
    }
}

#[test]
fn front_app_set_checks_arguments_and_resets_out_err() {
    let plain = Plain::new("ffi-front-app");
    let core = plain.0;

    let mut err = ptr::dangling_mut();
    // SAFETY: NULL app_id with len 0 clears and resets out_err.
    let status = unsafe { flash_front_app_set(core, ptr::null(), 0, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    assert!(err.is_null());

    // NULL app_id with non-zero length is InvalidArgument.
    // SAFETY: invalid pointer/len pair tested against bridge validation.
    let status = unsafe { flash_front_app_set(core, ptr::null(), 4, &raw mut err) };
    assert_eq!(status, FlashStatus::InvalidArgument);
    assert!(!err.is_null());
    // SAFETY: error allocated by bridge.
    unsafe { flash_error_free(err) };

    // NULL core is InvalidArgument.
    err = ptr::null_mut();
    // SAFETY: NULL core tested against bridge validation.
    let status = unsafe { flash_front_app_set(ptr::null(), ptr::null(), 0, &raw mut err) };
    assert_eq!(status, FlashStatus::InvalidArgument);
    assert!(!err.is_null());
    // SAFETY: error allocated by bridge.
    unsafe { flash_error_free(err) };
}

#[test]
fn file_selection_set_checks_stride_and_empty_feed() {
    let plain = Plain::new("ffi-file-selection");
    let core = plain.0;
    let path = os_path("notes.md");
    let rec = FlashFileSelectionRecord {
        path: fs(&path),
        flags: 0,
    };
    let stride = size_of::<FlashFileSelectionRecord>();

    // Short stride is refused.
    let mut err = ptr::null_mut();
    // SAFETY: rec is valid, stride is intentionally too small.
    let status =
        unsafe { flash_file_selection_set(core, &raw const rec, 1, stride - 1, &raw mut err) };
    assert_eq!(status, FlashStatus::InvalidArgument);
    assert!(!err.is_null());
    // SAFETY: error allocated by bridge.
    unsafe { flash_error_free(err) };

    // Valid feed succeeds.
    err = ptr::dangling_mut();
    // SAFETY: rec is valid with exact stride.
    let status = unsafe { flash_file_selection_set(core, &raw const rec, 1, stride, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    assert!(err.is_null());

    // Larger stride (prefix-compatible) succeeds.
    let dir_path = os_path("folder");
    let padded = PaddedRecord {
        rec: FlashFileSelectionRecord {
            path: fs(&dir_path),
            flags: FLASH_FILE_SELECTION_FLAG_DIR | FLASH_FILE_SELECTION_FLAG_CURRENT_FOLDER,
        },
        extra: [0; 2],
    };
    // SAFETY: padded holds 1 properly aligned record with stride sizeof(PaddedRecord) (40).
    let status = unsafe {
        flash_file_selection_set(
            core,
            (&raw const padded).cast::<FlashFileSelectionRecord>(),
            1,
            size_of::<PaddedRecord>(),
            &raw mut err,
        )
    };
    assert_eq!(status, FlashStatus::Ok);
    assert!(err.is_null());

    // Count 0 with NULL pointer clears.
    // SAFETY: count 0 allows NULL records.
    let status = unsafe { flash_file_selection_set(core, ptr::null(), 0, 0, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    assert!(err.is_null());
}

#[test]
fn front_tab_set_checks_stride_validation_and_null_clear() {
    let plain = Plain::new("ffi-front-tab");
    let core = plain.0;
    let title = "Example Page";
    let url = "https://example.com/page";
    let icon = "com.apple.Safari";
    let rec = FlashTabRecord {
        title: fs(title),
        url: fs(url),
        icon_key: fs(icon),
        flags: FLASH_TAB_FLAG_CAN_READING_LIST,
    };
    let stride = size_of::<FlashTabRecord>();

    // Short stride is refused.
    let mut err = ptr::null_mut();
    // SAFETY: rec is valid, stride is intentionally too small.
    let status = unsafe { flash_front_tab_set(core, &raw const rec, stride - 1, &raw mut err) };
    assert_eq!(status, FlashStatus::InvalidArgument);
    assert!(!err.is_null());
    // SAFETY: error allocated by bridge.
    unsafe { flash_error_free(err) };

    // Valid feed succeeds.
    err = ptr::dangling_mut();
    // SAFETY: rec is valid with exact stride.
    let status = unsafe { flash_front_tab_set(core, &raw const rec, stride, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    assert!(err.is_null());

    // Larger stride (prefix-compatible) succeeds.
    let padded = PaddedTabRecord {
        rec: FlashTabRecord {
            title: fs(""),
            url: fs("https://example.com/untitled"),
            icon_key: fs("com.google.Chrome"),
            flags: 0,
        },
        extra: [0; 2],
    };
    // SAFETY: padded holds a properly aligned record with larger stride.
    let status = unsafe {
        flash_front_tab_set(
            core,
            (&raw const padded).cast::<FlashTabRecord>(),
            size_of::<PaddedTabRecord>(),
            &raw mut err,
        )
    };
    assert_eq!(status, FlashStatus::Ok);
    assert!(err.is_null());

    // Empty URL is refused.
    let bad = FlashTabRecord {
        title: fs("No URL"),
        url: fs(""),
        icon_key: fs(""),
        flags: 0,
    };
    err = ptr::null_mut();
    // SAFETY: bad is valid for stride bytes.
    let status = unsafe { flash_front_tab_set(core, &raw const bad, stride, &raw mut err) };
    assert_eq!(status, FlashStatus::InvalidArgument);
    assert!(!err.is_null());
    // SAFETY: error allocated by bridge.
    unsafe { flash_error_free(err) };

    // NULL pointer clears.
    err = ptr::dangling_mut();
    // SAFETY: NULL tab clears.
    let status = unsafe { flash_front_tab_set(core, ptr::null(), 0, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    assert!(err.is_null());
}

#[test]
fn now_playing_set_checks_stride_validation_and_empty_clear() {
    let plain = Plain::new("ffi-now-playing");
    let core = plain.0;
    let rec = FlashTrackRecord {
        token: fs("music"),
        title: fs("Midnight City"),
        artist: fs("M83"),
        album: fs("Hurry Up"),
        app_name: fs("Music"),
        icon_key: fs("com.apple.Music"),
        flags: FLASH_TRACK_FLAG_PLAYING | FLASH_TRACK_FLAG_CAN_FAVORITE,
    };
    let stride = size_of::<FlashTrackRecord>();

    // Short stride is refused.
    let mut err = ptr::null_mut();
    // SAFETY: rec is valid, stride is intentionally too small.
    let status =
        unsafe { flash_now_playing_set(core, &raw const rec, 1, stride - 1, &raw mut err) };
    assert_eq!(status, FlashStatus::InvalidArgument);
    assert!(!err.is_null());
    // SAFETY: error allocated by bridge.
    unsafe { flash_error_free(err) };

    // Valid feed succeeds.
    err = ptr::dangling_mut();
    // SAFETY: rec is valid with exact stride.
    let status = unsafe { flash_now_playing_set(core, &raw const rec, 1, stride, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    assert!(err.is_null());

    // Larger stride (prefix-compatible) succeeds.
    let padded = PaddedTrackRecord {
        rec: FlashTrackRecord {
            token: fs("spotify"),
            title: fs("Bohemian Rhapsody"),
            artist: fs("Queen"),
            album: fs("A Night at the Opera"),
            app_name: fs("Spotify"),
            icon_key: fs("com.spotify.client"),
            flags: 0,
        },
        extra: [0; 2],
    };
    // SAFETY: padded holds a properly aligned record with larger stride.
    let status = unsafe {
        flash_now_playing_set(
            core,
            (&raw const padded).cast::<FlashTrackRecord>(),
            1,
            size_of::<PaddedTrackRecord>(),
            &raw mut err,
        )
    };
    assert_eq!(status, FlashStatus::Ok);
    assert!(err.is_null());

    // Empty app_name is refused.
    let bad = FlashTrackRecord {
        token: fs("music"),
        title: fs("Song"),
        artist: fs(""),
        album: fs(""),
        app_name: fs(""),
        icon_key: fs(""),
        flags: 0,
    };
    err = ptr::null_mut();
    // SAFETY: bad is valid for stride bytes.
    let status = unsafe { flash_now_playing_set(core, &raw const bad, 1, stride, &raw mut err) };
    assert_eq!(status, FlashStatus::InvalidArgument);
    assert!(!err.is_null());
    // SAFETY: error allocated by bridge.
    unsafe { flash_error_free(err) };

    // Count 0 with NULL clears.
    err = ptr::dangling_mut();
    // SAFETY: count 0 allows NULL records.
    let status = unsafe { flash_now_playing_set(core, ptr::null(), 0, 0, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    assert!(err.is_null());
}

#[test]
fn now_playing_set_rejects_bad_pointers_cap_and_long_token() {
    let plain = Plain::new("ffi-now-playing-invalid");
    let core = plain.0;
    let rec = FlashTrackRecord {
        token: fs("music"),
        title: fs("Midnight City"),
        artist: fs("M83"),
        album: fs("Hurry Up"),
        app_name: fs("Music"),
        icon_key: fs("com.apple.Music"),
        flags: FLASH_TRACK_FLAG_PLAYING,
    };
    let stride = size_of::<FlashTrackRecord>();

    let check_invalid = |call: &dyn Fn(*mut *mut flash_ffi::FlashError) -> FlashStatus| {
        let mut err = ptr::dangling_mut();
        let status = call(&raw mut err);
        assert_eq!(status, FlashStatus::InvalidArgument);
        assert!(!err.is_null());
        assert!(!ptr::eq(err, ptr::dangling_mut()));
        // SAFETY: error allocated by bridge.
        unsafe { flash_error_free(err) };
    };

    // NULL core.
    check_invalid(&|out_err| {
        // SAFETY: NULL core tested against bridge validation.
        unsafe { flash_now_playing_set(ptr::null(), ptr::null(), 0, 0, out_err) }
    });

    // NULL records with count > 0.
    check_invalid(&|out_err| {
        // SAFETY: NULL records with non-zero count tested against bridge validation.
        unsafe { flash_now_playing_set(core, ptr::null(), 1, stride, out_err) }
    });

    // More than 16 records (count == 17).
    let over_cap = vec![rec; FLASH_NOW_PLAYING_MAX_TRACKS + 1];
    assert_eq!(over_cap.len(), 17);
    check_invalid(&|out_err| {
        // SAFETY: over_cap has 17 valid records.
        unsafe { flash_now_playing_set(core, over_cap.as_ptr(), over_cap.len(), stride, out_err) }
    });

    // Oversized token (len > 32) rejected before slicing.
    let long_token = "a".repeat(33);
    let bad_token = FlashTrackRecord {
        token: fs(&long_token),
        title: fs("Song"),
        artist: fs(""),
        album: fs(""),
        app_name: fs("Music"),
        icon_key: fs(""),
        flags: 0,
    };
    check_invalid(&|out_err| {
        // SAFETY: bad_token is valid for stride bytes.
        unsafe { flash_now_playing_set(core, &raw const bad_token, 1, stride, out_err) }
    });
}
