//! XML property-list reader built on `crate::xml::parse_plist`, supporting macOS Text
//! Replacements (`Text Substitutions.plist`) and Alfred collection `info.plist` files.

use super::csv::RawSnippet;
use crate::error::Error;
use crate::xml::{Element, parse_plist};

/// Decodes UTF-8 or UTF-16 (LE/BE with BOM) XML bytes to a UTF-8 `String`.
pub(crate) fn decode_xml_bytes(bytes: &[u8]) -> Result<String, Error> {
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return decode_utf16(rest, true);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return decode_utf16(rest, false);
    }
    let s = std::str::from_utf8(bytes).map_err(|_| Error::InvalidArgument {
        what: "import file not recognised",
    })?;
    Ok(s.to_owned())
}

fn decode_utf16(bytes: &[u8], little_endian: bool) -> Result<String, Error> {
    if !bytes.len().is_multiple_of(2) {
        return Err(Error::InvalidArgument {
            what: "import file not recognised",
        });
    }
    let units = bytes.as_chunks::<2>().0.iter().map(|pair| {
        if little_endian {
            u16::from_le_bytes([pair[0], pair[1]])
        } else {
            u16::from_be_bytes([pair[0], pair[1]])
        }
    });
    char::decode_utf16(units)
        .collect::<Result<String, _>>()
        .map_err(|_| Error::InvalidArgument {
            what: "import file not recognised",
        })
}

/// Parses a macOS Text Replacements XML property list (`array` of `dict`s with `phrase` and
/// `shortcut`) into raw snippets.
pub(crate) fn parse_text_replacements_plist(bytes: &[u8]) -> Result<Vec<RawSnippet>, Error> {
    let text = decode_xml_bytes(bytes)?;
    let root = parse_plist(&text).map_err(|_| Error::InvalidArgument {
        what: "import file not recognised",
    })?;
    if root.name != "plist" {
        return Err(Error::InvalidArgument {
            what: "import file not recognised",
        });
    }
    let array = root
        .children
        .iter()
        .find(|c| c.name == "array")
        .ok_or(Error::InvalidArgument {
            what: "import file not recognised",
        })?;
    let mut out = Vec::new();
    for item in &array.children {
        if item.name != "dict" {
            continue;
        }
        let pairs = dict_string_pairs(item);
        let shortcut = pairs
            .iter()
            .find(|(k, _)| k == "shortcut")
            .map_or("", |(_, v)| v.as_str());
        let phrase = pairs
            .iter()
            .find(|(k, _)| k == "phrase")
            .map_or("", |(_, v)| v.as_str());
        if shortcut.is_empty() && phrase.is_empty() {
            continue;
        }
        let keyword = if flash_search::check_keyword(shortcut).is_ok() {
            shortcut.to_owned()
        } else {
            String::new()
        };
        out.push(RawSnippet {
            name: shortcut.to_owned(),
            keyword,
            text: phrase.to_owned(),
            tags: Vec::new(),
            kept_placeholders: 0,
            options_ignored: 0,
        });
    }
    Ok(out)
}

/// Parses an Alfred collection `info.plist` for `(snippetkeywordprefix, snippetkeywordsuffix)`.
pub(crate) fn parse_alfred_info_plist(bytes: &[u8]) -> Result<(String, String), Error> {
    let text = decode_xml_bytes(bytes)?;
    let root = parse_plist(&text).map_err(|_| Error::InvalidArgument {
        what: "import file not recognised",
    })?;
    if root.name != "plist" {
        return Err(Error::InvalidArgument {
            what: "import file not recognised",
        });
    }
    let Some(dict) = root.children.iter().find(|c| c.name == "dict") else {
        return Ok((String::new(), String::new()));
    };
    let pairs = dict_string_pairs(dict);
    let prefix = pairs
        .iter()
        .find(|(k, _)| k == "snippetkeywordprefix")
        .map_or_else(String::new, |(_, v)| v.clone());
    let suffix = pairs
        .iter()
        .find(|(k, _)| k == "snippetkeywordsuffix")
        .map_or_else(String::new, |(_, v)| v.clone());
    Ok((prefix, suffix))
}

fn dict_string_pairs(dict: &Element) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i + 1 < dict.children.len() {
        if dict.children[i].name == "key" {
            let key = dict.children[i].text.clone();
            let val = &dict.children[i + 1];
            if val.name == "string" {
                out.push((key, val.text.clone()));
            }
            i += 2;
        } else {
            i += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{parse_alfred_info_plist, parse_text_replacements_plist};

    #[test]
    fn parses_text_replacements_and_utf16() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<array>
  <dict>
    <key>phrase</key><string>On my way!</string>
    <key>shortcut</key><string>omw</string>
  </dict>
  <dict>
    <key>phrase</key><string>Single char</string>
    <key>shortcut</key><string>x</string>
  </dict>
</array>
</plist>"#;
        let got = parse_text_replacements_plist(xml.as_bytes()).unwrap();
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].keyword, "omw");
        assert_eq!(got[0].text, "On my way!");
        assert_eq!(
            got[1].keyword, "",
            "1-char shortcut imports without keyword"
        );
        assert_eq!(got[1].name, "x");

        // UTF-16 LE with BOM
        let mut utf16 = vec![0xFF_u8, 0xFE];
        for u in xml.encode_utf16() {
            utf16.extend_from_slice(&u.to_le_bytes());
        }
        let got_u16 = parse_text_replacements_plist(&utf16).unwrap();
        assert_eq!(got_u16.len(), 2);
    }

    #[test]
    fn parses_alfred_info_plist() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>snippetkeywordprefix</key><string>!</string>
  <key>snippetkeywordsuffix</key><string>;</string>
</dict></plist>"#;
        assert_eq!(
            parse_alfred_info_plist(xml.as_bytes()).unwrap(),
            ("!".into(), ";".into())
        );
    }
}
