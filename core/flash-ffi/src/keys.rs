//! The key path across the bridge: one call per typed key, the
//! decision in the same call.

use flash_core::abi::{DecisionKind, ExpandMode, KeyKind};
use flash_core::{Error, Key, KeyDecision};

use crate::boundary::boundary_with_reset;
use crate::core::core_ref;
use crate::string::{EMPTY_STR, borrowed_str};
use crate::types::{FlashCore, FlashError, FlashKeyDecision, FlashStatus};

const NONE: FlashKeyDecision = FlashKeyDecision {
    kind: DecisionKind::None as u32,
    erase: 0,
    cursor_back: 0,
    mode: ExpandMode::None as u32,
    text: EMPTY_STR,
};

// Every check runs before the core sees the key, so invalid input never reaches the window.
fn key_of(kind: u32, ch: u32) -> Result<Key, Error> {
    let bad = || Error::InvalidArgument { what: "key" };
    match KeyKind::from_u32(kind).ok_or_else(bad)? {
        KeyKind::Char => char::from_u32(ch).map(Key::Char).ok_or_else(bad),
        _ if ch != 0 => Err(bad()),
        KeyKind::Backspace => Ok(Key::Backspace),
        KeyKind::Enter => Ok(Key::Enter),
        KeyKind::Other => Ok(Key::Other),
    }
}

/// One key the user typed, in order: `kind` is a `FlashKeyKind`; `ch` is the Unicode
/// scalar for `FLASH_KEY_KIND_CHAR` and must be 0 for the other kinds. Call it from one thread only
/// (the key monitor's), for every key, in order. Returns at once: it never waits for the disk,
/// search or settings, and allocates nothing. `*out_decision` is `FLASH_DECISION_KIND_NONE` for
/// almost every key; on `EXPAND` the app deletes `erase` characters and inserts `text` by typing
/// (`FLASH_EXPAND_MODE_TYPE`) or by clipboard paste (`FLASH_EXPAND_MODE_PASTE`); on
/// `EXPAND_TEMPLATE` (only with `FLASH_CONFIG_FLAG_SNIPPET_TEMPLATES`) `mode` is
/// `FLASH_EXPAND_MODE_NONE` and the app copies `text`, renders it off the key thread via
/// `flash_snippet_render`, deletes `erase` characters, inserts the rendered text, and sends
/// `FLASH_KEY_KIND_OTHER` on every outcome. `text` is
/// borrowed: valid until the next `flash_key_typed` on this core or `flash_core_free`, never freed
/// by the app; `cursor_back` is reserved and always 0. The core ignores its own expansion when the
/// app's synthetic keys come back. An invalid kind, a CHAR that is not a Unicode scalar, a non-zero
/// `ch` for another kind, or a NULL `core` / `out_decision` is `FLASH_STATUS_INVALID_ARGUMENT` and
/// changes nothing; after free started it is `FLASH_STATUS_CANCELLED`. On any failure
/// `*out_decision` is all zeros (`FLASH_DECISION_KIND_NONE`, text `{NULL, 0}`). Typed text is never
/// stored or logged. While `[snippets] expand` is false every key answers
/// `FLASH_DECISION_KIND_NONE`.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_decision` must be NULL or valid for writing one
/// `FlashKeyDecision`; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_key_typed(
    core: *const FlashCore,
    kind: u32,
    ch: u32,
    out_decision: *mut FlashKeyDecision,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let reset = || {
        if !out_decision.is_null() {
            // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
            unsafe { out_decision.write(NONE) };
        }
    };
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        if out_decision.is_null() {
            return Err(Error::InvalidArgument {
                what: "out_decision",
            });
        }
        let key = key_of(kind, ch)?;
        match core.key_typed(key)? {
            KeyDecision::None => {}
            KeyDecision::Expand(e) => {
                // The pointer stays valid after this `Arc` clone is dropped: the snippets plugin
                // pins the same text until the next key or the core's free.
                let decision = FlashKeyDecision {
                    kind: DecisionKind::Expand as u32,
                    erase: e.erase,
                    cursor_back: 0,
                    mode: e.mode as u32,
                    text: borrowed_str(&e.text),
                };
                // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
                unsafe { out_decision.write(decision) };
            }
            KeyDecision::ExpandTemplate { erase, text } => {
                let decision = FlashKeyDecision {
                    kind: DecisionKind::ExpandTemplate as u32,
                    erase,
                    cursor_back: 0,
                    mode: ExpandMode::None as u32,
                    text: borrowed_str(&text),
                };
                // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
                unsafe { out_decision.write(decision) };
            }
            KeyDecision::ExpandThenKey(e) => {
                let decision = FlashKeyDecision {
                    kind: DecisionKind::ExpandThenKey as u32,
                    erase: e.erase,
                    cursor_back: 0,
                    mode: e.mode as u32,
                    text: borrowed_str(&e.text),
                };
                // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
                unsafe { out_decision.write(decision) };
            }
            KeyDecision::ExpandTemplateThenKey { erase, text } => {
                let decision = FlashKeyDecision {
                    kind: DecisionKind::ExpandTemplateThenKey as u32,
                    erase,
                    cursor_back: 0,
                    mode: ExpandMode::None as u32,
                    text: borrowed_str(&text),
                };
                // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
                unsafe { out_decision.write(decision) };
            }
            KeyDecision::ExpandArguments { erase, snippet_id } => {
                let decision = FlashKeyDecision {
                    kind: DecisionKind::ExpandArguments as u32,
                    erase,
                    cursor_back: 0,
                    mode: ExpandMode::None as u32,
                    text: borrowed_str(&snippet_id),
                };
                // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
                unsafe { out_decision.write(decision) };
            }
            KeyDecision::ExpandArgumentsThenKey { erase, snippet_id } => {
                let decision = FlashKeyDecision {
                    kind: DecisionKind::ExpandArgumentsThenKey as u32,
                    erase,
                    cursor_back: 0,
                    mode: ExpandMode::None as u32,
                    text: borrowed_str(&snippet_id),
                };
                // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
                unsafe { out_decision.write(decision) };
            }
        }
        Ok(())
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}
