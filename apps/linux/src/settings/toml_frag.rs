//! Minimal TOML value fragment encoding and decoding for `Core::setting_get` / `setting_set`.

use std::collections::BTreeMap;

/// Quotes a string as a TOML basic string fragment (`"..."`).
pub fn encode_string(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 2);
    out.push('"');
    for ch in raw.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => {
                out.push_str(&format!("\\u{:04X}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Decodes a TOML basic or literal string fragment.
pub fn decode_string(raw: &str) -> Option<String> {
    let s = raw.trim();
    if let Some(inner) = s.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')) {
        return Some(inner.to_owned());
    }
    let inner = s.strip_prefix('"')?.strip_suffix('"')?;
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next()? {
            '\\' => out.push('\\'),
            '"' => out.push('"'),
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            't' => out.push('\t'),
            'b' => out.push('\u{0008}'),
            'f' => out.push('\u{000C}'),
            'u' => {
                let hex: String = chars.by_ref().take(4).collect();
                let code = u32::from_str_radix(&hex, 16).ok()?;
                out.push(char::from_u32(code)?);
            }
            'U' => {
                let hex: String = chars.by_ref().take(8).collect();
                let code = u32::from_str_radix(&hex, 16).ok()?;
                out.push(char::from_u32(code)?);
            }
            _ => return None,
        }
    }
    Some(out)
}

pub fn decode_bool(raw: &str) -> Option<bool> {
    match raw.trim() {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

pub fn decode_int(raw: &str) -> Option<i64> {
    raw.trim().replace('_', "").parse::<i64>().ok()
}

/// Encodes a slice of strings as a TOML array fragment (`["a", "b"]`).
pub fn encode_string_list(items: &[String]) -> String {
    let mut out = String::from("[");
    for (idx, item) in items.iter().enumerate() {
        if idx > 0 {
            out.push_str(", ");
        }
        out.push_str(&encode_string(item));
    }
    out.push(']');
    out
}

/// Decodes a TOML string array fragment (`["a", "b"]`).
pub fn decode_string_list(raw: &str) -> Option<Vec<String>> {
    let s = raw.trim();
    let inner = s.strip_prefix('[')?.strip_suffix(']')?.trim();
    if inner.is_empty() {
        return Some(Vec::new());
    }
    let parts = split_top_level(inner, ',')?;
    let mut out = Vec::with_capacity(parts.len());
    for part in parts {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        out.push(decode_string(trimmed)?);
    }
    Some(out)
}

/// Encodes a string-to-string map as an inline TOML table (`{"k" = "v"}`).
pub fn encode_string_map(map: &BTreeMap<String, String>) -> String {
    let mut out = String::from("{");
    for (idx, (k, v)) in map.iter().enumerate() {
        if idx > 0 {
            out.push_str(", ");
        }
        out.push_str(&encode_string(k));
        out.push_str(" = ");
        out.push_str(&encode_string(v));
    }
    out.push('}');
    out
}

/// Decodes an inline TOML string-to-string table (`{k = "v"}` or `{"k" = "v"}`).
pub fn decode_string_map(raw: &str) -> Option<BTreeMap<String, String>> {
    let s = raw.trim();
    let inner = s.strip_prefix('{')?.strip_suffix('}')?.trim();
    if inner.is_empty() {
        return Some(BTreeMap::new());
    }
    let parts = split_top_level(inner, ',')?;
    let mut map = BTreeMap::new();
    for part in parts {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        let (k_raw, v_raw) = split_key_value(trimmed)?;
        let key = if k_raw.starts_with('"') || k_raw.starts_with('\'') {
            decode_string(k_raw)?
        } else {
            k_raw.to_owned()
        };
        let val = decode_string(v_raw)?;
        map.insert(key, val);
    }
    Some(map)
}

fn split_top_level(input: &str, sep: char) -> Option<Vec<&str>> {
    let mut out = Vec::new();
    let mut start = 0usize;
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for (idx, ch) in input.char_indices() {
        if let Some(q) = quote {
            if q == '"' && !escaped && ch == '\\' {
                escaped = true;
                continue;
            }
            if !escaped && ch == q {
                quote = None;
            }
            escaped = false;
            continue;
        }
        match ch {
            '"' | '\'' => quote = Some(ch),
            c if c == sep => {
                out.push(&input[start..idx]);
                start = idx + ch.len_utf8();
            }
            _ => {}
        }
    }
    if quote.is_some() {
        return None;
    }
    out.push(&input[start..]);
    Some(out)
}

fn split_key_value(entry: &str) -> Option<(&str, &str)> {
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for (idx, ch) in entry.char_indices() {
        if let Some(q) = quote {
            if q == '"' && !escaped && ch == '\\' {
                escaped = true;
                continue;
            }
            if !escaped && ch == q {
                quote = None;
            }
            escaped = false;
            continue;
        }
        match ch {
            '"' | '\'' => quote = Some(ch),
            '=' => {
                let key = entry[..idx].trim();
                let val = entry[idx + 1..].trim();
                return Some((key, val));
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_string_lists_and_maps_with_special_chars() {
        let items = vec![
            "~/Documents".to_owned(),
            "dir with \"quotes\"".to_owned(),
            "comma,here".to_owned(),
        ];
        let enc = encode_string_list(&items);
        assert_eq!(decode_string_list(&enc).unwrap(), items);

        let mut map = BTreeMap::new();
        map.insert("org.gnome.Terminal".to_owned(), "dev, shell".to_owned());
        map.insert("a=b".to_owned(), "c, \"d\"".to_owned());
        let enc_map = encode_string_map(&map);
        assert_eq!(decode_string_map(&enc_map).unwrap(), map);
    }
}
