//! App-Aware Auto-Styling for offline Dictation output.
//!
//! Resolves a target application's style profile (`formal`, `casual`, `code`, or `raw`) from
//! user overrides plus built-in defaults (mail/docs -> formal, chat -> casual, terminals/IDEs -> code)
//! and applies deterministic, zero-network text formatting.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::focus::state::app_id_matches;

/// Formatting profile applied to dictated text based on the active target app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DictationStyle {
    /// Mail, documents, notes: sentence-cased with clean terminal punctuation.
    Formal,
    /// Messaging/chat: relaxed, drops trailing period on single short sentences.
    Casual,
    /// Terminals and code editors: preserves exact casing/symbols without sentence rewriting.
    Code,
    /// Unmodified output (only vocabulary canonicalization applied).
    Raw,
}

impl DictationStyle {
    /// Canonical lowercase string representation.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Formal => "formal",
            Self::Casual => "casual",
            Self::Code => "code",
            Self::Raw => "raw",
        }
    }

    /// Parses a profile string.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "formal" => Some(Self::Formal),
            "casual" => Some(Self::Casual),
            "code" => Some(Self::Code),
            "raw" => Some(Self::Raw),
            _ => None,
        }
    }
}

const DEFAULT_FORMAL_APPS: &[&str] = &[
    "com.apple.mail",
    "com.microsoft.outlook",
    "com.apple.iwork.pages",
    "com.apple.notes",
    "com.readdle.smartemail-macos",
    "com.superhuman.electron",
    "outlook.exe",
    "olk.exe",
    "winword.exe",
];

const DEFAULT_CASUAL_APPS: &[&str] = &[
    "com.apple.mobilesms",
    "com.tinyspeck.slackmacgap",
    "com.hnc.discord",
    "ru.keepcoder.telegram",
    "net.whatsapp.whatsapp",
    "org.whispersystems.signal-desktop",
    "slack.exe",
    "discord.exe",
    "telegram.exe",
    "whatsapp.exe",
];

const DEFAULT_CODE_APPS: &[&str] = &[
    "com.apple.terminal",
    "com.googlecode.iterm2",
    "com.mitchellh.ghostty",
    "dev.warp.warp-stable",
    "com.apple.dt.xcode",
    "com.microsoft.vscode",
    "com.todesktop.230313mzl4w4u92",
    "dev.zed.zed",
    "windowsterminal.exe",
    "wt.exe",
    "code.exe",
    "devenv.exe",
];

/// Resolves the styling profile for `app_id` using user overrides first, then built-in defaults.
#[must_use]
pub fn resolve_style(
    app_id: &str,
    auto_styling: bool,
    overrides: &BTreeMap<String, String>,
) -> DictationStyle {
    if !auto_styling {
        return DictationStyle::Raw;
    }
    let trimmed = app_id.trim();
    if trimmed.is_empty() {
        return DictationStyle::Raw;
    }
    for (rule, value) in overrides {
        if app_id_matches(trimmed, rule)
            && let Some(style) = DictationStyle::parse(value)
        {
            return style;
        }
    }
    if DEFAULT_CODE_APPS.iter().any(|p| app_id_matches(trimmed, p)) {
        return DictationStyle::Code;
    }
    if DEFAULT_CASUAL_APPS
        .iter()
        .any(|p| app_id_matches(trimmed, p))
    {
        return DictationStyle::Casual;
    }
    if DEFAULT_FORMAL_APPS
        .iter()
        .any(|p| app_id_matches(trimmed, p))
    {
        return DictationStyle::Formal;
    }
    DictationStyle::Raw
}

/// Applies deterministic auto-styling rules to `text`.
#[must_use]
pub fn apply_style(text: &str, style: DictationStyle) -> String {
    let collapsed = collapse_spaces(text);
    if collapsed.is_empty() {
        return String::new();
    }
    match style {
        DictationStyle::Raw | DictationStyle::Code => collapsed,
        DictationStyle::Formal => format_formal(&collapsed),
        DictationStyle::Casual => format_casual(&collapsed),
    }
}

fn collapse_spaces(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut prev_space = false;
    for ch in input.trim().chars() {
        if ch == '\n' {
            if out.ends_with(' ') {
                out.pop();
            }
            out.push('\n');
            prev_space = false;
        } else if ch.is_whitespace() {
            if !prev_space && !out.ends_with('\n') {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(ch);
            prev_space = false;
        }
    }
    out
}

fn format_formal(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 1);
    let mut cap_next = true;
    for ch in input.chars() {
        if cap_next && ch.is_alphabetic() {
            for upper in ch.to_uppercase() {
                out.push(upper);
            }
            cap_next = false;
        } else {
            out.push(ch);
            if matches!(ch, '.' | '!' | '?' | '\n') {
                cap_next = true;
            } else if !ch.is_whitespace() {
                cap_next = false;
            }
        }
    }
    if let Some(last) = out.chars().last()
        && !matches!(last, '.' | '!' | '?' | ':' | ';')
    {
        out.push('.');
    }
    out
}

fn format_casual(input: &str) -> String {
    let trimmed = input.trim();
    // Drop a solitary trailing period on a short single-sentence chat message (keep `?`, `!`, `...`).
    if let Some(stripped) = trimmed.strip_suffix('.')
        && !stripped.ends_with('.')
        && !stripped.contains('\n')
        && !stripped.contains(". ")
        && stripped.len() <= 140
    {
        return stripped.to_owned();
    }
    trimmed.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_builtin_and_override_styles() {
        let mut overrides = BTreeMap::new();
        assert_eq!(
            resolve_style("com.apple.mail", true, &overrides),
            DictationStyle::Formal
        );
        assert_eq!(
            resolve_style("com.tinyspeck.slackmacgap", true, &overrides),
            DictationStyle::Casual
        );
        assert_eq!(
            resolve_style("com.microsoft.VSCode", true, &overrides),
            DictationStyle::Code
        );
        overrides.insert("com.tinyspeck.slackmacgap".into(), "formal".into());
        assert_eq!(
            resolve_style("com.tinyspeck.slackmacgap", true, &overrides),
            DictationStyle::Formal
        );
        assert_eq!(
            resolve_style("com.apple.mail", false, &overrides),
            DictationStyle::Raw
        );
    }

    #[test]
    fn formal_and_casual_format_cleanly() {
        assert_eq!(
            apply_style(
                "hello team. let us ship v0.1.6 today",
                DictationStyle::Formal
            ),
            "Hello team. Let us ship v0.1.6 today."
        );
        assert_eq!(
            apply_style("sounds good see you at 5.", DictationStyle::Casual),
            "sounds good see you at 5"
        );
        assert_eq!(
            apply_style("are we ready?", DictationStyle::Casual),
            "are we ready?"
        );
    }
}
