//! `flash_apps_sync` and `flash_apps_changed` through the C ABI.
#![expect(
    clippy::unwrap_used,
    reason = "test binaries fail loudly on bad library output"
)]
use crate::common;

use std::ptr;

use common::{events_core, fs, owned_app, records, search, sync, take_error, wait_results};
use flash_ffi::{
    FlashAppRecord, FlashCore, FlashStatus, FlashStr, flash_apps_changed, flash_apps_sync,
    flash_core_free,
};

const STRIDE: usize = size_of::<FlashAppRecord>();

fn app_titles(
    core: *const FlashCore,
    rx: &std::sync::mpsc::Receiver<common::Ev>,
    query: &str,
) -> Vec<String> {
    let n = search(core, query).unwrap();
    // Only the app rows: these tests are about the app set, and a short query also finds commands.
    match wait_results(rx, n) {
        common::Ev::Results { titles, kinds, .. } => titles
            .into_iter()
            .zip(kinds)
            .filter(|(_, kind)| *kind == flash_ffi::FlashRecordKind::App as u16)
            .map(|(title, _)| title)
            .collect(),
        other => panic!("not a result block: {other:?}"),
    }
}

fn raw_sync(core: *const FlashCore, recs: &[FlashAppRecord], stride: usize) -> FlashStatus {
    let mut err = ptr::null_mut();
    // SAFETY: live core; the records and their strings outlive the call.
    let status = unsafe { flash_apps_sync(core, recs.as_ptr(), recs.len(), stride, &raw mut err) };
    take_error(err);
    status
}

#[test]
fn bad_records_are_invalid_and_keep_the_old_set() {
    let (core, events, rx) = events_core("apps-bad");
    assert_eq!(sync(core, &[owned_app("s", "Safari")]).0, FlashStatus::Ok);

    let apps_kept = [owned_app("k", "Slack")];
    let (recs, _alts) = records(&apps_kept);
    assert_eq!(
        raw_sync(core, &recs, STRIDE - 1),
        FlashStatus::InvalidArgument
    );

    let apps_kept = [owned_app("k", "Slack")];
    let (mut recs, _alts) = records(&apps_kept);
    recs[0].alt_count = 1;
    recs[0].alt_names = ptr::null();
    assert_eq!(raw_sync(core, &recs, STRIDE), FlashStatus::InvalidArgument);

    let bad = [b'S', 0xff];
    let apps_kept = [owned_app("k", "Slack")];
    let (mut recs, _alts) = records(&apps_kept);
    recs[0].name = FlashStr {
        ptr: bad.as_ptr(),
        len: 2,
    };
    assert_eq!(raw_sync(core, &recs, STRIDE), FlashStatus::InvalidArgument);

    // A repeated id keeps its first record
    // and the call applies, so the old set is synced again here to keep it.
    let (status, kind) = sync(core, &[owned_app("s", "Safari"), owned_app("s", "Slack 2")]);
    assert_eq!((status, kind), (FlashStatus::Ok, 0));
    assert_eq!(app_titles(core, &rx, "slack"), [] as [String; 0]);

    // NULL records with a count, but 0 records with NULL clears nothing yet.
    let mut err = ptr::null_mut();
    // SAFETY: NULL records with count 1 must be refused before any read.
    let status = unsafe { flash_apps_sync(core, ptr::null(), 1, STRIDE, &raw mut err) };
    take_error(err);
    assert_eq!(status, FlashStatus::InvalidArgument);

    assert_eq!(app_titles(core, &rx, "saf"), ["Safari"]);
    assert_eq!(app_titles(core, &rx, "sla"), [] as [String; 0]);

    // SAFETY: count 0 with NULL records clears the set.
    let status = unsafe { flash_apps_sync(core, ptr::null(), 0, STRIDE, ptr::null_mut()) };
    assert_eq!(status, FlashStatus::Ok);
    assert_eq!(app_titles(core, &rx, "saf"), [] as [String; 0]);
    // SAFETY: freed once, before `events`.
    unsafe { flash_core_free(core) };
    drop(events);
}

#[test]
fn a_larger_stride_reads_only_the_known_prefix() {
    #[repr(C)]
    struct Newer {
        v1: FlashAppRecord,
        extra: u32,
    }
    let (core, events, rx) = events_core("apps-stride");
    let apps = [owned_app("s", "Safari"), owned_app("k", "Slack")];
    let (recs, _alts) = records(&apps);
    let newer: Vec<Newer> = recs
        .into_iter()
        .map(|v1| Newer { v1, extra: 0xdead })
        .collect();
    let mut err = ptr::null_mut();
    // SAFETY: live core; `newer` holds two records at its own stride.
    let status = unsafe {
        flash_apps_sync(
            core,
            newer.as_ptr().cast(),
            newer.len(),
            size_of::<Newer>(),
            &raw mut err,
        )
    };
    take_error(err);
    assert_eq!(status, FlashStatus::Ok);
    assert_eq!(app_titles(core, &rx, "sla"), ["Slack"]);
    // SAFETY: freed once, before `events`.
    unsafe { flash_core_free(core) };
    drop(events);
}

#[test]
fn changed_adds_and_removes() {
    let (core, events, rx) = events_core("apps-changed");
    let mut notes = owned_app("com.apple.Notes", "Notes");
    notes.alts.push("Notlar".to_owned());
    sync(core, &[owned_app("s", "Safari")]);

    let apps_kept = [notes];
    let (recs, _alts) = records(&apps_kept);
    let removed = [fs("s")];
    let mut err = ptr::null_mut();
    // SAFETY: live core; all arrays outlive the call.
    let status = unsafe {
        flash_apps_changed(
            core,
            recs.as_ptr(),
            1,
            STRIDE,
            removed.as_ptr(),
            1,
            &raw mut err,
        )
    };
    take_error(err);
    assert_eq!(status, FlashStatus::Ok);
    assert_eq!(app_titles(core, &rx, "notlar"), ["Notes"]);
    assert_eq!(app_titles(core, &rx, "saf"), [] as [String; 0]);

    // An id in both lists changes nothing.
    let apps_kept = [owned_app("x", "Xcode")];
    let (recs, _alts) = records(&apps_kept);
    let both = [fs("x")];
    // SAFETY: as above.
    let status = unsafe {
        flash_apps_changed(
            core,
            recs.as_ptr(),
            1,
            STRIDE,
            both.as_ptr(),
            1,
            ptr::null_mut(),
        )
    };
    assert_eq!(status, FlashStatus::InvalidArgument);
    // NULL removed with a count.
    // SAFETY: refused before any read.
    let status = unsafe {
        flash_apps_changed(
            core,
            ptr::null(),
            0,
            STRIDE,
            ptr::null(),
            2,
            ptr::null_mut(),
        )
    };
    assert_eq!(status, FlashStatus::InvalidArgument);
    assert_eq!(app_titles(core, &rx, "xco"), [] as [String; 0]);
    // SAFETY: freed once, before `events`.
    unsafe { flash_core_free(core) };
    drop(events);
}

/// The kind and text of the alternate pick of the first app row for `query`.
fn alternate_of(
    core: *const FlashCore,
    rx: &std::sync::mpsc::Receiver<common::Ev>,
    query: &str,
) -> (u32, String) {
    let n = search(core, query).unwrap();
    let ev = wait_results(rx, n);
    let common::Ev::Results { kinds, .. } = &ev else {
        panic!("not a result block: {ev:?}")
    };
    let row = kinds
        .iter()
        .position(|k| *k == flash_ffi::FlashRecordKind::App as u16)
        .unwrap();
    let mut action = flash_ffi::FlashAction {
        kind: 0,
        arg: FlashStr {
            ptr: ptr::null(),
            len: 0,
        },
    };
    let mut err = ptr::null_mut();
    // SAFETY: live core; `action` and `err` are valid locals.
    let status = unsafe {
        flash_ffi::flash_activate(
            core,
            n,
            common::block_no(&ev),
            u32::try_from(row).unwrap(),
            flash_ffi::FlashPick::Alternate as u32,
            &raw mut action,
            &raw mut err,
        )
    };
    assert_eq!(status, FlashStatus::Ok, "{}", take_error(err).1);
    // SAFETY: the library wrote `len` readable bytes, freed once below.
    let text = unsafe {
        let bytes = if action.arg.ptr.is_null() {
            &[][..]
        } else {
            std::slice::from_raw_parts(action.arg.ptr, action.arg.len)
        };
        let text = String::from_utf8(bytes.to_vec()).unwrap();
        flash_ffi::flash_string_free(action.arg);
        text
    };
    (action.kind, text)
}

#[test]
fn the_reveal_path_is_read_only_from_the_second_version_stride() {
    #[repr(C)]
    struct Between {
        v1: FlashAppRecord,
        extra: u32,
    }
    let (core, events, rx) = events_core("apps-reveal-stride");
    let apps = [owned_app("com.apple.Safari", "Safari")];
    let open = (
        flash_ffi::FlashActionKind::OpenApp as u32,
        apps[0].launch.clone(),
    );
    let reveal = (
        flash_ffi::FlashActionKind::RevealFile as u32,
        apps[0].launch.clone(),
    );

    let (recs, _alts) = records(&apps);
    assert_eq!(raw_sync(core, &recs, STRIDE), FlashStatus::Ok);
    assert_eq!(
        alternate_of(core, &rx, "safari"),
        open,
        "88: the first record only"
    );

    let (recs, _alts) = common::records_v2(&apps);
    let mut err = ptr::null_mut();
    // SAFETY: live core; each second-version record starts with the first one.
    let status = unsafe {
        flash_apps_sync(
            core,
            recs.as_ptr().cast(),
            recs.len(),
            size_of::<flash_ffi::FlashAppRecordV2>(),
            &raw mut err,
        )
    };
    take_error(err);
    assert_eq!(status, FlashStatus::Ok);
    assert_eq!(
        alternate_of(core, &rx, "safari"),
        reveal,
        "104: the reveal path"
    );

    let (recs, _alts) = records(&apps);
    let between: Vec<Between> = recs
        .into_iter()
        .map(|v1| Between { v1, extra: 0xdead })
        .collect();
    assert_eq!(size_of::<Between>(), 96);
    // SAFETY: live core; `between` holds one record at its own stride.
    let status = unsafe {
        flash_apps_sync(
            core,
            between.as_ptr().cast(),
            between.len(),
            size_of::<Between>(),
            &raw mut err,
        )
    };
    take_error(err);
    assert_eq!(status, FlashStatus::Ok);
    assert_eq!(
        alternate_of(core, &rx, "safari"),
        open,
        "96: the first record only"
    );
    // SAFETY: freed once, before `events`.
    unsafe { flash_core_free(core) };
    drop(events);
}

#[test]
fn a_bad_reveal_path_is_invalid_and_keeps_the_old_set() {
    let (core, events, rx) = events_core("apps-reveal-bad");
    assert_eq!(sync(core, &[owned_app("s", "Safari")]).0, FlashStatus::Ok);
    let long = "r".repeat(4097);
    let bad = [b'/', 0xff];
    for path in [
        fs(&long),
        FlashStr {
            ptr: bad.as_ptr(),
            len: 2,
        },
    ] {
        let apps = [owned_app("k", "Slack")];
        let (mut recs, _alts) = common::records_v2(&apps);
        recs[0].reveal_path = path;
        let mut err = ptr::null_mut();
        // SAFETY: live core; the records and their strings outlive the call.
        let status = unsafe {
            flash_apps_sync(
                core,
                recs.as_ptr().cast(),
                recs.len(),
                size_of::<flash_ffi::FlashAppRecordV2>(),
                &raw mut err,
            )
        };
        assert_eq!(
            (status, take_error(err).0),
            (FlashStatus::InvalidArgument, 1)
        );
    }
    assert_eq!(app_titles(core, &rx, "saf"), ["Safari"]);
    assert_eq!(app_titles(core, &rx, "sla"), [] as [String; 0]);
    // SAFETY: freed once, before `events`.
    unsafe { flash_core_free(core) };
    drop(events);
}
