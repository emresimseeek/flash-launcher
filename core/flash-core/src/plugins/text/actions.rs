#![expect(
    clippy::unnecessary_wraps,
    reason = "action table functions return Result so future format-validating actions can fail cleanly"
)]
//! Const action table for the text plugin.

use super::counts::TextCounts;
use super::devtools::{
    apply_base64_decode, apply_base64_encode, apply_json_format, apply_json_minify,
    apply_jwt_decode, apply_md5, apply_sha1, apply_sha256, apply_sha384, apply_sha512,
    apply_url_decode, apply_url_encode, prev_base64_decode, prev_base64_encode, prev_json_format,
    prev_json_minify, prev_jwt_decode, prev_md5, prev_sha1, prev_sha256, prev_sha384, prev_sha512,
    prev_url_decode, prev_url_encode,
};
use super::sort::{sort_lines, sort_preview};
use super::transforms::{
    IdentStyle, ident_case, ident_preview, lower, lower_preview, lower_turkish,
    lower_turkish_preview, sentence_case, sentence_preview, title_case, title_preview, trim_lines,
    trim_lines_preview, trim_whitespace, trim_whitespace_preview, upper, upper_preview,
    upper_turkish, upper_turkish_preview,
};

/// Whether an entry transforms the text, only copies its derived result, or reports a count.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TextActionKind {
    /// Transforms the input text (Primary pastes/replaces, Alternate copies).
    Transform,
    /// Copies a derived output (Primary and Alternate both copy, never replacing the selection).
    CopyOnly(CopyOnlyAction),
    /// Reports a count (Primary and Alternate both copy the digits).
    Count(CountField),
    /// Displays the input text as a QR code (Primary and Alternate both answer `ShowQrCode`).
    ViewQr,
}

/// Which copy-only action label a derived row shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CopyOnlyAction {
    Jwt,
    Hash,
}

/// Which count field a count row reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CountField {
    Chars,
    CharsNoSpace,
    Words,
    Lines,
}

impl CountField {
    pub(crate) fn value(self, counts: TextCounts) -> usize {
        match self {
            CountField::Chars => counts.chars,
            CountField::CharsNoSpace => counts.chars_no_space,
            CountField::Words => counts.words,
            CountField::Lines => counts.lines,
        }
    }

    pub(crate) fn title(self, count: usize) -> String {
        let (singular, plural) = match self {
            CountField::Chars => ("Character", "Characters"),
            CountField::CharsNoSpace => ("Character Without Spaces", "Characters Without Spaces"),
            CountField::Words => ("Word", "Words"),
            CountField::Lines => ("Line", "Lines"),
        };
        let unit = if count == 1 { singular } else { plural };
        format!("{count} {unit}")
    }
}

/// Context passed to a text action function.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct TextFlags {
    /// Core clock timestamp in Unix milliseconds, used for JWT expiry labels.
    pub(crate) now_ms: i64,
}

/// Failure from applying a text action (reserved for future format-checking actions).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TextError;

/// One entry in the text plugin's action table.
pub(crate) struct ActionEntry {
    /// Stable id within the `text` plugin (`text:<id>`).
    pub(crate) id: &'static str,
    /// Display title (for count rows, the label used for search matching; actual row title carries
    /// the formatted number).
    pub(crate) title: &'static str,
    /// Alternative search names.
    pub(crate) alt_names: &'static [&'static str],
    /// Row icon key.
    pub(crate) icon_key: &'static str,
    /// Transform, copy-only, or count.
    pub(crate) kind: TextActionKind,
    /// Included only when the input has the Turkish flag.
    pub(crate) turkish_only: bool,
    /// Included only when `dev_tools` is enabled on the core.
    pub(crate) dev_tools_only: bool,
    /// Computes the full result on activation.
    pub(crate) apply: fn(&str, TextFlags) -> Result<String, TextError>,
    /// Computes the bounded one-line preview when building rows; `Err` omits the row.
    pub(crate) preview: fn(&str, TextFlags) -> Result<String, TextError>,
}

fn apply_upper(text: &str, _: TextFlags) -> Result<String, TextError> {
    Ok(upper(text))
}
fn prev_upper(text: &str, _: TextFlags) -> Result<String, TextError> {
    Ok(upper_preview(text))
}

fn apply_lower(text: &str, _: TextFlags) -> Result<String, TextError> {
    Ok(lower(text))
}
fn prev_lower(text: &str, _: TextFlags) -> Result<String, TextError> {
    Ok(lower_preview(text))
}

fn apply_title(text: &str, _: TextFlags) -> Result<String, TextError> {
    Ok(title_case(text, false))
}
fn prev_title(text: &str, _: TextFlags) -> Result<String, TextError> {
    Ok(title_preview(text, false))
}

fn apply_sentence(text: &str, _: TextFlags) -> Result<String, TextError> {
    Ok(sentence_case(text, false))
}
fn prev_sentence(text: &str, _: TextFlags) -> Result<String, TextError> {
    Ok(sentence_preview(text, false))
}

fn apply_camel(text: &str, _: TextFlags) -> Result<String, TextError> {
    Ok(ident_case(text, IdentStyle::Camel))
}
fn prev_camel(text: &str, _: TextFlags) -> Result<String, TextError> {
    Ok(ident_preview(text, IdentStyle::Camel))
}

fn apply_pascal(text: &str, _: TextFlags) -> Result<String, TextError> {
    Ok(ident_case(text, IdentStyle::Pascal))
}
fn prev_pascal(text: &str, _: TextFlags) -> Result<String, TextError> {
    Ok(ident_preview(text, IdentStyle::Pascal))
}

fn apply_snake(text: &str, _: TextFlags) -> Result<String, TextError> {
    Ok(ident_case(text, IdentStyle::Snake))
}
fn prev_snake(text: &str, _: TextFlags) -> Result<String, TextError> {
    Ok(ident_preview(text, IdentStyle::Snake))
}

fn apply_kebab(text: &str, _: TextFlags) -> Result<String, TextError> {
    Ok(ident_case(text, IdentStyle::Kebab))
}
fn prev_kebab(text: &str, _: TextFlags) -> Result<String, TextError> {
    Ok(ident_preview(text, IdentStyle::Kebab))
}

fn apply_constant(text: &str, _: TextFlags) -> Result<String, TextError> {
    Ok(ident_case(text, IdentStyle::Constant))
}
fn prev_constant(text: &str, _: TextFlags) -> Result<String, TextError> {
    Ok(ident_preview(text, IdentStyle::Constant))
}

fn apply_upper_tr(text: &str, _: TextFlags) -> Result<String, TextError> {
    Ok(upper_turkish(text))
}
fn prev_upper_tr(text: &str, _: TextFlags) -> Result<String, TextError> {
    Ok(upper_turkish_preview(text))
}

fn apply_lower_tr(text: &str, _: TextFlags) -> Result<String, TextError> {
    Ok(lower_turkish(text))
}
fn prev_lower_tr(text: &str, _: TextFlags) -> Result<String, TextError> {
    Ok(lower_turkish_preview(text))
}

fn apply_title_tr(text: &str, _: TextFlags) -> Result<String, TextError> {
    Ok(title_case(text, true))
}
fn prev_title_tr(text: &str, _: TextFlags) -> Result<String, TextError> {
    Ok(title_preview(text, true))
}

fn apply_sentence_tr(text: &str, _: TextFlags) -> Result<String, TextError> {
    Ok(sentence_case(text, true))
}
fn prev_sentence_tr(text: &str, _: TextFlags) -> Result<String, TextError> {
    Ok(sentence_preview(text, true))
}

fn apply_trim(text: &str, _: TextFlags) -> Result<String, TextError> {
    Ok(trim_whitespace(text))
}
fn prev_trim(text: &str, _: TextFlags) -> Result<String, TextError> {
    Ok(trim_whitespace_preview(text))
}

fn apply_trim_lines(text: &str, _: TextFlags) -> Result<String, TextError> {
    Ok(trim_lines(text))
}
fn prev_trim_lines(text: &str, _: TextFlags) -> Result<String, TextError> {
    Ok(trim_lines_preview(text))
}

fn apply_sort(text: &str, _: TextFlags) -> Result<String, TextError> {
    Ok(sort_lines(text, false))
}
fn prev_sort(text: &str, _: TextFlags) -> Result<String, TextError> {
    Ok(sort_preview(text, false))
}

fn apply_sort_desc(text: &str, _: TextFlags) -> Result<String, TextError> {
    Ok(sort_lines(text, true))
}
fn prev_sort_desc(text: &str, _: TextFlags) -> Result<String, TextError> {
    Ok(sort_preview(text, true))
}

fn apply_count_chars(text: &str, _: TextFlags) -> Result<String, TextError> {
    Ok(super::counts::count_all(text).chars.to_string())
}
fn apply_count_chars_no_space(text: &str, _: TextFlags) -> Result<String, TextError> {
    Ok(super::counts::count_all(text).chars_no_space.to_string())
}
fn apply_count_words(text: &str, _: TextFlags) -> Result<String, TextError> {
    Ok(super::counts::count_all(text).words.to_string())
}
fn apply_count_lines(text: &str, _: TextFlags) -> Result<String, TextError> {
    Ok(super::counts::count_all(text).lines.to_string())
}
fn prev_count_empty(_: &str, _: TextFlags) -> Result<String, TextError> {
    Ok(String::new())
}

/// The complete text action table in display order: transforms first, counts last.
pub(crate) const ACTIONS: &[ActionEntry] = &[
    ActionEntry {
        id: "upper",
        title: "UPPER CASE",
        alt_names: &["Uppercase", "Caps", "Change Case"],
        icon_key: "text.case",
        kind: TextActionKind::Transform,
        turkish_only: false,
        dev_tools_only: false,
        apply: apply_upper,
        preview: prev_upper,
    },
    ActionEntry {
        id: "lower",
        title: "lower case",
        alt_names: &["Lowercase", "Change Case"],
        icon_key: "text.case",
        kind: TextActionKind::Transform,
        turkish_only: false,
        dev_tools_only: false,
        apply: apply_lower,
        preview: prev_lower,
    },
    ActionEntry {
        id: "title",
        title: "Title Case",
        alt_names: &["Capitalize Words", "Change Case"],
        icon_key: "text.case",
        kind: TextActionKind::Transform,
        turkish_only: false,
        dev_tools_only: false,
        apply: apply_title,
        preview: prev_title,
    },
    ActionEntry {
        id: "sentence",
        title: "Sentence case",
        alt_names: &["Change Case"],
        icon_key: "text.case",
        kind: TextActionKind::Transform,
        turkish_only: false,
        dev_tools_only: false,
        apply: apply_sentence,
        preview: prev_sentence,
    },
    ActionEntry {
        id: "camel",
        title: "camelCase",
        alt_names: &["Camel Case"],
        icon_key: "text.case",
        kind: TextActionKind::Transform,
        turkish_only: false,
        dev_tools_only: false,
        apply: apply_camel,
        preview: prev_camel,
    },
    ActionEntry {
        id: "pascal",
        title: "PascalCase",
        alt_names: &["Pascal Case"],
        icon_key: "text.case",
        kind: TextActionKind::Transform,
        turkish_only: false,
        dev_tools_only: false,
        apply: apply_pascal,
        preview: prev_pascal,
    },
    ActionEntry {
        id: "snake",
        title: "snake_case",
        alt_names: &["Snake Case"],
        icon_key: "text.case",
        kind: TextActionKind::Transform,
        turkish_only: false,
        dev_tools_only: false,
        apply: apply_snake,
        preview: prev_snake,
    },
    ActionEntry {
        id: "kebab",
        title: "kebab-case",
        alt_names: &["Kebab Case", "Dash Case"],
        icon_key: "text.case",
        kind: TextActionKind::Transform,
        turkish_only: false,
        dev_tools_only: false,
        apply: apply_kebab,
        preview: prev_kebab,
    },
    ActionEntry {
        id: "constant",
        title: "CONSTANT_CASE",
        alt_names: &["Constant Case", "Screaming Snake Case"],
        icon_key: "text.case",
        kind: TextActionKind::Transform,
        turkish_only: false,
        dev_tools_only: false,
        apply: apply_constant,
        preview: prev_constant,
    },
    ActionEntry {
        id: "upper_tr",
        title: "UPPER CASE (Turkish)",
        alt_names: &["Turkish", "Türkçe"],
        icon_key: "text.case",
        kind: TextActionKind::Transform,
        turkish_only: true,
        dev_tools_only: false,
        apply: apply_upper_tr,
        preview: prev_upper_tr,
    },
    ActionEntry {
        id: "lower_tr",
        title: "lower case (Turkish)",
        alt_names: &["Turkish", "Türkçe"],
        icon_key: "text.case",
        kind: TextActionKind::Transform,
        turkish_only: true,
        dev_tools_only: false,
        apply: apply_lower_tr,
        preview: prev_lower_tr,
    },
    ActionEntry {
        id: "title_tr",
        title: "Title Case (Turkish)",
        alt_names: &["Turkish", "Türkçe"],
        icon_key: "text.case",
        kind: TextActionKind::Transform,
        turkish_only: true,
        dev_tools_only: false,
        apply: apply_title_tr,
        preview: prev_title_tr,
    },
    ActionEntry {
        id: "sentence_tr",
        title: "Sentence case (Turkish)",
        alt_names: &["Turkish", "Türkçe"],
        icon_key: "text.case",
        kind: TextActionKind::Transform,
        turkish_only: true,
        dev_tools_only: false,
        apply: apply_sentence_tr,
        preview: prev_sentence_tr,
    },
    ActionEntry {
        id: "trim",
        title: "Trim Whitespace",
        alt_names: &["Trim"],
        icon_key: "text.trim",
        kind: TextActionKind::Transform,
        turkish_only: false,
        dev_tools_only: false,
        apply: apply_trim,
        preview: prev_trim,
    },
    ActionEntry {
        id: "trim_lines",
        title: "Trim Lines",
        alt_names: &["Trim"],
        icon_key: "text.trim",
        kind: TextActionKind::Transform,
        turkish_only: false,
        dev_tools_only: false,
        apply: apply_trim_lines,
        preview: prev_trim_lines,
    },
    ActionEntry {
        id: "sort",
        title: "Sort Lines",
        alt_names: &["Sort"],
        icon_key: "text.sort",
        kind: TextActionKind::Transform,
        turkish_only: false,
        dev_tools_only: false,
        apply: apply_sort,
        preview: prev_sort,
    },
    ActionEntry {
        id: "sort_desc",
        title: "Sort Lines Descending",
        alt_names: &["Sort", "Reverse Sort"],
        icon_key: "text.sort",
        kind: TextActionKind::Transform,
        turkish_only: false,
        dev_tools_only: false,
        apply: apply_sort_desc,
        preview: prev_sort_desc,
    },
    ActionEntry {
        id: "json_format",
        title: "Format JSON",
        alt_names: &["JSON", "Pretty Print", "Beautify JSON"],
        icon_key: "text.json",
        kind: TextActionKind::Transform,
        turkish_only: false,
        dev_tools_only: true,
        apply: apply_json_format,
        preview: prev_json_format,
    },
    ActionEntry {
        id: "json_minify",
        title: "Minify JSON",
        alt_names: &["JSON", "Compact JSON"],
        icon_key: "text.json",
        kind: TextActionKind::Transform,
        turkish_only: false,
        dev_tools_only: true,
        apply: apply_json_minify,
        preview: prev_json_minify,
    },
    ActionEntry {
        id: "base64_encode",
        title: "Encode Base64",
        alt_names: &["Base64"],
        icon_key: "text.base64",
        kind: TextActionKind::Transform,
        turkish_only: false,
        dev_tools_only: true,
        apply: apply_base64_encode,
        preview: prev_base64_encode,
    },
    ActionEntry {
        id: "base64_decode",
        title: "Decode Base64",
        alt_names: &["Base64"],
        icon_key: "text.base64",
        kind: TextActionKind::Transform,
        turkish_only: false,
        dev_tools_only: true,
        apply: apply_base64_decode,
        preview: prev_base64_decode,
    },
    ActionEntry {
        id: "url_encode",
        title: "URL Encode",
        alt_names: &["Percent Encode", "Escape URL"],
        icon_key: "text.url",
        kind: TextActionKind::Transform,
        turkish_only: false,
        dev_tools_only: true,
        apply: apply_url_encode,
        preview: prev_url_encode,
    },
    ActionEntry {
        id: "url_decode",
        title: "URL Decode",
        alt_names: &["Percent Decode", "Unescape URL"],
        icon_key: "text.url",
        kind: TextActionKind::Transform,
        turkish_only: false,
        dev_tools_only: true,
        apply: apply_url_decode,
        preview: prev_url_decode,
    },
    ActionEntry {
        id: "jwt_decode",
        title: "Decode JWT",
        alt_names: &["JWT", "Token"],
        icon_key: "text.jwt",
        kind: TextActionKind::CopyOnly(CopyOnlyAction::Jwt),
        turkish_only: false,
        dev_tools_only: true,
        apply: apply_jwt_decode,
        preview: prev_jwt_decode,
    },
    ActionEntry {
        id: "md5",
        title: "MD5 Hash",
        alt_names: &["Hash", "Checksum", "Digest"],
        icon_key: "text.hash",
        kind: TextActionKind::CopyOnly(CopyOnlyAction::Hash),
        turkish_only: false,
        dev_tools_only: true,
        apply: apply_md5,
        preview: prev_md5,
    },
    ActionEntry {
        id: "sha1",
        title: "SHA-1 Hash",
        alt_names: &["Hash", "Checksum", "Digest"],
        icon_key: "text.hash",
        kind: TextActionKind::CopyOnly(CopyOnlyAction::Hash),
        turkish_only: false,
        dev_tools_only: true,
        apply: apply_sha1,
        preview: prev_sha1,
    },
    ActionEntry {
        id: "sha256",
        title: "SHA-256 Hash",
        alt_names: &["Hash", "Checksum", "Digest"],
        icon_key: "text.hash",
        kind: TextActionKind::CopyOnly(CopyOnlyAction::Hash),
        turkish_only: false,
        dev_tools_only: true,
        apply: apply_sha256,
        preview: prev_sha256,
    },
    ActionEntry {
        id: "sha384",
        title: "SHA-384 Hash",
        alt_names: &["Hash", "Checksum", "Digest"],
        icon_key: "text.hash",
        kind: TextActionKind::CopyOnly(CopyOnlyAction::Hash),
        turkish_only: false,
        dev_tools_only: true,
        apply: apply_sha384,
        preview: prev_sha384,
    },
    ActionEntry {
        id: "sha512",
        title: "SHA-512 Hash",
        alt_names: &["Hash", "Checksum", "Digest"],
        icon_key: "text.hash",
        kind: TextActionKind::CopyOnly(CopyOnlyAction::Hash),
        turkish_only: false,
        dev_tools_only: true,
        apply: apply_sha512,
        preview: prev_sha512,
    },
    ActionEntry {
        id: "chars",
        title: "Characters",
        alt_names: &["Character Count", "Count", "Length"],
        icon_key: "text.count",
        kind: TextActionKind::Count(CountField::Chars),
        turkish_only: false,
        dev_tools_only: false,
        apply: apply_count_chars,
        preview: prev_count_empty,
    },
    ActionEntry {
        id: "chars_no_space",
        title: "Characters Without Spaces",
        alt_names: &["Character Count", "Count"],
        icon_key: "text.count",
        kind: TextActionKind::Count(CountField::CharsNoSpace),
        turkish_only: false,
        dev_tools_only: false,
        apply: apply_count_chars_no_space,
        preview: prev_count_empty,
    },
    ActionEntry {
        id: "words",
        title: "Words",
        alt_names: &["Word Count", "Count"],
        icon_key: "text.count",
        kind: TextActionKind::Count(CountField::Words),
        turkish_only: false,
        dev_tools_only: false,
        apply: apply_count_words,
        preview: prev_count_empty,
    },
    ActionEntry {
        id: "lines",
        title: "Lines",
        alt_names: &["Line Count", "Count"],
        icon_key: "text.count",
        kind: TextActionKind::Count(CountField::Lines),
        turkish_only: false,
        dev_tools_only: false,
        apply: apply_count_lines,
        preview: prev_count_empty,
    },
    ActionEntry {
        id: "qr_code",
        title: "Show as QR Code",
        alt_names: &["QR Code", "QR"],
        icon_key: "text.qr_code",
        kind: TextActionKind::ViewQr,
        turkish_only: false,
        dev_tools_only: false,
        apply: apply_qr_code,
        preview: prev_qr_code,
    },
];

fn apply_qr_code(text: &str, _: TextFlags) -> Result<String, TextError> {
    if text.len() > crate::qr::tables::MAX_QR_BYTES {
        return Err(TextError);
    }
    Ok(text.to_owned())
}

fn prev_qr_code(text: &str, _: TextFlags) -> Result<String, TextError> {
    if text.len() > crate::qr::tables::MAX_QR_BYTES {
        return Err(TextError);
    }
    Ok(String::new())
}

/// Looks up an action entry by its stable id.
pub(crate) fn find_action(id: &str) -> Option<&'static ActionEntry> {
    ACTIONS.iter().find(|entry| entry.id == id)
}
