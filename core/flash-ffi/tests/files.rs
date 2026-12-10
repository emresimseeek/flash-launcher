//! `flash_files_changed`, `flash_index_scan` and `flash_index_status` through the C ABI.
//! Every tree is a temp folder; no test scans a real one.
#![expect(
    clippy::unwrap_used,
    reason = "test binaries fail loudly on bad library output"
)]
use crate::common;

use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::mpsc::Receiver;

use common::{Ev, Events, collect_events, new_core, search_req, take_error, temp_dir, titles};
use flash_ffi::{
    FLASH_FILE_BATCH_V1_SIZE, FLASH_PATH_LIST_V1_SIZE, FlashCore, FlashFileBatch, FlashFileChange,
    FlashFileChangeKind, FlashIndexPriority, FlashIndexStatus, FlashPathList, FlashStatus,
    FlashTextRef, flash_core_flush, flash_core_free, flash_files_changed, flash_files_set_blocked,
    flash_index_scan, flash_index_set_priority, flash_index_status,
};

struct Fixture {
    core: *mut FlashCore,
    _events: Box<Events>,
    rx: Receiver<Ev>,
    tree: PathBuf,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        // SAFETY: the core is live and freed once.
        unsafe { flash_core_free(self.core) };
    }
}

fn touch(p: &Path) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, b"").unwrap();
}

fn fixture(name: &str) -> Fixture {
    let base = temp_dir(name);
    let tree = base.join("tree");
    touch(&tree.join("Documents/budget-2026.xlsx"));
    let data = base.join("data");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(
        data.join("config.toml"),
        format!("[files]\nroots = [{:?}]\n", tree.to_str().unwrap()),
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
    let f = Fixture {
        core,
        _events: events,
        rx,
        tree,
    };
    let mut err = ptr::null_mut();
    // SAFETY: live core.
    let scanned = unsafe { flash_index_scan(f.core, &raw mut err) };
    assert_eq!(scanned, FlashStatus::Ok);
    f.flush();
    f
}

impl Fixture {
    fn flush(&self) {
        let mut err = ptr::null_mut();
        // SAFETY: live core.
        let s = unsafe { flash_core_flush(self.core, 60_000, &raw mut err) };
        assert_eq!(s, FlashStatus::Ok, "{}", take_error(err).1);
    }

    fn found(&self, text: &str) -> Vec<String> {
        let mut req = common::request(text);
        req.scope = flash_ffi::FlashScope::Files as u32;
        let n = search_req(self.core, &req).unwrap();
        titles(&common::wait_results(&self.rx, n))
    }

    fn path(&self, rel: &str) -> Vec<u8> {
        let mut out = self.tree.clone();
        for part in rel.split('/') {
            if !part.is_empty() {
                out = out.join(part);
            }
        }
        out.to_str().unwrap().as_bytes().to_vec()
    }
}

/// One batch's records and text, packed as the app would.
#[derive(Default)]
struct Packed {
    text: Vec<u8>,
    records: Vec<u8>,
    record_size: usize,
}

impl Packed {
    fn new(record_size: usize) -> Packed {
        Packed {
            record_size,
            ..Packed::default()
        }
    }

    fn text_ref(&mut self, bytes: &[u8]) -> FlashTextRef {
        let offset = u32::try_from(self.text.len()).unwrap();
        self.text.extend_from_slice(bytes);
        FlashTextRef {
            offset,
            len: u32::try_from(bytes.len()).unwrap(),
        }
    }

    fn push_raw(&mut self, kind: u8, is_dir: u8, reserved: u16, path: &[u8], old: &[u8]) {
        let rec = FlashFileChange {
            kind,
            is_dir,
            reserved,
            path: self.text_ref(path),
            old_path: self.text_ref(old),
        };
        self.push_record(rec);
    }

    fn push_record(&mut self, rec: FlashFileChange) {
        let start = self.records.len();
        self.records.resize(start + self.record_size, 0xEE);
        // SAFETY: plain-old-data copied into a byte buffer the test owns, unaligned on purpose.
        unsafe {
            self.records
                .as_mut_ptr()
                .add(start)
                .cast::<FlashFileChange>()
                .write_unaligned(rec);
        }
    }

    fn batch(&self, cursor: u64) -> FlashFileBatch {
        FlashFileBatch {
            struct_size: FLASH_FILE_BATCH_V1_SIZE,
            record_size: u32::try_from(self.record_size).unwrap(),
            records: self.records.as_ptr().cast(),
            count: self.records.len() / self.record_size,
            text: self.text.as_ptr(),
            text_len: self.text.len(),
            cursor,
        }
    }
}

/// Adds the bad part of one malformed case to a batch that already holds a good record.
type MakeBatch = Box<dyn Fn(&mut Packed) -> FlashFileBatch>;

const CREATED: u8 = FlashFileChangeKind::Created as u8;
const RENAMED: u8 = FlashFileChangeKind::Renamed as u8;

fn send(core: *const FlashCore, batch: *const FlashFileBatch) -> (FlashStatus, u32, u32) {
    let mut skipped = 77_u32;
    let mut err = ptr::null_mut();
    // SAFETY: live core; the batch and its buffers outlive the call.
    let s = unsafe { flash_files_changed(core, batch, &raw mut skipped, &raw mut err) };
    (s, take_error(err).0, skipped)
}

#[test]
fn a_non_utf8_path_is_skipped_and_counted_and_the_rest_applies() {
    let f = fixture("ffi-files-utf8");
    touch(&f.tree.join("Documents/apricot.txt"));
    let mut p = Packed::new(20);
    let mut bad = f.path("Documents/bad");
    bad.extend_from_slice(b"\xff.txt");
    p.push_raw(CREATED, 0, 0, &bad, b"");
    p.push_raw(CREATED, 0, 0, &f.path("Documents/apricot.txt"), b"");
    let b = p.batch(0);
    assert_eq!(send(f.core, &raw const b), (FlashStatus::Ok, 0, 1));
    f.flush();
    assert_eq!(f.found("apricot"), ["apricot.txt"]);
    let mut st = FlashIndexStatus::default();
    let mut err = ptr::null_mut();
    // SAFETY: live core and a local status.
    let s = unsafe { flash_index_status(f.core, &raw mut st, 48, &raw mut err) };
    assert_eq!(s, FlashStatus::Ok);
    assert_eq!(st.skipped, 1);
}

#[test]
fn a_rename_to_a_non_utf8_name_still_removes_the_old_entry() {
    let f = fixture("ffi-files-rename-utf8");
    let mut bad = f.path("Documents/budget");
    bad.extend_from_slice(b"\xff.xlsx");
    // Windows sends a lone surrogate as 0xFF: the old entry must still go.
    let mut p = Packed::new(20);
    p.push_raw(RENAMED, 0, 0, &bad, &f.path("Documents/budget-2026.xlsx"));
    let b = p.batch(0);
    assert_eq!(send(f.core, &raw const b), (FlashStatus::Ok, 0, 1));
    f.flush();
    assert_eq!(f.found("budget"), Vec::<String>::new());
}

#[test]
fn every_malformed_batch_is_refused_whole() {
    let f = fixture("ffi-files-errors");
    touch(&f.tree.join("Documents/cherry.txt"));
    let good = f.path("Documents/cherry.txt");
    let cases: Vec<(&str, MakeBatch)> = vec![
        (
            "struct_size 40",
            Box::new(|p: &mut Packed| {
                let mut b = p.batch(0);
                b.struct_size = 40;
                b
            }),
        ),
        (
            "kind 0",
            Box::new(|p: &mut Packed| {
                p.push_raw(0, 0, 0, b"/x", b"");
                p.batch(0)
            }),
        ),
        (
            "kind 6",
            Box::new(|p: &mut Packed| {
                p.push_raw(6, 0, 0, b"/x", b"");
                p.batch(0)
            }),
        ),
        (
            "is_dir 2",
            Box::new(|p: &mut Packed| {
                p.push_raw(CREATED, 2, 0, b"/x", b"");
                p.batch(0)
            }),
        ),
        (
            "reserved 1",
            Box::new(|p: &mut Packed| {
                p.push_raw(CREATED, 0, 1, b"/x", b"");
                p.batch(0)
            }),
        ),
        (
            "a ref past text_len",
            Box::new(|p: &mut Packed| {
                let path = p.text_ref(b"/x");
                p.push_record(FlashFileChange {
                    kind: CREATED,
                    is_dir: 0,
                    reserved: 0,
                    path: FlashTextRef {
                        offset: path.offset,
                        len: 900,
                    },
                    old_path: FlashTextRef { offset: 0, len: 0 },
                });
                p.batch(0)
            }),
        ),
        (
            "renamed without old_path",
            Box::new(|p: &mut Packed| {
                p.push_raw(RENAMED, 0, 0, b"/x", b"");
                p.batch(0)
            }),
        ),
        (
            "a relative path",
            Box::new(|p: &mut Packed| {
                p.push_raw(CREATED, 0, 0, b"relative/x.txt", b"");
                p.batch(0)
            }),
        ),
    ];
    for (label, make) in &cases {
        let mut p = Packed::new(20);
        // A valid record first, so a refusal that applied part of the batch would show.
        p.push_raw(CREATED, 0, 0, &good, b"");
        let b = make(&mut p);
        let (status, kind, skipped) = send(f.core, &raw const b);
        assert_eq!(
            (status, kind, skipped),
            (FlashStatus::InvalidArgument, 1, 0),
            "{label}"
        );
    }
    let (status, _, skipped) = send(f.core, ptr::null());
    assert_eq!(
        (status, skipped),
        (FlashStatus::InvalidArgument, 0),
        "NULL batch"
    );
    let p = Packed::new(20);
    let b = p.batch(0);
    let mut err = ptr::null_mut();
    // SAFETY: live core and batch; NULL out_skipped on purpose.
    let s = unsafe { flash_files_changed(f.core, &raw const b, ptr::null_mut(), &raw mut err) };
    assert_eq!(
        (s, take_error(err).0),
        (FlashStatus::InvalidArgument, 1),
        "NULL out_skipped"
    );
    f.flush();
    assert_eq!(f.found("cherry"), [] as [&str; 0], "nothing was applied");
}

#[test]
fn longer_records_from_a_newer_app_are_read_by_their_stride() {
    let f = fixture("ffi-files-stride");
    touch(&f.tree.join("Documents/damson.txt"));
    touch(&f.tree.join("Documents/elder.txt"));
    let mut p = Packed::new(32);
    p.push_raw(CREATED, 0, 0, &f.path("Documents/damson.txt"), b"");
    p.push_raw(CREATED, 0, 0, &f.path("Documents/elder.txt"), b"");
    let b = p.batch(5);
    assert_eq!(send(f.core, &raw const b), (FlashStatus::Ok, 0, 0));
    f.flush();
    assert_eq!(f.found("damson"), ["damson.txt"]);
    assert_eq!(f.found("elder"), ["elder.txt"]);
    let mut st = FlashIndexStatus::default();
    let mut err = ptr::null_mut();
    // SAFETY: live core and a local status.
    unsafe { flash_index_status(f.core, &raw mut st, 64, &raw mut err) };
    assert_eq!((st.cursor, st.struct_size), (5, 48));
}

// A failed call with a full-size buffer leaves all zeros, never the app's old bytes;
// a buffer below 48 bytes is not touched at all.
#[test]
fn a_failed_index_status_zeroes_a_full_buffer_and_skips_a_short_one() {
    let mut full = [0xAA_u8; 48];
    // SAFETY: a NULL core is refused; the buffer has 48 writable bytes.
    let s =
        unsafe { flash_index_status(ptr::null(), full.as_mut_ptr().cast(), 48, ptr::null_mut()) };
    assert_eq!(s, FlashStatus::InvalidArgument);
    assert_eq!(full, [0_u8; 48]);

    let mut short = [0xAA_u8; 48];
    // SAFETY: as above; `out_size` 47 promises fewer bytes than the struct, so nothing is written.
    let s =
        unsafe { flash_index_status(ptr::null(), short.as_mut_ptr().cast(), 47, ptr::null_mut()) };
    assert_eq!(s, FlashStatus::InvalidArgument);
    assert_eq!(short, [0xAA_u8; 48]);
}

/// Paths packed as the app packs them: one text area and one ref per path.
struct PathPack {
    text: Vec<u8>,
    refs: Vec<FlashTextRef>,
}

impl PathPack {
    fn of(paths: &[&[u8]]) -> PathPack {
        let mut pack = PathPack {
            text: Vec::new(),
            refs: Vec::new(),
        };
        for p in paths {
            let offset = u32::try_from(pack.text.len()).unwrap();
            pack.text.extend_from_slice(p);
            pack.refs.push(FlashTextRef {
                offset,
                len: u32::try_from(p.len()).unwrap(),
            });
        }
        pack
    }

    fn list(&self) -> FlashPathList {
        FlashPathList {
            struct_size: FLASH_PATH_LIST_V1_SIZE,
            reserved: 0,
            paths: self.refs.as_ptr(),
            count: self.refs.len(),
            text: self.text.as_ptr(),
            text_len: self.text.len(),
        }
    }
}

fn set_blocked(core: *const FlashCore, list: *const FlashPathList) -> FlashStatus {
    let mut err = ptr::null_mut();
    // SAFETY: the list points at memory this test owns for the call.
    let status = unsafe { flash_files_set_blocked(core, list, &raw mut err) };
    let _ = take_error(err);
    status
}

// Paths are built with the OS separator and the OS's absolute form, so every case means the same
// on macOS and Windows.
fn os_path(p: &Path) -> Vec<u8> {
    p.to_str().unwrap().as_bytes().to_vec()
}

/// `folder` followed by two separators and a name: one empty component, on either OS.
fn empty_component(folder: &Path) -> Vec<u8> {
    let sep = std::path::MAIN_SEPARATOR_STR;
    format!("{}{sep}{sep}b", folder.to_str().unwrap()).into_bytes()
}

/// One refused list: its paths and what is changed after packing them.
struct BadList {
    name: &'static str,
    paths: Vec<Vec<u8>>,
    edit: fn(&mut PathPack, &mut FlashPathList),
}

fn bad_lists(f: &Fixture) -> Vec<BadList> {
    let good = os_path(&f.tree.join("Documents"));
    let mut not_utf8 = good.clone();
    not_utf8.push(0xff);
    let none: fn(&mut PathPack, &mut FlashPathList) = |_, _| {};
    vec![
        BadList {
            name: "struct_size 32",
            paths: vec![good.clone()],
            edit: |_, l| l.struct_size = 32,
        },
        BadList {
            name: "reserved 1",
            paths: vec![good.clone()],
            edit: |_, l| l.reserved = 1,
        },
        BadList {
            name: "65 paths",
            paths: (0..65)
                .map(|i| os_path(&f.tree.join(format!("d{i}"))))
                .collect(),
            edit: none,
        },
        BadList {
            name: "NULL refs",
            paths: vec![good.clone()],
            edit: |_, l| l.paths = ptr::null(),
        },
        BadList {
            name: "NULL text",
            paths: vec![good.clone()],
            edit: |_, l| l.text = ptr::null(),
        },
        BadList {
            name: "text over the cap",
            paths: vec![good.clone()],
            edit: |_, l| l.text_len = 64 * 4096 + 1,
        },
        BadList {
            name: "a ref past the text",
            paths: vec![good.clone()],
            edit: |p, l| {
                p.refs[0].len += 1;
                l.paths = p.refs.as_ptr();
            },
        },
        BadList {
            name: "an empty path",
            paths: vec![Vec::new()],
            edit: none,
        },
        BadList {
            name: "a path over 4096 bytes",
            paths: vec![os_path(&f.tree.join("x".repeat(4100)))],
            edit: none,
        },
        BadList {
            name: "not UTF-8",
            paths: vec![not_utf8],
            edit: none,
        },
        BadList {
            name: "relative",
            paths: vec![b"relative/folder".to_vec()],
            edit: none,
        },
        BadList {
            name: "a .. component",
            paths: vec![
                good.clone(),
                os_path(&f.tree.join("a").join("..").join("b")),
            ],
            edit: none,
        },
        BadList {
            name: "a . component",
            paths: vec![good.clone(), os_path(&f.tree.join(".").join("b"))],
            edit: none,
        },
        BadList {
            name: "an empty component",
            paths: vec![good, empty_component(&f.tree)],
            edit: none,
        },
    ]
}

#[test]
fn set_blocked_refuses_each_bad_shape() {
    let f = fixture("ffi-blocked-shapes");
    for case in bad_lists(&f) {
        let refs: Vec<&[u8]> = case.paths.iter().map(Vec::as_slice).collect();
        let mut pack = PathPack::of(&refs);
        let mut list = pack.list();
        (case.edit)(&mut pack, &mut list);
        assert_eq!(
            set_blocked(f.core, &raw const list),
            FlashStatus::InvalidArgument,
            "{}",
            case.name
        );
    }
    // None of them changed anything: the folder's contents are still found.
    f.flush();
    assert_eq!(f.found("budget-2026")[0], "budget-2026.xlsx");
    // A good list applies.
    let good = os_path(&f.tree.join("Documents"));
    let pack = PathPack::of(&[good.as_slice()]);
    let list = pack.list();
    assert_eq!(set_blocked(f.core, &raw const list), FlashStatus::Ok);
    f.flush();
    assert_eq!(f.found("budget-2026"), Vec::<String>::new());
    assert_eq!(f.found("documents"), ["Documents"]);
}

#[test]
fn set_blocked_null_args() {
    let f = fixture("ffi-blocked-null");
    let pack = PathPack::of(&[]);
    let list = pack.list();
    assert_eq!(
        set_blocked(ptr::null(), &raw const list),
        FlashStatus::InvalidArgument
    );
    assert_eq!(
        set_blocked(f.core, ptr::null()),
        FlashStatus::InvalidArgument
    );
    // An empty list with NULL pointers is a valid empty list.
    let empty = FlashPathList {
        struct_size: FLASH_PATH_LIST_V1_SIZE,
        reserved: 0,
        paths: ptr::null(),
        count: 0,
        text: ptr::null(),
        text_len: 0,
    };
    assert_eq!(set_blocked(f.core, &raw const empty), FlashStatus::Ok);
}

#[test]
fn set_priority_refuses_unknown() {
    let f = fixture("ffi-priority");
    let set = |core: *const FlashCore, value: u32| {
        let mut err = ptr::null_mut();
        // SAFETY: NULL or a live core.
        let status = unsafe { flash_index_set_priority(core, value, &raw mut err) };
        let _ = take_error(err);
        status
    };
    assert_eq!(set(f.core, FlashIndexPriority::Low as u32), FlashStatus::Ok);
    assert_eq!(
        set(f.core, FlashIndexPriority::Normal as u32),
        FlashStatus::Ok
    );
    assert_eq!(set(f.core, 2), FlashStatus::InvalidArgument);
    assert_eq!(set(ptr::null(), 0), FlashStatus::InvalidArgument);
    // A scan at low priority still finds the tree.
    assert_eq!(set(f.core, FlashIndexPriority::Low as u32), FlashStatus::Ok);
    let mut err = ptr::null_mut();
    // SAFETY: live core.
    let scanned = unsafe { flash_index_scan(f.core, &raw mut err) };
    assert_eq!(scanned, FlashStatus::Ok);
    f.flush();
    assert_eq!(f.found("budget-2026")[0], "budget-2026.xlsx");
}
