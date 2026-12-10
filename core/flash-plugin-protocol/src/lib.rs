//! The plugin wire protocol v1, shared by the host and the schema generator.
//!
//! - [`message`]: the JSON-RPC 2.0 subset (no batches) Flash and a plugin speak over stdio.
//! - [`row`]: rows, actions and follow-ups, decoded one element at a time and checked.
//! - [`decode`]: how one line from a plugin is read, and its result decoded by the kind of request
//!   its id names.
//! - [`frame`]: NDJSON lines.
//! - [`manifest`]: the plugin.json file.
//! - [`limits`]: every cap and wait.
//!
//! The committed JSON Schema under `sdk/schema/v1/` is generated from these types (`cargo xtask
//! protocol`), and the TypeScript types from that schema, so the published contract and this
//! crate cannot drift. No I/O and no threads live here.
#![forbid(unsafe_code)]

pub mod base64;
pub mod capability;
pub mod commands;
pub mod data_caps;
pub mod decode;
pub mod frame;
pub mod harness;
pub mod imports;
mod lenient;
pub mod limits;
pub mod manifest;
pub mod menu;
pub mod message;
pub mod pages;
pub mod rich_ui;
pub mod row;
pub mod system_caps;
pub mod visuals;
pub mod web_url;

pub use limits::Limits;
