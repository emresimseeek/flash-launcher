//! Public store ratings document wire schema.
//!
//! Inside format 1 only additive members are introduced, so none of these structs use
//! `deny_unknown_fields`.

use serde::{Deserialize, Serialize};

/// Schema version number of the public store ratings document.
pub const RATINGS_FORMAT: u32 = 1;

/// Minimum number of ratings a plugin needs before its aggregate appears in the ratings document.
/// One or two ratings are noisy, and a single rating would expose that rater's score to the author.
pub const RATINGS_SHOWN_MIN: u32 = 3;

/// Aggregated rating summary for one listed store plugin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[non_exhaustive]
pub struct PluginRatingEntry {
    pub id: String,
    /// Weighted average rating in integer tenths of a star (`10..=50`, so 4.6 stars is `46`).
    pub stars10: u8,
    /// Total number of ratings counted (at least [`RATINGS_SHOWN_MIN`]).
    pub count: u32,
}

impl PluginRatingEntry {
    #[must_use]
    pub fn new(id: String, stars10: u8, count: u32) -> Self {
        Self { id, stars10, count }
    }
}

/// Public JSON document carrying aggregated ratings for listed store plugins.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[non_exhaustive]
pub struct StoreRatingsFile {
    pub format: u32,
    #[serde(default)]
    pub plugins: Vec<PluginRatingEntry>,
}

impl StoreRatingsFile {
    #[must_use]
    pub fn new(plugins: Vec<PluginRatingEntry>) -> Self {
        Self {
            format: RATINGS_FORMAT,
            plugins,
        }
    }
}
