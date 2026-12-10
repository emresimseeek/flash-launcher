//! Pure document compiler (Markdown and HTML), form compiler, and form validator.
//!
//! No I/O, no threads, and no clock live in this crate: `flash-core` calls it on a prep thread
//! so hostile or large documents never touch the hot search or UI paths.
#![forbid(unsafe_code)]

pub mod form;
pub mod html;
pub mod markdown;
pub mod model;
