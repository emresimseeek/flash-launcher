//! Script command argument specifications (`@flash.argument1..3`), `@flash.refreshTime`
//! duration parsing, multi-argument tokenization, and community header directive extraction.

use crate::script::SCRIPT_ARGUMENT_BYTES;

/// Maximum positional arguments a script command may declare (`$1`, `$2`, `$3`).
pub const MAX_SCRIPT_ARGUMENTS: usize = 3;
/// Default refresh interval for `inline` scripts when `@flash.refreshTime` is omitted (60 s).
pub const DEFAULT_INLINE_REFRESH_SECS: u64 = 60;
/// Minimum allowed `@flash.refreshTime` interval (10 seconds).
pub const MIN_REFRESH_SECS: u64 = 10;
/// Maximum allowed `@flash.refreshTime` interval (7 days).
pub const MAX_REFRESH_SECS: u64 = 7 * 24 * 60 * 60;

/// Input field type for a script command argument.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ScriptArgType {
    /// Standard visible text input.
    #[default]
    Text,
    /// Masked password/secret input (never logged).
    Password,
}

/// One validated script command positional argument specification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptArgument {
    /// Short placeholder shown in the launcher argument bar.
    pub placeholder: String,
    /// Input type (`text` or `password`).
    pub arg_type: ScriptArgType,
    /// Whether this argument may be omitted when invoking the script.
    pub optional: bool,
    /// Whether the value should be URL percent-encoded before passing to the script.
    pub percent_encoded: bool,
}

/// Parses either a plain placeholder (`City`) or a JSON object
/// (`{ "type": "text", "placeholder": "City", "optional": true, "percentEncoded": false }`).
pub fn parse_argument_spec(raw: &str) -> Result<ScriptArgument, &'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("argument: 1-64 bytes without control characters");
    }
    if trimmed.starts_with('{') {
        let value: serde_json::Value = serde_json::from_str(trimmed)
            .map_err(|_| "argument JSON must be a valid object with a placeholder")?;
        let Some(obj) = value.as_object() else {
            return Err("argument JSON must be an object");
        };
        let placeholder = obj
            .get("placeholder")
            .and_then(serde_json::Value::as_str)
            .map_or("", str::trim);
        if placeholder.is_empty()
            || placeholder.len() > SCRIPT_ARGUMENT_BYTES
            || placeholder.chars().any(char::is_control)
        {
            return Err("argument placeholder: 1-64 bytes without control characters");
        }
        let arg_type = match obj.get("type").and_then(serde_json::Value::as_str) {
            None | Some("text") => ScriptArgType::Text,
            Some("password") => ScriptArgType::Password,
            Some(_) => return Err("argument type must be \"text\" or \"password\""),
        };
        let optional = obj
            .get("optional")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        let percent_encoded = obj
            .get("percentEncoded")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        return Ok(ScriptArgument {
            placeholder: placeholder.to_owned(),
            arg_type,
            optional,
            percent_encoded,
        });
    }
    if trimmed.len() > SCRIPT_ARGUMENT_BYTES || trimmed.chars().any(char::is_control) {
        return Err("argument: 1-64 bytes without control characters");
    }
    Ok(ScriptArgument {
        placeholder: trimmed.to_owned(),
        arg_type: ScriptArgType::Text,
        optional: false,
        percent_encoded: false,
    })
}

/// Parses a `@flash.refreshTime` duration such as `10s`, `1m`, `5m`, `1h`, or `1d` into seconds.
pub fn parse_refresh_time(raw: &str) -> Result<u64, &'static str> {
    let trimmed = raw.trim();
    if trimmed.len() < 2 {
        return Err("refreshTime must be a duration like 10s, 1m, 5m, 1h, or 1d");
    }
    let (num_str, unit) = trimmed.split_at(trimmed.len() - 1);
    let count: u64 = num_str
        .parse()
        .map_err(|_| "refreshTime must start with a positive integer")?;
    let mult: u64 = match unit {
        "s" => 1,
        "m" => 60,
        "h" => 3_600,
        "d" => 86_400,
        _ => return Err("refreshTime unit must be s, m, h, or d"),
    };
    let secs = count.saturating_mul(mult);
    if !(MIN_REFRESH_SECS..=MAX_REFRESH_SECS).contains(&secs) {
        return Err("refreshTime must be between 10s and 7d");
    }
    Ok(secs)
}

/// Extracts `(namespace, key, value)` from a comment directive line like
/// `# @flash.title Hello` or `// @tool.mode inline`.
///
/// The namespace must be 2..=24 ASCII lowercase letters.
#[must_use]
pub fn extract_comment_directive(line: &str) -> Option<(&str, &str, &str)> {
    let trimmed = line.trim_start_matches([' ', '\t']);
    let after_comment = if let Some(rest) = trimmed.strip_prefix('#') {
        rest
    } else if let Some(rest) = trimmed.strip_prefix("//") {
        rest
    } else if let Some(rest) = trimmed.strip_prefix("--") {
        rest
    } else if let Some(rest) = trimmed.strip_prefix("::") {
        rest
    } else if let Some(rest) = trimmed.strip_prefix("REM")
        && rest.starts_with([' ', '\t'])
    {
        rest
    } else {
        return None;
    };
    let after_ws = after_comment.trim_start_matches([' ', '\t']);
    let after_at = after_ws.strip_prefix('@')?;
    let dot = after_at.find('.')?;
    let ns = &after_at[..dot];
    if !(2..=24).contains(&ns.len()) || !ns.bytes().all(|b| b.is_ascii_lowercase()) {
        return None;
    }
    let after_dot = &after_at[dot + 1..];
    let (key, rest) = match after_dot.find([' ', '\t']) {
        Some(pos) => (&after_dot[..pos], &after_dot[pos..]),
        None => (after_dot, ""),
    };
    if key.is_empty() {
        return None;
    }
    Some((ns, key, rest.trim()))
}

/// Extra community metadata keys safely ignored when importing non-`@flash` script headers.
#[must_use]
pub fn is_compat_ignored_key(key: &str) -> bool {
    matches!(
        key,
        "icon"
            | "iconDark"
            | "author"
            | "authorURL"
            | "currentDirectoryPath"
            | "needsConfirmation"
            | "documentation"
    )
}

/// Splits raw launcher argument text into at most `max_args` positional script arguments.
///
/// - `max_args <= 1`: returns the trimmed text verbatim as a single argument (if non-empty).
/// - Tab-separated input (`a\tb\tc`): splits on `\t` up to `max_args`.
/// - Otherwise: parses up to `max_args - 1` whitespace/quoted tokens and preserves the remaining
///   tail as the final argument so multi-word final arguments work without quotes.
#[must_use]
pub fn split_script_args(raw: &str, max_args: usize) -> Vec<String> {
    if max_args == 0 {
        return Vec::new();
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    if max_args == 1 {
        return vec![trimmed.to_owned()];
    }
    if raw.contains('\t') {
        return raw
            .splitn(max_args, '\t')
            .map(|part| part.trim().to_owned())
            .collect();
    }
    let mut out = Vec::with_capacity(max_args);
    let mut rest = trimmed;
    while out.len() + 1 < max_args && !rest.is_empty() {
        let (tok, tail) = take_token(rest);
        out.push(tok);
        rest = tail.trim_start();
    }
    if !rest.is_empty() {
        out.push(strip_wrapping_quotes(rest).to_owned());
    }
    out
}

fn take_token(input: &str) -> (String, &str) {
    let bytes = input.as_bytes();
    if let Some(&quote @ (b'"' | b'\'')) = bytes.first() {
        let mut tok = String::new();
        let mut i = 1;
        while i < bytes.len() {
            if bytes[i] == quote {
                return (tok, &input[i + 1..]);
            }
            let ch = input[i..].chars().next().unwrap_or_default();
            tok.push(ch);
            i += ch.len_utf8();
        }
        return (tok, "");
    }
    match input.find(char::is_whitespace) {
        Some(pos) => (input[..pos].to_owned(), &input[pos..]),
        None => (input.to_owned(), ""),
    }
}

fn strip_wrapping_quotes(s: &str) -> &str {
    if s.len() >= 2
        && ((s.starts_with('"') && s.ends_with('"')) || (s.starts_with('\'') && s.ends_with('\'')))
    {
        &s[1..s.len() - 1]
    } else {
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_plain_and_json_argument_specs() {
        let plain = parse_argument_spec("City").unwrap();
        assert_eq!(plain.placeholder, "City");
        assert_eq!(plain.arg_type, ScriptArgType::Text);
        assert!(!plain.optional);
        assert!(!plain.percent_encoded);

        let json = parse_argument_spec(
            r#"{ "type": "password", "placeholder": "API Token", "optional": true, "percentEncoded": true }"#,
        )
        .unwrap();
        assert_eq!(json.placeholder, "API Token");
        assert_eq!(json.arg_type, ScriptArgType::Password);
        assert!(json.optional);
        assert!(json.percent_encoded);

        assert!(parse_argument_spec(r#"{"type":"dropdown","placeholder":"x"}"#).is_err());
        assert!(parse_argument_spec(r#"{"placeholder":""}"#).is_err());
    }

    #[test]
    fn parses_refresh_time_bounds() {
        assert_eq!(parse_refresh_time("10s"), Ok(10));
        assert_eq!(parse_refresh_time("5m"), Ok(300));
        assert_eq!(parse_refresh_time("2h"), Ok(7_200));
        assert_eq!(parse_refresh_time("1d"), Ok(86_400));
        assert!(parse_refresh_time("5s").is_err());
        assert!(parse_refresh_time("8d").is_err());
        assert!(parse_refresh_time("abc").is_err());
    }

    #[test]
    fn splits_multi_args_with_tabs_quotes_and_tail() {
        assert_eq!(split_script_args("hello world", 1), vec!["hello world"]);
        assert_eq!(
            split_script_args("prod fix login bug", 2),
            vec!["prod", "fix login bug"]
        );
        assert_eq!(
            split_script_args("\"us east\" prod deploy now", 3),
            vec!["us east", "prod", "deploy now"]
        );
        assert_eq!(
            split_script_args("alpha\tbeta\tgamma delta", 3),
            vec!["alpha", "beta", "gamma delta"]
        );
    }

    #[test]
    fn parses_multi_args_inline_mode_and_community_header_import() {
        let src = "\
#!/bin/sh
# @flash.schemaVersion 1
# @flash.title Deploy Service
# @flash.mode compact
# @flash.keyword dep
# @flash.argument1 { \"type\": \"text\", \"placeholder\": \"Env\" }
# @flash.argument2 { \"type\": \"text\", \"placeholder\": \"Tag\", \"percentEncoded\": true }
# @flash.argument3 { \"type\": \"password\", \"placeholder\": \"Token\", \"optional\": true }
echo ok
";
        let parsed = crate::parse_script_header(src, "deploy.sh", true).unwrap();
        assert!(parsed.findings.is_empty(), "{:?}", parsed.findings);
        let h = parsed.header.unwrap();
        assert_eq!(h.arguments.len(), 3);
        assert_eq!(h.argument.as_deref(), Some("Env"));
        assert!(h.arguments[1].percent_encoded);
        assert_eq!(h.arguments[2].arg_type, ScriptArgType::Password);
        assert!(h.arguments[2].optional);

        let inline_src = "\
#!/bin/sh
# @flash.schemaVersion 1
# @flash.title Disk Free
# @flash.mode inline
# @flash.refreshTime 5m
echo 42 GB
";
        let parsed = crate::parse_script_header(inline_src, "disk.sh", true).unwrap();
        let h = parsed.header.unwrap();
        assert_eq!(h.mode, crate::ScriptMode::Inline);
        assert_eq!(h.refresh_time_secs, Some(300));

        let imported_src = "\
#!/bin/sh
# @tool.schemaVersion 1
# @tool.title External Community Script
# @tool.mode compact
# @tool.packageName Dev Utilities
# @tool.icon 🚀
# @tool.author someone
# @tool.argument1 { \"type\": \"text\", \"placeholder\": \"Query\", \"percentEncoded\": true }
echo hi
";
        let parsed = crate::parse_script_header(imported_src, "community.sh", true).unwrap();
        assert!(parsed.findings.is_empty(), "{:?}", parsed.findings);
        let h = parsed.header.unwrap();
        assert_eq!(h.title, "External Community Script");
        assert_eq!(h.package_name.as_deref(), Some("Dev Utilities"));
        assert_eq!(h.arguments.len(), 1);
        assert!(h.arguments[0].percent_encoded);
    }
}
