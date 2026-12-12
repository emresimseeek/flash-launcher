//! Turning one copy into a mirror entry and a queued row, on the
//! caller's thread with no lock held.

use std::path::Path;

use flash_search::fold;
use flash_store::ClipPut;

use super::files::SideFile;
use super::intelligence::{ClipHistorySettings, compute_auto_tags, is_formattable_json};
use super::mirror::{Entry, fold_key, icon_key_of, title_of};
use super::{
    ClipItem, ClipKind, ClipSettings, FORMAT_HTML, FORMAT_PNG, FORMAT_RTF, MAX_ID_BYTES, MAX_PATHS,
    MAX_PNG_BYTES, MAX_RICH_BYTES, MAX_TEXT_BYTES, image_path, rich_path,
};
use crate::error::Error;

/// The 8-byte PNG signature.
const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
// The IHDR chunk the PNG format puts right after the signature: its data length (always 13),
// its type, then the width and the height, each a big-endian u32.
const IHDR_LENGTH_AT: usize = PNG_SIGNATURE.len();
const IHDR_DATA_LENGTH: u32 = 13;
const IHDR_TYPE_AT: usize = IHDR_LENGTH_AT + 4;
const IHDR_WIDTH_AT: usize = IHDR_TYPE_AT + 4;
const IHDR_HEIGHT_AT: usize = IHDR_WIDTH_AT + 4;

/// URI schemes that carry a one-time-password seed: a kept copy would hand out the second factor.
const OTP_URI_SCHEMES: [&[u8]; 2] = [b"otpauth://", b"otpauth-migration://"];
/// RFC 7468 encapsulation boundary start; a private key's label ends in `PRIVATE KEY`
/// (`RSA`, `EC`, `DSA`, `OPENSSH`, `ENCRYPTED`, or none) or holds it (`PGP PRIVATE KEY BLOCK`).
const PEM_BEGIN: &[u8] = b"-----BEGIN ";
const PEM_PRIVATE_KEY: &[u8] = b"PRIVATE KEY";
/// Longest PEM label looked at: the real private key labels are under 30 bytes.
const MAX_PEM_LABEL_BYTES: usize = 64;

/// A copy that passed every check.
pub(crate) struct Prepared {
    pub(crate) put: ClipPut,
    pub(crate) files: Vec<SideFile>,
    pub(crate) entry: Entry,
    pub(crate) hash: [u8; 32],
}

/// What `prepare` decided.
pub(crate) enum Checked {
    /// Not kept, by a skip rule; only the kind and size may be logged.
    Skip { kind: ClipKind, bytes: usize },
    /// Kept.
    Keep(Box<Prepared>),
}

fn invalid(what: &'static str) -> Error {
    Error::InvalidArgument { what }
}

/// The pixel size in a PNG's IHDR chunk, which must follow the signature; `(0, 0)` when the header
/// is not a valid IHDR, so a bad header only costs the size in the title.
pub(crate) fn png_size(png: &[u8]) -> (u32, u32) {
    let field = |at: usize| {
        png.get(at..at + 4)
            .and_then(|b| b.try_into().ok())
            .map(u32::from_be_bytes)
    };
    let ihdr = png.starts_with(&PNG_SIGNATURE)
        && field(IHDR_LENGTH_AT) == Some(IHDR_DATA_LENGTH)
        && png.get(IHDR_TYPE_AT..IHDR_WIDTH_AT) == Some(b"IHDR".as_slice());
    match (ihdr, field(IHDR_WIDTH_AT), field(IHDR_HEIGHT_AT)) {
        (true, Some(w), Some(h)) if w > 0 && h > 0 => (w, h),
        _ => (0, 0),
    }
}

/// The identity of a copy: blake3 over a kind tag and the primary content. Rich
/// formats and the source app are not part of it, and file lists are sorted, so the same text
/// from two apps or the same files in another order are one item.
#[must_use]
pub fn hash_of(kind: ClipKind, text: &str, png: &[u8], paths: &[&str]) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new();
    hasher.update(&[kind as u8]);
    match kind {
        ClipKind::Text => {
            hasher.update(text.as_bytes());
        }
        ClipKind::Image => {
            hasher.update(png);
        }
        ClipKind::Files => {
            let mut sorted: Vec<&str> = paths.to_vec();
            sorted.sort_unstable_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
            for (i, path) in sorted.iter().enumerate() {
                if i > 0 {
                    hasher.update(b"\n");
                }
                hasher.update(path.as_bytes());
            }
        }
    }
    *hasher.finalize().as_bytes()
}

/// Text that is a secret by its shape, whatever app it came from: an OTP provisioning URI or a
/// PEM private key. Neither is kept, so neither reaches the history or its full-text index.
fn holds_secret(text: &str) -> bool {
    let bytes = text.as_bytes();
    OTP_URI_SCHEMES
        .iter()
        .any(|scheme| contains_ignore_ascii_case(bytes, scheme))
        || has_pem_private_key(bytes)
}

fn has_pem_private_key(bytes: &[u8]) -> bool {
    bytes
        .windows(PEM_BEGIN.len())
        .enumerate()
        .filter(|(_, window)| window.eq_ignore_ascii_case(PEM_BEGIN))
        .any(|(at, _)| {
            let rest = bytes.get(at + PEM_BEGIN.len()..).unwrap_or_default();
            let near = rest.get(..MAX_PEM_LABEL_BYTES).unwrap_or(rest);
            // The label ends at the closing dashes or, in a cut-off copy, at the line end.
            let end = near
                .iter()
                .position(|b| matches!(*b, b'-' | b'\n' | b'\r'))
                .unwrap_or(near.len());
            contains_ignore_ascii_case(near.get(..end).unwrap_or_default(), PEM_PRIVATE_KEY)
        })
}

// Byte windows instead of an uppercased copy: a text clip can be megabytes long.
fn contains_ignore_ascii_case(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window.eq_ignore_ascii_case(needle))
}

/// Every input rule that refuses the call, checked before any skip rule.
fn validate(item: &ClipItem<'_>) -> Result<(), Error> {
    let has_rich = !item.html.is_empty() || !item.rtf.is_empty();
    if has_rich && item.kind != ClipKind::Text {
        return Err(invalid("clip rich formats"));
    }
    if !item.png.is_empty() && item.kind != ClipKind::Image {
        return Err(invalid("clip png"));
    }
    if !item.paths.is_empty() && item.kind != ClipKind::Files {
        return Err(invalid("clip paths"));
    }
    if item.source_app.len() > MAX_ID_BYTES {
        return Err(invalid("clip source_app"));
    }
    match item.kind {
        ClipKind::Text => {}
        ClipKind::Image => {
            if !item.png.starts_with(&PNG_SIGNATURE) {
                return Err(invalid("clip png"));
            }
            if !item.text.is_empty() {
                return Err(invalid("clip text"));
            }
        }
        ClipKind::Files => {
            if item.paths.is_empty() || item.paths.len() > MAX_PATHS {
                return Err(invalid("clip paths"));
            }
            let bad = |p: &&str| p.is_empty() || p.len() > MAX_ID_BYTES || p.contains(['\n', '\0']);
            if item.paths.iter().any(bad) {
                return Err(invalid("clip paths"));
            }
            if !item.text.is_empty() {
                return Err(invalid("clip text"));
            }
        }
    }
    Ok(())
}

/// Validates, applies the skip rules, then hashes, folds and copies.
#[expect(
    clippy::too_many_lines,
    reason = "single linear capture pipeline validating, hashing, tagging, and building mirror entry"
)]
pub(crate) fn prepare(
    item: &ClipItem<'_>,
    settings: &ClipSettings,
    history_settings: &ClipHistorySettings,
    data_dir: &Path,
    image_text_wanted: bool,
) -> Result<Checked, Error> {
    validate(item)?;
    let skip = |bytes: usize| {
        Ok(Checked::Skip {
            kind: item.kind,
            bytes,
        })
    };
    match item.kind {
        ClipKind::Text if item.text.trim().is_empty() => return skip(item.text.len()),
        ClipKind::Text if item.text.len() > MAX_TEXT_BYTES => return skip(item.text.len()),
        ClipKind::Text if holds_secret(item.text) => return skip(item.text.len()),
        ClipKind::Image if item.png.len() > MAX_PNG_BYTES => return skip(item.png.len()),
        _ => {}
    }
    if settings.ignores(item.source_app) {
        let bytes = item.text.len() + item.png.len();
        return skip(bytes);
    }

    let hash = hash_of(item.kind, item.text, item.png, item.paths);
    let joined;
    let text: &str = match item.kind {
        ClipKind::Files => {
            joined = item.paths.join("\n");
            &joined
        }
        ClipKind::Text | ClipKind::Image => item.text,
    };
    let mut files = Vec::new();
    let mut formats = 0_u8;
    for (bytes, bit) in [(item.html, FORMAT_HTML), (item.rtf, FORMAT_RTF)] {
        // A rich format past the cap is dropped alone; the plain text stays.
        if !bytes.is_empty() && bytes.len() <= MAX_RICH_BYTES {
            formats |= bit;
            files.push(SideFile {
                path: rich_path(data_dir, &hash, bit),
                bytes: bytes.to_vec(),
                format: bit,
            });
        }
    }
    if item.kind == ClipKind::Image {
        files.push(SideFile {
            path: image_path(data_dir, &hash),
            bytes: item.png.to_vec(),
            format: FORMAT_PNG,
        });
    }

    let (key, word_starts) = fold_key(text);
    let (width, height) = if item.kind == ClipKind::Image {
        png_size(item.png)
    } else {
        (0, 0)
    };
    let mut title = String::new();
    let more = u64::try_from(item.paths.len().saturating_sub(1)).unwrap_or(u64::MAX);
    title_of(item.kind, text, more, (width, height), &mut title);
    let icon_key = icon_key_of(item.kind, &hash, item.source_app);
    let is_json = item.kind == ClipKind::Text && is_formattable_json(text);
    let tags = compute_auto_tags(item.kind, item.source_app, is_json, history_settings);
    let fts_body = (item.kind != ClipKind::Image).then(|| fold(text));
    let put = ClipPut {
        hash,
        kind: item.kind as u8,
        text: text.to_owned(),
        fts_body,
        formats,
        source_app: item.source_app.to_owned(),
        at_ms: 0,
        width,
        height,
        image_text_wanted: item.kind == ClipKind::Image && image_text_wanted,
        tags: tags.clone(),
    };
    let head_is_whole = text.chars().nth(super::KEY_CHARS).is_none();
    let can_save_as_snippet = item.kind == ClipKind::Text
        && !text.is_empty()
        && text.len() <= crate::plugins::snippets::MAX_TEXT_BYTES
        && !text
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'));
    let entry = Entry {
        hash,
        last_used_at: 0,
        key,
        word_starts,
        title,
        user_title: String::new(),
        icon_key,
        kind: item.kind,
        formats,
        text_bytes: u32::try_from(text.len()).unwrap_or(u32::MAX),
        can_save_as_snippet,
        pinned: false,
        head_is_whole,
        has_image_text: false,
        is_json,
        tags,
    };
    Ok(Checked::Keep(Box::new(Prepared {
        put,
        files,
        entry,
        hash,
    })))
}
