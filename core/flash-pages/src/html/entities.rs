//! HTML character reference decoder (named + numeric decimal/hex).
//!
//! NUL (`\0`) is stripped and invalid numeric code points map to U+FFFD.

/// Decodes HTML character references in `input`, returning clean UTF-8 without NULs.
#[must_use]
pub fn decode_entities(input: &str) -> String {
    if !input.contains('&') && !input.contains('\0') {
        return input.to_owned();
    }
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == 0 {
            i += 1;
            continue;
        }
        if bytes[i] == b'&'
            && let Some((decoded, consumed)) = parse_reference(&input[i..])
        {
            out.push_str(&decoded);
            i += consumed;
            continue;
        }
        let ch = input[i..].chars().next().unwrap_or('\u{FFFD}');
        if ch != '\0' {
            out.push(ch);
        }
        i += ch.len_utf8();
    }
    out
}

fn parse_reference(s: &str) -> Option<(String, usize)> {
    let rest = s.strip_prefix('&')?;
    if let Some(after_hash) = rest.strip_prefix('#') {
        return parse_numeric(after_hash);
    }
    let end = rest
        .bytes()
        .take(32)
        .position(|b| b == b';' || !b.is_ascii_alphanumeric())?;
    if rest.as_bytes()[end] != b';' {
        return None;
    }
    let name = &rest[..end];
    let value = lookup_named(name)?;
    Some((value.to_owned(), 1 + end + 1))
}

fn parse_numeric(after_hash: &str) -> Option<(String, usize)> {
    let (hex, digits_start, prefix_len) = if let Some(r) = after_hash.strip_prefix(['x', 'X']) {
        (true, r, 3)
    } else {
        (false, after_hash, 2)
    };
    let count = digits_start
        .bytes()
        .take_while(|b| {
            if hex {
                b.is_ascii_hexdigit()
            } else {
                b.is_ascii_digit()
            }
        })
        .count();
    if count == 0 {
        return None;
    }
    let has_semi = digits_start.as_bytes().get(count) == Some(&b';');
    let consumed = prefix_len + count + usize::from(has_semi);
    let digits = &digits_start[..count];
    let radix = if hex { 16 } else { 10 };
    let code = u32::from_str_radix(digits, radix).unwrap_or(0xFFFD);
    if code == 0 {
        return Some((String::new(), consumed));
    }
    let ch = char::from_u32(code).unwrap_or('\u{FFFD}');
    Some((ch.to_string(), consumed))
}

fn lookup_named(name: &str) -> Option<&'static str> {
    NAMED_ENTITIES
        .binary_search_by_key(&name, |(k, _)| *k)
        .ok()
        .map(|idx| NAMED_ENTITIES[idx].1)
}

/// Sorted static table of HTML named character references commonly encountered in emails and docs.
static NAMED_ENTITIES: &[(&str, &str)] = &[
    ("AElig", "\u{00C6}"),
    ("AMP", "&"),
    ("Aacute", "\u{00C1}"),
    ("Acirc", "\u{00C2}"),
    ("Agrave", "\u{00C0}"),
    ("Aring", "\u{00C5}"),
    ("Atilde", "\u{00C3}"),
    ("Auml", "\u{00C4}"),
    ("Ccedil", "\u{00C7}"),
    ("Eacute", "\u{00C9}"),
    ("Ecirc", "\u{00CA}"),
    ("Egrave", "\u{00C8}"),
    ("Euml", "\u{00CB}"),
    ("GT", ">"),
    ("Iacute", "\u{00CD}"),
    ("Icirc", "\u{00CE}"),
    ("Igrave", "\u{00CC}"),
    ("Iuml", "\u{00CF}"),
    ("LT", "<"),
    ("Ntilde", "\u{00D1}"),
    ("Oacute", "\u{00D3}"),
    ("Ocirc", "\u{00D4}"),
    ("Ograve", "\u{00D2}"),
    ("Oslash", "\u{00D8}"),
    ("Otilde", "\u{00D5}"),
    ("Ouml", "\u{00D6}"),
    ("QUOT", "\""),
    ("Uacute", "\u{00DA}"),
    ("Ucirc", "\u{00DB}"),
    ("Ugrave", "\u{00D9}"),
    ("Uuml", "\u{00DC}"),
    ("aacute", "\u{00E1}"),
    ("acirc", "\u{00E2}"),
    ("aelig", "\u{00E6}"),
    ("agrave", "\u{00E0}"),
    ("amp", "&"),
    ("apos", "'"),
    ("aring", "\u{00E5}"),
    ("atilde", "\u{00E3}"),
    ("auml", "\u{00E4}"),
    ("bull", "\u{2022}"),
    ("ccedil", "\u{00E7}"),
    ("cent", "\u{00A2}"),
    ("copy", "\u{00A9}"),
    ("deg", "\u{00B0}"),
    ("divide", "\u{00F7}"),
    ("eacute", "\u{00E9}"),
    ("ecirc", "\u{00EA}"),
    ("egrave", "\u{00E8}"),
    ("emsp", " "),
    ("ensp", " "),
    ("euml", "\u{00EB}"),
    ("euro", "\u{20AC}"),
    ("frac12", "\u{00BD}"),
    ("frac14", "\u{00BC}"),
    ("frac34", "\u{00BE}"),
    ("gt", ">"),
    ("hellip", "\u{2026}"),
    ("iacute", "\u{00ED}"),
    ("icirc", "\u{00EE}"),
    ("igrave", "\u{00EC}"),
    ("iuml", "\u{00EF}"),
    ("laquo", "\u{00AB}"),
    ("larr", "\u{2190}"),
    ("ldquo", "\u{201C}"),
    ("lsquo", "\u{2018}"),
    ("lt", "<"),
    ("mdash", "\u{2014}"),
    ("middot", "\u{00B7}"),
    ("minus", "\u{2212}"),
    ("nbsp", " "),
    ("ndash", "\u{2013}"),
    ("ntilde", "\u{00F1}"),
    ("oacute", "\u{00F3}"),
    ("ocirc", "\u{00F4}"),
    ("ograve", "\u{00F2}"),
    ("oslash", "\u{00F8}"),
    ("otilde", "\u{00F5}"),
    ("ouml", "\u{00F6}"),
    ("para", "\u{00B6}"),
    ("plusmn", "\u{00B1}"),
    ("pound", "\u{00A3}"),
    ("quot", "\""),
    ("raquo", "\u{00BB}"),
    ("rarr", "\u{2192}"),
    ("rdquo", "\u{201D}"),
    ("reg", "\u{00AE}"),
    ("rsquo", "\u{2019}"),
    ("sect", "\u{00A7}"),
    ("shy", ""),
    ("szlig", "\u{00DF}"),
    ("thinsp", " "),
    ("times", "\u{00D7}"),
    ("trade", "\u{2122}"),
    ("uacute", "\u{00FA}"),
    ("ucirc", "\u{00FB}"),
    ("ugrave", "\u{00F9}"),
    ("uuml", "\u{00FC}"),
    ("yen", "\u{00A5}"),
    ("zwj", ""),
    ("zwnj", ""),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_table_is_sorted() {
        for pair in NAMED_ENTITIES.windows(2) {
            assert!(
                pair[0].0 < pair[1].0,
                "out of order: {} >= {}",
                pair[0].0,
                pair[1].0
            );
        }
    }
}
