//! Wire types, item keys, limits and conflict resolution shared between the desktop sync engine
//! and the cloud sync API.
//!
//! Every type carrying an item `value` redacts it as `***` in `Debug` output because values hold
//! user settings, snippets and quicklinks.

mod key;
pub mod limits;
pub mod rule;

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::redact::redacted_debug;

pub use key::{ItemKey, ItemKeyError, ItemKind, Scope};

/// Account sync position embedded in `GET /v1/account` so periodic account reads detect remote
/// changes without an extra request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[non_exhaustive]
pub struct SyncMarker {
    pub generation: u32,
    pub revision: i64,
}

impl SyncMarker {
    #[must_use]
    pub const fn new(generation: u32, revision: i64) -> Self {
        Self {
            generation,
            revision,
        }
    }
}

/// Request body for `POST /v1/sync/changes`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PushRequest {
    pub generation: u32,
    /// Client clock when the push was sent, in Unix seconds.
    pub sent_at: i64,
    /// When `true`, existing server heads win instead of being overwritten by a first-sync upload.
    #[serde(default)]
    pub merge: bool,
    pub changes: Vec<Change>,
}

/// One item mutation inside a [`PushRequest`].
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Change {
    pub key: String,
    pub base_revision: i64,
    /// Client clock when the edit happened, in Unix seconds (`0` for a device-made default).
    pub changed_at: i64,
    #[serde(default)]
    pub deleted: bool,
    /// Opaque UTF-8 JSON value text; absent exactly when `deleted` is `true`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
}
redacted_debug!(Change { key, base_revision, changed_at, deleted ; value });

/// Response body for `POST /v1/sync/changes`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[non_exhaustive]
pub struct PushReply {
    pub generation: u32,
    pub revision: i64,
    /// One outcome per change, in the request's order.
    pub results: Vec<ChangeResult>,
}

impl PushReply {
    #[must_use]
    pub fn new(generation: u32, revision: i64, results: Vec<ChangeResult>) -> Self {
        Self {
            generation,
            revision,
            results,
        }
    }
}

/// Per-change outcome returned in [`PushReply::results`].
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(tag = "status", rename_all = "snake_case")]
#[non_exhaustive]
pub enum ChangeResult {
    /// Accepted as the new head at `revision`.
    Applied { revision: i64 },
    /// Matched the current head (or tombstone with no head); nothing was written.
    Same { revision: i64 },
    /// Rejected in favour of the stored head, returned here so the client can apply it.
    Kept {
        revision: i64,
        changed_at: i64,
        deleted: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        value: Option<String>,
    },
    /// A status newer than this crate. The server never sends it.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl fmt::Debug for ChangeResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Applied { revision } => f
                .debug_struct("Applied")
                .field("revision", revision)
                .finish(),
            Self::Same { revision } => f.debug_struct("Same").field("revision", revision).finish(),
            Self::Kept {
                revision,
                changed_at,
                deleted,
                ..
            } => f
                .debug_struct("Kept")
                .field("revision", revision)
                .field("changed_at", changed_at)
                .field("deleted", deleted)
                .field("value", &crate::redact::Redacted)
                .finish(),
            Self::Unknown => f.write_str("Unknown"),
        }
    }
}

/// Response body for `GET /v1/sync/changes`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[non_exhaustive]
pub struct ChangesPage {
    pub generation: u32,
    pub revision: i64,
    pub pruned_through: i64,
    pub items: Vec<ItemState>,
    pub has_more: bool,
}

impl ChangesPage {
    #[must_use]
    pub fn new(
        generation: u32,
        revision: i64,
        pruned_through: i64,
        items: Vec<ItemState>,
        has_more: bool,
    ) -> Self {
        Self {
            generation,
            revision,
            pruned_through,
            items,
            has_more,
        }
    }
}

/// Current head state of one synced item returned in [`ChangesPage::items`].
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[non_exhaustive]
pub struct ItemState {
    pub key: String,
    pub revision: i64,
    /// Effective change time in Unix seconds.
    pub changed_at: i64,
    pub deleted: bool,
    /// Opaque UTF-8 JSON value text; absent when `deleted` is `true`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
}
redacted_debug!(ItemState { key, revision, changed_at, deleted ; value });

impl ItemState {
    #[must_use]
    pub fn new(
        key: String,
        revision: i64,
        changed_at: i64,
        deleted: bool,
        value: Option<String>,
    ) -> Self {
        Self {
            key,
            revision,
            changed_at,
            deleted,
            value,
        }
    }
}

/// Response body for `GET /v1/sync` and `DELETE /v1/sync`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[non_exhaustive]
pub struct SyncSummary {
    pub generation: u32,
    pub revision: i64,
    /// Stable opaque account reference so clients detect account switches without internal ids.
    pub account_ref: String,
    pub items_used: u32,
    pub items_limit: u32,
    pub bytes_used: u64,
    pub bytes_limit: u64,
    pub conflicts: u32,
}

/// Fields used to construct a [`SyncSummary`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncSummaryParts {
    pub generation: u32,
    pub revision: i64,
    pub account_ref: String,
    pub items_used: u32,
    pub items_limit: u32,
    pub bytes_used: u64,
    pub bytes_limit: u64,
    pub conflicts: u32,
}

impl SyncSummary {
    #[must_use]
    pub fn new(parts: SyncSummaryParts) -> Self {
        let SyncSummaryParts {
            generation,
            revision,
            account_ref,
            items_used,
            items_limit,
            bytes_used,
            bytes_limit,
            conflicts,
        } = parts;
        Self {
            generation,
            revision,
            account_ref,
            items_used,
            items_limit,
            bytes_used,
            bytes_limit,
            conflicts,
        }
    }
}

/// One retained losing version returned by `GET /v1/sync/conflicts`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[non_exhaustive]
pub struct Conflict {
    pub id: i64,
    pub key: String,
    /// Effective change time of the losing version, in Unix seconds.
    pub changed_at: i64,
    /// When the conflict occurred, in Unix seconds.
    pub lost_at: i64,
    /// When the conflict copy expires and may be swept, in Unix seconds.
    pub kept_until: i64,
    /// Opaque UTF-8 JSON value text (a conflict copy is never a tombstone).
    pub value: String,
}
redacted_debug!(Conflict { id, key, changed_at, lost_at, kept_until ; value });

/// Fields used to construct a [`Conflict`].
#[derive(Clone, PartialEq, Eq)]
pub struct ConflictParts {
    pub id: i64,
    pub key: String,
    pub changed_at: i64,
    pub lost_at: i64,
    pub kept_until: i64,
    pub value: String,
}
redacted_debug!(ConflictParts { id, key, changed_at, lost_at, kept_until ; value });

impl Conflict {
    #[must_use]
    pub fn new(parts: ConflictParts) -> Self {
        let ConflictParts {
            id,
            key,
            changed_at,
            lost_at,
            kept_until,
            value,
        } = parts;
        Self {
            id,
            key,
            changed_at,
            lost_at,
            kept_until,
            value,
        }
    }
}
