//! The C# constants the Windows app reads from code.

use std::fmt::Write as _;

use super::super::{GENERATED_HEADER, Tokens, Val};
use super::lookup;
use super::naming::{Node, number, pascal, quoted_list, tree};

pub fn csharp(tokens: &Tokens) -> String {
    let mut out = format!("// {GENERATED_HEADER}\n\nnamespace Flash.Design;\n\n");
    out.push_str(
        "/// <summary>A colour role: its value in each theme as 0xRRGGBB, and the system colour resource\n/// that replaces it in high contrast. Prefer the XAML brushes, which switch on their own.</summary>\n",
    );
    out.push_str(
        "public readonly record struct ThemedColor(uint Light, uint Dark, string HighContrastResource);\n\n",
    );
    out.push_str("/// <summary>The design tokens shared with the Mac app.</summary>\n");
    out.push_str("public static class FlashTokens\n{\n");
    let colours = tokens.themes["dark"].keys().map(String::as_str);
    let all = tokens.app_paths("windows").chain(colours);
    csharp_node(&mut out, tokens, &tree(all), 1);
    out.push_str("}\n");
    out
}

fn csharp_node(out: &mut String, tokens: &Tokens, node: &Node, depth: usize) {
    let pad = "    ".repeat(depth);
    let mut is_first = true;
    for (name, child) in &node.children {
        if !is_first {
            out.push('\n');
        }
        is_first = false;
        let member = pascal(name);
        if let Some(path) = child.leaf {
            // A description holds no `<`, `>` or `&` (the parser refuses them), so it goes into the
            // XML doc comment as it is.
            let summary = tokens.description("windows", path).unwrap_or(path);
            let _ = writeln!(out, "{pad}/// <summary>{summary}</summary>");
            let _ = writeln!(out, "{pad}{}", csharp_member(tokens, path, &member));
        } else {
            let _ = writeln!(out, "{pad}/// <summary>The {name} tokens.</summary>");
            let _ = writeln!(out, "{pad}public static class {member}\n{pad}{{");
            csharp_node(out, tokens, child, depth + 1);
            let _ = writeln!(out, "{pad}}}");
        }
    }
}

fn csharp_member(tokens: &Tokens, path: &str, member: &str) -> String {
    if let Some((light, dark)) = tokens.themed_colour(path) {
        let system = tokens
            .high_contrast
            .get(path)
            .map_or("SystemColorWindowTextColor", String::as_str);
        return format!(
            "public static readonly ThemedColor {member} = new(0x{light:06X}, 0x{dark:06X}, \"{system}\");"
        );
    }
    match lookup(tokens, "windows", path) {
        Val::Dimension(n) | Val::Number(n) => {
            format!("public const double {member} = {};", number(*n))
        }
        Val::Weight(w) => format!("public const ushort {member} = {w};"),
        Val::Family(f) => format!(
            "public static readonly IReadOnlyList<string> {member} = [{}];",
            quoted_list(f)
        ),
        Val::Color(c) => format!("public const uint {member} = 0x{c:06X};"),
    }
}
