//! Form compilation, default normalisation, and value validation.

use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use flash_plugin_protocol::limits::{ATTACH_BYTES, ATTACHMENTS, RECIPIENTS, TEXT_AREA_CHARS};
use flash_plugin_protocol::pages::{
    Field, FieldChoice, FormValues, Recipient, valid_address, valid_recipient_name,
};
use serde_json::{Map, Value};

/// ABI field kind numbers (match `FlashFieldKind`).
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FieldKind {
    /// Single-line text.
    Text = 1,
    /// Multi-line text area.
    TextArea = 2,
    /// Finite number.
    Number = 3,
    /// Boolean toggle.
    Toggle = 4,
    /// Single-choice selector.
    Choice = 5,
    /// Multi-choice tags.
    Tags = 6,
    /// Date or date-time picker.
    Date = 7,
    /// Email recipients.
    Recipients = 8,
    /// User-picked file attachments.
    Attachments = 9,
    /// Plain description text (not submitted).
    Description = 10,
    /// Masked secret input (never logged or saved in form drafts; `api >= 1.12`).
    Password = 11,
    /// File or directory picker (`api >= 1.12`).
    FilePicker = 12,
}

/// Field flag: value is required.
pub const FIELD_FLAG_REQUIRED: u32 = 1;
/// Field flag: date includes time of day.
pub const FIELD_FLAG_WITH_TIME: u32 = 2;
/// Field flag: recipients field supports `suggest`.
pub const FIELD_FLAG_SUGGEST: u32 = 4;
/// Field flag: toggle default on, or option selected by default.
pub const FIELD_FLAG_DEFAULT_ON: u32 = 8;
/// Field flag: `FilePicker` allows selecting multiple items.
pub const FIELD_FLAG_ALLOW_MULTIPLE: u32 = 16;
/// Field flag: `FilePicker` allows choosing directories.
pub const FIELD_FLAG_CHOOSE_DIRS: u32 = 32;
/// Field flag: `FilePicker` allows choosing files.
pub const FIELD_FLAG_CHOOSE_FILES: u32 = 64;

/// One compiled choice option.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompiledOption {
    /// Wire value.
    pub value: String,
    /// Display title.
    pub title: String,
    /// Selected by default.
    pub default_selected: bool,
}

/// One compiled form field ready to emit as `FlashFormRecord`s.
#[derive(Debug, Clone, PartialEq)]
pub struct CompiledField {
    /// 0-based index in the form.
    pub field_no: u32,
    /// Field kind.
    pub kind: FieldKind,
    /// Unique field id.
    pub id: String,
    /// Field title (or description text).
    pub title: String,
    /// `FIELD_FLAG_*` bitmask.
    pub flags: u32,
    /// `maxChars`, `maxCount`, or `maxBytes` (clamped to `u32::MAX` for ABI `limit`), else 0.
    pub limit: u32,
    /// Full 64-bit byte cap for `Attachments`.
    pub max_bytes: u64,
    /// Normalised default encoded in `FlashFormValue` wire text format.
    pub default_value: String,
    /// `placeholder\ninfo` (or `label\ninfo` for Toggle).
    pub hint: String,
    /// Options for `Choice` / `Tags`.
    pub options: Vec<CompiledOption>,
}

/// One compiled form page.
#[derive(Debug, Clone, PartialEq)]
pub struct CompiledForm {
    /// Form title.
    pub title: String,
    /// Submit button label.
    pub submit_title: String,
    /// Compiled fields in display order.
    pub fields: Vec<CompiledField>,
    /// Approximate memory footprint in bytes.
    pub approx_bytes: usize,
}

/// One validation error for a form field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldError {
    /// Field index (`0xFFFF_FFFF` for a form-level error).
    pub field_no: u32,
    /// Human-readable message in core words.
    pub message: String,
}

/// Sentinel `field_no` for form-level errors.
pub const NO_FIELD: u32 = 0xFFFF_FFFF;

/// Validated submission ready for attachment opening and `submit` dispatch.
#[derive(Debug, Clone, PartialEq)]
pub struct ValidatedSubmit {
    /// JSON values for non-attachment, non-description fields.
    pub values: FormValues,
    /// Attachment field id -> list of absolute file paths to open on the prep thread.
    pub attachment_paths: Vec<(u32, String, u64, Vec<String>)>,
}

/// Compiles protocol [`Field`] definitions into a [`CompiledForm`].
#[must_use]
pub fn compile_form(title: &str, submit_title: Option<&str>, fields: &[Field]) -> CompiledForm {
    let mut compiled = Vec::with_capacity(fields.len());
    for (idx, field) in fields.iter().enumerate() {
        let field_no = u32::try_from(idx).unwrap_or(u32::MAX);
        compiled.push(compile_field(field_no, field));
    }
    let approx_bytes = title.len()
        + submit_title.map_or(6, str::len)
        + compiled
            .iter()
            .map(|f| {
                64 + f.id.len()
                    + f.title.len()
                    + f.default_value.len()
                    + f.hint.len()
                    + f.options
                        .iter()
                        .map(|o| 16 + o.value.len() + o.title.len())
                        .sum::<usize>()
            })
            .sum::<usize>();
    CompiledForm {
        title: title.to_owned(),
        submit_title: submit_title.unwrap_or("Submit").to_owned(),
        fields: compiled,
        approx_bytes,
    }
}

fn join_hint(first: Option<&str>, info: Option<&str>) -> String {
    match (first, info) {
        (None, None) => String::new(),
        (Some(a), None) => a.to_owned(),
        (None, Some(b)) => format!("\n{b}"),
        (Some(a), Some(b)) => format!("{a}\n{b}"),
    }
}

fn compile_options(choices: &[FieldChoice], defaults: &[String]) -> Vec<CompiledOption> {
    let set: HashSet<&str> = defaults.iter().map(String::as_str).collect();
    choices
        .iter()
        .map(|c| CompiledOption {
            value: c.value.clone(),
            title: c.title.clone(),
            default_selected: set.contains(c.value.as_str()),
        })
        .collect()
}

fn base_field(
    field_no: u32,
    kind: FieldKind,
    id: &str,
    title: &str,
    flags: u32,
    hint: String,
) -> CompiledField {
    CompiledField {
        field_no,
        kind,
        id: id.to_owned(),
        title: title.to_owned(),
        flags,
        limit: 0,
        max_bytes: 0,
        default_value: String::new(),
        hint,
        options: Vec::new(),
    }
}

fn req_flag(required: bool) -> u32 {
    if required { FIELD_FLAG_REQUIRED } else { 0 }
}

fn compile_field(field_no: u32, field: &Field) -> CompiledField {
    match field {
        Field::Text { .. }
        | Field::TextArea { .. }
        | Field::Number { .. }
        | Field::Toggle { .. } => compile_scalar_field(field_no, field),
        Field::Password { .. } => compile_password_field(field_no, field),
        Field::Choice { .. } | Field::Tags { .. } => compile_select_field(field_no, field),
        Field::Date { .. }
        | Field::Recipients { .. }
        | Field::Attachments { .. }
        | Field::Description { .. } => compile_rich_field(field_no, field),
        Field::FilePicker { .. } => compile_file_picker_field(field_no, field),
    }
}

fn compile_scalar_field(field_no: u32, field: &Field) -> CompiledField {
    match field {
        Field::Text {
            id,
            title,
            required,
            info,
            placeholder,
            default,
            max_chars,
        } => {
            let mut f = base_field(
                field_no,
                FieldKind::Text,
                id,
                title,
                req_flag(*required),
                join_hint(placeholder.as_deref(), info.as_deref()),
            );
            f.limit = max_chars.unwrap_or(256);
            f.default_value = default
                .as_deref()
                .unwrap_or_default()
                .replace(['\r', '\n'], " ");
            f
        }
        Field::TextArea {
            id,
            title,
            required,
            info,
            placeholder,
            default,
            max_chars,
        } => {
            let mut f = base_field(
                field_no,
                FieldKind::TextArea,
                id,
                title,
                req_flag(*required),
                join_hint(placeholder.as_deref(), info.as_deref()),
            );
            f.limit = max_chars.unwrap_or(10_000);
            f.default_value = default
                .as_deref()
                .unwrap_or_default()
                .replace("\r\n", "\n")
                .replace('\r', "\n");
            f
        }
        Field::Number {
            id,
            title,
            required,
            info,
            placeholder,
            default,
        } => {
            let mut f = base_field(
                field_no,
                FieldKind::Number,
                id,
                title,
                req_flag(*required),
                join_hint(placeholder.as_deref(), info.as_deref()),
            );
            f.default_value = default
                .filter(|n| n.is_finite())
                .map_or_default(|n| n.to_string());
            f
        }
        Field::Toggle {
            id,
            title,
            info,
            label,
            default,
        } => {
            let mut f = base_field(
                field_no,
                FieldKind::Toggle,
                id,
                title,
                if *default { FIELD_FLAG_DEFAULT_ON } else { 0 },
                join_hint(label.as_deref(), info.as_deref()),
            );
            (if *default { "1" } else { "0" }).clone_into(&mut f.default_value);
            f
        }
        _ => unreachable!(),
    }
}

fn compile_password_field(field_no: u32, field: &Field) -> CompiledField {
    let Field::Password {
        id,
        title,
        required,
        info,
        placeholder,
        max_chars,
    } = field
    else {
        unreachable!()
    };
    let mut f = base_field(
        field_no,
        FieldKind::Password,
        id,
        title,
        req_flag(*required),
        join_hint(placeholder.as_deref(), info.as_deref()),
    );
    f.limit = max_chars.unwrap_or(256);
    f
}

fn compile_select_field(field_no: u32, field: &Field) -> CompiledField {
    match field {
        Field::Choice {
            id,
            title,
            required,
            info,
            choices,
            default,
        } => {
            let defs: Vec<String> = default.iter().cloned().collect();
            let mut f = base_field(
                field_no,
                FieldKind::Choice,
                id,
                title,
                req_flag(*required),
                join_hint(None, info.as_deref()),
            );
            f.default_value = default.clone().unwrap_or_default();
            f.options = compile_options(choices, &defs);
            f
        }
        Field::Tags {
            id,
            title,
            required,
            info,
            choices,
            default,
        } => {
            let defs = default.clone().unwrap_or_default();
            let mut f = base_field(
                field_no,
                FieldKind::Tags,
                id,
                title,
                req_flag(*required),
                join_hint(None, info.as_deref()),
            );
            f.default_value = defs.join("\n");
            f.options = compile_options(choices, &defs);
            f
        }
        _ => unreachable!(),
    }
}

fn compile_rich_field(field_no: u32, field: &Field) -> CompiledField {
    match field {
        Field::Date {
            id,
            title,
            required,
            info,
            with_time,
            default,
        } => {
            let mut flags = req_flag(*required);
            if *with_time {
                flags |= FIELD_FLAG_WITH_TIME;
            }
            let mut f = base_field(
                field_no,
                FieldKind::Date,
                id,
                title,
                flags,
                join_hint(None, info.as_deref()),
            );
            default
                .as_deref()
                .filter(|d| valid_date_str(d, *with_time))
                .unwrap_or_default()
                .clone_into(&mut f.default_value);
            f
        }
        Field::Recipients {
            id,
            title,
            required,
            info,
            default,
            suggest,
            max_count,
        } => {
            let mut flags = req_flag(*required);
            if *suggest {
                flags |= FIELD_FLAG_SUGGEST;
            }
            let lines: Vec<String> = default
                .as_deref()
                .unwrap_or(&[])
                .iter()
                .filter(|r| valid_address(&r.address))
                .map(format_recipient)
                .collect();
            let mut f = base_field(
                field_no,
                FieldKind::Recipients,
                id,
                title,
                flags,
                join_hint(None, info.as_deref()),
            );
            f.limit = max_count.unwrap_or(50);
            f.default_value = lines.join("\n");
            f
        }
        Field::Attachments {
            id,
            title,
            required,
            info,
            max_count,
            max_bytes,
        } => {
            let mut f = base_field(
                field_no,
                FieldKind::Attachments,
                id,
                title,
                req_flag(*required),
                join_hint(None, info.as_deref()),
            );
            f.limit = max_count.unwrap_or(u32::try_from(ATTACHMENTS).unwrap_or(10));
            f.max_bytes = max_bytes.unwrap_or(ATTACH_BYTES);
            f
        }
        Field::Description { id, text, info } => base_field(
            field_no,
            FieldKind::Description,
            id,
            text,
            0,
            join_hint(None, info.as_deref()),
        ),
        _ => unreachable!(),
    }
}

fn compile_file_picker_field(field_no: u32, field: &Field) -> CompiledField {
    let Field::FilePicker {
        id,
        title,
        required,
        info,
        allow_multiple,
        can_choose_directories,
        can_choose_files,
        extensions,
    } = field
    else {
        unreachable!()
    };
    let mut flags = req_flag(*required);
    if *allow_multiple {
        flags |= FIELD_FLAG_ALLOW_MULTIPLE;
    }
    if *can_choose_directories {
        flags |= FIELD_FLAG_CHOOSE_DIRS;
    }
    if *can_choose_files {
        flags |= FIELD_FLAG_CHOOSE_FILES;
    }
    let mut f = base_field(
        field_no,
        FieldKind::FilePicker,
        id,
        title,
        flags,
        join_hint(None, info.as_deref()),
    );
    f.limit = if *allow_multiple {
        u32::try_from(ATTACHMENTS).unwrap_or(10)
    } else {
        1
    };
    f.max_bytes = ATTACH_BYTES;
    f.options = extensions
        .iter()
        .map(|ext| CompiledOption {
            value: ext.clone(),
            title: ext.clone(),
            default_selected: false,
        })
        .collect();
    f
}

/// Formats one recipient as `"Name <addr>"` or `"addr"`.
#[must_use]
pub fn format_recipient(r: &Recipient) -> String {
    match r.name.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(name) => format!("{name} <{}>", r.address),
        None => r.address.clone(),
    }
}

/// Parses one recipient line (`"Name <addr>"` or `"addr"`).
#[must_use]
pub fn parse_recipient(line: &str) -> Option<Recipient> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(open) = trimmed.rfind('<')
        && trimmed.ends_with('>')
    {
        let addr = trimmed[open + 1..trimmed.len() - 1].trim();
        let name = trimmed[..open].trim();
        if !valid_address(addr) {
            return None;
        }
        if !name.is_empty() && !valid_recipient_name(name) {
            return None;
        }
        return Some(Recipient {
            name: (!name.is_empty()).then(|| name.to_owned()),
            address: addr.to_owned(),
        });
    }
    valid_address(trimmed).then(|| Recipient {
        name: None,
        address: trimmed.to_owned(),
    })
}

/// Validates `"YYYY-MM-DD"` (when `with_time` is false) or RFC 3339 with offset/`Z` (when true).
#[must_use]
pub fn valid_date_str(s: &str, with_time: bool) -> bool {
    if !with_time {
        return valid_calendar_date(s);
    }
    if s.len() < 20 {
        return false;
    }
    let bytes = s.as_bytes();
    if !valid_calendar_date(&s[..10]) || (bytes[10] != b'T' && bytes[10] != b't') {
        return false;
    }
    let rest = &s[11..];
    let Some(tz_pos) = rest.find(['Z', 'z', '+', '-']) else {
        return false;
    };
    let time_part = &rest[..tz_pos];
    let tz_part = &rest[tz_pos..];
    valid_time_part(time_part) && valid_tz_part(tz_part)
}

fn valid_calendar_date(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return false;
    }
    let Ok(year) = s[0..4].parse::<u32>() else {
        return false;
    };
    let Ok(month) = s[5..7].parse::<u32>() else {
        return false;
    };
    let Ok(day) = s[8..10].parse::<u32>() else {
        return false;
    };
    if !(1..=12).contains(&month) || day == 0 {
        return false;
    }
    let max_day = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 {
                29
            } else {
                28
            }
        }
        _ => return false,
    };
    day <= max_day
}

fn valid_time_part(s: &str) -> bool {
    let main = s.split_once('.').map_or(s, |(m, frac)| {
        if frac.is_empty() || !frac.bytes().all(|b| b.is_ascii_digit()) {
            ""
        } else {
            m
        }
    });
    let b = main.as_bytes();
    if b.len() != 8 || b[2] != b':' || b[5] != b':' {
        return false;
    }
    let (Ok(h), Ok(m), Ok(sec)) = (
        main[0..2].parse::<u32>(),
        main[3..5].parse::<u32>(),
        main[6..8].parse::<u32>(),
    ) else {
        return false;
    };
    h <= 23 && m <= 59 && sec <= 60
}

fn valid_tz_part(s: &str) -> bool {
    if s == "Z" || s == "z" {
        return true;
    }
    let b = s.as_bytes();
    if b.len() != 6 || (b[0] != b'+' && b[0] != b'-') || b[3] != b':' {
        return false;
    }
    let (Ok(h), Ok(m)) = (s[1..3].parse::<u32>(), s[4..6].parse::<u32>()) else {
        return false;
    };
    h <= 23 && m <= 59
}

/// Validates submitted raw string values (keyed by field id) against `form`.
pub fn validate_values(
    form: &CompiledForm,
    raw: &BTreeMap<String, String>,
) -> Result<ValidatedSubmit, Vec<FieldError>> {
    let mut errors = Vec::new();
    let mut values = FormValues::new();
    let mut attachment_paths = Vec::new();

    for field in &form.fields {
        if field.kind == FieldKind::Description {
            continue;
        }
        let text = raw.get(&field.id).map_or("", String::as_str);
        let required = (field.flags & FIELD_FLAG_REQUIRED) != 0;
        validate_one_field(
            field,
            text,
            required,
            &mut values,
            &mut attachment_paths,
            &mut errors,
        );
    }

    if errors.is_empty() {
        Ok(ValidatedSubmit {
            values,
            attachment_paths,
        })
    } else {
        Err(errors)
    }
}

fn push_field_err(errors: &mut Vec<FieldError>, field_no: u32, msg: &str) {
    errors.push(FieldError {
        field_no,
        message: msg.to_owned(),
    });
}

fn validate_one_field(
    field: &CompiledField,
    text: &str,
    required: bool,
    values: &mut FormValues,
    attachment_paths: &mut Vec<(u32, String, u64, Vec<String>)>,
    errors: &mut Vec<FieldError>,
) {
    match field.kind {
        FieldKind::Text | FieldKind::Password => {
            validate_text_input(field, text, required, values, errors);
        }
        FieldKind::TextArea => validate_textarea_input(field, text, required, values, errors),
        FieldKind::Number => validate_number_input(field, text, required, values, errors),
        FieldKind::Toggle => {
            let on = text == "1" || text.eq_ignore_ascii_case("true");
            values.insert(field.id.clone(), Value::Bool(on));
        }
        FieldKind::Choice => validate_choice_input(field, text, required, values, errors),
        FieldKind::Tags => validate_tags_input(field, text, required, values, errors),
        FieldKind::Date => validate_date_input(field, text, required, values, errors),
        FieldKind::Recipients => validate_recipients_input(field, text, required, values, errors),
        FieldKind::Attachments | FieldKind::FilePicker => {
            validate_attachments_input(field, text, required, attachment_paths, errors);
        }
        FieldKind::Description => {}
    }
}

fn validate_text_input(
    field: &CompiledField,
    text: &str,
    required: bool,
    values: &mut FormValues,
    errors: &mut Vec<FieldError>,
) {
    if required && text.trim().is_empty() {
        push_field_err(errors, field.field_no, "Required");
        return;
    }
    if text.contains('\n') || text.contains('\r') {
        push_field_err(errors, field.field_no, "Single line only");
        return;
    }
    if text.chars().count() > field.limit as usize {
        push_field_err(errors, field.field_no, "Too long");
        return;
    }
    values.insert(field.id.clone(), Value::String(text.to_owned()));
}

fn validate_textarea_input(
    field: &CompiledField,
    text: &str,
    required: bool,
    values: &mut FormValues,
    errors: &mut Vec<FieldError>,
) {
    let norm = text.replace("\r\n", "\n").replace('\r', "\n");
    if required && norm.trim().is_empty() {
        push_field_err(errors, field.field_no, "Required");
        return;
    }
    let cap = (field.limit as usize).min(TEXT_AREA_CHARS);
    if norm.chars().count() > cap {
        push_field_err(errors, field.field_no, "Too long");
        return;
    }
    values.insert(field.id.clone(), Value::String(norm));
}

fn validate_number_input(
    field: &CompiledField,
    text: &str,
    required: bool,
    values: &mut FormValues,
    errors: &mut Vec<FieldError>,
) {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        if required {
            push_field_err(errors, field.field_no, "Required");
        }
        return;
    }
    match trimmed.parse::<f64>() {
        Ok(n) if n.is_finite() => {
            if let Some(num) = serde_json::Number::from_f64(n) {
                values.insert(field.id.clone(), Value::Number(num));
            } else {
                push_field_err(errors, field.field_no, "Not a number");
            }
        }
        _ => push_field_err(errors, field.field_no, "Not a number"),
    }
}

fn validate_choice_input(
    field: &CompiledField,
    text: &str,
    required: bool,
    values: &mut FormValues,
    errors: &mut Vec<FieldError>,
) {
    if text.is_empty() {
        if required {
            push_field_err(errors, field.field_no, "Required");
        }
        return;
    }
    if !field.options.iter().any(|o| o.value == text) {
        push_field_err(errors, field.field_no, "Invalid choice");
        return;
    }
    values.insert(field.id.clone(), Value::String(text.to_owned()));
}

fn validate_tags_input(
    field: &CompiledField,
    text: &str,
    required: bool,
    values: &mut FormValues,
    errors: &mut Vec<FieldError>,
) {
    let picked: HashSet<&str> = text.lines().filter(|l| !l.is_empty()).collect();
    if required && picked.is_empty() {
        push_field_err(errors, field.field_no, "Required");
        return;
    }
    let valid_set: HashSet<&str> = field.options.iter().map(|o| o.value.as_str()).collect();
    if picked.iter().any(|p| !valid_set.contains(p)) {
        push_field_err(errors, field.field_no, "Invalid choice");
        return;
    }
    let ordered: Vec<Value> = field
        .options
        .iter()
        .filter(|o| picked.contains(o.value.as_str()))
        .map(|o| Value::String(o.value.clone()))
        .collect();
    values.insert(field.id.clone(), Value::Array(ordered));
}

fn validate_date_input(
    field: &CompiledField,
    text: &str,
    required: bool,
    values: &mut FormValues,
    errors: &mut Vec<FieldError>,
) {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        if required {
            push_field_err(errors, field.field_no, "Required");
        }
        return;
    }
    let with_time = (field.flags & FIELD_FLAG_WITH_TIME) != 0;
    if !valid_date_str(trimmed, with_time) {
        push_field_err(errors, field.field_no, "Not a date");
        return;
    }
    values.insert(field.id.clone(), Value::String(trimmed.to_owned()));
}

fn validate_recipients_input(
    field: &CompiledField,
    text: &str,
    required: bool,
    values: &mut FormValues,
    errors: &mut Vec<FieldError>,
) {
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    if required && lines.is_empty() {
        push_field_err(errors, field.field_no, "Required");
        return;
    }
    let cap = (field.limit as usize).min(RECIPIENTS);
    if lines.len() > cap {
        push_field_err(errors, field.field_no, "Too many");
        return;
    }
    let mut list = Vec::with_capacity(lines.len());
    for line in lines {
        let Some(r) = parse_recipient(line) else {
            push_field_err(errors, field.field_no, "Not an email address");
            return;
        };
        let mut obj = Map::new();
        if let Some(name) = r.name {
            obj.insert("name".to_owned(), Value::String(name));
        }
        obj.insert("address".to_owned(), Value::String(r.address));
        list.push(Value::Object(obj));
    }
    values.insert(field.id.clone(), Value::Array(list));
}

fn validate_attachments_input(
    field: &CompiledField,
    text: &str,
    required: bool,
    attachment_paths: &mut Vec<(u32, String, u64, Vec<String>)>,
    errors: &mut Vec<FieldError>,
) {
    let paths: Vec<String> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(ToOwned::to_owned)
        .collect();
    if required && paths.is_empty() {
        push_field_err(errors, field.field_no, "Required");
        return;
    }
    let cap = (field.limit as usize).min(ATTACHMENTS);
    if paths.len() > cap {
        push_field_err(errors, field.field_no, "Too many");
        return;
    }
    if paths
        .iter()
        .any(|p| p.contains('\0') || !Path::new(p).is_absolute())
    {
        push_field_err(errors, field.field_no, "Invalid file path");
        return;
    }
    attachment_paths.push((field.field_no, field.id.clone(), field.max_bytes, paths));
}
