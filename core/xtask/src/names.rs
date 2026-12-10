//! The export name check: flash-ffi sources, flash.h and the C# bindings must name the same
//! functions, because csbindgen silently skips what it cannot see.

use std::collections::BTreeSet;

/// Names of functions marked `#[unsafe(no_mangle)]` or `#[no_mangle]` in Rust source.
pub fn exported_in_rust(source: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let mut is_export_pending = false;
    for line in source.lines().map(str::trim) {
        if line == "#[unsafe(no_mangle)]" || line == "#[no_mangle]" {
            is_export_pending = true;
            continue;
        }
        if !is_export_pending || line.starts_with("//") {
            continue;
        }
        if let Some(at) = line.find("fn ") {
            let name: String = line[at + 3..]
                .chars()
                .take_while(|c| is_ident(*c))
                .collect();
            names.insert(name);
            is_export_pending = false;
        }
    }
    names
}

/// `flash_*` functions declared in a C header, ignoring comments.
pub fn declared_in_header(header: &str) -> BTreeSet<String> {
    strip_c_comments(header)
        .lines()
        .flat_map(calls_in)
        .collect()
}

/// `flash_*` extern methods in csbindgen output.
pub fn declared_in_csharp(bindings: &str) -> BTreeSet<String> {
    bindings
        .lines()
        .filter(|line| line.contains("static extern "))
        .flat_map(calls_in)
        .collect()
}

/// Every `flash_*` identifier directly followed by `(` in `line`.
fn calls_in(line: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut rest = line;
    let mut previous: Option<char> = None;
    while let Some(at) = rest.find("flash_") {
        let before = rest[..at]
            .chars()
            .next_back()
            .or(if at == 0 { previous } else { None });
        let tail = &rest[at..];
        let len = tail.find(|c: char| !is_ident(c)).unwrap_or(tail.len());
        if !before.is_some_and(is_ident) && tail[len..].starts_with('(') {
            found.push(tail[..len].to_owned());
        }
        previous = tail[..len].chars().next_back();
        rest = &tail[len..];
    }
    found
}

/// A character of a C, C# or Swift identifier.
pub(crate) fn is_ident(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// Drops `/* */` and `//` comments; line breaks inside block comments are kept so lines stay apart.
pub fn strip_c_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match (c, chars.peek()) {
            ('/', Some('*')) => {
                chars.next();
                skip_block_comment(&mut chars, &mut out);
            }
            ('/', Some('/')) => skip_line_comment(&mut chars, &mut out),
            _ => out.push(c),
        }
    }
    out
}

/// Skips a block comment up to its `*/`, keeping its line breaks.
fn skip_block_comment(chars: &mut impl Iterator<Item = char>, out: &mut String) {
    let mut last = ' ';
    for c in chars {
        if c == '\n' {
            out.push('\n');
        }
        if last == '*' && c == '/' {
            return;
        }
        last = c;
    }
}

/// Skips a line comment, keeping the line break that ends it.
fn skip_line_comment(chars: &mut impl Iterator<Item = char>, out: &mut String) {
    if chars.any(|c| c == '\n') {
        out.push('\n');
    }
}

/// Live C bridge export counts derived from `flash-ffi` and `abi/v1/exports.txt`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExportCounts {
    /// Total exported `flash_*` functions (frozen plus `flash_test_*` hooks).
    pub total: usize,
    /// Stable exports under the bridge v1 freeze (`core/flash-ffi/abi/v1/exports.txt`).
    pub frozen: usize,
    /// Unstable `flash_test_*` test hooks outside the freeze.
    pub test_hooks: usize,
}

/// Checks that every C export count stated in `doc_text` agrees with `expected`, and that at least
/// one total, frozen, and `flash_test_*` hook count appears so rewording cannot silently disarm
/// the check.
pub fn check_doc_export_counts(
    doc_name: &str,
    doc_text: &str,
    expected: ExportCounts,
) -> Vec<String> {
    const TOTAL_SUFFIXES: &[&str] = &[" C exports", " exports", " functions"];
    const FROZEN_SUFFIX: &str = " under the bridge v1 freeze";
    const HOOK_SUFFIX: &str = " `flash_test_*` hooks";

    let mut problems = Vec::new();
    let mut saw_total = false;
    let mut saw_frozen = false;
    let mut saw_hooks = false;

    for (idx, line) in doc_text.lines().enumerate() {
        let line_no = idx + 1;
        for suffix in TOTAL_SUFFIXES {
            for found in numbers_before(line, suffix) {
                if *suffix == " functions" && !line.contains("exports ") {
                    continue;
                }
                saw_total = true;
                if found != expected.total {
                    problems.push(format!(
                        "{doc_name}:{line_no}: states {found}{suffix}, expected {}",
                        expected.total
                    ));
                }
            }
        }
        for found in numbers_before(line, FROZEN_SUFFIX) {
            saw_frozen = true;
            if found != expected.frozen {
                problems.push(format!(
                    "{doc_name}:{line_no}: states {found}{FROZEN_SUFFIX}, expected {}",
                    expected.frozen
                ));
            }
        }
        for found in numbers_before(line, HOOK_SUFFIX) {
            saw_hooks = true;
            if found != expected.test_hooks {
                problems.push(format!(
                    "{doc_name}:{line_no}: states {found}{HOOK_SUFFIX}, expected {}",
                    expected.test_hooks
                ));
            }
        }
    }

    if !saw_total {
        problems.push(format!(
            "{doc_name}: no total export count phrase found (expected {})",
            expected.total
        ));
    }
    if !saw_frozen {
        problems.push(format!(
            "{doc_name}: no frozen export count phrase found (expected {})",
            expected.frozen
        ));
    }
    if !saw_hooks {
        problems.push(format!(
            "{doc_name}: no `flash_test_*` hook count phrase found (expected {})",
            expected.test_hooks
        ));
    }
    problems
}

/// Unsigned decimal integers immediately preceding `suffix` on `line`, bounded on the left by a
/// non-alphanumeric character.
fn numbers_before(line: &str, suffix: &str) -> Vec<usize> {
    let mut found = Vec::new();
    let mut search_from = 0;
    while let Some(rel) = line[search_from..].find(suffix) {
        let end = search_from + rel;
        let prefix = &line[..end];
        let digits_len = prefix.bytes().rev().take_while(u8::is_ascii_digit).count();
        if digits_len > 0 {
            let start = end - digits_len;
            let bounded = start == 0
                || !prefix.as_bytes()[start - 1].is_ascii_alphanumeric()
                    && prefix.as_bytes()[start - 1] != b'_';
            if bounded && let Ok(value) = prefix[start..end].parse::<usize>() {
                found.push(value);
            }
        }
        search_from = end + suffix.len();
    }
    found
}

#[cfg(test)]
mod tests {
    use super::{
        ExportCounts, calls_in, check_doc_export_counts, declared_in_csharp, declared_in_header,
        exported_in_rust,
    };

    #[test]
    fn rust_exports_need_the_attribute() {
        let src = r#"
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_a(x: u32) {}

#[no_mangle]
pub extern "C" fn flash_b() {}

/// Docs between the attribute and the fn are fine.
#[unsafe(no_mangle)]
/// more docs
pub unsafe extern "C" fn flash_c(
    x: u32,
) {}

pub fn flash_not_exported() {}
fn helper() { flash_a(1); }
"#;
        let names: Vec<String> = exported_in_rust(src).into_iter().collect();
        assert_eq!(names, ["flash_a", "flash_b", "flash_c"]);
    }

    #[test]
    fn header_declarations_skip_comments() {
        let header = "/**\n * Frees it; see flash_other(core).\n */\nvoid flash_core_free(FlashCore *core);\n\
                      FlashStatus flash_version(FlashStr *out_version,\n                          FlashError **out_err);\n\
                      // flash_commented(x)\n#define FLASH_PLUGIN_APPS 1\n";
        let names: Vec<String> = declared_in_header(header).into_iter().collect();
        assert_eq!(names, ["flash_core_free", "flash_version"]);
    }

    #[test]
    fn csharp_externs_only() {
        let cs = "        /// <summary>flash_doc(x)</summary>\n\
                  [DllImport(__DllName, EntryPoint = \"flash_version\", CallingConvention = CallingConvention.Cdecl, ExactSpelling = true)]\n\
                  internal static extern FlashStatus flash_version(FlashStr* out_version, FlashError** out_err);\n\
                  internal static extern void flash_core_free(FlashCore* core);\n";
        let names: Vec<String> = declared_in_csharp(cs).into_iter().collect();
        assert_eq!(names, ["flash_core_free", "flash_version"]);
    }

    #[test]
    fn identifiers_must_start_at_a_word_boundary() {
        assert_eq!(
            calls_in("x my_flash_a(1) flash_b (2) flash_c(3)"),
            ["flash_c"]
        );
    }

    #[test]
    fn doc_export_counts_accepts_matching_phrases() {
        let doc = "the core exposes 223 C exports (204 under the bridge v1 freeze plus 19 `flash_test_*` hooks).\n\
                   The library exports 223 functions (204 under the bridge v1 freeze plus 19 `flash_test_*` hooks).\n\
                   The library has 223 exports.\n";
        let counts = ExportCounts {
            total: 223,
            frozen: 204,
            test_hooks: 19,
        };
        assert_eq!(
            check_doc_export_counts("DEVELOPMENT.md", doc, counts),
            Vec::<String>::new()
        );
    }

    #[test]
    fn doc_export_counts_catches_drift() {
        let doc = "the core exposes 141 C exports (123 under the bridge v1 freeze plus 18 `flash_test_*` hooks).\n";
        let counts = ExportCounts {
            total: 223,
            frozen: 204,
            test_hooks: 19,
        };
        let errs = check_doc_export_counts("DEVELOPMENT.md", doc, counts);
        assert_eq!(errs.len(), 3);
        assert!(errs[0].contains("DEVELOPMENT.md:1: states 141 C exports, expected 223"));
        assert!(
            errs[1]
                .contains("DEVELOPMENT.md:1: states 123 under the bridge v1 freeze, expected 204")
        );
        assert!(errs[2].contains("DEVELOPMENT.md:1: states 18 `flash_test_*` hooks, expected 19"));
    }

    #[test]
    fn doc_export_counts_fails_when_phrases_disappear() {
        let counts = ExportCounts {
            total: 223,
            frozen: 204,
            test_hooks: 19,
        };
        let errs = check_doc_export_counts("ARCHITECTURE.md", "no counts here\n", counts);
        assert_eq!(errs.len(), 3);
    }
}
