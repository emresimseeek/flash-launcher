//! `cargo xtask ui-values`: fails when the Mac app's sources hard-code a UI value (a colour, a
//! font size or weight, a size, radius or spacing) outside the token adapter. The app reads every
//! such value from the generated design tokens, so a literal there is a second source of truth
//! that the token files, the contrast check and the Windows app would never see.
//!
//! Swift is lexed just enough to blank comments and string literals; the rules then look at the
//! remaining tokens. A number is a UI value by where it stands (a geometry argument label, a metric
//! property, a `CGFloat` constant, a `SwiftUI` layout modifier, or an offset added to a layout
//! expression), so timeouts, buffer sizes and key codes pass without a list.

mod context;
mod lex;
mod rules;
#[cfg(test)]
mod tests;
mod words;

use std::path::Path;

use crate::{TaskError, files_with_extension};
use context::is_leading_dot;
use lex::{Tok, blank, lex, unwrap_conversions};
use rules::{
    IdentAt, builder_rules, dot_rules, ident_rules, metric_literal_rules, number_rules,
    system_style_rules,
};

/// The sources the scan reads, relative to the repository root.
pub const SOURCES: &str = "apps/mac/Flash/Sources";
/// The token adapter and the generated token file: the only place literals may live.
pub const ADAPTER_DIR: &str = "apps/mac/Flash/Sources/FlashKit/Design/";

/// Literals that are not UI values, by file and an exact piece of the line, with the reason. An
/// entry that no longer matches anything fails the scan, so the list cannot grow stale.
pub const ALLOWED: &[(&str, &str, &str)] = &[
    (
        "apps/mac/Flash/Sources/FlashKit/Apps/BundleReader.swift",
        "Int64(time.tv_sec) * 1000",
        "seconds to milliseconds of a file time",
    ),
    (
        "apps/mac/Flash/Sources/FlashKit/Support/TimingProbe.swift",
        "(seconds * 1e9)",
        "seconds to nanoseconds of a timing line",
    ),
    (
        "apps/mac/Flash/Sources/FlashKit/Selection/AXSelection.swift",
        "axMessagingTimeout: Float = 0.1",
        "AXUIElementSetMessagingTimeout IPC timeout in seconds",
    ),
    (
        "apps/mac/Flash/Sources/FlashKit/Windows/WindowAccess.swift",
        "let tolerance = 1.0",
        "1-point AX frame comparison tolerance for full-screen detection",
    ),
    (
        "apps/mac/Flash/Sources/FlashKit/Windows/WindowAccess.swift",
        "messagingTimeoutSeconds: Float = 1.0",
        "Accessibility IPC messaging timeout in seconds",
    ),
    (
        "apps/mac/Flash/Sources/FlashKit/Lookups/LanguageChoice.swift",
        "targetLanguageHint = 0.5",
        "NLLanguageRecognizer prior probability weight for primary target language",
    ),
    (
        "apps/mac/Flash/Sources/FlashKit/Lookups/LanguageChoice.swift",
        "secondaryLanguageHint = 0.25",
        "NLLanguageRecognizer prior probability weight for secondary target language",
    ),
    (
        "apps/mac/Flash/Sources/FlashKit/Windows/WindowAccess.swift",
        "listReadTimeoutSeconds: Float = 0.25",
        "Accessibility IPC list-read timeout in seconds",
    ),
    (
        "apps/mac/Flash/Sources/FlashKit/Windows/WindowMover.swift",
        "let tolerance = 1.0",
        "1-point AX read-back geometry comparison tolerance",
    ),
    (
        "apps/mac/Flash/Sources/FlashKit/Windows/WindowMover.swift",
        "(seconds + atto) * 1000.0",
        "seconds to milliseconds of a window move timing line",
    ),
];

/// One hard-coded UI value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub line: usize,
    pub what: String,
}

/// Every hard-coded UI value in one Swift file.
pub fn scan(text: &str) -> Vec<Finding> {
    let tokens = unwrap_conversions(&lex(&blank(text)));
    let mut out: Vec<Finding> = Vec::new();
    let mut add = |line: usize, what: String| {
        if !out.iter().any(|f| f.line == line && f.what == what) {
            out.push(Finding { line, what });
        }
    };
    for (i, token) in tokens.iter().enumerate() {
        match &token.tok {
            Tok::Ident(name) => {
                let at = IdentAt::new(&tokens, i, name);
                ident_rules(&tokens, &at, &mut add);
                system_style_rules(&at, &mut add);
                metric_literal_rules(&tokens, &at, &mut add);
                builder_rules(&tokens, &at, &mut add);
            }
            Tok::Punct('.') if is_leading_dot(&tokens, i) => dot_rules(&tokens, i, &mut add),
            Tok::Num(value) if *value != 0.0 => number_rules(&tokens, i, *value, &mut add),
            _ => {}
        }
    }
    out
}

/// Every `.swift` file under `dir`, as paths relative to `root` with `/` separators.
pub fn swift_files(root: &Path, dir: &Path) -> Result<Vec<String>, TaskError> {
    let mut out: Vec<String> = files_with_extension(dir, "swift")?
        .iter()
        .map(|path| {
            path.strip_prefix(root)
                .unwrap_or(path)
                .components()
                .map(|c| c.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/")
        })
        .collect();
    out.sort();
    Ok(out)
}

/// The findings of every file with the allow list applied: `path:line: what` lines, then one line
/// per allow entry that matched nothing.
pub fn check(files: &[(String, String)], allowed: &[(&str, &str, &str)]) -> Vec<String> {
    let mut is_entry_used = vec![false; allowed.len()];
    let mut problems = Vec::new();
    for (path, text) in files {
        if path.starts_with(ADAPTER_DIR) {
            continue;
        }
        let lines: Vec<&str> = text.lines().collect();
        for finding in scan(text) {
            let source = lines.get(finding.line - 1).copied().unwrap_or("");
            let hit = allowed
                .iter()
                .position(|(file, snippet, _)| file == path && source.contains(snippet));
            if let Some(index) = hit {
                is_entry_used[index] = true;
            } else {
                problems.push(format!("{path}:{}: {}", finding.line, finding.what));
            }
        }
    }
    for (index, (file, snippet, _)) in allowed.iter().enumerate() {
        if !is_entry_used[index] {
            problems.push(format!(
                "{file}: the allowed literal `{snippet}` is gone; drop it from the allow list"
            ));
        }
    }
    problems
}
