//! Wire types for store install tickets, plugin ratings, and plugin reports.
//!
//! Every type carrying an install `ticket` redacts it as `***` in `Debug` output because once used
//! a ticket links an installation to an account.

use serde::{Deserialize, Serialize};

use crate::redact::redacted_debug;

/// Maximum encoded byte length of an install ticket, shared between client and server validation.
pub const TICKET_BYTES: usize = 256;

/// Request body for `POST /v1/store/tickets`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TicketRequest {
    pub plugin: String,
}

/// Response body for `POST /v1/store/tickets`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[non_exhaustive]
pub struct TicketResponse {
    pub ticket: String,
}
redacted_debug!(TicketResponse { ; ticket });

impl TicketResponse {
    #[must_use]
    pub fn new(ticket: String) -> Self {
        Self { ticket }
    }
}

/// Request body for `PUT /v1/store/plugins/{author}/{name}/rating`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RatingRequest {
    pub stars: u8,
    pub version: String,
    pub ticket: String,
}
redacted_debug!(RatingRequest { stars, version ; ticket });

/// Category chosen when reporting a store plugin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum ReportReason {
    Malicious,
    Misleading,
    Offensive,
    Legal,
    Broken,
    /// A reason newer than this crate. Writers never emit it.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl ReportReason {
    /// The wire name, in snake case.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Malicious => "malicious",
            Self::Misleading => "misleading",
            Self::Offensive => "offensive",
            Self::Legal => "legal",
            Self::Broken => "broken",
            Self::Unknown => "unknown",
        }
    }
}

/// Request body for `PUT /v1/store/plugins/{author}/{name}/report`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ReportRequest {
    pub reason: ReportReason,
    pub version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ticket: Option<String>,
}
redacted_debug!(ReportRequest { reason, version ; ticket });

/// The signed-in account's own rating for a plugin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[non_exhaustive]
pub struct OwnRating {
    pub stars: u8,
    pub rated_at: i64,
}

impl OwnRating {
    #[must_use]
    pub const fn new(stars: u8, rated_at: i64) -> Self {
        Self { stars, rated_at }
    }
}

/// The signed-in account's own report for a plugin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[non_exhaustive]
pub struct OwnReport {
    pub reason: ReportReason,
    pub reported_at: i64,
}

impl OwnReport {
    #[must_use]
    pub const fn new(reason: ReportReason, reported_at: i64) -> Self {
        Self {
            reason,
            reported_at,
        }
    }
}

/// Response body for `GET /v1/store/plugins/{author}/{name}/feedback`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[non_exhaustive]
pub struct FeedbackState {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating: Option<OwnRating>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report: Option<OwnReport>,
}

impl FeedbackState {
    #[must_use]
    pub const fn new(rating: Option<OwnRating>, report: Option<OwnReport>) -> Self {
        Self { rating, report }
    }
}
