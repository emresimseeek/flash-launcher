//! Bridge v1 freeze: `cargo xtask freeze --check` and `--update`.
//!
//! The frozen copy is `core/flash-ffi/abi/v1/{flash.h, exports.txt}`. The check compares the
//! comment-free, whitespace-normalized header (minus `flash_test_*`) and the normalized C#
//! declarations against it, and the frozen copy itself against the one committed on `main`, so a
//! hand copy over the snapshot cannot pass. The update writes a new frozen copy only when the change
//! is additive; a breaking change is bridge v2, which is the owner's decision, so there is no
//! override.

use std::collections::BTreeMap;
use std::fmt;

use crate::names::{is_ident, strip_c_comments};
use crate::non_blank_lines;

/// One top-level item of the normalized header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    /// A function prototype, by name.
    Function { name: String, text: String },
    /// An enum and its `NAME = value` entries in order.
    Enum { name: String, values: Vec<String> },
    /// `#define NAME value`.
    Define { name: String, value: String },
    /// `typedef struct X { fields } X;`, its fields in order.
    Struct { name: String, fields: Vec<String> },
    /// Anything else, compared as text, so an unknown shape can only fail closed.
    Opaque(String),
}

impl Item {
    fn key(&self) -> String {
        match self {
            Item::Function { name, .. } => format!("function {name}"),
            Item::Enum { name, .. } => format!("enum {name}"),
            Item::Define { name, .. } => format!("define {name}"),
            Item::Struct { name, .. } => format!("struct {name}"),
            Item::Opaque(text) => format!("item {text}"),
        }
    }

    fn name(&self) -> &str {
        match self {
            Item::Function { name, .. }
            | Item::Enum { name, .. }
            | Item::Define { name, .. }
            | Item::Struct { name, .. } => name,
            Item::Opaque(text) => text,
        }
    }
}

impl fmt::Display for Item {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Item::Function { text, .. } | Item::Opaque(text) => write!(f, "{text}"),
            Item::Enum { name, values } => write!(f, "enum {name} {{ {} }}", values.join(", ")),
            Item::Define { name, value } => write!(f, "#define {name} {value}"),
            Item::Struct { name, fields } => {
                write!(f, "struct {name} {{ {} }}", fields.join("; "))
            }
        }
    }
}

fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The header as items, sorted by key, without comments, preprocessor conditionals and
/// `flash_test_*` (test hooks are outside the freeze).
#[must_use]
pub fn header_items(text: &str) -> Vec<Item> {
    let stripped = strip_c_comments(text);
    let mut items = Vec::new();
    let mut body = String::new();
    for line in stripped.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("#define") {
            let rest = collapse(rest);
            let (name, value) = rest.split_once(' ').unwrap_or((rest.as_str(), ""));
            items.push(Item::Define {
                name: name.to_owned(),
                value: value.to_owned(),
            });
        } else if !trimmed.starts_with('#') {
            body.push_str(line);
            body.push('\n');
        }
    }
    let mut depth = 0_i32;
    let mut current = String::new();
    for c in body.chars() {
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            _ => {}
        }
        if c == ';' && depth == 0 {
            let statement = collapse(&current);
            if !statement.is_empty() {
                items.push(classify(&statement));
            }
            current.clear();
        } else {
            current.push(c);
        }
    }
    let rest = collapse(&current);
    if !rest.is_empty() {
        items.push(Item::Opaque(rest));
    }
    items.retain(|item| !item.name().starts_with("flash_test_"));
    items.sort_by_key(Item::key);
    items
}

fn braces(statement: &str) -> Option<(&str, &str, &str)> {
    let open = statement.find('{')?;
    let close = statement.rfind('}')?;
    Some((
        statement[..open].trim(),
        statement[open + 1..close].trim(),
        statement[close + 1..].trim(),
    ))
}

fn classify(statement: &str) -> Item {
    if let Some(head) = statement.strip_prefix("enum ")
        && let Some((before, inner, after)) = braces(head)
        && after.is_empty()
    {
        let name = before.split(' ').next().unwrap_or(before).to_owned();
        let values = inner
            .split(',')
            .map(collapse)
            .filter(|v| !v.is_empty())
            .collect();
        return Item::Enum { name, values };
    }
    if let Some(head) = statement.strip_prefix("typedef struct ")
        && let Some((before, inner, after)) = braces(head)
        && before == after
    {
        let fields = inner
            .split(';')
            .map(collapse)
            .filter(|f| !f.is_empty())
            .collect();
        return Item::Struct {
            name: before.to_owned(),
            fields,
        };
    }
    if !statement.starts_with("typedef")
        && let Some(open) = statement.find('(')
    {
        let name = statement[..open]
            .rsplit(|c: char| !is_ident(c))
            .next()
            .unwrap_or("");
        if name.starts_with("flash_") {
            return Item::Function {
                name: name.to_owned(),
                text: statement.to_owned(),
            };
        }
    }
    Item::Opaque(statement.to_owned())
}

/// The C# bindings' `static extern` declarations as `name(type, …) -> return`, sorted, without
/// `flash_test_*`: attributes and parameter names dropped, csbindgen's types kept as written.
#[must_use]
pub fn csharp_lines(bindings: &str) -> Vec<String> {
    let mut lines = Vec::new();
    for line in bindings.lines() {
        let Some(at) = line.find("static extern ") else {
            continue;
        };
        let decl = collapse(&line[at + "static extern ".len()..]);
        let (Some(open), Some(close)) = (decl.find('('), decl.rfind(')')) else {
            lines.push(decl);
            continue;
        };
        let head = &decl[..open];
        let (ret, name) = head.rsplit_once(' ').unwrap_or(("", head));
        if name.starts_with("flash_test_") {
            continue;
        }
        let params: Vec<String> = decl[open + 1..close]
            .split(',')
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .map(|p| p.rsplit_once(' ').map_or(p, |(ty, _)| ty).to_owned())
            .collect();
        lines.push(format!("{name}({}) -> {ret}", params.join(", ")));
    }
    lines.sort();
    lines
}

/// The first normalized difference between two item lists, if any.
#[must_use]
pub fn first_difference(frozen: &[Item], current: &[Item]) -> Option<String> {
    let frozen: BTreeMap<String, &Item> = frozen.iter().map(|i| (i.key(), i)).collect();
    let current: BTreeMap<String, &Item> = current.iter().map(|i| (i.key(), i)).collect();
    for (key, old) in &frozen {
        match current.get(key) {
            None => return Some(removed(old)),
            Some(new) if new != old => return Some(changed(old, new)),
            Some(_) => {}
        }
    }
    current
        .iter()
        .find(|(key, _)| !frozen.contains_key(*key))
        .map(|(_, new)| format!("added: {new}"))
}

fn removed(old: &Item) -> String {
    format!("removed: {old}")
}

fn changed(old: &Item, new: &Item) -> String {
    format!("changed: {old}\n  now: {new}")
}

/// The first frozen C# declaration that `current` lacks, as the gate reports it.
fn removed_line(frozen: &[String], current: &[String]) -> Option<String> {
    frozen
        .iter()
        .find(|l| !current.contains(l))
        .map(|old| format!("C# declaration removed or changed: {old}"))
}

fn first_line_difference(frozen: &[String], current: &[String]) -> Option<String> {
    if let Some(diff) = removed_line(frozen, current) {
        return Some(diff);
    }
    current
        .iter()
        .find(|l| !frozen.contains(l))
        .map(|new| format!("C# declaration added: {new}"))
}

/// Why `current` is not an additive change of `frozen`, if it is not.
#[must_use]
pub fn breaking_change(
    frozen: &[Item],
    current: &[Item],
    frozen_cs: &[String],
    current_cs: &[String],
) -> Option<String> {
    let current_by_key: BTreeMap<String, &Item> = current.iter().map(|i| (i.key(), i)).collect();
    for old in frozen {
        let Some(new) = current_by_key.get(&old.key()) else {
            return Some(removed(old));
        };
        let is_additive = match (old, new) {
            (Item::Enum { values: a, .. }, Item::Enum { values: b, .. }) => {
                a.iter().all(|v| b.contains(v))
            }
            (Item::Struct { fields: a, .. }, Item::Struct { fields: b, .. }) => {
                if a.first().is_some_and(|f| f == "uint32_t struct_size") {
                    b.starts_with(a)
                } else {
                    a == b
                }
            }
            (a, b) => a == *b,
        };
        if !is_additive {
            return Some(changed(old, new));
        }
    }
    removed_line(frozen_cs, current_cs)
}

#[derive(Debug, PartialEq, Eq)]
pub enum Verdict {
    Clean { anchor: AnchorState },
    Differs(String),
    AnchorBroken(String),
}

/// Whether the frozen copy could be compared with the one on `main`.
#[derive(Debug, PartialEq, Eq)]
pub enum AnchorState {
    Checked,
    NoneOnMain,
}

/// The frozen texts and the current ones; `anchor` is the committed frozen copy on the merge base
/// (`None` while `main` has no `abi/v1`, the bootstrap case).
pub struct Snapshot<'a> {
    pub frozen_header: &'a str,
    pub frozen_exports: &'a str,
    pub header: &'a str,
    pub bindings: &'a str,
    pub anchor: Option<(String, String)>,
}

#[must_use]
pub fn check(s: &Snapshot<'_>) -> Verdict {
    let frozen = header_items(s.frozen_header);
    let current = header_items(s.header);
    if let Some(diff) = first_difference(&frozen, &current) {
        return Verdict::Differs(diff);
    }
    let frozen_cs = non_blank_lines(s.frozen_exports);
    let current_cs = csharp_lines(s.bindings);
    if let Some(diff) = first_line_difference(&frozen_cs, &current_cs) {
        return Verdict::Differs(diff);
    }
    let Some((anchor_header, anchor_exports)) = &s.anchor else {
        return Verdict::Clean {
            anchor: AnchorState::NoneOnMain,
        };
    };
    match breaking_change(
        &header_items(anchor_header),
        &frozen,
        &non_blank_lines(anchor_exports),
        &frozen_cs,
    ) {
        Some(diff) => Verdict::AnchorBroken(diff),
        None => Verdict::Clean {
            anchor: AnchorState::Checked,
        },
    }
}

#[must_use]
pub fn exports_text(bindings: &str) -> String {
    let mut text = csharp_lines(bindings).join("\n");
    text.push('\n');
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEADER: &str = r"
#define FLASH_ABI_VERSION 1
enum FlashScope
#if __STDC_VERSION__ >= 202311L
  : uint32_t
#endif // __STDC_VERSION__ >= 202311L
 {
  /** root */
  FLASH_SCOPE_ROOT = 0,
  FLASH_SCOPE_CLIPBOARD = 1,
};
typedef struct FlashSearchRequest {
  uint32_t struct_size;
  struct FlashStr text;
  uint32_t scope;
} FlashSearchRequest;
typedef struct FlashResultRecord {
  uint64_t score;
  uint16_t kind;
} FlashResultRecord;
/** Searches. */
FlashStatus flash_search(const struct FlashCore *core, uint64_t *out_query_no);
FlashStatus flash_test_set_clock(const struct FlashCore *core, int64_t now_ms);
";

    const CS: &str = r#"
        [DllImport(__DllName, EntryPoint = "flash_search", CallingConvention = CallingConvention.Cdecl, ExactSpelling = true)]
        internal static extern FlashStatus flash_search(FlashCore* core, ulong* out_query_no);
        [DllImport(__DllName, EntryPoint = "flash_test_set_clock")]
        internal static extern FlashStatus flash_test_set_clock(FlashCore* core, long now_ms);
"#;

    fn edited(from: &str, to: &str) -> String {
        assert!(HEADER.contains(from), "{from}");
        HEADER.replacen(from, to, 1)
    }

    fn refused(header: &str) -> bool {
        breaking_change(
            &header_items(HEADER),
            &header_items(header),
            &csharp_lines(CS),
            &csharp_lines(CS),
        )
        .is_some()
    }

    #[test]
    fn items_are_normalized() {
        assert_eq!(
            header_items(HEADER),
            vec![
                Item::Define {
                    name: "FLASH_ABI_VERSION".into(),
                    value: "1".into()
                },
                Item::Enum {
                    name: "FlashScope".into(),
                    values: vec![
                        "FLASH_SCOPE_ROOT = 0".into(),
                        "FLASH_SCOPE_CLIPBOARD = 1".into()
                    ],
                },
                Item::Function {
                    name: "flash_search".into(),
                    text: "FlashStatus flash_search(const struct FlashCore *core, uint64_t *out_query_no)"
                        .into(),
                },
                Item::Struct {
                    name: "FlashResultRecord".into(),
                    fields: vec!["uint64_t score".into(), "uint16_t kind".into()],
                },
                Item::Struct {
                    name: "FlashSearchRequest".into(),
                    fields: vec![
                        "uint32_t struct_size".into(),
                        "struct FlashStr text".into(),
                        "uint32_t scope".into()
                    ],
                },
            ]
        );
    }

    #[test]
    fn csharp_lines_keep_types_and_drop_test_hooks() {
        assert_eq!(
            csharp_lines(CS),
            vec!["flash_search(FlashCore*, ulong*) -> FlashStatus".to_owned()]
        );
    }

    #[test]
    fn breaking_edits_are_refused() {
        // A removed function, a changed parameter, a renumbered enum value, a field mid-struct.
        assert!(refused(&edited(
            "FlashStatus flash_search(const struct FlashCore *core, uint64_t *out_query_no);",
            ""
        )));
        assert!(refused(&edited(
            "uint64_t *out_query_no",
            "uint32_t *out_query_no"
        )));
        assert!(refused(&edited(
            "FLASH_SCOPE_CLIPBOARD = 1",
            "FLASH_SCOPE_CLIPBOARD = 2"
        )));
        assert!(refused(&edited(
            "  struct FlashStr text;\n",
            "  uint32_t flags;\n  struct FlashStr text;\n"
        )));
        assert!(refused(&edited(
            "#define FLASH_ABI_VERSION 1",
            "#define FLASH_ABI_VERSION 2"
        )));
    }

    #[test]
    fn a_field_appended_after_struct_size_is_additive() {
        assert!(!refused(&edited(
            "  uint32_t scope;\n} FlashSearchRequest;",
            "  uint32_t scope;\n  uint32_t more;\n} FlashSearchRequest;"
        )));
    }

    #[test]
    fn a_field_appended_to_a_struct_without_struct_size_is_refused() {
        assert!(refused(&edited(
            "  uint16_t kind;\n} FlashResultRecord;",
            "  uint16_t kind;\n  uint16_t more;\n} FlashResultRecord;"
        )));
    }

    fn with_new_items() -> String {
        format!("{HEADER}\n#define FLASH_NEW 3\nFlashStatus flash_new(void);\n").replacen(
            "FLASH_SCOPE_CLIPBOARD = 1,",
            "FLASH_SCOPE_CLIPBOARD = 1,\n  FLASH_SCOPE_FILES = 2,",
            1,
        )
    }

    #[test]
    fn new_items_are_additive() {
        assert!(!refused(&with_new_items()));
    }

    // The check itself still fails on any difference until the copy is updated on purpose.
    #[test]
    fn the_check_reports_an_additive_change_as_a_difference() {
        assert_eq!(
            first_difference(&header_items(HEADER), &header_items(&with_new_items())),
            Some(
                "changed: enum FlashScope { FLASH_SCOPE_ROOT = 0, FLASH_SCOPE_CLIPBOARD = 1 }\n  now: enum FlashScope { FLASH_SCOPE_ROOT = 0, FLASH_SCOPE_CLIPBOARD = 1, FLASH_SCOPE_FILES = 2 }"
                    .to_owned()
            )
        );
    }

    #[test]
    fn comments_and_test_hooks_do_not_count() {
        let reworded = edited(
            "/** Searches. */",
            "/** Runs a search, now with better words. */",
        );
        assert_eq!(
            first_difference(&header_items(HEADER), &header_items(&reworded)),
            None
        );
        let hook = edited("int64_t now_ms", "uint64_t now_ms");
        assert_eq!(
            first_difference(&header_items(HEADER), &header_items(&hook)),
            None
        );
    }

    #[test]
    fn the_check_names_a_function_removed_from_the_header() {
        let header = edited(
            "FlashStatus flash_search(const struct FlashCore *core, uint64_t *out_query_no);",
            "",
        );
        let verdict = check(&Snapshot {
            frozen_header: HEADER,
            frozen_exports: &exports_text(CS),
            header: &header,
            bindings: CS,
            anchor: None,
        });
        assert_eq!(
            verdict,
            Verdict::Differs(
                "removed: FlashStatus flash_search(const struct FlashCore *core, uint64_t *out_query_no)"
                    .to_owned()
            )
        );
    }

    /// The bindings with `flash_search`'s out parameter changed from `ulong*` to `long*`.
    fn retyped_cs() -> String {
        CS.replace("ulong* out_query_no", "long* out_query_no")
    }

    const RETYPED: &str =
        "C# declaration removed or changed: flash_search(FlashCore*, ulong*) -> FlashStatus";

    #[test]
    fn the_check_fails_on_a_changed_csharp_type_with_the_same_header() {
        let verdict = check(&Snapshot {
            frozen_header: HEADER,
            frozen_exports: &exports_text(CS),
            header: HEADER,
            bindings: &retyped_cs(),
            anchor: None,
        });
        assert_eq!(verdict, Verdict::Differs(RETYPED.to_owned()));
    }

    #[test]
    fn an_update_refuses_a_changed_csharp_type_with_the_same_header() {
        assert_eq!(
            breaking_change(
                &header_items(HEADER),
                &header_items(HEADER),
                &csharp_lines(CS),
                &csharp_lines(&retyped_cs())
            ),
            Some(RETYPED.to_owned())
        );
    }

    /// `check` over a frozen copy that the header matches, against `anchor`.
    fn check_frozen(frozen: &str, anchor: Option<(String, String)>) -> Verdict {
        check(&Snapshot {
            frozen_header: frozen,
            frozen_exports: &exports_text(CS),
            header: frozen,
            bindings: CS,
            anchor,
        })
    }

    fn main_anchor() -> (String, String) {
        (HEADER.to_owned(), exports_text(CS))
    }

    // The frozen copy and the header edited together, non-additively: the anchor catches it.
    #[test]
    fn a_frozen_copy_edited_non_additively_against_main_breaks_the_anchor() {
        let broken = edited("FLASH_SCOPE_CLIPBOARD = 1", "FLASH_SCOPE_CLIPBOARD = 7");
        assert_eq!(
            check_frozen(&broken, Some(main_anchor())),
            Verdict::AnchorBroken(
                "changed: enum FlashScope { FLASH_SCOPE_ROOT = 0, FLASH_SCOPE_CLIPBOARD = 1 }\n  now: enum FlashScope { FLASH_SCOPE_ROOT = 0, FLASH_SCOPE_CLIPBOARD = 7 }"
                    .to_owned()
            )
        );
    }

    #[test]
    fn a_frozen_copy_grown_additively_against_main_is_clean() {
        let additive = edited(
            "FLASH_SCOPE_CLIPBOARD = 1,",
            "FLASH_SCOPE_CLIPBOARD = 1,\n  FLASH_SCOPE_FILES = 2,",
        );
        assert_eq!(
            check_frozen(&additive, Some(main_anchor())),
            Verdict::Clean {
                anchor: AnchorState::Checked
            }
        );
    }

    #[test]
    fn without_a_copy_on_main_the_check_is_clean_and_says_so() {
        assert_eq!(
            check_frozen(HEADER, None),
            Verdict::Clean {
                anchor: AnchorState::NoneOnMain
            }
        );
    }
}
