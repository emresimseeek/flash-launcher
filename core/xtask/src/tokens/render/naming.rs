//! Names and number forms the three code emitters share.

use std::collections::BTreeMap;

pub(crate) fn pascal(segment: &str) -> String {
    let mut chars = segment.chars();
    chars.next().map_or_else(String::new, |c| {
        c.to_ascii_uppercase().to_string() + chars.as_str()
    })
}

/// `color.bg.window` -> `BgWindow` (the colour group is implied by the resource kind).
pub(crate) fn xaml_key(path: &str) -> String {
    path.split('.')
        .skip_while(|s| *s == "color")
        .map(pascal)
        .collect()
}

/// The largest magnitude printed as a plain integer: below it every whole f64 is exact, so `{:.0}`
/// shows the token's own digits; above it the shortest round-trip form is clearer.
const MAX_EXACT_INTEGER: f64 = 1e15;

pub(crate) fn number(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < MAX_EXACT_INTEGER {
        format!("{n:.0}")
    } else {
        format!("{n}")
    }
}

pub(crate) fn argb(rgb: u32) -> String {
    format!("#FF{rgb:06X}")
}

/// `["A", "B"]` as the quoted, comma-separated list Swift and C# array literals take.
pub(crate) fn quoted_list(names: &[String]) -> String {
    names
        .iter()
        .map(|s| format!("{s:?}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Groups dotted paths into a tree so each language can mirror the groups as nested types.
#[derive(Default)]
pub(crate) struct Node<'a> {
    pub(crate) leaf: Option<&'a str>,
    pub(crate) children: BTreeMap<&'a str, Node<'a>>,
}

pub(crate) fn tree<'a>(paths: impl Iterator<Item = &'a str>) -> Node<'a> {
    let mut root = Node::default();
    for path in paths {
        let mut node = &mut root;
        let parts: Vec<&str> = path.split('.').collect();
        for (i, part) in parts.iter().enumerate() {
            node = node.children.entry(part).or_default();
            if i + 1 == parts.len() {
                node.leaf = Some(path);
            }
        }
    }
    root
}
