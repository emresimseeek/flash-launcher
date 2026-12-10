//! Plugin store wire types: plugin identifiers, `SemVer` 2.0.0 versions, check/build/audit reports,
//! signed index schemas, signing envelopes, and submission/approval HTTP bodies.

pub mod envelope;
pub mod feedback;
mod id;
pub mod index;
pub mod ratings;
mod report;
mod version;

use serde::{Deserialize, Serialize};

pub use envelope::{
    ED25519_PUBLIC_KEY_BYTES, ED25519_SIGNATURE_BYTES, EnvelopeRejected, INDEX_BYTES,
    INDEX_CERT_BYTES, INDEX_LIFETIME_S, INDEX_PAYLOAD_TYPE, IndexEnvelope, IndexHead,
    KEY_CERT_PAYLOAD_TYPE, KeyCert, SIGNED_INDEX_CONTENT_TYPE, STORE_ROOT_KEY, ToolchainInfo,
    ToolchainInfoParts, TrustState, VERDICT_BODY_BYTES, VERDICT_PAYLOAD_TYPE, VerdictBody,
    VerdictBodyParts, VerdictEnvelope, VerdictOutcome, decode_hex_fixed, decode_index_envelope,
    decode_verdict_envelope, dsse_pae, encode_hex_lower, encode_index_envelope,
    encode_verdict_envelope,
};
pub use feedback::{
    FeedbackState, OwnRating, OwnReport, RatingRequest, ReportReason, ReportRequest, TICKET_BYTES,
    TicketRequest, TicketResponse,
};
pub use id::{PLUGIN_ID_PART_BYTES, ParsePluginIdError, PluginId};
pub use index::{
    BlobRef, INDEX_FORMAT, INDEX_VERSIONS_PER_PLUGIN, IndexBody, IndexLocalNetwork,
    IndexPermissions, IndexPermissionsParts, IndexPlugin, IndexPluginParts, IndexVersion,
    IndexVersionParts, LISTING_BYTES, Listing, ListingMedia, Platform, QuarantinedEntry,
    RevokeReason, RevokedEntry,
};
pub use ratings::{PluginRatingEntry, RATINGS_FORMAT, RATINGS_SHOWN_MIN, StoreRatingsFile};
pub use report::{BundleSummary, Finding, FindingParts, Report, Severity};
pub use version::{ParseVersionError, VERSION_MAX_BYTES, Version};

/// Whether a store submission came from an author publish or a toolchain rebuild.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum SubmissionKind {
    Publish,
    Rebuild,
    /// A kind newer than this crate. Writers never emit it.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl SubmissionKind {
    /// The wire name, in snake case.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Publish => "publish",
            Self::Rebuild => "rebuild",
            Self::Unknown => "unknown",
        }
    }
}

/// Lifecycle state of a store submission.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum SubmissionState {
    Queued,
    Claimed,
    Approved,
    Rejected,
    Failed,
    Superseded,
    /// A state newer than this crate. Writers never emit it.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl SubmissionState {
    /// The wire name, in snake case.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Claimed => "claimed",
            Self::Approved => "approved",
            Self::Rejected => "rejected",
            Self::Failed => "failed",
            Self::Superseded => "superseded",
            Self::Unknown => "unknown",
        }
    }
}

/// Active processing stage reported by the approval worker while a job is claimed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum SubmissionStage {
    Checking,
    Building,
    Auditing,
    Packaging,
    /// A stage newer than this crate. Writers never emit it.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl SubmissionStage {
    /// The wire name, in snake case.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Checking => "checking",
            Self::Building => "building",
            Self::Auditing => "auditing",
            Self::Packaging => "packaging",
            Self::Unknown => "unknown",
        }
    }
}

/// Trust tier assigned to an approved plugin version, governing cooldown and staged rollout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum StoreTier {
    New,
    Established,
    /// A tier newer than this crate. Writers never emit it.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl StoreTier {
    /// The wire name, in snake case.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::New => "new",
            Self::Established => "established",
            Self::Unknown => "unknown",
        }
    }
}

/// Answer to `POST /v1/store/submissions` (202 Accepted).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[non_exhaustive]
pub struct SubmissionAccepted {
    pub id: i64,
    pub state: SubmissionState,
}

impl SubmissionAccepted {
    #[must_use]
    pub const fn new(id: i64, state: SubmissionState) -> Self {
        Self { id, state }
    }
}

/// Answer to `GET /v1/store/submissions/{id}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct SubmissionStatus {
    pub id: i64,
    pub state: SubmissionState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage: Option<SubmissionStage>,
    #[serde(default)]
    pub findings: Vec<Finding>,
    pub version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tier: Option<StoreTier>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listed_from: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// Fields used to construct a [`SubmissionStatus`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubmissionStatusParts {
    pub id: i64,
    pub state: SubmissionState,
    pub stage: Option<SubmissionStage>,
    pub findings: Vec<Finding>,
    pub version: String,
    pub tier: Option<StoreTier>,
    pub listed_from: Option<i64>,
    pub message: Option<String>,
}

impl SubmissionStatus {
    #[must_use]
    pub fn new(parts: SubmissionStatusParts) -> Self {
        let SubmissionStatusParts {
            id,
            state,
            stage,
            findings,
            version,
            tier,
            listed_from,
            message,
        } = parts;
        Self {
            id,
            state,
            stage,
            findings,
            version,
            tier,
            listed_from,
            message,
        }
    }
}

/// Public summary of another author's listed plugin, sent in an approval job's catalog snapshot
/// for confusable-name and similarity checks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[non_exhaustive]
pub struct CatalogEntry {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keyword: Option<String>,
    pub description: String,
}

impl CatalogEntry {
    #[must_use]
    pub fn new(id: String, name: String, keyword: Option<String>, description: String) -> Self {
        Self {
            id,
            name,
            keyword,
            description,
        }
    }
}

/// Job payload returned by `POST /approval/v1/jobs/claim`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct ApprovalJob {
    pub submission: i64,
    pub kind: SubmissionKind,
    pub plugin: String,
    pub version: String,
    pub source: BlobRef,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_manifest: Option<String>,
    #[serde(default)]
    pub catalog: Vec<CatalogEntry>,
    pub toolchain: String,
}

/// Fields used to construct an [`ApprovalJob`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApprovalJobParts {
    pub submission: i64,
    pub kind: SubmissionKind,
    pub plugin: String,
    pub version: String,
    pub source: BlobRef,
    pub previous_manifest: Option<String>,
    pub catalog: Vec<CatalogEntry>,
    pub toolchain: String,
}

impl ApprovalJob {
    #[must_use]
    pub fn new(parts: ApprovalJobParts) -> Self {
        let ApprovalJobParts {
            submission,
            kind,
            plugin,
            version,
            source,
            previous_manifest,
            catalog,
            toolchain,
        } = parts;
        Self {
            submission,
            kind,
            plugin,
            version,
            source,
            previous_manifest,
            catalog,
            toolchain,
        }
    }
}

/// Request body for `POST /approval/v1/jobs/{id}/stage`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct StageUpdateRequest {
    pub stage: SubmissionStage,
}
