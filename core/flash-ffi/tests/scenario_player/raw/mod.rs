//! The misuse catalogue: one function per case, each status from the
//! function's flash.h doc. The Swift and C# players hold the same table.
#![expect(
    clippy::unwrap_used,
    reason = "player helpers fail the scenario loudly on bad library output"
)]

mod nulls;
mod nulls_text;
mod rules;
mod sizes;

use std::ptr;

use flash_ffi::{
    FlashAppRecord, FlashClipItem, FlashClipKind, FlashError, FlashFileBatch, FlashFileChange,
    FlashRecordKind, FlashSearchRequest, FlashStatus, FlashStr, FlashTextRef,
};

use super::bridge::{self, CoreStart, fs, status_name};
use super::builders::{flash_bytes, ptr_or_null};
use super::format::Step;
use super::player::{Out, Player};

pub(super) const BAD: &[u8] = &[0xff];

/// Packs `value` into a zero-padded byte buffer of `total` bytes, for testing newer/larger
/// `struct_size` callers.
pub(super) fn padded<T: Copy>(value: &T, total: usize) -> Vec<u8> {
    let mut buf = vec![0_u8; total];
    let size = size_of::<T>().min(total);
    // SAFETY: `value` is `Copy` and `buf` has at least `size` writable bytes.
    unsafe {
        ptr::copy_nonoverlapping(ptr::from_ref(value).cast::<u8>(), buf.as_mut_ptr(), size);
    }
    buf
}

macro_rules! raw_call {
    ($c:expr, $what:expr, $expr:expr) => {{
        let mut err = std::ptr::null_mut();
        // SAFETY: raw misuse test with intentionally invalid pointers; `err` is a valid local.
        let status = unsafe { $expr(&raw mut err) };
        $c.want($what, status, super::INVALID);
        super::drop_err(err);
    }};
}
pub(super) use raw_call;

pub(super) struct Case {
    pub(super) failures: Vec<String>,
}

impl Case {
    pub(super) fn want(&mut self, what: &str, got: FlashStatus, want: FlashStatus) {
        if got != want {
            self.failures.push(format!(
                "{what}: {} instead of {}",
                status_name(got),
                status_name(want)
            ));
        }
    }

    pub(super) fn check(
        &mut self,
        what: &str,
        r: Result<(bridge::Called, impl Sized), String>,
        want: FlashStatus,
    ) {
        match r {
            Ok((c, _)) => self.want(what, c.status, want),
            Err(e) => self.failures.push(format!("{what}: {e}")),
        }
    }

    fn done(self) -> Out {
        if self.failures.is_empty() {
            Ok(())
        } else {
            Err(self.failures.join("; "))
        }
    }
}

pub(super) use FlashStatus::{InvalidArgument as INVALID, Ok as OK};

/// Frees an error object a raw call may have returned.
pub(super) fn drop_err(err: *mut FlashError) {
    // SAFETY: NULL or an error from the library, freed once.
    unsafe { flash_ffi::flash_error_free(err) };
}

pub(super) fn empty_str() -> FlashStr {
    FlashStr {
        ptr: ptr::null(),
        len: 0,
    }
}

pub(super) fn request(text: &[u8], size: u32) -> FlashSearchRequest {
    FlashSearchRequest {
        struct_size: size,
        text: fs(text),
        scope: 0,
        limit: 0,
        offset: 0,
        plugin: empty_str(),
        clip_kinds: 0,
        reserved: 0,
        tag: empty_str(),
        filter: empty_str(),
        cursor: empty_str(),
    }
}

pub(super) fn clip_item(text: &[u8]) -> FlashClipItem {
    FlashClipItem {
        struct_size: u32::try_from(size_of::<FlashClipItem>()).unwrap(),
        kind: FlashClipKind::Text as u32,
        text: fs(text),
        html: flash_bytes(&[]),
        rtf: flash_bytes(&[]),
        png: flash_bytes(&[]),
        paths: ptr::null(),
        path_count: 0,
        source_app: empty_str(),
    }
}

pub(super) fn app(id: &[u8], name: &[u8]) -> FlashAppRecord {
    FlashAppRecord {
        stable_id: fs(id),
        name: fs(name),
        alt_names: ptr::null(),
        alt_count: 0,
        launch: fs(b"/Applications/X.app"),
        icon_key: empty_str(),
        modified_ms: 0,
    }
}

pub(super) fn batch(records: &[FlashFileChange], text: &[u8]) -> FlashFileBatch {
    FlashFileBatch {
        struct_size: flash_ffi::FLASH_FILE_BATCH_V1_SIZE,
        record_size: u32::try_from(size_of::<FlashFileChange>()).unwrap(),
        records: ptr_or_null(records),
        count: records.len(),
        text: ptr_or_null(text),
        text_len: text.len(),
        cursor: 0,
    }
}

pub(super) fn change(kind: u8, is_dir: u8, path: (u32, u32), old: (u32, u32)) -> FlashFileChange {
    FlashFileChange {
        kind,
        is_dir,
        reserved: 0,
        path: FlashTextRef {
            offset: path.0,
            len: path.1,
        },
        old_path: FlashTextRef {
            offset: old.0,
            len: old.1,
        },
    }
}

/// Searches `9/2` on a fresh core of its own recorder and returns the calculator row's title.
pub(super) fn calc_title(
    size: u32,
    dir: &str,
    sep: u32,
) -> Result<(FlashStatus, Option<String>), String> {
    let rec = super::recorder::Recorder::new();
    let ctx = std::sync::Arc::as_ptr(&rec)
        .cast_mut()
        .cast::<std::ffi::c_void>();
    let (called, made) = bridge::core_new(&CoreStart {
        callback: Some(super::recorder::callback),
        ctx,
        separator: sep,
        ..CoreStart::new(size, dir.as_bytes())
    })?;
    if made.is_null() {
        return Ok((called.status, None));
    }
    let title = (|| {
        let (c, q) = bridge::search(made, b"9/2", 0, 0, 0)?;
        if c.status != OK {
            return Err(format!("search: {}", status_name(c.status)));
        }
        let block = rec
            .wait(std::time::Duration::from_secs(10), |st| {
                let at = st.blocks.iter().position(|b| b.query_no == q)?;
                st.blocks.remove(at)
            })
            .ok_or("no block for 9/2")?;
        Ok(block
            .rows
            .iter()
            .find(|r| r.kind == FlashRecordKind::Calc as u16)
            .map(|r| r.title.clone()))
    })();
    bridge::core_free(made);
    Ok((called.status, title?))
}

pub fn run(p: &mut Player<'_>, step: &Step, label: usize) -> Out {
    let case = step.case.as_deref().ok_or("misuse needs case")?;
    let core = p.core_ptr(label);
    let mut c = Case {
        failures: Vec::new(),
    };
    match case {
        "null_core" => nulls::null_core(&mut c),
        "null_outs" => nulls::null_outs(&mut c, core.ok_or("null_outs needs a core")?),
        "bad_utf8_inputs" => {
            let core = core.ok_or("needs a core")?;
            rules::bad_utf8(&mut c, core);
            c.check(
                "a normal search after",
                bridge::search(core, b"sa", 0, 0, 0),
                OK,
            );
        }
        "struct_size_guards" => sizes::struct_sizes(&mut c, core.ok_or("needs a core")?, p),
        "limits" => rules::limits(&mut c, core.ok_or("needs a core")?, p, label)?,
        "unknown_enum_values" => rules::unknown_enums(&mut c, core.ok_or("needs a core")?),
        "free_null_noops" => {
            // SAFETY: NULL is the documented no-op for each of these.
            unsafe {
                flash_ffi::flash_results_free(ptr::null_mut());
                flash_ffi::flash_list_free(ptr::null_mut());
                flash_ffi::flash_error_free(ptr::null_mut());
                flash_ffi::flash_string_free(empty_str());
                flash_ffi::flash_core_free(ptr::null_mut());
            }
        }
        "forced_panic" => {
            let mut err = ptr::null_mut();
            // SAFETY: valid outs.
            let status = unsafe { flash_ffi::flash_test_force_panic(&raw mut err) };
            c.want("flash_test_force_panic", status, FlashStatus::Internal);
            if err.is_null() {
                c.failures.push("no error object for the panic".into());
            } else {
                // SAFETY: a live error object.
                let details = bridge::read_str(unsafe { (*err).details })?;
                if !details.contains("forced panic") {
                    c.failures
                        .push(format!("details {details:?} lack \"forced panic\""));
                }
                drop_err(err);
            }
        }
        "config_and_core_new" => sizes::config_and_core_new(&mut c, p)?,
        "null_with_length" => nulls::null_with_length(&mut c, core.ok_or("needs a core")?),
        "record_sizes" => sizes::record_sizes(&mut c, core.ok_or("needs a core")?),
        "files_batch_rules" => rules::files_batch_rules(&mut c, core.ok_or("needs a core")?, p),
        "apps_record_rules" => {
            rules::apps_record_rules(&mut c, core.ok_or("needs a core")?, p, label);
        }
        "call_argument_ranges" => rules::call_ranges(&mut c, core.ok_or("needs a core")?),
        "log_arguments" => rules::log_arguments(&mut c),
        other => return Err(format!("unknown misuse case {other:?}")),
    }
    c.done()
}
