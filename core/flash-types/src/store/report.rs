//! Check, build and audit findings shared between the CLI, the approval worker and the API.

use serde::{Deserialize, Serialize};

/// Whether a finding blocks store approval or advises the author.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Severity {
    Error,
    Warning,
    /// A severity newer than this crate. Writers never emit it.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl Severity {
    /// The wire name, in snake case.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warning => "warning",
            Self::Unknown => "unknown",
        }
    }
}

/// One finding emitted by a plugin check, build or audit stage.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[non_exhaustive]
pub struct Finding {
    pub rule: String,
    pub severity: Severity,
    pub path: String,
    pub line: u32,
    pub col: u32,
    pub message: String,
}

/// Fields used to construct a [`Finding`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FindingParts {
    pub rule: String,
    pub severity: Severity,
    pub path: String,
    pub line: u32,
    pub col: u32,
    pub message: String,
}

impl Finding {
    #[must_use]
    pub fn new(parts: FindingParts) -> Self {
        let FindingParts {
            rule,
            severity,
            path,
            line,
            col,
            message,
        } = parts;
        Self {
            rule,
            severity,
            path,
            line,
            col,
            message,
        }
    }
}

/// Summary of the deterministic source bundle produced by `check --store`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[non_exhaustive]
pub struct BundleSummary {
    pub files: u32,
    pub bytes: u64,
    pub sha256: String,
}

impl BundleSummary {
    #[must_use]
    pub fn new(files: u32, bytes: u64, sha256: String) -> Self {
        Self {
            files,
            bytes,
            sha256,
        }
    }
}

/// JSON report emitted by `--format json` on `check`, `build` and `audit`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[non_exhaustive]
pub struct Report {
    pub findings: Vec<Finding>,
    pub errors: u32,
    pub warnings: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bundle: Option<BundleSummary>,
    #[serde(
        rename = "contactedHosts",
        default,
        skip_serializing_if = "Vec::is_empty"
    )]
    pub contacted_hosts: Vec<String>,
}

impl Report {
    #[must_use]
    pub fn new(findings: Vec<Finding>, errors: u32, warnings: u32) -> Self {
        Self {
            findings,
            errors,
            warnings,
            bundle: None,
            contacted_hosts: Vec::new(),
        }
    }

    #[must_use]
    pub fn with_bundle(mut self, bundle: BundleSummary) -> Self {
        self.bundle = Some(bundle);
        self
    }

    #[must_use]
    pub fn with_contacted_hosts(mut self, hosts: Vec<String>) -> Self {
        self.contacted_hosts = hosts;
        self
    }
}
