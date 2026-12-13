//! Theme Studio & `.flashtheme` v1 custom theme subsystem.
//!
//! Pure Rust (`#![forbid(unsafe_code)]`), storing validated `.flashtheme` JSON files under
//! `<data_dir>/themes/<id>.flashtheme`, deterministically deriving all 31 semantic UI roles into
//! [`ResolvedPalette`], and evaluating WCAG 2.1 AA contrast ratios in [`contrast`].

pub mod contrast;
pub mod schema;
pub mod store;
#[cfg(test)]
mod tests;

pub use contrast::{ContrastCheck, ContrastReport, contrast_ratio, evaluate_contrast};
pub use schema::{
    MAX_CUSTOM_THEMES, MAX_THEME_FILE_BYTES, RESERVED_THEME_IDS, ResolvedPalette, THEME_FORMAT,
    THEME_VERSION, ThemeDocument, ThemeGlass, ThemePaletteInput, ThemePreview, ThemeSummary,
    parse_hex_rgb, rgb_to_hex, validate_theme_id,
};
pub use store::{ThemeExportResult, ThemeStore};
