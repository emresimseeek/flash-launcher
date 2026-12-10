//! OS lookup ABI enums and limits re-exported through `crate::abi`.

use crate::abi::Scope;

/// Kind of OS lookup (`Translate` or `Define`). Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LookupKind {
    /// On-device text translation.
    Translate = 1,
    /// System dictionary definition lookup.
    Define = 2,
}

impl LookupKind {
    /// The lookup kind with this ABI number, if there is one.
    #[must_use]
    pub fn from_u32(value: u32) -> Option<LookupKind> {
        match value {
            1 => Some(LookupKind::Translate),
            2 => Some(LookupKind::Define),
            _ => None,
        }
    }

    /// The search scope served by this lookup kind.
    #[must_use]
    pub const fn scope(self) -> Scope {
        match self {
            LookupKind::Translate => Scope::Translate,
            LookupKind::Define => Scope::Define,
        }
    }
}

/// Outcome of an OS lookup reported by the app. Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LookupStatus {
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

impl LookupStatus {
    /// The lookup status with this ABI number, if there is one.
    #[must_use]
    pub fn from_u32(value: u32) -> Option<LookupStatus> {
        match value {
            0 => Some(LookupStatus::Ok),
            1 => Some(LookupStatus::NoResult),
            2 => Some(LookupStatus::NotInstalled),
            3 => Some(LookupStatus::Unsupported),
            4 => Some(LookupStatus::SameLanguage),
            5 => Some(LookupStatus::Undetected),
            6 => Some(LookupStatus::TooLong),
            7 => Some(LookupStatus::Failed),
            _ => None,
        }
    }
}

/// Maximum UTF-8 bytes kept for a lookup result (64 KiB): covers long dictionary entries while
/// keeping per-key result block copies small.
pub const MAX_LOOKUP_RESULT_BYTES: usize = 65_536;
/// Maximum UTF-8 bytes accepted for a language display name in a lookup answer.
pub const MAX_LOOKUP_NAME_BYTES: usize = 256;

/// Input passed from the app through `flash_lookup_answer` (retained for Bridge v1 ABI).
#[derive(Debug, Clone, Copy)]
pub struct LookupAnswerInput<'a> {
    /// Which lookup produced this answer.
    pub kind: LookupKind,
    /// Outcome reported by the OS service.
    pub status: LookupStatus,
    /// The input text the app looked up, as sent.
    pub source: &'a str,
    /// Translation or definition text.
    pub result: &'a str,
    /// Dictionary headword matched by Define Word.
    pub term: &'a str,
    /// Source language display name (Translate).
    pub from_name: &'a str,
    /// Target language display name (Translate).
    pub to_name: &'a str,
}
