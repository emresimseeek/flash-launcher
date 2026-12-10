//! Duplicate File & Photo Finder (`Scope::DuplicateFinder`):
//! 3-stage BLAKE3 duplicate detector (size -> partial 8 KiB head+tail -> full stream)
//! with last-copy deletion protection.

mod identity;
pub mod plugin;
pub mod scanner;
#[cfg(test)]
mod scanner_tests;

pub use plugin::{DuplicateFinderPlugin, DuplicateFinderState};
