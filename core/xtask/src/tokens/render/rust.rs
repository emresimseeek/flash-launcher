//! The Rust constants the Linux app compiles from shared and macOS tokens.

use std::fmt::Write as _;

use super::super::{GENERATED_HEADER, Tokens, Val};
use super::lookup;
use super::naming::{Node, number, quoted_list, tree};

/// Converts a `camelCase` or `PascalCase` token segment to `snake_case`.
fn to_snake(segment: &str) -> String {
    let mut out = String::with_capacity(segment.len() + 4);
    let mut prev_lower_or_digit = false;
    for ch in segment.chars() {
        if ch.is_ascii_uppercase() {
            if prev_lower_or_digit {
                out.push('_');
            }
            out.push(ch.to_ascii_lowercase());
            prev_lower_or_digit = false;
        } else {
            out.push(ch);
            prev_lower_or_digit = ch.is_ascii_lowercase() || ch.is_ascii_digit();
        }
    }
    out
}

/// Converts a token leaf name to `SCREAMING_SNAKE_CASE`.
fn to_const(segment: &str) -> String {
    to_snake(segment).to_ascii_uppercase()
}

/// Formats an `f64` literal guaranteed to parse as a Rust float (always includes a decimal point).
fn rust_float(n: f64) -> String {
    let s = number(n);
    if s.contains('.') || s.contains('e') || s.contains('E') {
        s
    } else {
        format!("{s}.0")
    }
}

pub fn rust(tokens: &Tokens) -> String {
    let mut out = format!("// {GENERATED_HEADER}\n\n");
    out.push_str("/// A colour role with its value in each appearance, as 0xRRGGBB.\n");
    out.push_str("#[derive(Debug, Clone, Copy, PartialEq, Eq)]\n");
    out.push_str("pub struct ThemedColor {\n");
    out.push_str("    pub light: u32,\n");
    out.push_str("    pub dark: u32,\n");
    out.push_str("}\n\n");
    out.push_str("impl ThemedColor {\n");
    out.push_str("    /// Returns the packed 0xRRGGBB value for the selected theme polarity.\n");
    out.push_str("    #[must_use]\n");
    out.push_str("    pub const fn rgb(self, dark: bool) -> u32 {\n");
    out.push_str("        if dark { self.dark } else { self.light }\n");
    out.push_str("    }\n");
    out.push_str("}\n\n");
    let colours = tokens.themes["dark"].keys().map(String::as_str);
    let all = tokens.app_paths("mac").chain(colours);
    rust_node(&mut out, tokens, &tree(all), 0);
    out
}

fn rust_node(out: &mut String, tokens: &Tokens, node: &Node, depth: usize) {
    let pad = "    ".repeat(depth);
    let mut is_first = true;
    for (name, child) in &node.children {
        if !is_first {
            out.push('\n');
        }
        is_first = false;
        if let Some(path) = child.leaf {
            if let Some(d) = tokens.description("mac", path) {
                let _ = writeln!(out, "{pad}/// {d}");
            }
            let ident = to_const(name);
            let _ = writeln!(out, "{pad}pub const {ident}{}", rust_value(tokens, path));
        } else {
            let mod_name = to_snake(name);
            let _ = writeln!(out, "{pad}pub mod {mod_name} {{");
            if (depth == 0 && mod_name == "color")
                || (depth > 0 && has_themed_descendant(tokens, child))
            {
                let _ = writeln!(out, "{pad}    use super::ThemedColor;\n");
            }
            rust_node(out, tokens, child, depth + 1);
            let _ = writeln!(out, "{pad}}}");
        }
    }
}

fn has_themed_descendant(tokens: &Tokens, node: &Node) -> bool {
    node.children.values().any(|child| {
        if let Some(path) = child.leaf {
            tokens.themed_colour(path).is_some()
        } else {
            has_themed_descendant(tokens, child)
        }
    })
}

fn rust_value(tokens: &Tokens, path: &str) -> String {
    if let Some((light, dark)) = tokens.themed_colour(path) {
        return format!(
            ": ThemedColor = ThemedColor {{ light: 0x{light:06X}, dark: 0x{dark:06X} }};"
        );
    }
    match lookup(tokens, "mac", path) {
        Val::Dimension(n) | Val::Number(n) => format!(": f64 = {};", rust_float(*n)),
        Val::Weight(w) => format!(": u16 = {w};"),
        Val::Family(f) => format!(": &[&str] = &[{}];", quoted_list(f)),
        Val::Color(c) => format!(": u32 = 0x{c:06X};"),
    }
}
