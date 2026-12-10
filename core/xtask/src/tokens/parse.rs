//! Reading the token files: JSON with no repeated key, names and descriptions the generated code
//! can carry, `$type` inherited from groups, aliases resolved to typed values, and where each kind
//! of token may live.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value};

use super::render::naming::pascal;
use super::{BRAND, Raw, RawSet, Val, err, is_brand};
use crate::TaskError;

pub(crate) fn parse_json(file: &str, text: &str) -> Result<Value, TaskError> {
    // serde_json keeps the last of two equal keys without a word, which would hide a token or a
    // second high-contrast mapping, so equal keys are refused before parsing.
    if let Some(key) = duplicate_key(text) {
        return Err(err(format!(
            "{file}: key {key:?} appears twice in one object"
        )));
    }
    serde_json::from_str(text).map_err(|e| err(format!("{file}: {e}")))
}

/// The first object key that repeats within its object, scanning the raw text. Strings are tracked
/// so braces and colons inside values do not count.
pub(crate) fn duplicate_key(text: &str) -> Option<String> {
    let mut objects: Vec<BTreeSet<String>> = Vec::new();
    let mut chars = text.char_indices().peekable();
    while let Some((start, c)) = chars.next() {
        match c {
            '{' => objects.push(BTreeSet::new()),
            '}' => {
                objects.pop();
            }
            '"' => {
                let end = string_end(&mut chars, start);
                let quoted = text.get(start..=end).unwrap_or_default();
                let rest = text.get(end + 1..).unwrap_or_default();
                // Decoded, so a key and an escaped spelling of it count as one key, as serde_json sees them.
                let key =
                    serde_json::from_str::<String>(quoted).unwrap_or_else(|_| quoted.to_owned());
                if rest.trim_start().starts_with(':')
                    && let Some(keys) = objects.last_mut()
                    && !keys.insert(key.clone())
                {
                    return Some(key);
                }
            }
            _ => {}
        }
    }
    None
}

/// Consumes a JSON string whose opening quote is at `start` and returns the offset of its closing
/// quote (just past `start` when the text ends first).
fn string_end(chars: &mut impl Iterator<Item = (usize, char)>, start: usize) -> usize {
    while let Some((i, c)) = chars.next() {
        if c == '\\' {
            chars.next();
        } else if c == '"' {
            return i;
        }
    }
    start + 1
}

/// Words a generated member may not be named: Swift and C# keywords that would need escaping.
const RESERVED: &[&str] = &[
    "as",
    "associatedtype",
    "base",
    "bool",
    "break",
    "byte",
    "case",
    "catch",
    "char",
    "checked",
    "class",
    "const",
    "continue",
    "decimal",
    "default",
    "defer",
    "deinit",
    "delegate",
    "do",
    "double",
    "else",
    "enum",
    "event",
    "explicit",
    "extension",
    "extern",
    "fallthrough",
    "false",
    "fileprivate",
    "finally",
    "fixed",
    "float",
    "for",
    "foreach",
    "func",
    "goto",
    "guard",
    "if",
    "implicit",
    "import",
    "in",
    "init",
    "inout",
    "int",
    "interface",
    "internal",
    "is",
    "let",
    "lock",
    "long",
    "namespace",
    "new",
    "nil",
    "null",
    "object",
    "operator",
    "out",
    "override",
    "params",
    "private",
    "protocol",
    "public",
    "readonly",
    "ref",
    "repeat",
    "rethrows",
    "return",
    "sbyte",
    "sealed",
    "self",
    "short",
    "sizeof",
    "stackalloc",
    "static",
    "string",
    "struct",
    "subscript",
    "super",
    "switch",
    "this",
    "throw",
    "throws",
    "true",
    "try",
    "typealias",
    "typeof",
    "uint",
    "ulong",
    "unchecked",
    "unsafe",
    "ushort",
    "using",
    "var",
    "virtual",
    "void",
    "volatile",
    "where",
    "while",
    "precedencegroup",
    "actor",
    "macro",
    "some",
    "any",
];

/// Type names a group may not take once turned into a type name: Swift's own types and the generator's.
const RESERVED_TYPES: &[&str] = &[
    "Any",
    "Self",
    "Type",
    "Protocol",
    "FlashTokens",
    "FlashThemedColor",
    "ThemedColor",
];

const TOKEN_KEYS: &[&str] = &["$value", "$type", "$description"];
const GROUP_KEYS: &[&str] = &["$type", "$description"];

fn check_name(file: &str, key: &str, parent: &str) -> Result<(), TaskError> {
    if !key.chars().all(|c| c.is_ascii_alphanumeric())
        || !key.starts_with(|c: char| c.is_ascii_lowercase())
    {
        return Err(err(format!(
            "{file}: name {key:?} must be lowerCamelCase letters and digits"
        )));
    }
    if RESERVED.contains(&key) || RESERVED_TYPES.contains(&pascal(key).as_str()) {
        return Err(err(format!(
            "{file}: name {key:?} is a Swift or C# keyword or type; pick another"
        )));
    }
    // C# refuses a member named like the class that holds it.
    if pascal(key) == pascal(parent) {
        return Err(err(format!(
            "{file}: {key:?} repeats its group's name; pick another"
        )));
    }
    Ok(())
}

/// Free text that is copied into doc comments, XML and table cells as it is: printable, one line,
/// and none of '|', '<', '>' or '&'. C# also ends a line at U+0085, U+2028 and U+2029, which are
/// control or separator characters.
fn is_plain_text(text: &str) -> bool {
    text.chars()
        .all(|c| !c.is_control() && !matches!(c, '|' | '\u{2028}' | '\u{2029}' | '<' | '>' | '&'))
}

fn check_description(file: &str, path: &str, map: &Map<String, Value>) -> Result<(), TaskError> {
    match map.get("$description") {
        None => Ok(()),
        Some(Value::String(d)) if is_plain_text(d) => Ok(()),
        Some(_) => Err(err(format!(
            "{file}: {path}: $description must be one line of plain text, without '|', '<', '>' or '&'"
        ))),
    }
}

fn type_of<'a>(
    file: &str,
    here: &str,
    map: &'a Map<String, Value>,
) -> Result<Option<&'a str>, TaskError> {
    match map.get("$type") {
        None => Ok(None),
        Some(Value::String(t)) => Ok(Some(t)),
        Some(_) => Err(err(format!("{file}: {here}: $type must be a string"))),
    }
}

/// Flattens one token file into dotted paths, carrying `$type` down from groups.
pub(crate) fn flatten(file: &str, root: &Value) -> Result<RawSet, TaskError> {
    let mut out = RawSet::new();
    let Value::Object(map) = root else {
        return Err(err(format!("{file}: the top level must be an object")));
    };
    walk(file, map, "", None, &mut out)?;
    Ok(out)
}

fn walk(
    file: &str,
    map: &Map<String, Value>,
    prefix: &str,
    inherited: Option<&str>,
    out: &mut RawSet,
) -> Result<(), TaskError> {
    let here = if prefix.is_empty() {
        "the top level"
    } else {
        prefix
    };
    let ty = type_of(file, here, map)?.or(inherited);
    if let Some(unknown) = map
        .keys()
        .find(|k| k.starts_with('$') && !GROUP_KEYS.contains(&k.as_str()))
    {
        return Err(err(format!(
            "{file}: {here} has {unknown:?}; a group allows $type and $description (a token needs $value)"
        )));
    }
    if !map.keys().any(|k| !k.starts_with('$')) {
        // An object without $value and without children is a token that lost its value.
        return Err(err(format!(
            "{file}: {here} has neither $value nor tokens inside it"
        )));
    }
    let parent = prefix.rsplit('.').next().unwrap_or_default();
    check_description(file, here, map)?;
    for (key, child) in map {
        if key.starts_with('$') {
            continue;
        }
        check_name(file, key, parent)?;
        let path = if prefix.is_empty() {
            key.clone()
        } else {
            format!("{prefix}.{key}")
        };
        let Value::Object(child_map) = child else {
            return Err(err(format!("{file}: {path} must be an object")));
        };
        if let Some(value) = child_map.get("$value") {
            if let Some(extra) = child_map.keys().find(|k| !TOKEN_KEYS.contains(&k.as_str())) {
                return Err(err(format!(
                    "{file}: {path} is a token, so {extra:?} is not allowed inside it"
                )));
            }
            check_description(file, &path, child_map)?;
            let token_type = type_of(file, &path, child_map)?.or(ty);
            let Some(token_type) = token_type else {
                return Err(err(format!(
                    "{file}: {path} has no $type on itself or a group"
                )));
            };
            out.insert(
                path,
                Raw {
                    ty: token_type.to_owned(),
                    value: value.clone(),
                    file: file.to_owned(),
                    description: child_map
                        .get("$description")
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                },
            );
        } else {
            walk(file, child_map, &path, ty, out)?;
        }
    }
    Ok(())
}

/// Joins sets that must not share a path.
pub(crate) fn merge(sets: &[&RawSet]) -> Result<RawSet, TaskError> {
    let mut out = RawSet::new();
    for set in sets {
        for (path, raw) in *set {
            if let Some(previous) = out.insert(path.clone(), raw.clone()) {
                return Err(err(format!(
                    "{path} is defined in both {} and {}",
                    previous.file, raw.file
                )));
            }
        }
    }
    Ok(out)
}

fn alias_target(value: &Value) -> Option<&str> {
    value.as_str()?.strip_prefix('{')?.strip_suffix('}')
}

/// Follows aliases to a literal and parses it by type; returns the value and the first alias target.
fn resolve(path: &str, all: &RawSet) -> Result<(Val, Option<String>), TaskError> {
    let mut seen = vec![path.to_owned()];
    let mut current = all
        .get(path)
        .ok_or_else(|| err(format!("unknown token {path}")))?;
    let first_alias = alias_target(&current.value).map(str::to_owned);
    while let Some(target) = alias_target(&current.value) {
        if seen.iter().any(|s| s == target) {
            return Err(err(format!(
                "alias cycle: {} -> {target}",
                seen.join(" -> ")
            )));
        }
        let next = all.get(target).ok_or_else(|| {
            err(format!(
                "{}: {path} points at unknown token {target}",
                current.file
            ))
        })?;
        if next.ty != current.ty {
            return Err(err(format!(
                "{path} is {} but its alias {target} is {}",
                current.ty, next.ty
            )));
        }
        seen.push(target.to_owned());
        current = next;
    }
    let val = parse_value(&current.ty, &current.value)
        .map_err(|m| err(format!("{}: {path}: {m}", current.file)))?;
    Ok((val, first_alias))
}

pub fn parse_value(ty: &str, value: &Value) -> Result<Val, TaskError> {
    match ty {
        "color" => {
            let text = value
                .as_str()
                .ok_or_else(|| err("a colour must be a \"#RRGGBB\" string"))?;
            parse_hex(text).map(Val::Color)
        }
        "dimension" => {
            let text = value
                .as_str()
                .ok_or_else(|| err("a dimension must be a \"<n>px\" string"))?;
            let number = text
                .strip_suffix("px")
                .ok_or_else(|| err("a dimension must end in px"))?;
            // Digits with an optional fraction only: f64's parser would also take signs and exponents.
            let (whole, fraction) = number.split_once('.').unwrap_or((number, "0"));
            if whole.is_empty()
                || fraction.is_empty()
                || !whole
                    .bytes()
                    .chain(fraction.bytes())
                    .all(|b| b.is_ascii_digit())
            {
                return Err(err(format!("{text:?} is not <digits>[.<digits>]px")));
            }
            number
                .parse()
                .map(Val::Dimension)
                .map_err(|_| err(format!("{text:?} is not a number of px")))
        }
        "number" => value
            .as_f64()
            .map(Val::Number)
            .ok_or_else(|| err("a number must be a JSON number")),
        "fontWeight" => {
            let n = value
                .as_u64()
                .ok_or_else(|| err("a font weight must be a whole number"))?;
            u16::try_from(n)
                .ok()
                .filter(|w| weight_name(*w).is_some())
                .map(Val::Weight)
                .ok_or_else(|| err(format!("font weight {n} is not one of {WEIGHTS:?}")))
        }
        "fontFamily" => {
            let names: Vec<&Value> = match value {
                Value::Array(items) if !items.is_empty() => items.iter().collect(),
                Value::String(_) => vec![value],
                _ => return Err(err("a font family is a name or a non-empty list of names")),
            };
            // Names go into XAML, C# and Swift literals and table cells, so only plain names pass.
            names
                .into_iter()
                .map(|n| {
                    n.as_str()
                        .filter(|s| {
                            !s.is_empty()
                                && s.bytes()
                                    .all(|b| b.is_ascii_alphanumeric() || b == b' ' || b == b'-')
                        })
                        .map(str::to_owned)
                        .ok_or_else(|| {
                            err("a font name holds ASCII letters, digits, spaces and '-'")
                        })
                })
                .collect::<Result<Vec<_>, _>>()
                .map(Val::Family)
        }
        other => Err(err(format!("type {other:?} is not supported"))),
    }
}

/// The weights both platforms name: the `FontWeights` names of `WinUI` and the CSS scale share these numbers.
pub(crate) const WEIGHTS: [(u16, &str); 10] = [
    (100, "Thin"),
    (200, "ExtraLight"),
    (300, "Light"),
    (350, "SemiLight"),
    (400, "Normal"),
    (500, "Medium"),
    (600, "SemiBold"),
    (700, "Bold"),
    (800, "ExtraBold"),
    (900, "Black"),
];

pub(crate) fn weight_name(weight: u16) -> Option<&'static str> {
    WEIGHTS.iter().find(|(w, _)| *w == weight).map(|(_, n)| *n)
}

pub fn parse_hex(text: &str) -> Result<u32, TaskError> {
    let not_hex = || err(format!("{text:?} is not #RRGGBB"));
    // from_str_radix alone would take "+12345", so every digit is checked first.
    let hex = text
        .strip_prefix('#')
        .filter(|h| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(not_hex)?;
    u32::from_str_radix(hex, 16).map_err(|_| not_hex())
}

pub(crate) fn resolve_all(
    keys: &BTreeSet<String>,
    all: &RawSet,
) -> Result<BTreeMap<String, (Val, Option<String>)>, TaskError> {
    keys.iter()
        .map(|k| resolve(k, all).map(|v| (k.clone(), v)))
        .collect()
}

pub(crate) fn same_keys(
    name: &str,
    a: (&str, &RawSet),
    b: (&str, &RawSet),
) -> Result<(), TaskError> {
    let ka: BTreeSet<&String> = a.1.keys().collect();
    let kb: BTreeSet<&String> = b.1.keys().collect();
    let only_a: Vec<&&String> = ka.difference(&kb).collect();
    let only_b: Vec<&&String> = kb.difference(&ka).collect();
    if !only_a.is_empty() || !only_b.is_empty() {
        return Err(err(format!(
            "the {name} files must define the same tokens; only in {}: {only_a:?}; only in {}: {only_b:?}",
            a.0, b.0
        )));
    }
    for (path, raw) in a.1 {
        if let Some(other) = b.1.get(path).filter(|o| o.ty != raw.ty) {
            return Err(err(format!(
                "{path} is {} in {} but {} in {}",
                raw.ty, a.0, other.ty, b.0
            )));
        }
    }
    Ok(())
}

/// A path that is both a token and a group would become a value and a type of the same name in
/// the generated code, and one of them would be lost.
fn check_no_prefix_paths(set: &RawSet) -> Result<(), TaskError> {
    for path in set.keys() {
        let group = format!("{path}.");
        if let Some((child, _)) = set
            .range(group.clone()..)
            .next()
            .filter(|(k, _)| k.starts_with(&group))
        {
            return Err(err(format!(
                "{path} is a token and also the group of {child}; rename one"
            )));
        }
    }
    Ok(())
}

/// Colours live in the brand file and the themes only: anywhere else a colour would reach the apps
/// with no light, dark or high-contrast value. The brand file holds the brand group only, because
/// the outputs leave out every `brand.` path.
pub(crate) fn check_placement(brand: &RawSet, size: &RawSet) -> Result<(), TaskError> {
    if let Some(path) = brand.keys().find(|p| !is_brand(p)) {
        return Err(err(format!(
            "{BRAND}: {path} must sit inside the brand group"
        )));
    }
    check_no_colour_or_brand(size)
}

/// A file outside the brand file and the themes holds no colour and no brand token.
pub(crate) fn check_no_colour_or_brand(set: &RawSet) -> Result<(), TaskError> {
    if let Some((path, raw)) = set.iter().find(|(p, r)| is_brand(p) || r.ty == "color") {
        return Err(err(format!(
            "{}: {path}: colours and the brand group belong in {BRAND} or the theme files",
            raw.file
        )));
    }
    Ok(())
}

/// Platform descriptions are keyed "<platform>:<path>" so each language repeats its own platform's
/// rule; shared ones by path.
pub(crate) fn collect_descriptions(
    shared: &[&RawSet],
    platforms: &[(&str, RawSet)],
) -> BTreeMap<String, String> {
    let mut descriptions = BTreeMap::new();
    for set in shared {
        for (path, raw) in *set {
            if let Some(d) = &raw.description {
                descriptions.insert(path.clone(), d.clone());
            }
        }
    }
    for (name, set) in platforms {
        for (path, raw) in set {
            if let Some(d) = &raw.description {
                descriptions.insert(format!("{name}:{path}"), d.clone());
            }
        }
    }
    descriptions
}

/// Every combination an app sees (shared files plus one theme plus one platform) must hold each
/// path once and keep groups and tokens apart.
pub(crate) fn check_combinations(
    common: &RawSet,
    themes: &[(&str, RawSet)],
    platforms: &[(&str, RawSet)],
) -> Result<(), TaskError> {
    for (_, theme) in themes {
        for (_, platform) in platforms {
            check_no_prefix_paths(&merge(&[common, theme, platform])?)?;
        }
    }
    Ok(())
}
