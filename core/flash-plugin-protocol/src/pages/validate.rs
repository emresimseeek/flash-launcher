//! Page, field, and address validation for plugin protocol 1.3.

use std::collections::{BTreeMap, HashSet};

use crate::limits::{
    ATTACH_BYTES, ATTACHMENTS, DOC_IMAGES, FIELD_CHOICES, FORM_FIELDS, METADATA_ENTRIES,
    PAGE_ID_BYTES, PAGE_NEST_DEPTH, RECIPIENTS, TEXT_AREA_CHARS,
};
use crate::row::{Action, url_ok};

use super::{AttachmentEntry, Field, FieldChoice, HeaderEntry, MetadataEntry, Page, Recipient};

/// Why a page was refused whole.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageRefusal {
    /// Stable reason code (`"page/kind"`, `"page/field"`, or `"page/cap"`).
    pub code: &'static str,
    /// Specific field or property at fault, for the plugin's own developer log.
    pub detail: String,
}

impl PageRefusal {
    fn field(detail: impl Into<String>) -> Self {
        Self {
            code: "page/field",
            detail: detail.into(),
        }
    }

    fn cap(detail: impl Into<String>) -> Self {
        Self {
            code: "page/cap",
            detail: detail.into(),
        }
    }
}

/// Checks whether `address` is a valid plain ASCII email address:
/// local part 1-64 bytes without space, control chars or `"(),:;<>@[\]`,
/// one `@`, domain with at least two host labels, no trailing dot, at most 254 bytes total.
#[must_use]
pub fn valid_address(address: &str) -> bool {
    if address.is_empty() || address.len() > 254 || !address.is_ascii() {
        return false;
    }
    let Some((local, domain)) = address.split_once('@') else {
        return false;
    };
    if local.is_empty() || local.len() > 64 || domain.is_empty() || domain.contains('@') {
        return false;
    }
    if local.bytes().any(|b| {
        b <= 0x20
            || b == 0x7F
            || matches!(
                b,
                b'"' | b'(' | b')' | b',' | b':' | b';' | b'<' | b'>' | b'@' | b'[' | b'\\' | b']'
            )
    }) {
        return false;
    }
    if domain.ends_with('.') || domain.starts_with('.') {
        return false;
    }
    let mut labels = 0usize;
    for label in domain.split('.') {
        if label.is_empty() || label.len() > 63 {
            return false;
        }
        let bytes = label.as_bytes();
        if bytes[0] == b'-' || bytes[bytes.len() - 1] == b'-' {
            return false;
        }
        if !bytes
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || *b == b'-')
        {
            return false;
        }
        labels += 1;
    }
    labels >= 2
}

/// Checks whether a recipient display name is valid (at most 128 bytes, no control chars).
#[must_use]
pub fn valid_recipient_name(name: &str) -> bool {
    name.len() <= 128 && !name.chars().any(char::is_control)
}

/// Checks whether a save/attachment file name is valid (1-255 bytes, no path separators,
/// control characters, or leading dot when `forbid_leading_dot` is true).
#[must_use]
pub fn valid_file_name(name: &str, forbid_leading_dot: bool) -> bool {
    if name.is_empty() || name.len() > 255 {
        return false;
    }
    if forbid_leading_dot && name.starts_with('.') {
        return false;
    }
    !name
        .chars()
        .any(|c| c == '/' || c == '\\' || c.is_control())
}

fn valid_field_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
}

fn valid_page_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= PAGE_ID_BYTES && !id.chars().any(char::is_control)
}

/// Validates a whole page at inline nesting depth `depth` (0 for top-level `push`).
pub fn validate_page(page: &Page, depth: usize) -> Result<(), PageRefusal> {
    if depth >= PAGE_NEST_DEPTH {
        return Err(PageRefusal::cap("inline page nesting depth exceeded"));
    }
    if !valid_page_id(page.id()) {
        return Err(PageRefusal::field("id"));
    }
    if let Some(title) = page.title()
        && title.len() > 256
    {
        return Err(PageRefusal::cap("title"));
    }
    match page {
        Page::List { rows, actions, .. } => {
            validate_inline_actions(&actions.items, depth)?;
            for row in rows.items.iter().flatten() {
                validate_inline_actions(&row.actions.items, depth)?;
            }
            Ok(())
        }
        Page::Detail {
            actions, metadata, ..
        } => {
            validate_inline_actions(&actions.items, depth)?;
            validate_metadata(metadata)
        }
        Page::Reading {
            actions,
            headers,
            images,
            attachments,
            ..
        } => {
            validate_inline_actions(&actions.items, depth)?;
            validate_reading(headers, images, attachments)
        }
        Page::Form {
            actions,
            fields,
            submit_title,
            ..
        } => {
            validate_inline_actions(&actions.items, depth)?;
            validate_form(fields, submit_title.as_deref())
        }
    }
}

fn validate_inline_actions(
    actions: &[Result<Action, String>],
    depth: usize,
) -> Result<(), PageRefusal> {
    for action in actions.iter().flatten() {
        if let Action::Push { view, .. } = action {
            validate_page(view, depth + 1)?;
        }
    }
    Ok(())
}

fn validate_metadata(metadata: &[MetadataEntry]) -> Result<(), PageRefusal> {
    if metadata.len() > METADATA_ENTRIES {
        return Err(PageRefusal::cap("metadata"));
    }
    for entry in metadata {
        if entry.label.is_empty() || entry.label.len() > 64 {
            return Err(PageRefusal::field("metadata.label"));
        }
        if let Some(text) = &entry.text
            && text.len() > 1024
        {
            return Err(PageRefusal::cap("metadata.text"));
        }
        if let Some(url) = &entry.url
            && !url_ok(url)
        {
            return Err(PageRefusal::field("metadata.url"));
        }
    }
    Ok(())
}

fn validate_reading(
    headers: &[HeaderEntry],
    images: &BTreeMap<String, String>,
    attachments: &[AttachmentEntry],
) -> Result<(), PageRefusal> {
    if headers.len() > METADATA_ENTRIES {
        return Err(PageRefusal::cap("headers"));
    }
    for entry in headers {
        if entry.label.is_empty() || entry.label.len() > 64 {
            return Err(PageRefusal::field("headers.label"));
        }
        if entry.text.len() > 1024 {
            return Err(PageRefusal::cap("headers.text"));
        }
    }
    if images.len() > DOC_IMAGES {
        return Err(PageRefusal::cap("images"));
    }
    for cid in images.keys() {
        if cid.is_empty() || cid.len() > 256 {
            return Err(PageRefusal::field("images.cid"));
        }
    }
    if attachments.len() > METADATA_ENTRIES {
        return Err(PageRefusal::cap("attachments"));
    }
    for att in attachments {
        if !valid_file_name(&att.name, true) {
            return Err(PageRefusal::field("attachments.name"));
        }
        if att.path.is_empty() || att.path.len() > crate::limits::PATH_BYTES {
            return Err(PageRefusal::field("attachments.path"));
        }
    }
    Ok(())
}

fn validate_form(fields: &[Field], submit_title: Option<&str>) -> Result<(), PageRefusal> {
    if fields.is_empty() || fields.len() > FORM_FIELDS {
        return Err(PageRefusal::cap("fields"));
    }
    if let Some(title) = submit_title
        && (title.is_empty() || title.len() > 64)
    {
        return Err(PageRefusal::field("submitTitle"));
    }
    let mut seen = HashSet::with_capacity(fields.len());
    for field in fields {
        let id = field.id();
        if !valid_field_id(id) {
            return Err(PageRefusal::field(format!("{id}: invalid field id")));
        }
        if !seen.insert(id) {
            return Err(PageRefusal::field(format!("{id}: duplicate field id")));
        }
        validate_field(field)?;
    }
    Ok(())
}

fn validate_field(field: &Field) -> Result<(), PageRefusal> {
    match field {
        Field::Text {
            id,
            title,
            info,
            placeholder,
            max_chars,
            ..
        }
        | Field::Password {
            id,
            title,
            info,
            placeholder,
            max_chars,
            ..
        } => validate_text_field(
            id,
            title,
            info.as_deref(),
            placeholder.as_deref(),
            *max_chars,
            1024,
        ),
        Field::TextArea {
            id,
            title,
            info,
            placeholder,
            max_chars,
            ..
        } => validate_text_field(
            id,
            title,
            info.as_deref(),
            placeholder.as_deref(),
            *max_chars,
            TEXT_AREA_CHARS,
        ),
        Field::Number {
            id,
            title,
            info,
            placeholder,
            default,
            ..
        } => validate_number_field(id, title, info.as_deref(), placeholder.as_deref(), *default),
        Field::Toggle {
            id,
            title,
            info,
            label,
            ..
        } => {
            check_title_info(id, title, info.as_deref())?;
            check_opt_len(id, label.as_deref(), 128, "label")
        }
        Field::Date {
            id, title, info, ..
        } => check_title_info(id, title, info.as_deref()),
        Field::Description { id, text, info } => {
            if text.is_empty() || text.len() > 4096 {
                return Err(PageRefusal::cap(format!("{id}: text")));
            }
            check_opt_len(id, info.as_deref(), 512, "info")
        }
        other => validate_complex_field(other),
    }
}

fn validate_complex_field(field: &Field) -> Result<(), PageRefusal> {
    match field {
        Field::Choice {
            id,
            title,
            info,
            choices,
            default,
            ..
        } => validate_choice_field(id, title, info.as_deref(), choices, default.as_deref()),
        Field::Tags {
            id,
            title,
            info,
            choices,
            default,
            ..
        } => validate_tags_field(id, title, info.as_deref(), choices, default.as_deref()),
        Field::Recipients {
            id,
            title,
            info,
            default,
            max_count,
            ..
        } => validate_recipients_field(id, title, info.as_deref(), default.as_deref(), *max_count),
        Field::Attachments {
            id,
            title,
            info,
            max_count,
            max_bytes,
            ..
        } => validate_attachments_field(id, title, info.as_deref(), *max_count, *max_bytes),
        Field::FilePicker {
            id,
            title,
            info,
            can_choose_directories,
            can_choose_files,
            extensions,
            ..
        } => validate_file_picker_field(
            id,
            title,
            info.as_deref(),
            *can_choose_directories,
            *can_choose_files,
            extensions,
        ),
        Field::Text { .. }
        | Field::Password { .. }
        | Field::TextArea { .. }
        | Field::Number { .. }
        | Field::Toggle { .. }
        | Field::Date { .. }
        | Field::Description { .. } => Ok(()),
    }
}

fn validate_file_picker_field(
    id: &str,
    title: &str,
    info: Option<&str>,
    can_choose_directories: bool,
    can_choose_files: bool,
    extensions: &[String],
) -> Result<(), PageRefusal> {
    check_title_info(id, title, info)?;
    if !can_choose_directories && !can_choose_files {
        return Err(PageRefusal::field(format!(
            "{id}: filePicker must allow files or directories"
        )));
    }
    if extensions.len() > 16
        || extensions
            .iter()
            .any(|e| e.is_empty() || e.len() > 16 || !e.bytes().all(|b| b.is_ascii_alphanumeric()))
    {
        return Err(PageRefusal::field(format!("{id}: extensions")));
    }
    Ok(())
}

fn validate_text_field(
    id: &str,
    title: &str,
    info: Option<&str>,
    placeholder: Option<&str>,
    max_chars: Option<u32>,
    cap: usize,
) -> Result<(), PageRefusal> {
    check_title_info(id, title, info)?;
    check_opt_len(id, placeholder, 128, "placeholder")?;
    if let Some(max) = max_chars
        && (max == 0 || (max as usize) > cap)
    {
        return Err(PageRefusal::cap(format!("{id}: maxChars")));
    }
    Ok(())
}

fn validate_number_field(
    id: &str,
    title: &str,
    info: Option<&str>,
    placeholder: Option<&str>,
    default: Option<f64>,
) -> Result<(), PageRefusal> {
    check_title_info(id, title, info)?;
    check_opt_len(id, placeholder, 128, "placeholder")?;
    if let Some(n) = default
        && !n.is_finite()
    {
        return Err(PageRefusal::field(format!("{id}: default not finite")));
    }
    Ok(())
}

fn validate_choice_field(
    id: &str,
    title: &str,
    info: Option<&str>,
    choices: &[FieldChoice],
    default: Option<&str>,
) -> Result<(), PageRefusal> {
    check_title_info(id, title, info)?;
    let values = check_choices(id, choices)?;
    if let Some(def) = default
        && !values.contains(def)
    {
        return Err(PageRefusal::field(format!("{id}: default not in choices")));
    }
    Ok(())
}

fn validate_tags_field(
    id: &str,
    title: &str,
    info: Option<&str>,
    choices: &[FieldChoice],
    default: Option<&[String]>,
) -> Result<(), PageRefusal> {
    check_title_info(id, title, info)?;
    let values = check_choices(id, choices)?;
    if let Some(defs) = default {
        for def in defs {
            if !values.contains(def.as_str()) {
                return Err(PageRefusal::field(format!("{id}: default not in choices")));
            }
        }
    }
    Ok(())
}

fn validate_recipients_field(
    id: &str,
    title: &str,
    info: Option<&str>,
    default: Option<&[Recipient]>,
    max_count: Option<u32>,
) -> Result<(), PageRefusal> {
    check_title_info(id, title, info)?;
    if let Some(max) = max_count
        && (max == 0 || (max as usize) > RECIPIENTS)
    {
        return Err(PageRefusal::cap(format!("{id}: maxCount")));
    }
    if let Some(defs) = default {
        let cap = max_count.map_or(50, |v| v as usize);
        if defs.len() > cap {
            return Err(PageRefusal::cap(format!("{id}: default count")));
        }
        for r in defs {
            if !valid_address(&r.address) {
                return Err(PageRefusal::field(format!("{id}: invalid address")));
            }
            if let Some(name) = &r.name
                && !valid_recipient_name(name)
            {
                return Err(PageRefusal::field(format!("{id}: invalid name")));
            }
        }
    }
    Ok(())
}

fn validate_attachments_field(
    id: &str,
    title: &str,
    info: Option<&str>,
    max_count: Option<u32>,
    max_bytes: Option<u64>,
) -> Result<(), PageRefusal> {
    check_title_info(id, title, info)?;
    if let Some(max) = max_count
        && (max == 0 || (max as usize) > ATTACHMENTS)
    {
        return Err(PageRefusal::cap(format!("{id}: maxCount")));
    }
    if let Some(max) = max_bytes
        && (max == 0 || max > ATTACH_BYTES)
    {
        return Err(PageRefusal::cap(format!("{id}: maxBytes")));
    }
    Ok(())
}

fn check_title_info(id: &str, title: &str, info: Option<&str>) -> Result<(), PageRefusal> {
    if title.is_empty() || title.len() > 128 {
        return Err(PageRefusal::field(format!("{id}: title")));
    }
    check_opt_len(id, info, 512, "info")
}

fn check_opt_len(id: &str, text: Option<&str>, max: usize, name: &str) -> Result<(), PageRefusal> {
    if let Some(value) = text
        && value.len() > max
    {
        return Err(PageRefusal::cap(format!("{id}: {name}")));
    }
    Ok(())
}

fn check_choices<'a>(
    id: &str,
    choices: &'a [FieldChoice],
) -> Result<HashSet<&'a str>, PageRefusal> {
    if choices.is_empty() || choices.len() > FIELD_CHOICES {
        return Err(PageRefusal::cap(format!("{id}: choices")));
    }
    let mut values = HashSet::with_capacity(choices.len());
    for choice in choices {
        if choice.value.is_empty()
            || choice.value.len() > 128
            || choice.title.is_empty()
            || choice.title.len() > 128
        {
            return Err(PageRefusal::field(format!("{id}: choice")));
        }
        if !values.insert(choice.value.as_str()) {
            return Err(PageRefusal::field(format!("{id}: duplicate choice")));
        }
    }
    Ok(values)
}
