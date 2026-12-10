//! Error-tolerant HTML tokenizer for reading pages.

use crate::html::entities::decode_entities;

/// One token produced by [`tokenize`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Token {
    /// Character data (entities already decoded).
    Text(String),
    /// Opening tag with lowercased name, lowercased attribute names, and decoded attribute values.
    StartTag {
        /// Lowercased tag name.
        name: String,
        /// Attribute `(name, value)` pairs.
        attrs: Vec<(String, String)>,
        /// True when the tag ended with `/>`.
        self_closing: bool,
    },
    /// Closing tag with lowercased name.
    EndTag(String),
}

/// Elements whose contents are raw text (not parsed as nested tags) until the matching end tag.
fn is_rawtext_tag(name: &str) -> bool {
    matches!(
        name,
        "script"
            | "style"
            | "title"
            | "textarea"
            | "xmp"
            | "iframe"
            | "noembed"
            | "noframes"
            | "plaintext"
            | "noscript"
    )
}

/// Tokenizes an HTML string into a stream of [`Token`]s without ever panicking or failing.
#[must_use]
pub fn tokenize(input: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut i = 0;

    while i < len {
        if bytes[i] == b'<' {
            if let Some(next) = parse_markup(input, bytes, i, &mut out) {
                i = next;
                continue;
            }
            // Bare `<` treated as text.
            push_text(&mut out, "<");
            i += 1;
            continue;
        }
        let start = i;
        while i < len && bytes[i] != b'<' {
            i += 1;
        }
        push_text(&mut out, &decode_entities(&input[start..i]));
    }
    out
}

fn push_text(out: &mut Vec<Token>, text: &str) {
    if text.is_empty() {
        return;
    }
    if let Some(Token::Text(prev)) = out.last_mut() {
        prev.push_str(text);
    } else {
        out.push(Token::Text(text.to_owned()));
    }
}

fn parse_markup(input: &str, bytes: &[u8], start: usize, out: &mut Vec<Token>) -> Option<usize> {
    let len = bytes.len();
    let i = start + 1;
    if i >= len {
        return None;
    }
    // Comment or doctype / declaration.
    if bytes[i] == b'!' {
        if input[i..].starts_with("!--") {
            let body = &input[i + 3..];
            return Some(body.find("-->").map_or(len, |pos| i + 3 + pos + 3));
        }
        let body = &input[i..];
        return Some(body.find('>').map_or(len, |pos| i + pos + 1));
    }
    // Processing instruction / bogus comment `<?...>`
    if bytes[i] == b'?' {
        let body = &input[i..];
        return Some(body.find('>').map_or(len, |pos| i + pos + 1));
    }
    // End tag `</name ...>`
    if bytes[i] == b'/' {
        let name_start = i + 1;
        if name_start >= len || !bytes[name_start].is_ascii_alphabetic() {
            let body = &input[i..];
            return Some(body.find('>').map_or(len, |pos| i + pos + 1));
        }
        let mut j = name_start;
        while j < len && is_tag_name_byte(bytes[j]) {
            j += 1;
        }
        let name = input[name_start..j].to_ascii_lowercase();
        while j < len && bytes[j] != b'>' {
            j += 1;
        }
        let end = if j < len { j + 1 } else { len };
        out.push(Token::EndTag(name));
        return Some(end);
    }
    // Start tag `<name ...>`
    if !bytes[i].is_ascii_alphabetic() {
        return None;
    }
    let mut j = i;
    while j < len && is_tag_name_byte(bytes[j]) {
        j += 1;
    }
    let name = input[i..j].to_ascii_lowercase();
    let (attrs, self_closing, next) = parse_attributes(input, bytes, j);
    let raw = is_rawtext_tag(&name) && !self_closing;
    out.push(Token::StartTag {
        name: name.clone(),
        attrs,
        self_closing,
    });
    if raw {
        return Some(skip_rawtext(input, next, &name, out));
    }
    Some(next)
}

fn is_tag_name_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b':' | b'_')
}

fn parse_attributes(
    input: &str,
    bytes: &[u8],
    mut j: usize,
) -> (Vec<(String, String)>, bool, usize) {
    let len = bytes.len();
    let mut attrs = Vec::new();
    let mut self_closing = false;

    while j < len {
        while j < len && bytes[j].is_ascii_whitespace() {
            j += 1;
        }
        if j >= len {
            break;
        }
        if bytes[j] == b'>' {
            j += 1;
            break;
        }
        if bytes[j] == b'/' {
            j += 1;
            if j < len && bytes[j] == b'>' {
                self_closing = true;
                j += 1;
                break;
            }
            continue;
        }
        let attr_start = j;
        while j < len && !bytes[j].is_ascii_whitespace() && !matches!(bytes[j], b'=' | b'>' | b'/')
        {
            j += 1;
        }
        if j == attr_start {
            j += 1;
            continue;
        }
        let attr_name = input[attr_start..j].to_ascii_lowercase();
        while j < len && bytes[j].is_ascii_whitespace() {
            j += 1;
        }
        let mut attr_val = String::new();
        if j < len && bytes[j] == b'=' {
            j += 1;
            while j < len && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j < len && (bytes[j] == b'"' || bytes[j] == b'\'') {
                let quote = bytes[j];
                j += 1;
                let val_start = j;
                while j < len && bytes[j] != quote {
                    j += 1;
                }
                attr_val = decode_entities(&input[val_start..j]);
                if j < len {
                    j += 1;
                }
            } else {
                let val_start = j;
                while j < len && !bytes[j].is_ascii_whitespace() && bytes[j] != b'>' {
                    j += 1;
                }
                attr_val = decode_entities(&input[val_start..j]);
            }
        }
        if attrs.len() < 64 {
            attrs.push((attr_name, attr_val));
        }
    }
    (attrs, self_closing, j)
}

fn skip_rawtext(input: &str, start: usize, tag_name: &str, out: &mut Vec<Token>) -> usize {
    if tag_name == "plaintext" {
        return input.len();
    }
    let bytes = &input.as_bytes()[start..];
    let needle = format!("</{tag_name}");
    let needle_bytes = needle.as_bytes();
    let mut pos = 0;
    while pos + needle_bytes.len() <= bytes.len() {
        if bytes[pos..pos + needle_bytes.len()].eq_ignore_ascii_case(needle_bytes) {
            let after = pos + needle_bytes.len();
            let valid_boundary = bytes
                .get(after)
                .is_none_or(|b| b.is_ascii_whitespace() || *b == b'>' || *b == b'/');
            if valid_boundary {
                let close_end = bytes[after..]
                    .iter()
                    .position(|b| *b == b'>')
                    .map_or(bytes.len(), |gt| after + gt + 1);
                out.push(Token::EndTag(tag_name.to_owned()));
                return start + close_end;
            }
        }
        pos += 1;
    }
    input.len()
}
