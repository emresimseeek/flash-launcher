//! Validated `author/name` plugin identifiers.

use std::cmp::Ordering;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Maximum byte length of each part (`author` and `name`) of a plugin identifier.
pub const PLUGIN_ID_PART_BYTES: usize = 32;

/// A validated plugin identifier of the form `author/name`, where each part matches
/// `[a-z0-9][a-z0-9-]{0,31}`.
#[derive(Clone)]
pub struct PluginId {
    raw: String,
    slash: usize,
}

/// The input string is not a valid `author/name` plugin identifier.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsePluginIdError(());

impl fmt::Display for ParsePluginIdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("invalid plugin id: expected author/name in lowercase ASCII letters, digits and hyphens")
    }
}

impl std::error::Error for ParsePluginIdError {}

impl PluginId {
    /// Checks whether a single `author` or `name` segment matches `[a-z0-9][a-z0-9-]{0,31}`.
    #[must_use]
    pub fn is_valid_part(part: &str) -> bool {
        let bytes = part.as_bytes();
        !bytes.is_empty()
            && bytes.len() <= PLUGIN_ID_PART_BYTES
            && (bytes[0].is_ascii_lowercase() || bytes[0].is_ascii_digit())
            && bytes
                .iter()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-')
    }

    /// Parses and validates `author/name`.
    pub fn parse(text: &str) -> Result<Self, ParsePluginIdError> {
        let Some((author, name)) = text.split_once('/') else {
            return Err(ParsePluginIdError(()));
        };
        if !Self::is_valid_part(author) || !Self::is_valid_part(name) {
            return Err(ParsePluginIdError(()));
        }
        Ok(Self {
            raw: text.to_owned(),
            slash: author.len(),
        })
    }

    /// The author handle before `/`.
    #[must_use]
    pub fn author(&self) -> &str {
        &self.raw[..self.slash]
    }

    /// The plugin name after `/`.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.raw[self.slash + 1..]
    }

    /// The full `author/name` string.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.raw
    }
}

impl fmt::Debug for PluginId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.raw, f)
    }
}

impl fmt::Display for PluginId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.raw)
    }
}

impl PartialEq for PluginId {
    fn eq(&self, other: &Self) -> bool {
        self.raw == other.raw
    }
}

impl Eq for PluginId {}

impl PartialOrd for PluginId {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for PluginId {
    fn cmp(&self, other: &Self) -> Ordering {
        self.raw.cmp(&other.raw)
    }
}

impl Hash for PluginId {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.raw.hash(state);
    }
}

impl FromStr for PluginId {
    type Err = ParsePluginIdError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

impl Serialize for PluginId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.raw)
    }
}

impl<'de> Deserialize<'de> for PluginId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).map_err(serde::de::Error::custom)
    }
}

#[cfg(feature = "openapi")]
impl utoipa::PartialSchema for PluginId {
    fn schema() -> utoipa::openapi::RefOr<utoipa::openapi::schema::Schema> {
        String::schema()
    }
}

#[cfg(feature = "openapi")]
impl utoipa::ToSchema for PluginId {}
