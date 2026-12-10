//! Types for Translate and Define Word lookup answers (`flash_lookup_answer`).

use super::status::FlashStr;

/// Which OS lookup produced an answer. 0 is never valid; append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashLookupKind {
    /// On-device text translation.
    Translate = 1,
    /// System dictionary definition lookup.
    Define = 2,
}

/// Outcome of an OS lookup reported by the app. Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashLookupStatus {
    /// `result` holds the translation or definition.
    Ok = 0,
    /// Define: no active dictionary has the term.
    NoResult = 1,
    /// Translate: a language of the pair is not downloaded.
    NotInstalled = 2,
    /// Translate: the pair is not available on this Mac.
    Unsupported = 3,
    /// Translate: text is already in the target language and no secondary language is set.
    SameLanguage = 4,
    /// Translate: the source language could not be identified.
    Undetected = 5,
    /// The input exceeds the app's limit for this kind.
    TooLong = 6,
    /// The OS service failed.
    Failed = 7,
}

/// Lookup answer passed to `flash_lookup_answer`, 96 bytes, align 8. Borrowed for the call only.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashLookupAnswer {
    /// `sizeof(FlashLookupAnswer)` as the caller filled it; must be at least 96.
    pub struct_size: u32,
    /// A `FlashLookupKind` value.
    pub kind: u32,
    /// A `FlashLookupStatus` value.
    pub status: u32,
    /// Must be 0; reserved for future fields.
    pub reserved: u32,
    /// The text the app looked up, as sent; non-empty UTF-8, cut to 1024 bytes as the match key.
    pub source: FlashStr,
    /// The translation or definition; non-empty UTF-8 only when `status == OK`, cut to 65,536 bytes.
    pub result: FlashStr,
    /// Define: the word or phrase the dictionary matched; at most 1024 bytes.
    pub term: FlashStr,
    /// Translate: source language display name; at most 256 bytes.
    pub from_name: FlashStr,
    /// Translate: target language display name; at most 256 bytes.
    pub to_name: FlashStr,
}

/// Minimum `struct_size` accepted for `FlashLookupAnswer`.
pub(crate) const FLASH_LOOKUP_ANSWER_SIZE: usize = 96;

const _: () = assert!(std::mem::size_of::<FlashLookupAnswer>() == FLASH_LOOKUP_ANSWER_SIZE);
const _: () = assert!(std::mem::align_of::<FlashLookupAnswer>() == 8);
const _: () = assert!(std::mem::offset_of!(FlashLookupAnswer, struct_size) == 0);
const _: () = assert!(std::mem::offset_of!(FlashLookupAnswer, kind) == 4);
const _: () = assert!(std::mem::offset_of!(FlashLookupAnswer, status) == 8);
const _: () = assert!(std::mem::offset_of!(FlashLookupAnswer, reserved) == 12);
const _: () = assert!(std::mem::offset_of!(FlashLookupAnswer, source) == 16);
const _: () = assert!(std::mem::offset_of!(FlashLookupAnswer, result) == 32);
const _: () = assert!(std::mem::offset_of!(FlashLookupAnswer, term) == 48);
const _: () = assert!(std::mem::offset_of!(FlashLookupAnswer, from_name) == 64);
const _: () = assert!(std::mem::offset_of!(FlashLookupAnswer, to_name) == 80);
const _: () =
    assert!(FlashLookupKind::Translate as u32 == flash_core::LookupKind::Translate as u32);
const _: () = assert!(FlashLookupKind::Define as u32 == flash_core::LookupKind::Define as u32);
const _: () = assert!(FlashLookupStatus::Ok as u32 == flash_core::LookupStatus::Ok as u32);
const _: () = assert!(FlashLookupStatus::Failed as u32 == flash_core::LookupStatus::Failed as u32);
