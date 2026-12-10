//! Import preview/apply, export, and backup restore across the bridge.

use flash_core::Error;
use flash_core::export::ExportKind;
use flash_core::import::{
    ImportCounts, ImportFile, ImportSource, MAX_IMPORT_BYTES, MAX_IMPORT_FILE_BYTES,
    MAX_IMPORT_FILES,
};
use flash_core::lists::{export_block, import_preview_block};

use crate::boundary::{boundary_with_reset, check_len, str_arg};
use crate::core::core_ref;
use crate::lists::{into_raw_list, list_export};
use crate::types::{
    FlashCore, FlashError, FlashImportCounts, FlashImportRequest, FlashListHeader, FlashStatus,
};

fn counts_to_ffi(c: ImportCounts) -> FlashImportCounts {
    FlashImportCounts {
        added: c.added,
        duplicates: c.duplicates,
        without_keyword: c.without_keyword,
        invalid: c.invalid,
        over_cap: c.over_cap,
        kept_placeholders: c.kept_placeholders,
        options_ignored: c.options_ignored,
        config_skipped: c.config_skipped,
    }
}

/// Reads `FlashImportRequest` into `(ImportSource, Vec<ImportFile>)`.
///
/// # Safety
/// `request` must be NULL or readable for `request->struct_size` bytes with `files[..file_count]`
/// and each file's `name` / `bytes` readable for `'a`.
unsafe fn read_import_request<'a>(
    request: *const FlashImportRequest,
) -> Result<(ImportSource, Vec<ImportFile<'a>>), Error> {
    if request.is_null() {
        return Err(Error::InvalidArgument { what: "request" });
    }
    // SAFETY: non-NULL; reading the leading u32 alone is valid for any version.
    let struct_size =
        unsafe { std::ptr::addr_of!((*request).struct_size).read_unaligned() } as usize;
    if struct_size < std::mem::size_of::<FlashImportRequest>() {
        return Err(Error::InvalidArgument {
            what: "request.struct_size",
        });
    }
    // SAFETY: `struct_size` covers the full `FlashImportRequest`.
    let raw = unsafe { request.read_unaligned() };
    let source = ImportSource::from_u32(raw.source).ok_or(Error::InvalidArgument {
        what: "request.source",
    })?;
    if raw.file_count == 0 || raw.file_count > MAX_IMPORT_FILES {
        return Err(Error::InvalidArgument {
            what: "request.file_count",
        });
    }
    if raw.files.is_null() {
        return Err(Error::InvalidArgument {
            what: "request.files",
        });
    }
    let mut files = Vec::with_capacity(raw.file_count);
    let mut total_bytes = 0_usize;
    for i in 0..raw.file_count {
        // SAFETY: caller guarantees `file_count` readable `FlashImportFile`s at `raw.files`.
        let f = unsafe { raw.files.add(i).read_unaligned() };
        // SAFETY: caller guarantees `name` readable for its length.
        let name = unsafe { str_arg(f.name.ptr, f.name.len, "file.name") }?;
        check_len(f.bytes.len, MAX_IMPORT_FILE_BYTES, "file.bytes")?;
        total_bytes = total_bytes.saturating_add(f.bytes.len);
        if total_bytes > MAX_IMPORT_BYTES {
            return Err(Error::InvalidArgument {
                what: "import total size",
            });
        }
        let bytes = if f.bytes.len == 0 {
            &[][..]
        } else {
            if f.bytes.ptr.is_null() {
                return Err(Error::InvalidArgument { what: "file.bytes" });
            }
            // SAFETY: caller guarantees `f.bytes.ptr` readable for `f.bytes.len` bytes.
            unsafe { std::slice::from_raw_parts(f.bytes.ptr, f.bytes.len) }
        };
        files.push(ImportFile { name, bytes });
    }
    Ok((source, files))
}

unsafe fn run_import(
    core: *const FlashCore,
    request: *const FlashImportRequest,
    apply: bool,
    out_counts: *mut FlashImportCounts,
    out_list: *mut *mut FlashListHeader,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let reset = || {
        if !out_counts.is_null() {
            // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
            unsafe { out_counts.write(FlashImportCounts::default()) };
        }
        if !out_list.is_null() {
            // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
            unsafe { out_list.write(std::ptr::null_mut()) };
        }
    };
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        if out_counts.is_null() {
            return Err(Error::InvalidArgument { what: "out_counts" });
        }
        if out_list.is_null() {
            return Err(Error::InvalidArgument { what: "out_list" });
        }
        // SAFETY: caller guarantees `request` per the export's contract.
        let (source, files) = unsafe { read_import_request(request) }?;
        let preview = if apply {
            core.import_apply(source, &files)?
        } else {
            core.import_preview(source, &files)?
        };
        let bytes = import_preview_block(&preview.items)?;
        let block = into_raw_list(bytes)?;
        // SAFETY: non-NULL, and the caller guarantees both are valid for writes.
        unsafe {
            out_counts.write(counts_to_ffi(preview.counts));
            out_list.write(block);
        }
        Ok(())
    };
    // SAFETY: the caller guarantees `out_err` per the export's contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}

/// Parses and plans an import without writing anything, writing summary counts to `*out_counts`
/// and up to 200 preview items as a `FLASH_LIST_KIND_IMPORT_PREVIEW` block to `*out_list` (freed
/// with `flash_list_free`). Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `request` must be NULL or readable for
/// `request->struct_size` bytes with all file buffers readable; `out_counts`, `out_list`, and
/// `out_err` must each be NULL or valid for writing.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_import_preview(
    core: *const FlashCore,
    request: *const FlashImportRequest,
    out_counts: *mut FlashImportCounts,
    out_list: *mut *mut FlashListHeader,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: forwarded under this function's own contract.
    unsafe { run_import(core, request, false, out_counts, out_list, out_err) }
}

/// Parses, plans, and commits an import, writing summary counts to `*out_counts` and up to 200
/// preview items as a `FLASH_LIST_KIND_IMPORT_PREVIEW` block to `*out_list` (freed with
/// `flash_list_free`). Thread-safe.
///
/// # Safety
/// Same as `flash_import_preview`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_import_apply(
    core: *const FlashCore,
    request: *const FlashImportRequest,
    out_counts: *mut FlashImportCounts,
    out_list: *mut *mut FlashListHeader,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: forwarded under this function's own contract.
    unsafe { run_import(core, request, true, out_counts, out_list, out_err) }
}

/// Exports snippets JSON, quicklinks JSON, or a full Flash backup JSON as a one-record
/// `FLASH_LIST_KIND_EXPORT` block of `FlashExportRecord` to `*out_list` (freed with
/// `flash_list_free`). Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_list` and `out_err` must each be NULL or valid for
/// writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_export(
    core: *const FlashCore,
    kind: u32,
    out_list: *mut *mut FlashListHeader,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: forwarded under this function's own contract.
    unsafe {
        list_export(core, out_list, out_err, |core| {
            let kind = ExportKind::from_u32(kind).ok_or(Error::InvalidArgument { what: "kind" })?;
            let exported = core.export(kind)?;
            export_block(&exported)
        })
    }
}

/// Restores a Flash backup JSON (`json_bytes[..json_len]`) and writes summary counts to
/// `*out_counts`. Same-OS backups replace `config.toml`, snippets, quicklinks, and seed marks
/// after writing a safety copy; cross-OS backups merge snippets and quicklinks and set
/// `out_counts->config_skipped = 1`. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `json_bytes` must be NULL or readable for `json_len`
/// bytes; `out_counts` and `out_err` must each be NULL or valid for writing.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_backup_restore(
    core: *const FlashCore,
    json_bytes: *const u8,
    json_len: usize,
    out_counts: *mut FlashImportCounts,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let reset = || {
        if !out_counts.is_null() {
            // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
            unsafe { out_counts.write(FlashImportCounts::default()) };
        }
    };
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        if out_counts.is_null() {
            return Err(Error::InvalidArgument { what: "out_counts" });
        }
        check_len(json_len, MAX_IMPORT_BYTES, "backup json")?;
        if json_len == 0 || json_bytes.is_null() {
            return Err(Error::InvalidArgument {
                what: "backup json",
            });
        }
        // SAFETY: caller guarantees `json_bytes` readable for `json_len` bytes.
        let bytes = unsafe { std::slice::from_raw_parts(json_bytes, json_len) };
        let counts = core.backup_restore(bytes)?;
        // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
        unsafe { out_counts.write(counts_to_ffi(counts)) };
        Ok(())
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}
