use std::fmt;
use std::str::FromStr;

/// The version of the flash cloud API, written `major.minor` (`1.0`).
///
/// Inside one major version only additions happen (a new code, route, optional member or type),
/// so a client built for 1.0 keeps working against every 1.x server. Anything that would break
/// such a client (a rename, a removal, a changed meaning) is the next major version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ApiVersion {
    pub major: u16,
    pub minor: u16,
}

/// The API version this crate describes.
pub const API_VERSION: ApiVersion = ApiVersion { major: 1, minor: 6 };

impl fmt::Display for ApiVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.major, self.minor)
    }
}

/// The text is not an API version in the one spelling `Display` writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseApiVersionError(());

impl fmt::Display for ParseApiVersionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("not an API version: expected major.minor in decimal, such as 1.0")
    }
}

impl std::error::Error for ParseApiVersionError {}

impl FromStr for ApiVersion {
    type Err = ParseApiVersionError;

    /// Accepts only what `Display` writes, so a version has one spelling and two sides that
    /// compare the strings they exchange never disagree with two sides that compare numbers.
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let parsed = text.split_once('.').and_then(|(major, minor)| {
            Some(ApiVersion {
                major: component(major)?,
                minor: component(minor)?,
            })
        });
        match parsed {
            // Leading zeros parse to the same number; the comparison turns them away.
            Some(version) if version.to_string() == text => Ok(version),
            _ => Err(ParseApiVersionError(())),
        }
    }
}

fn component(text: &str) -> Option<u16> {
    // u16's own parser also takes a leading `+`, which is not part of a version.
    if text.bytes().all(|b| b.is_ascii_digit()) {
        text.parse().ok()
    } else {
        None
    }
}
