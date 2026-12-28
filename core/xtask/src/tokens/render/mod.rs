//! The generated files: Swift, XAML, C# and Rust code and the reference page.

mod csharp;
pub(super) mod naming;
mod reference;
mod rust;
mod swift;
mod xaml;

use std::path::PathBuf;

use super::{OUTPUTS, Tokens, Val};
pub(super) use csharp::csharp;
use reference::reference;
pub(super) use rust::rust;
pub(super) use swift::swift;
pub(super) use xaml::xaml;

/// The value an app on `platform` reads at `path`: shared, platform or colour role.
fn lookup<'a>(tokens: &'a Tokens, platform: &str, path: &str) -> &'a Val {
    tokens
        .common
        .get(path)
        .or_else(|| tokens.platforms[platform].get(path))
        .or_else(|| tokens.themes["dark"].get(path))
        .unwrap_or(&Val::Number(0.0))
}

/// Every generated file with its content, in [`OUTPUTS`] order.
pub fn render(tokens: &Tokens) -> [(PathBuf, String); 6] {
    let swift = swift(tokens);
    [
        (PathBuf::from(OUTPUTS[0]), swift.clone()),
        (PathBuf::from(OUTPUTS[1]), xaml(tokens)),
        (PathBuf::from(OUTPUTS[2]), csharp(tokens)),
        (PathBuf::from(OUTPUTS[3]), reference(tokens)),
        (PathBuf::from(OUTPUTS[4]), swift),
        (PathBuf::from(OUTPUTS[5]), rust(tokens)),
    ]
}
