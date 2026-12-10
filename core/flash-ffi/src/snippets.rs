//! Snippets across the bridge, shaped like quicklinks: typed add, update, remove and list.

use flash_core::Error;
use flash_core::lists::{arguments_block, snippet_render_block, snippets_block};
use flash_core::plugins::snippets::{
    MAX_ARGUMENT_VALUE_BYTES, MAX_ARGUMENTS, MAX_DATE_WORDS_BYTES, MAX_KEYWORD_BYTES,
    MAX_NAME_BYTES, MAX_TEXT_BYTES, SnippetInput, SnippetRenderRequest,
};

use crate::boundary::{boundary, boundary_with_reset, check_len, str_arg};
use crate::core::core_ref;
use crate::lists::list_export;
use crate::types::{
    FLASH_SNIPPET_RENDER_REQUEST_V1_SIZE, FLASH_SNIPPET_RENDER_REQUEST_V2_SIZE, FlashCore,
    FlashError, FlashListHeader, FlashSnippetInput, FlashSnippetRenderRequest, FlashStatus,
};

/// Reads a caller-supplied `FlashSnippetRenderRequest` (V1 32 bytes or V2 48 bytes with
/// `argument_values`) into a `SnippetRenderRequest` borrowing from `request` and `arg_buf`.
///
/// # Safety
/// `request` must be NULL or readable for `request->struct_size` bytes with `date_words` and
/// (when V2) `argument_values[..argument_count]` readable for the duration of `'a`.
pub(crate) unsafe fn read_render_request<'a>(
    request: *const FlashSnippetRenderRequest,
    arg_buf: &'a mut Vec<&'a str>,
) -> Result<SnippetRenderRequest<'a>, Error> {
    if request.is_null() {
        return Err(Error::InvalidArgument { what: "request" });
    }
    // SAFETY: non-NULL; reading the leading u32 alone is valid for any request version.
    let struct_size =
        unsafe { std::ptr::addr_of!((*request).struct_size).read_unaligned() } as usize;
    if struct_size < FLASH_SNIPPET_RENDER_REQUEST_V1_SIZE {
        return Err(Error::InvalidArgument {
            what: "request.struct_size",
        });
    }
    // SAFETY: `struct_size` covers the V1 prefix (32 bytes), which the caller guarantees readable.
    let (flags, utc_offset_s, reserved, raw_date_words) = unsafe {
        (
            std::ptr::addr_of!((*request).flags).read_unaligned(),
            std::ptr::addr_of!((*request).utc_offset_s).read_unaligned(),
            std::ptr::addr_of!((*request).reserved).read_unaligned(),
            std::ptr::addr_of!((*request).date_words).read_unaligned(),
        )
    };
    if reserved != 0 {
        return Err(Error::InvalidArgument {
            what: "request.reserved",
        });
    }
    let date_words = if raw_date_words.len == 0 {
        ""
    } else {
        check_len(
            raw_date_words.len,
            MAX_DATE_WORDS_BYTES,
            "snippet date words",
        )?;
        // SAFETY: caller guarantees `date_words` readable for its length during `'a`.
        unsafe { str_arg(raw_date_words.ptr, raw_date_words.len, "snippet date words") }?
    };
    let argument_values = if struct_size >= FLASH_SNIPPET_RENDER_REQUEST_V2_SIZE {
        // SAFETY: `struct_size` covers the V2 fields, which the caller guarantees readable.
        let (ptr, count, reserved2) = unsafe {
            (
                std::ptr::addr_of!((*request).argument_values).read_unaligned(),
                std::ptr::addr_of!((*request).argument_count).read_unaligned(),
                std::ptr::addr_of!((*request).reserved2).read_unaligned(),
            )
        };
        if reserved2 != 0 {
            return Err(Error::InvalidArgument {
                what: "request.reserved2",
            });
        }
        let count = count as usize;
        if count > MAX_ARGUMENTS {
            return Err(Error::InvalidArgument {
                what: "request.argument_count",
            });
        }
        if count == 0 {
            Some(&[][..])
        } else {
            if ptr.is_null() {
                return Err(Error::InvalidArgument {
                    what: "request.argument_values",
                });
            }
            arg_buf.clear();
            arg_buf.reserve(count);
            for i in 0..count {
                // SAFETY: caller guarantees `count` readable `FlashStr`s at `ptr`.
                let item = unsafe { ptr.add(i).read_unaligned() };
                check_len(item.len, MAX_ARGUMENT_VALUE_BYTES, "argument value")?;
                // SAFETY: caller guarantees each argument string readable for its length.
                let s = unsafe { str_arg(item.ptr, item.len, "argument value") }?;
                arg_buf.push(s);
            }
            Some(arg_buf.as_slice())
        }
    } else {
        None
    };
    Ok(SnippetRenderRequest {
        flags,
        utc_offset_s,
        date_words,
        argument_values,
    })
}

/// Adds a snippet and writes its id (1 or more) to `*out_id` once the row is on disk.
///
/// `name` is trimmed, 1-256 bytes, no control characters; `keyword` is 2-64 characters (Unicode
/// scalars, at most 256 bytes) without whitespace, control characters or combining marks, matched
/// exactly and case-sensitively; `text` is 1-65536 bytes, control characters only `\n` `\r` `\t`.
/// A keyword that is the start of, equal to, or inside another snippet's keyword (or the reverse)
/// is `FLASH_STATUS_INVALID_ARGUMENT`; a keyword that only ends another one is allowed (the longer
/// one wins when both complete). More than 10 000 snippets, a NULL `core` or `out_id` and bad
/// UTF-8 are `FLASH_STATUS_INVALID_ARGUMENT`; a locked or damaged database is
/// `FLASH_STATUS_DATABASE_BUSY` / `FLASH_STATUS_DATABASE_CORRUPT`, and then nothing was written.
/// `*out_id` is 0 on failure. Ids are never reused. Thread-safe; waits for the writer thread.
///
/// # Safety
/// `core` must be NULL or a live handle; `name`, `keyword` and `text` must each be NULL or
/// readable for their length; `out_id` must be NULL or valid for writing an `int64_t`; `out_err`
/// must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_snippet_add(
    core: *const FlashCore,
    name: *const u8,
    name_len: usize,
    keyword: *const u8,
    keyword_len: usize,
    text: *const u8,
    text_len: usize,
    out_id: *mut i64,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let reset = || {
        if !out_id.is_null() {
            // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
            unsafe { out_id.write(0) };
        }
    };
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        if out_id.is_null() {
            return Err(Error::InvalidArgument { what: "out_id" });
        }
        check_len(name_len, MAX_NAME_BYTES, "snippet name")?;
        check_len(keyword_len, MAX_KEYWORD_BYTES, "snippet keyword")?;
        check_len(text_len, MAX_TEXT_BYTES, "snippet text")?;
        // SAFETY: the caller guarantees each string readable for its length.
        let name = unsafe { str_arg(name, name_len, "name") }?;
        // SAFETY: as above.
        let keyword = unsafe { str_arg(keyword, keyword_len, "keyword") }?;
        // SAFETY: as above.
        let text = unsafe { str_arg(text, text_len, "text") }?;
        let id = core.snippet_add(name, keyword, text)?;
        // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
        unsafe { out_id.write(id) };
        Ok(())
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}

/// Replaces snippet `id`'s name, keyword and text with the rules of `flash_snippet_add`; the
/// keyword conflict check runs only when the keyword changes. Returns once the change is on disk.
/// Unknown id is `FLASH_STATUS_NOT_FOUND`. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `name`, `keyword` and `text` must each be NULL or
/// readable for their length; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_snippet_update(
    core: *const FlashCore,
    id: i64,
    name: *const u8,
    name_len: usize,
    keyword: *const u8,
    keyword_len: usize,
    text: *const u8,
    text_len: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        check_len(name_len, MAX_NAME_BYTES, "snippet name")?;
        check_len(keyword_len, MAX_KEYWORD_BYTES, "snippet keyword")?;
        check_len(text_len, MAX_TEXT_BYTES, "snippet text")?;
        // SAFETY: the caller guarantees each string readable for its length.
        let name = unsafe { str_arg(name, name_len, "name") }?;
        // SAFETY: as above.
        let keyword = unsafe { str_arg(keyword, keyword_len, "keyword") }?;
        // SAFETY: as above.
        let text = unsafe { str_arg(text, text_len, "text") }?;
        core.snippet_update(id, name, keyword, text)
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Removes snippet `id` once the change is on disk, and the aliases and hotkey naming it from
/// config.toml (one `SETTINGS_CHANGED("commands")`); if that config step fails the snippet stays
/// removed, the call still returns `FLASH_STATUS_OK` and the error arrives as a
/// `FLASH_EVENT_KIND_ERROR` event. Unknown id is `FLASH_STATUS_NOT_FOUND`. Its id is never handed
/// out again. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_snippet_remove(
    core: *const FlashCore,
    id: i64,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        core.snippet_remove(id)
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Writes every snippet in id order as a `FLASH_LIST_KIND_SNIPPETS` block of `FlashSnippetRecord`s
/// to `*out_list`; freed with `flash_list_free`. `FLASH_SNIPPET_FLAG_DISABLED` marks a snippet
/// whose keyword conflicts with an older one (loaded from disk): it is listed and searchable, but
/// never expands. An empty list is a 24-byte block, never NULL. `*out_list` is NULL on any
/// failure; a NULL `core` or `out_list` is `FLASH_STATUS_INVALID_ARGUMENT`. Thread-safe and
/// lock-free.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_list` must be NULL or valid for writing one pointer;
/// `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_snippet_list(
    core: *const FlashCore,
    out_list: *mut *mut FlashListHeader,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: forwarded under this function's own contract.
    unsafe {
        list_export(core, out_list, out_err, |core| {
            snippets_block(&core.snippets()?)
        })
    }
}

/// Renders snippet template `text` with placeholder values and writes a one-record
/// `FLASH_LIST_KIND_SNIPPET_RENDER` block of `FlashSnippetRenderRecord` to `*out_list`; freed
/// with `flash_list_free`.
///
/// Supported placeholders: `{date}`, `{time}`, `{datetime}`, `{day}` (options `format`, `offset`),
/// `{clipboard}` (option `offset=0..99`), `{cursor}` (no options or modifiers), `{uuid}` (no
/// options; upper-case RFC 9562 v4), and `{snippet name="..."}` (exact name, lowest id wins, one
/// level, nested `{cursor}` removed). Supported modifiers (left to right): `uppercase`,
/// `lowercase`, `trim`, `percent-encode`, `json-stringify`, `raw`. Any unrecognized or invalid
/// placeholder stays literal.
///
/// Supported TR35 date pattern letters: `y`, `M`/`L` (1-4), `d` (1-2), `D` (1-3), `E` (1-4),
/// `a` (1-3), `h`/`H`/`K`/`k`/`m`/`s` (1-2), `S` (1-3), `Z` (1-3, 5), with `'...'` quoting and
/// `''` for a literal quote. `request->date_words` is either empty (built-in English: `d MMM y`,
/// `HH:mm`, `d MMM y HH:mm`) or 67 LF-separated lines (at most 16384 bytes total, 1-256 bytes per
/// line, no control chars): 3 default patterns, 12 wide + 12 abbrev format months, 12 wide + 12
/// abbrev standalone months, 7 wide + 7 abbrev weekdays Sunday first, AM, PM.
///
/// The first outer `{cursor}` sets `cursor_at` as a byte offset into the rendered text unless more
/// than 2000 Unicode scalars follow it, in which case `cursor_at` equals `text.len`. Input `text`
/// is 1-65536 bytes UTF-8 (control chars only `\n`, `\r`, `\t`); rendered output is capped at
/// 10 MiB + 64 KiB.
///
/// Requires a core started with `FLASH_CONFIG_FLAG_SNIPPET_TEMPLATES`. May read the disk and wait
/// up to 5 s for a queued clipboard write (`FLASH_STATUS_TIMEOUT`), so never call it on the key
/// thread or inside the event callback; it never takes the key-state mutex. `*out_list` is NULL
/// first and on every failure. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `text` must be NULL or readable for `text_len` bytes;
/// `request` must be NULL or readable for `request->struct_size` bytes with `date_words` readable
/// for its length; `out_list` and `out_err` must each be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_snippet_render(
    core: *const FlashCore,
    text: *const u8,
    text_len: usize,
    request: *const FlashSnippetRenderRequest,
    out_list: *mut *mut FlashListHeader,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: forwarded under this function's own contract; `list_export` resets `*out_list` to
    // NULL before running the closure and again on any failure.
    unsafe {
        list_export(core, out_list, out_err, |core| {
            check_len(text_len, MAX_TEXT_BYTES, "snippet text")?;
            let text = str_arg(text, text_len, "snippet text")?;
            let mut arg_buf = Vec::new();
            let req = read_render_request(request, &mut arg_buf)?;
            let rendered = core.snippet_render(text, &req)?;
            snippet_render_block(&rendered)
        })
    }
}

/// Adds (`input->id == 0`) or updates (`input->id > 0`) a snippet with optional keyword and tags,
/// writing its id to `*out_id` once committed. `*out_id` is 0 on any failure. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `input` must be NULL or readable for `input->struct_size`
/// bytes with all `FlashStr` buffers readable for their lengths; `out_id` must be NULL or valid
/// for writing an `int64_t`; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_snippet_put(
    core: *const FlashCore,
    input: *const FlashSnippetInput,
    out_id: *mut i64,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let reset = || {
        if !out_id.is_null() {
            // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
            unsafe { out_id.write(0) };
        }
    };
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        if input.is_null() {
            return Err(Error::InvalidArgument { what: "input" });
        }
        if out_id.is_null() {
            return Err(Error::InvalidArgument { what: "out_id" });
        }
        // SAFETY: non-NULL; reading the leading u32 alone is valid for any input version.
        let struct_size =
            unsafe { std::ptr::addr_of!((*input).struct_size).read_unaligned() } as usize;
        if struct_size < std::mem::size_of::<FlashSnippetInput>() {
            return Err(Error::InvalidArgument {
                what: "input.struct_size",
            });
        }
        // SAFETY: `struct_size` covers the full `FlashSnippetInput`.
        let raw = unsafe { input.read_unaligned() };
        if raw.reserved != 0 {
            return Err(Error::InvalidArgument {
                what: "input.reserved",
            });
        }
        check_len(raw.name.len, MAX_NAME_BYTES, "snippet name")?;
        check_len(raw.keyword.len, MAX_KEYWORD_BYTES, "snippet keyword")?;
        check_len(raw.text.len, MAX_TEXT_BYTES, "snippet text")?;
        // SAFETY: caller guarantees each string readable for its length.
        let name = unsafe { str_arg(raw.name.ptr, raw.name.len, "name") }?;
        // SAFETY: caller guarantees `keyword` is valid for its length when non-null.
        let keyword = unsafe { str_arg(raw.keyword.ptr, raw.keyword.len, "keyword") }?;
        // SAFETY: caller guarantees `text` is valid for its length when non-null.
        let text = unsafe { str_arg(raw.text.ptr, raw.text.len, "text") }?;
        // SAFETY: caller guarantees `tags` is valid for its length when non-null.
        let tags = unsafe { str_arg(raw.tags.ptr, raw.tags.len, "tags") }?;
        let id = core.snippet_put(&SnippetInput {
            id: raw.id,
            name,
            keyword,
            text,
            tags,
        })?;
        // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
        unsafe { out_id.write(id) };
        Ok(())
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}

/// Writes the `{argument}` declarations of `item_key` as a `FLASH_LIST_KIND_ARGUMENTS` block of
/// `FlashArgumentRecord`s to `*out_list`; freed with `flash_list_free`. RAM only; thread-safe and
/// allowed inside the event callback.
///
/// # Safety
/// `core` must be NULL or a live handle; `item_key` must be NULL or readable for `item_key_len`
/// bytes; `out_list` and `out_err` must each be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_item_arguments(
    core: *const FlashCore,
    item_key: *const u8,
    item_key_len: usize,
    out_list: *mut *mut FlashListHeader,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: forwarded under this function's own contract.
    unsafe {
        list_export(core, out_list, out_err, |core| {
            let key = str_arg(item_key, item_key_len, "item_key")?;
            let args = core.item_arguments(key)?;
            arguments_block(&args)
        })
    }
}
