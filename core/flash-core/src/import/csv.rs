//! RFC 4180 CSV parser and `TextExpander` CSV source mapper.

use crate::error::Error;

/// One parsed raw candidate snippet from a source reader.
#[derive(Debug, Clone)]
pub(crate) struct RawSnippet {
    pub(crate) name: String,
    pub(crate) keyword: String,
    pub(crate) text: String,
    pub(crate) tags: Vec<String>,
    pub(crate) kept_placeholders: u32,
    pub(crate) options_ignored: u32,
}

/// Parses RFC 4180 CSV bytes (UTF-8, optional UTF-8 BOM, CRLF or LF) into rows of fields.
pub(crate) fn parse_csv(bytes: &[u8]) -> Result<Vec<Vec<String>>, Error> {
    let text = std::str::from_utf8(bytes).map_err(|_| Error::InvalidArgument {
        what: "import file not recognised",
    })?;
    let src = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut chars = src.chars().peekable();
    let mut in_quotes = false;
    let mut at_field_start = true;

    while let Some(c) = chars.next() {
        if in_quotes {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(c);
            }
            continue;
        }
        match c {
            '"' if at_field_start => {
                in_quotes = true;
                at_field_start = false;
            }
            ',' => {
                row.push(std::mem::take(&mut field));
                at_field_start = true;
            }
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                row.push(std::mem::take(&mut field));
                if row.len() == 1 && row[0].is_empty() {
                    row.clear();
                } else {
                    rows.push(std::mem::take(&mut row));
                }
                at_field_start = true;
            }
            '\n' => {
                row.push(std::mem::take(&mut field));
                if row.len() == 1 && row[0].is_empty() {
                    row.clear();
                } else {
                    rows.push(std::mem::take(&mut row));
                }
                at_field_start = true;
            }
            other => {
                field.push(other);
                at_field_start = false;
            }
        }
    }
    if in_quotes {
        return Err(Error::InvalidArgument {
            what: "import file not recognised",
        });
    }
    if !at_field_start || !row.is_empty() {
        row.push(field);
        if !(row.len() == 1 && row[0].is_empty()) {
            rows.push(row);
        }
    }
    Ok(rows)
}

/// Maps `TextExpander` CSV rows (with optional header row in any column order, or headerless 2-3
/// columns in `abbreviation, snippet[, label]` order) into raw snippets.
pub(crate) fn parse_textexpander_csv(bytes: &[u8]) -> Result<Vec<RawSnippet>, Error> {
    let rows = parse_csv(bytes)?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let first = &rows[0];
    let (abbr_col, snip_col, label_col, start_row) = detect_columns(first)?;
    let mut out = Vec::with_capacity(rows.len().saturating_sub(start_row));
    for row in &rows[start_row..] {
        let keyword = row.get(abbr_col).map_or("", String::as_str).trim();
        let raw_text = row.get(snip_col).map_or("", String::as_str);
        let label = label_col
            .and_then(|c| row.get(c))
            .map_or("", String::as_str)
            .trim();
        let name = if label.is_empty() { keyword } else { label };
        let (text, kept_placeholders) = map_textexpander_macros(raw_text);
        out.push(RawSnippet {
            name: name.to_owned(),
            keyword: keyword.to_owned(),
            text,
            tags: Vec::new(),
            kept_placeholders,
            options_ignored: 0,
        });
    }
    Ok(out)
}

fn detect_columns(first: &[String]) -> Result<(usize, usize, Option<usize>, usize), Error> {
    let mut abbr = None;
    let mut snip = None;
    let mut label = None;
    let mut all_known = !first.is_empty();
    for (idx, cell) in first.iter().enumerate() {
        match cell.trim().to_ascii_lowercase().as_str() {
            "abbreviation" => abbr = Some(idx),
            "snippet" => snip = Some(idx),
            "label" => label = Some(idx),
            _ => all_known = false,
        }
    }
    if all_known && let (Some(a), Some(s)) = (abbr, snip) {
        return Ok((a, s, label, 1));
    }
    match first.len() {
        2 => Ok((0, 1, None, 0)),
        3 => Ok((0, 1, Some(2), 0)),
        _ => Err(Error::InvalidArgument {
            what: "import file not recognised",
        }),
    }
}

/// Translates `TextExpander` `%clipboard` -> `{clipboard}` and `%|` -> `{cursor}`, counting any
/// other `%...` macro left as text.
fn map_textexpander_macros(input: &str) -> (String, u32) {
    let mut out = String::with_capacity(input.len());
    let mut kept = 0_u32;
    let mut rest = input;
    while let Some(pos) = rest.find('%') {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + 1..];
        if let Some(tail) = after.strip_prefix("clipboard") {
            out.push_str("{clipboard}");
            rest = tail;
        } else if let Some(tail) = after.strip_prefix('|') {
            out.push_str("{cursor}");
            rest = tail;
        } else if let Some(tail) = after.strip_prefix('%') {
            out.push('%');
            rest = tail;
        } else if after
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || matches!(c, 'Y' | 'm' | 'd' | 'H' | 'M'))
        {
            kept = kept.saturating_add(1);
            out.push('%');
            rest = after;
        } else {
            out.push('%');
            rest = after;
        }
    }
    out.push_str(rest);
    (out, kept)
}

#[cfg(test)]
mod tests {
    use super::{parse_csv, parse_textexpander_csv};

    #[test]
    fn csv_handles_quotes_doubled_quotes_and_crlf() {
        let data = b"abbreviation,snippet,label\r\n;sig,\"Best,\r\n\"\"Ayse\"\"\",Signature\r\n";
        let rows = parse_csv(data).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1], vec![";sig", "Best,\r\n\"Ayse\"", "Signature"]);
    }

    #[test]
    fn textexpander_accepts_reordered_headers_and_headerless() {
        let headed = b"label,snippet,abbreviation\nGreeting,Hi %clipboard %| %Y,;hi\n";
        let got = parse_textexpander_csv(headed).unwrap();
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].name, "Greeting");
        assert_eq!(got[0].keyword, ";hi");
        assert_eq!(got[0].text, "Hi {clipboard} {cursor} %Y");
        assert_eq!(got[0].kept_placeholders, 1);

        let two_col = b";a,Alpha\n";
        let got2 = parse_textexpander_csv(two_col).unwrap();
        assert_eq!(got2[0].name, ";a");
        assert_eq!(got2[0].text, "Alpha");

        assert!(parse_textexpander_csv(b"only_one_col\n").is_err());
        assert!(parse_textexpander_csv(b"a,b,c,d\n").is_err());
    }
}
