//! Sandboxed WebAssembly plugin helper (`flash-box`).
//!
//! `unsafe` is denied everywhere except [`code`], which loads core-verified `.cwasm` artifacts.
#![deny(unsafe_code)]

pub mod code;
pub mod compile;
pub mod engine;
pub mod limiter;
pub mod run;
pub mod sandbox;
pub mod sleep;
pub mod wasi;
pub mod watchdog;
