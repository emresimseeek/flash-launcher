//! File URI decoding and multi-folder workspace key encoding.

use std::fmt::Write as _;

use percent_encoding::percent_decode_str;

use super::limits::MAX_MULTI_FOLDERS;

/// Leading prefix for multi-folder Zed workspace stable ids. Never begins an absolute OS path,
/// keeping single-path and multi-folder keys disjoint.
pub const MULTI_FOLDER_PREFIX: &str = "folders/";

/// Decodes a `file://` URI into an OS path string.
///
/// Rejects non-`file` schemes, non-local authorities (anything other than empty or `localhost`),
/// and decoded bytes that are not valid UTF-8. On Windows, `file:///c%3A/Users/x` decodes to
/// `C:\Users\x` with an upper-cased drive letter.
#[must_use]
pub fn decode_file_uri(uri: &str) -> Option<String> {
    decode_file_uri_for_os(uri, cfg!(windows))
}

/// Decodes a `file://` URI using explicit OS path rules (tested on both platforms).
#[must_use]
pub fn decode_file_uri_for_os(uri: &str, is_windows: bool) -> Option<String> {
    let rest = uri.strip_prefix("file://")?;
    let path_part = if let Some(after_slash) = rest.strip_prefix('/') {
        format!("/{after_slash}")
    } else {
        let after_localhost = rest
            .strip_prefix("localhost/")
            .or_else(|| rest.strip_prefix("LOCALHOST/"))?;
        format!("/{after_localhost}")
    };

    let decoded = percent_decode_str(&path_part).decode_utf8().ok()?;
    let decoded = decoded.as_ref();

    if is_windows {
        let stripped = decoded.strip_prefix('/').unwrap_or(decoded);
        let bytes = stripped.as_bytes();
        if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
            let mut out = String::with_capacity(stripped.len());
            out.push(char::from(bytes[0].to_ascii_uppercase()));
            out.push(':');
            for ch in stripped[2..].chars() {
                if ch == '/' {
                    out.push('\\');
                } else {
                    out.push(ch);
                }
            }
            return Some(out);
        }
        return None;
    }

    if decoded.starts_with('/') {
        Some(decoded.to_owned())
    } else {
        None
    }
}

/// Percent-encodes one folder path for a multi-folder workspace key: keeps ASCII letters, digits,
/// `-._~`, and `/`, encoding every other byte (including `,` and `%`) as `%XX`.
fn encode_folder_segment(path: &str, out: &mut String) {
    for &byte in path.as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~' | b'/') {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
}

/// Encodes a multi-folder workspace's paths into the `folders/<enc>,<enc>,...` suffix.
#[must_use]
pub fn encode_multi_folder_suffix(paths: &[String]) -> Option<String> {
    if paths.len() < 2 || paths.len() > MAX_MULTI_FOLDERS {
        return None;
    }
    let mut out = String::from(MULTI_FOLDER_PREFIX);
    for (i, path) in paths.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        encode_folder_segment(path, &mut out);
    }
    Some(out)
}

/// Decodes a `folders/<enc>,<enc>,...` suffix back into its list of folder paths.
#[must_use]
pub fn decode_multi_folder_suffix(suffix: &str) -> Option<Vec<String>> {
    let body = suffix.strip_prefix(MULTI_FOLDER_PREFIX)?;
    if body.is_empty() {
        return None;
    }
    let mut out = Vec::new();
    for part in body.split(',') {
        if part.is_empty() || out.len() >= MAX_MULTI_FOLDERS {
            return None;
        }
        let decoded = percent_decode_str(part).decode_utf8().ok()?.into_owned();
        out.push(decoded);
    }
    if out.len() < 2 {
        return None;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::{decode_file_uri_for_os, decode_multi_folder_suffix, encode_multi_folder_suffix};

    #[test]
    fn file_uris_decode_per_os() {
        assert_eq!(
            decode_file_uri_for_os("file:///Users/dev/my%20app%231/%2520/caf%C3%A9", false),
            Some("/Users/dev/my app#1/%20/café".to_owned())
        );
        assert_eq!(
            decode_file_uri_for_os("file:///c%3A/Users/dev/my%20app", true),
            Some(r"C:\Users\dev\my app".to_owned())
        );
        assert_eq!(
            decode_file_uri_for_os("vscode-remote://ssh-remote+box/home/dev/proj", false),
            None
        );
        assert_eq!(decode_file_uri_for_os("file:///bad/%FF%FE", false), None);
    }

    #[test]
    fn a_multi_folder_key_round_trips() {
        let folders = vec![
            "/Users/dev/a,b".to_owned(),
            "/Users/dev/100% done".to_owned(),
            "/Users/dev/café".to_owned(),
        ];
        let encoded = encode_multi_folder_suffix(&folders).unwrap();
        assert!(encoded.starts_with("folders/"));
        let decoded = decode_multi_folder_suffix(&encoded).unwrap();
        assert_eq!(decoded, folders);
    }
}
