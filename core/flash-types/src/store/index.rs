//! Signed store index body and per-version listing wire schemas.
//!
//! Inside format 1 only additive members are introduced, so none of these structs use
//! `deny_unknown_fields` and every enum carries an `Unknown` fallback variant.

use serde::{Deserialize, Serialize};

/// Schema version number of the signed index body.
pub const INDEX_FORMAT: u32 = 1;
/// Maximum number of versions listed per plugin in the signed index (the rolling-out version,
/// the newest fully rolled-out version below it, and one fallback for older app API versions).
pub const INDEX_VERSIONS_PER_PLUGIN: usize = 3;
/// Maximum size in bytes of a per-version listing blob (256 KiB).
pub const LISTING_BYTES: usize = 256 * 1024;

/// Operating systems a store plugin can target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Platform {
    Macos,
    Windows,
    Linux,
    /// A platform newer than this crate. Writers never emit it.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl Platform {
    /// The wire name, in snake case.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Macos => "macos",
            Self::Windows => "windows",
            Self::Linux => "linux",
            Self::Unknown => "unknown",
        }
    }
}

/// Content-addressed blob reference by lowercase SHA-256 hex digest and byte length.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[non_exhaustive]
pub struct BlobRef {
    pub sha256: String,
    pub size: u64,
}

impl BlobRef {
    #[must_use]
    pub fn new(sha256: String, size: u64) -> Self {
        Self { sha256, size }
    }
}

/// Why a plugin or version was placed on the signed kill list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum RevokeReason {
    Malware,
    Abuse,
    Legal,
    Broken,
    /// A reason newer than this crate. Writers never emit it.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl RevokeReason {
    /// The wire name, in snake case.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Malware => "malware",
            Self::Abuse => "abuse",
            Self::Legal => "legal",
            Self::Broken => "broken",
            Self::Unknown => "unknown",
        }
    }
}

/// Local network endpoints (`host:port`) a listed version declares, split like the manifest's
/// `permissions.localNetwork`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[non_exhaustive]
pub struct IndexLocalNetwork {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub loopback: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lan: Vec<String>,
}

impl IndexLocalNetwork {
    /// True when neither list names an endpoint.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.loopback.is_empty() && self.lan.is_empty()
    }
}

/// Every permission a listed version declares besides `network`, in the manifest's wire names.
///
/// It is signed with the index so a client can hold the downloaded package to exactly what the
/// listing showed. Kinds stay plain strings so this crate does not follow the plugin protocol's
/// enums; a kind newer than the reader is ignored like any unknown member.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct IndexPermissions {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub input: Vec<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub measure: bool,
    #[serde(default, skip_serializing_if = "IndexLocalNetwork::is_empty")]
    pub local_network: IndexLocalNetwork,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub system: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub data: Vec<String>,
}

/// Fields used to construct an [`IndexPermissions`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IndexPermissionsParts {
    pub files: Vec<String>,
    pub input: Vec<String>,
    pub measure: bool,
    pub loopback: Vec<String>,
    pub lan: Vec<String>,
    pub system: Vec<String>,
    pub data: Vec<String>,
}

impl IndexPermissions {
    /// Builds the set in its one canonical spelling: every list sorted and free of repeats.
    #[must_use]
    pub fn new(parts: IndexPermissionsParts) -> Self {
        let IndexPermissionsParts {
            files,
            input,
            measure,
            loopback,
            lan,
            system,
            data,
        } = parts;
        Self {
            files,
            input,
            measure,
            local_network: IndexLocalNetwork { loopback, lan },
            system,
            data,
        }
        .normalized()
    }

    /// The same set with every list sorted and free of repeats, so two spellings of one set
    /// compare equal.
    #[must_use]
    pub fn normalized(mut self) -> Self {
        for list in [
            &mut self.files,
            &mut self.input,
            &mut self.local_network.loopback,
            &mut self.local_network.lan,
            &mut self.system,
            &mut self.data,
        ] {
            list.sort();
            list.dedup();
        }
        self
    }
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's skip_serializing_if passes a reference"
)]
fn is_false(value: &bool) -> bool {
    !*value
}

/// One listed version of a plugin inside the signed index.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct IndexVersion {
    pub version: String,
    pub build: u32,
    pub api: String,
    pub package: BlobRef,
    pub source: BlobRef,
    pub listing: BlobRef,
    /// Optional content-addressed PNG icon blob for displaying the plugin before installation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<BlobRef>,
    #[serde(default)]
    pub network: Vec<String>,
    /// Absent in indexes signed before the field existed; the client then checks `network` only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permissions: Option<IndexPermissions>,
    pub rollout_percent: u8,
    pub listed_at: i64,
}

/// Fields used to construct an [`IndexVersion`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexVersionParts {
    pub version: String,
    pub build: u32,
    pub api: String,
    pub package: BlobRef,
    pub source: BlobRef,
    pub listing: BlobRef,
    pub network: Vec<String>,
    pub permissions: Option<IndexPermissions>,
    pub rollout_percent: u8,
    pub listed_at: i64,
}

impl IndexVersion {
    #[must_use]
    pub fn new(parts: IndexVersionParts) -> Self {
        let IndexVersionParts {
            version,
            build,
            api,
            package,
            source,
            listing,
            network,
            permissions,
            rollout_percent,
            listed_at,
        } = parts;
        Self {
            version,
            build,
            api,
            package,
            source,
            listing,
            icon: None,
            network,
            permissions,
            rollout_percent,
            listed_at,
        }
    }

    #[must_use]
    pub fn with_icon(mut self, icon: Option<BlobRef>) -> Self {
        self.icon = icon;
        self
    }
}

/// One plugin entry inside the signed store index.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct IndexPlugin {
    pub id: String,
    pub name: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keyword: Option<String>,
    pub platforms: Vec<Platform>,
    pub verified: bool,
    pub unmaintained: bool,
    pub versions: Vec<IndexVersion>,
}

/// Fields used to construct an [`IndexPlugin`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexPluginParts {
    pub id: String,
    pub name: String,
    pub description: String,
    pub keyword: Option<String>,
    pub platforms: Vec<Platform>,
    pub verified: bool,
    pub unmaintained: bool,
    pub versions: Vec<IndexVersion>,
}

impl IndexPlugin {
    #[must_use]
    pub fn new(parts: IndexPluginParts) -> Self {
        let IndexPluginParts {
            id,
            name,
            description,
            keyword,
            platforms,
            verified,
            unmaintained,
            versions,
        } = parts;
        Self {
            id,
            name,
            description,
            keyword,
            platforms,
            verified,
            unmaintained,
            versions,
        }
    }
}

/// One kill-list entry inside the signed index. `versions: None` revokes every version of `id`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[non_exhaustive]
pub struct RevokedEntry {
    pub id: String,
    pub versions: Option<Vec<String>>,
    pub reason: RevokeReason,
    pub since: i64,
}

impl RevokedEntry {
    #[must_use]
    pub fn new(
        id: String,
        versions: Option<Vec<String>>,
        reason: RevokeReason,
        since: i64,
    ) -> Self {
        Self {
            id,
            versions,
            reason,
            since,
        }
    }
}

/// One quarantined plugin entry inside the signed index.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[non_exhaustive]
pub struct QuarantinedEntry {
    pub id: String,
    pub since: i64,
}

impl QuarantinedEntry {
    #[must_use]
    pub fn new(id: String, since: i64) -> Self {
        Self { id, since }
    }
}

/// The signed store index JSON body.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[non_exhaustive]
pub struct IndexBody {
    pub version: u64,
    pub expires: i64,
    pub format: u32,
    pub plugins: Vec<IndexPlugin>,
    #[serde(default)]
    pub revoked: Vec<RevokedEntry>,
    #[serde(default)]
    pub quarantined: Vec<QuarantinedEntry>,
}

impl IndexBody {
    #[must_use]
    pub fn new(
        version: u64,
        expires: i64,
        plugins: Vec<IndexPlugin>,
        revoked: Vec<RevokedEntry>,
    ) -> Self {
        Self {
            version,
            expires,
            format: INDEX_FORMAT,
            plugins,
            revoked,
            quarantined: Vec::new(),
        }
    }

    #[must_use]
    pub fn with_quarantined(mut self, quarantined: Vec<QuarantinedEntry>) -> Self {
        self.quarantined = quarantined;
        self
    }
}

/// One screenshot or media PNG referenced by a plugin version's listing blob.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[non_exhaustive]
pub struct ListingMedia {
    pub sha256: String,
    pub width: u32,
    pub height: u32,
}

impl ListingMedia {
    #[must_use]
    pub fn new(sha256: String, width: u32, height: u32) -> Self {
        Self {
            sha256,
            width,
            height,
        }
    }
}

/// Per-version store listing blob (`changelog`, optional `readme`, `media`, `contactedHosts`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct Listing {
    pub changelog: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub readme: Option<String>,
    #[serde(default)]
    pub media: Vec<ListingMedia>,
    #[serde(default)]
    pub contacted_hosts: Vec<String>,
}

impl Listing {
    #[must_use]
    pub fn new(
        changelog: String,
        readme: Option<String>,
        media: Vec<ListingMedia>,
        contacted_hosts: Vec<String>,
    ) -> Self {
        Self {
            changelog,
            readme,
            media,
            contacted_hosts,
        }
    }
}
