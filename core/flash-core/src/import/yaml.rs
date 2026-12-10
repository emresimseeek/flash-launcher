//! Small YAML 1.2 subset reader for Espanso match files (`matches:` with `trigger`/`triggers`,
//! `replace`, `label`, `word`, `propagate_case`, literal `|` and folded `>` blocks, flow sequences).
//!
//! Unsupported YAML forms (anchors, aliases, tags, flow mappings, multi-document streams) skip
//! only the affected match item and increment the ignored count; nesting deeper than
//! [`MAX_YAML_DEPTH`] is refused.

use super::csv::RawSnippet;
use crate::error::Error;

/// Maximum indentation/nesting depth accepted in a YAML match file.
pub const MAX_YAML_DEPTH: usize = 32;

/// Outcome of parsing one Espanso YAML match file.
#[derive(Debug, Default)]
pub(crate) struct EspansoParsed {
    pub(crate) snippets: Vec<RawSnippet>,
    pub(crate) skipped_items: u32,
}

/// Parses one Espanso YAML match file (`matches:` top-level sequence).
pub(crate) fn parse_espanso_yaml(bytes: &[u8]) -> Result<EspansoParsed, Error> {
    let text = std::str::from_utf8(bytes).map_err(|_| Error::InvalidArgument {
        what: "import file not recognised",
    })?;
    let src = text.strip_prefix('\u{feff}').unwrap_or(text);
    let lines: Vec<&str> = src.lines().collect();

    // Check nesting depth by counting distinct indentation levels (cap at MAX_YAML_DEPTH).
    check_depth(&lines)?;

    let mut out = EspansoParsed::default();
    let mut i = 0;
    let mut found_matches = false;
    while i < lines.len() {
        let trimmed = strip_comment(lines[i]).trim();
        if trimmed.is_empty() || trimmed == "---" {
            i += 1;
            continue;
        }
        if trimmed == "..." {
            break;
        }
        if trimmed == "matches:" && leading_spaces(lines[i]) == 0 {
            found_matches = true;
            i += 1;
            i = parse_matches_sequence(&lines, i, &mut out);
            continue;
        }
        i += 1;
    }
    if !found_matches {
        return Err(Error::InvalidArgument {
            what: "import file not recognised",
        });
    }
    Ok(out)
}

fn check_depth(lines: &[&str]) -> Result<(), Error> {
    let mut stack: Vec<usize> = Vec::new();
    for line in lines {
        let stripped = strip_comment(line);
        if stripped.trim().is_empty() {
            continue;
        }
        let indent = leading_spaces(line);
        while stack.last().is_some_and(|&top| top > indent) {
            stack.pop();
        }
        if stack.last() != Some(&indent) {
            stack.push(indent);
            if stack.len() > MAX_YAML_DEPTH {
                return Err(Error::InvalidArgument {
                    what: "import yaml nesting too deep",
                });
            }
        }
    }
    Ok(())
}

fn parse_matches_sequence(lines: &[&str], mut i: usize, out: &mut EspansoParsed) -> usize {
    let mut item_indent: Option<usize> = None;
    while i < lines.len() {
        let raw = lines[i];
        let trimmed = strip_comment(raw).trim();
        if trimmed.is_empty() {
            i += 1;
            continue;
        }
        if trimmed == "---" || trimmed == "..." {
            break;
        }
        let indent = leading_spaces(raw);
        if indent == 0 && !trimmed.starts_with('-') {
            break;
        }
        if let Some(rest) = trimmed.strip_prefix('-')
            && (rest.is_empty() || rest.starts_with(' '))
        {
            let expected = *item_indent.get_or_insert(indent);
            if indent != expected {
                i += 1;
                continue;
            }
            let (next_i, item) = parse_match_item(lines, i, expected);
            i = next_i;
            apply_match_item(item, out);
        } else {
            i += 1;
        }
    }
    i
}

#[derive(Default)]
struct MatchItem {
    triggers: Vec<String>,
    replace: Option<String>,
    label: Option<String>,
    options_ignored: u32,
    unsupported: bool,
}

fn parse_match_item(lines: &[&str], start: usize, item_indent: usize) -> (usize, MatchItem) {
    let mut item = MatchItem::default();
    let first_after_dash = strip_comment(lines[start])[item_indent + 1..].trim_start();
    let mut i = start + 1;
    if !first_after_dash.is_empty() {
        if has_unsupported_token(first_after_dash) {
            item.unsupported = true;
        } else {
            i = parse_kv(first_after_dash, lines, i, item_indent + 2, &mut item);
        }
    }
    while i < lines.len() {
        let raw = lines[i];
        let trimmed = strip_comment(raw).trim();
        if trimmed.is_empty() {
            i += 1;
            continue;
        }
        if trimmed == "---" || trimmed == "..." {
            break;
        }
        let indent = leading_spaces(raw);
        if indent <= item_indent {
            break;
        }
        if has_unsupported_token(trimmed) {
            item.unsupported = true;
            i += 1;
            continue;
        }
        i = parse_kv(trimmed, lines, i + 1, indent, &mut item);
    }
    (i, item)
}

fn parse_kv(
    kv: &str,
    lines: &[&str],
    next_i: usize,
    key_indent: usize,
    item: &mut MatchItem,
) -> usize {
    let Some((key, rest)) = kv.split_once(':') else {
        return next_i;
    };
    let key = key.trim();
    let val_str = rest.trim();
    match key {
        "form" | "image_path" | "html" | "markdown" => {
            item.unsupported = true;
            next_i
        }
        "word" | "propagate_case" => {
            if val_str == "true" {
                item.options_ignored = item.options_ignored.saturating_add(1);
            }
            next_i
        }
        "trigger" => {
            if let Some(s) = parse_scalar(val_str) {
                item.triggers.push(s);
            } else {
                item.unsupported = true;
            }
            next_i
        }
        "triggers" => {
            if val_str.starts_with('[') {
                if let Some(list) = parse_flow_seq(val_str) {
                    item.triggers.extend(list);
                } else {
                    item.unsupported = true;
                }
                next_i
            } else if val_str.is_empty() {
                parse_block_seq(
                    lines,
                    next_i,
                    key_indent,
                    &mut item.triggers,
                    &mut item.unsupported,
                )
            } else {
                item.unsupported = true;
                next_i
            }
        }
        "replace" => {
            if matches!(val_str, "|" | "|-" | "|+" | ">" | ">-" | ">+") {
                let (ni, block) = parse_block_scalar(lines, next_i, key_indent, val_str);
                item.replace = Some(block);
                ni
            } else if let Some(s) = parse_scalar(val_str) {
                item.replace = Some(s);
                next_i
            } else {
                item.unsupported = true;
                next_i
            }
        }
        "label" => {
            if let Some(s) = parse_scalar(val_str) {
                item.label = Some(s);
            }
            next_i
        }
        _ => next_i,
    }
}

fn apply_match_item(item: MatchItem, out: &mut EspansoParsed) {
    if item.unsupported || item.triggers.is_empty() {
        out.skipped_items = out.skipped_items.saturating_add(1);
        return;
    }
    let Some(raw_replace) = item.replace else {
        out.skipped_items = out.skipped_items.saturating_add(1);
        return;
    };
    let (mapped, kept_placeholders) = map_espanso_replace(&raw_replace);
    for trigger in item.triggers {
        let name = item.label.clone().unwrap_or_else(|| trigger.clone());
        out.snippets.push(RawSnippet {
            name,
            keyword: trigger,
            text: mapped.clone(),
            tags: Vec::new(),
            kept_placeholders,
            options_ignored: item.options_ignored,
        });
    }
}

fn map_espanso_replace(input: &str) -> (String, u32) {
    let text = input.replace("$|$", "{cursor}");
    let mut kept = 0_u32;
    let mut rest = text.as_str();
    while let Some(pos) = rest.find("{{") {
        let after = &rest[pos + 2..];
        if let Some(close) = after.find("}}") {
            kept = kept.saturating_add(1);
            rest = &after[close + 2..];
        } else {
            break;
        }
    }
    (text, kept)
}

fn parse_block_seq(
    lines: &[&str],
    mut i: usize,
    parent_indent: usize,
    out: &mut Vec<String>,
    unsupported: &mut bool,
) -> usize {
    while i < lines.len() {
        let raw = lines[i];
        let trimmed = strip_comment(raw).trim();
        if trimmed.is_empty() {
            i += 1;
            continue;
        }
        let indent = leading_spaces(raw);
        if indent <= parent_indent {
            break;
        }
        if let Some(rest) = trimmed.strip_prefix('-')
            && (rest.is_empty() || rest.starts_with(' '))
        {
            if let Some(s) = parse_scalar(rest.trim()) {
                out.push(s);
            } else {
                *unsupported = true;
            }
            i += 1;
        } else {
            break;
        }
    }
    i
}

fn parse_block_scalar(
    lines: &[&str],
    mut i: usize,
    parent_indent: usize,
    header: &str,
) -> (usize, String) {
    let folded = header.starts_with('>');
    let strip = header.ends_with('-');
    let keep = header.ends_with('+');
    let mut content_indent: Option<usize> = None;
    let mut collected: Vec<String> = Vec::new();
    while i < lines.len() {
        let raw = lines[i];
        if raw.trim().is_empty() {
            collected.push(String::new());
            i += 1;
            continue;
        }
        let indent = leading_spaces(raw);
        if indent <= parent_indent {
            break;
        }
        let ci = *content_indent.get_or_insert(indent);
        if indent < ci {
            break;
        }
        collected.push(raw[ci..].to_owned());
        i += 1;
    }
    let mut trailing_empty = 0;
    while collected.last().is_some_and(String::is_empty) {
        collected.pop();
        trailing_empty += 1;
    }
    let mut out = if folded {
        fold_block_lines(&collected)
    } else {
        collected.join("\n")
    };
    if !strip && !collected.is_empty() {
        out.push('\n');
    }
    if keep {
        for _ in 0..trailing_empty {
            out.push('\n');
        }
    }
    (i, out)
}

fn fold_block_lines(lines: &[String]) -> String {
    let mut out = String::new();
    for (idx, line) in lines.iter().enumerate() {
        if idx > 0 {
            if line.is_empty() || lines[idx - 1].is_empty() {
                out.push('\n');
            } else {
                out.push(' ');
            }
        }
        out.push_str(line);
    }
    out
}

fn parse_flow_seq(s: &str) -> Option<Vec<String>> {
    let inner = s.strip_prefix('[')?.strip_suffix(']')?;
    let mut items = Vec::new();
    let mut current = String::new();
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    for c in inner.chars() {
        if escaped {
            current.push(c);
            escaped = false;
            continue;
        }
        if in_double && c == '\\' {
            current.push(c);
            escaped = true;
            continue;
        }
        if c == '\'' && !in_double {
            in_single = !in_single;
            current.push(c);
        } else if c == '"' && !in_single {
            in_double = !in_double;
            current.push(c);
        } else if c == ',' && !in_single && !in_double {
            let trimmed = current.trim();
            if !trimmed.is_empty() {
                items.push(parse_scalar(trimmed)?);
            }
            current.clear();
        } else {
            current.push(c);
        }
    }
    let trimmed = current.trim();
    if !trimmed.is_empty() {
        items.push(parse_scalar(trimmed)?);
    }
    Some(items)
}

fn parse_scalar(s: &str) -> Option<String> {
    if s.is_empty() {
        return Some(String::new());
    }
    if has_unsupported_token(s) {
        return None;
    }
    if let Some(inner) = s.strip_prefix('"').and_then(|v| v.strip_suffix('"')) {
        return unescape_double_quoted(inner);
    }
    if let Some(inner) = s.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')) {
        return Some(inner.replace("''", "'"));
    }
    Some(s.to_owned())
}

fn unescape_double_quoted(s: &str) -> Option<String> {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next()? {
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            't' => out.push('\t'),
            '\\' => out.push('\\'),
            '"' => out.push('"'),
            '/' => out.push('/'),
            other => {
                out.push('\\');
                out.push(other);
            }
        }
    }
    Some(out)
}

fn has_unsupported_token(s: &str) -> bool {
    let t = s.trim();
    t.starts_with('&') || t.starts_with('*') || t.starts_with('!') || t.starts_with('{')
}

fn leading_spaces(line: &str) -> usize {
    line.bytes().take_while(|&b| b == b' ').count()
}

fn strip_comment(line: &str) -> &str {
    let mut in_single = false;
    let mut in_double = false;
    let mut prev_space = true;
    for (i, c) in line.char_indices() {
        if c == '\'' && !in_double {
            in_single = !in_single;
        } else if c == '"' && !in_single {
            in_double = !in_double;
        } else if c == '#' && !in_single && !in_double && prev_space {
            return &line[..i];
        }
        prev_space = c.is_whitespace();
    }
    line
}

#[cfg(test)]
mod tests {
    use super::parse_espanso_yaml;

    #[test]
    fn parses_espanso_triggers_blocks_and_skips_unsupported() {
        let yaml = b"matches:
  - trigger: \":hi\"
    replace: \"Hello $|$ {{name}}\"
    word: true
  - triggers: [\":a\", \":b\"]
    label: Multi
    replace: |-
      line 1
      line 2
  - trigger: \":img\"
    image_path: /tmp/a.png
";
        let got = parse_espanso_yaml(yaml).unwrap();
        assert_eq!(got.skipped_items, 1);
        assert_eq!(got.snippets.len(), 3);
        assert_eq!(got.snippets[0].keyword, ":hi");
        assert_eq!(got.snippets[0].text, "Hello {cursor} {{name}}");
        assert_eq!(got.snippets[0].kept_placeholders, 1);
        assert_eq!(got.snippets[0].options_ignored, 1);
        assert_eq!(got.snippets[1].name, "Multi");
        assert_eq!(got.snippets[1].text, "line 1\nline 2");
        assert_eq!(got.snippets[2].keyword, ":b");
    }

    #[test]
    fn refuses_deep_yaml_nesting() {
        let mut yaml = String::from("matches:\n");
        for depth in 1..=35 {
            yaml.push_str(&"  ".repeat(depth));
            yaml.push_str("a: 1\n");
        }
        assert!(parse_espanso_yaml(yaml.as_bytes()).is_err());
    }
}
