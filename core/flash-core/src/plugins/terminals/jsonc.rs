//! Minimal JSONC stripper for Windows Terminal's `settings.json`: removes `//` line comments,
//! `/* ... */` block comments, and trailing commas outside string literals.

/// Strips comments and trailing commas from JSONC text so `serde_json` can parse it.
///
/// Returns `Err(byte_offset)` when a `/*` block comment is not terminated before EOF.
pub fn strip(input: &str) -> Result<String, usize> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    let mut in_string = false;
    let mut escaped = false;

    while i < bytes.len() {
        let b = bytes[i];
        if in_string {
            out.push(b);
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        if b == b'"' {
            in_string = true;
            out.push(b);
            i += 1;
            continue;
        }
        if b == b'/' && i + 1 < bytes.len() {
            if bytes[i + 1] == b'/' {
                i += 2;
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            if bytes[i + 1] == b'*' {
                let start = i;
                i += 2;
                let mut closed = false;
                while i + 1 < bytes.len() {
                    if bytes[i] == b'*' && bytes[i + 1] == b'/' {
                        i += 2;
                        closed = true;
                        break;
                    }
                    if bytes[i] == b'\n' {
                        out.push(b'\n');
                    }
                    i += 1;
                }
                if !closed {
                    return Err(start);
                }
                continue;
            }
        }
        out.push(b);
        i += 1;
    }

    let stripped = remove_trailing_commas(&out);
    String::from_utf8(stripped).map_err(|e| e.utf8_error().valid_up_to())
}

fn remove_trailing_commas(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    let mut in_string = false;
    let mut escaped = false;

    while i < bytes.len() {
        let b = bytes[i];
        if in_string {
            out.push(b);
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        if b == b'"' {
            in_string = true;
            out.push(b);
            i += 1;
            continue;
        }
        if b == b',' {
            let mut j = i + 1;
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j < bytes.len() && matches!(bytes[j], b'}' | b']') {
                i += 1;
                continue;
            }
        }
        out.push(b);
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::strip;

    #[test]
    fn jsonc_strip_keeps_strings() {
        let input = r#"{"url": "http://x", "escaped": "a\"//b", "block": "/*not*/"}"#;
        let out = strip(input).unwrap();
        let val: serde_json::Value = serde_json::from_str(&out).unwrap();
        assert_eq!(val["url"], "http://x");
        assert_eq!(val["escaped"], r#"a"//b"#);
        assert_eq!(val["block"], "/*not*/");
    }

    #[test]
    fn jsonc_strip_removes_line_block_and_trailing_commas() {
        let input = r#"{
            // line comment
            "a": [1, 2, /* block */ ],
            "b": 3, // trailing
        } // eof comment"#;
        let out = strip(input).unwrap();
        let val: serde_json::Value = serde_json::from_str(&out).unwrap();
        assert_eq!(val["a"], serde_json::json!([1, 2]));
        assert_eq!(val["b"], 3);
    }

    #[test]
    fn an_unterminated_comment_is_an_error() {
        assert_eq!(strip(r#"{"a": 1} /* oops"#), Err(9));
    }
}
