//! The Swift file both Mac packages compile.

use std::fmt::Write as _;

use super::super::{GENERATED_HEADER, Tokens, Val};
use super::lookup;
use super::naming::{Node, number, pascal, quoted_list, tree};

pub fn swift(tokens: &Tokens) -> String {
    let mut out = format!("// {GENERATED_HEADER}\n\n");
    out.push_str("/// A colour role with its value in each appearance, as 0xRRGGBB.\n");
    out.push_str("struct FlashThemedColor: Sendable, Equatable {\n    let light: UInt32\n    let dark: UInt32\n}\n\n");
    out.push_str("/// Sizes are points. Font weights use the 100-900 scale (400 regular, 500 medium, 600 semibold).\n");
    out.push_str("enum FlashTokens {\n");
    let colours = tokens.themes["dark"].keys().map(String::as_str);
    let all = tokens.app_paths("mac").chain(colours);
    swift_node(&mut out, tokens, &tree(all), 1);
    out.push_str("}\n");
    out
}

fn swift_node(out: &mut String, tokens: &Tokens, node: &Node, depth: usize) {
    let pad = "    ".repeat(depth);
    for (name, child) in &node.children {
        if let Some(path) = child.leaf {
            if let Some(d) = tokens.description("mac", path) {
                let _ = writeln!(out, "{pad}/// {d}");
            }
            let _ = writeln!(out, "{pad}static let {name}{}", swift_value(tokens, path));
        } else {
            let _ = writeln!(out, "{pad}enum {} {{", pascal(name));
            swift_node(out, tokens, child, depth + 1);
            let _ = writeln!(out, "{pad}}}");
        }
    }
}

fn swift_value(tokens: &Tokens, path: &str) -> String {
    if let Some((light, dark)) = tokens.themed_colour(path) {
        return format!(" = FlashThemedColor(light: 0x{light:06X}, dark: 0x{dark:06X})");
    }
    match lookup(tokens, "mac", path) {
        Val::Dimension(n) | Val::Number(n) => format!(": Double = {}", number(*n)),
        Val::Weight(w) => format!(": Int = {w}"),
        Val::Family(f) => format!(": [String] = [{}]", quoted_list(f)),
        Val::Color(c) => format!(": UInt32 = 0x{c:06X}"),
    }
}
