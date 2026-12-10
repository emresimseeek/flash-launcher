//! `SemVer` 2.0.0 plugin versions without build metadata.
//!
//! Build metadata (`+...`) is refused because `SemVer` 2.0.0 rule 10 ignores it for precedence,
//! which would allow two distinct strings with equal precedence to be listed for the same plugin.

use std::cmp::Ordering;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Maximum byte length of a plugin version string, matching the manifest cap.
pub const VERSION_MAX_BYTES: usize = 32;

/// A validated `SemVer` 2.0.0 version without build metadata, ordered by `SemVer` 2.0.0 rule 11.
#[derive(Clone)]
pub struct Version {
    raw: String,
    major: u64,
    minor: u64,
    patch: u64,
    prerelease_start: Option<usize>,
}

/// The input string is not a valid `SemVer` 2.0.0 version without build metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseVersionError(());

impl fmt::Display for ParseVersionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(
            "invalid version: expected SemVer 2.0.0 without build metadata, at most 32 bytes",
        )
    }
}

impl std::error::Error for ParseVersionError {}

impl Version {
    /// Parses a `SemVer` 2.0.0 version without build metadata (`+...`).
    pub fn parse(text: &str) -> Result<Self, ParseVersionError> {
        if text.is_empty() || text.len() > VERSION_MAX_BYTES || text.contains('+') {
            return Err(ParseVersionError(()));
        }
        let (core, prerelease_start) = match text.split_once('-') {
            Some((core, pre)) => {
                validate_prerelease(pre)?;
                (core, Some(core.len() + 1))
            }
            None => (text, None),
        };
        let mut parts = core.split('.');
        let (Some(maj), Some(min), Some(pat), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err(ParseVersionError(()));
        };
        let major = parse_core_number(maj)?;
        let minor = parse_core_number(min)?;
        let patch = parse_core_number(pat)?;
        Ok(Self {
            raw: text.to_owned(),
            major,
            minor,
            patch,
            prerelease_start,
        })
    }

    #[must_use]
    pub const fn major(&self) -> u64 {
        self.major
    }

    #[must_use]
    pub const fn minor(&self) -> u64 {
        self.minor
    }

    #[must_use]
    pub const fn patch(&self) -> u64 {
        self.patch
    }

    /// The pre-release portion after `-`, if any.
    #[must_use]
    pub fn prerelease(&self) -> Option<&str> {
        self.prerelease_start.map(|start| &self.raw[start..])
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.raw
    }
}

fn parse_core_number(part: &str) -> Result<u64, ParseVersionError> {
    let bytes = part.as_bytes();
    if bytes.is_empty()
        || (bytes.len() > 1 && bytes[0] == b'0')
        || !bytes.iter().all(u8::is_ascii_digit)
    {
        return Err(ParseVersionError(()));
    }
    part.parse::<u64>().map_err(|_| ParseVersionError(()))
}

fn validate_prerelease(pre: &str) -> Result<(), ParseVersionError> {
    if pre.is_empty() {
        return Err(ParseVersionError(()));
    }
    for ident in pre.split('.') {
        let bytes = ident.as_bytes();
        if bytes.is_empty() {
            return Err(ParseVersionError(()));
        }
        if !bytes
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || *b == b'-')
        {
            return Err(ParseVersionError(()));
        }
        // SemVer 2.0.0 rule 9 forbids leading zeroes only on numeric (all-digit) identifiers.
        if bytes.iter().all(u8::is_ascii_digit) && bytes.len() > 1 && bytes[0] == b'0' {
            return Err(ParseVersionError(()));
        }
    }
    Ok(())
}

fn compare_prerelease(a: &str, b: &str) -> Ordering {
    let mut left = a.split('.');
    let mut right = b.split('.');
    loop {
        match (left.next(), right.next()) {
            (Some(l), Some(r)) => {
                let ord = compare_identifier(l, r);
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            (None, None) => return Ordering::Equal,
            // SemVer 2.0.0 rule 11: a larger set of pre-release fields has higher precedence.
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
        }
    }
}

fn compare_identifier(a: &str, b: &str) -> Ordering {
    let a_num = a.bytes().all(|byte| byte.is_ascii_digit());
    let b_num = b.bytes().all(|byte| byte.is_ascii_digit());
    match (a_num, b_num) {
        // Canonical digit strings without leading zeroes compare numerically by length then bytes.
        (true, true) => a.len().cmp(&b.len()).then_with(|| a.cmp(b)),
        // SemVer 2.0.0 rule 11: numeric identifiers always have lower precedence than non-numeric.
        (true, false) => Ordering::Less,
        (false, true) => Ordering::Greater,
        (false, false) => a.as_bytes().cmp(b.as_bytes()),
    }
}

impl fmt::Debug for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.raw, f)
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.raw)
    }
}

impl PartialEq for Version {
    fn eq(&self, other: &Self) -> bool {
        self.raw == other.raw
    }
}

impl Eq for Version {}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (self.prerelease(), other.prerelease()) {
                (None, None) => Ordering::Equal,
                // A normal release has higher precedence than its pre-release.
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (Some(a), Some(b)) => compare_prerelease(a, b),
            })
    }
}

impl Hash for Version {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.raw.hash(state);
    }
}

impl FromStr for Version {
    type Err = ParseVersionError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

impl Serialize for Version {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.raw)
    }
}

impl<'de> Deserialize<'de> for Version {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).map_err(serde::de::Error::custom)
    }
}

#[cfg(feature = "openapi")]
impl utoipa::PartialSchema for Version {
    fn schema() -> utoipa::openapi::RefOr<utoipa::openapi::schema::Schema> {
        String::schema()
    }
}

#[cfg(feature = "openapi")]
impl utoipa::ToSchema for Version {}
