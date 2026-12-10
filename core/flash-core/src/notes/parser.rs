//! Pure parsers and formatters for Notes & Tasks:
//! 1-line quick-add task parsing, civil date arithmetic, Markdown frontmatter export, and FTS5
//! query building.

use std::fmt::Write as _;

use flash_store::CivilDate;

use super::{FlashNote, TaskPriority};

/// Milliseconds per 24-hour UTC day.
const MS_PER_DAY: i64 = 86_400_000;
/// Maximum number of tokens included in one FTS5 query.
const MAX_FTS_TOKENS: usize = 16;

/// Parsed result of a 1-line quick-add task string (e.g. `"buy milk !high tomorrow"`).
#[derive(Clone, PartialEq, Eq)]
pub struct ParsedQuickTask {
    /// Clean task title with recognized metadata tokens stripped.
    pub title: String,
    /// Parsed priority (defaults to [`TaskPriority::None`]).
    pub priority: TaskPriority,
    /// Parsed `YYYY-MM-DD` due date, or empty when none was specified.
    pub due_date: String,
}

impl std::fmt::Debug for ParsedQuickTask {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ParsedQuickTask")
            .field("title_len", &self.title.len())
            .field("priority", &self.priority)
            .field("due_date", &self.due_date)
            .finish_non_exhaustive()
    }
}

/// Converts a Unix millisecond timestamp to a UTC [`CivilDate`] using Howard Hinnant's
/// civil-from-days algorithm.
#[must_use]
pub fn civil_date_from_unix_ms(ms: i64) -> CivilDate {
    let days = ms.div_euclid(MS_PER_DAY);
    civil_from_days(days)
}

/// Adds `offset_days` to `date` and returns the resulting [`CivilDate`].
#[must_use]
pub fn add_days(date: CivilDate, offset_days: i64) -> CivilDate {
    let days = days_from_civil(date.year, date.month, date.day);
    civil_from_days(days.saturating_add(offset_days))
}

/// Formats `date` as `YYYY-MM-DD`.
#[must_use]
pub fn format_civil_date(date: CivilDate) -> String {
    format!("{:04}-{:02}-{:02}", date.year, date.month, date.day)
}

/// Validates a strict `YYYY-MM-DD` civil calendar date (including leap years).
#[must_use]
pub fn is_valid_civil_date(s: &str) -> bool {
    let bytes = s.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    if !bytes[0..4].iter().all(u8::is_ascii_digit)
        || !bytes[5..7].iter().all(u8::is_ascii_digit)
        || !bytes[8..10].iter().all(u8::is_ascii_digit)
    {
        return false;
    }
    let Ok(year) = s[0..4].parse::<i32>() else {
        return false;
    };
    let Ok(month) = s[5..7].parse::<u8>() else {
        return false;
    };
    let Ok(day) = s[8..10].parse::<u8>() else {
        return false;
    };
    if !(1970..=9999).contains(&year) || !(1..=12).contains(&month) || day == 0 {
        return false;
    }
    day <= days_in_month(year, month)
}

/// Parses a 1-line quick-add task string supporting optional priority tokens
/// (`!high`/`p1`, `!med`/`!medium`/`p2`, `!low`/`p3`, `!none`/`p4`) and optional due date tokens
/// (`today`, `tomorrow`, or `YYYY-MM-DD`).
///
/// If stripping recognized tokens leaves the title empty, returns the trimmed input verbatim with
/// default priority and no due date.
#[must_use]
pub fn parse_quick_task(raw: &str, today: CivilDate) -> ParsedQuickTask {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return ParsedQuickTask {
            title: String::new(),
            priority: TaskPriority::None,
            due_date: String::new(),
        };
    }

    let mut priority: Option<TaskPriority> = None;
    let mut due_date: Option<String> = None;
    let mut title_words: Vec<&str> = Vec::new();

    for word in trimmed.split_whitespace() {
        if priority.is_none()
            && let Some(p) = parse_priority_token(word)
        {
            priority = Some(p);
            continue;
        }
        if due_date.is_none()
            && let Some(d) = parse_due_token(word, today)
        {
            due_date = Some(d);
            continue;
        }
        title_words.push(word);
    }

    if title_words.is_empty() {
        return ParsedQuickTask {
            title: trimmed.to_owned(),
            priority: TaskPriority::None,
            due_date: String::new(),
        };
    }

    ParsedQuickTask {
        title: title_words.join(" "),
        priority: priority.unwrap_or(TaskPriority::None),
        due_date: due_date.unwrap_or_default(),
    }
}

/// Formats one [`FlashNote`] as a standalone Markdown document with YAML frontmatter.
#[must_use]
pub fn export_note_markdown(note: &FlashNote) -> String {
    let created = format_civil_date(civil_date_from_unix_ms(note.created_at));
    let updated = format_civil_date(civil_date_from_unix_ms(note.updated_at));
    let escaped_title = escape_yaml_double_quoted(&note.title);

    let mut out = String::with_capacity(note.body.len() + 128);
    let _ = writeln!(out, "---");
    let _ = writeln!(out, "title: \"{escaped_title}\"");
    let _ = writeln!(out, "created: {created}");
    let _ = writeln!(out, "updated: {updated}");
    let _ = writeln!(out, "pinned: {}", note.pinned);
    let _ = writeln!(out, "---");
    out.push('\n');
    out.push_str(&note.body);
    if !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

/// Builds a safe FTS5 prefix-match query from free-form user input, returning `None` when the
/// query contains no searchable alphanumeric tokens.
#[must_use]
pub fn build_notes_fts_query(query: &str) -> Option<String> {
    let mut out = String::new();
    let mut count = 0usize;
    let mut current = String::new();

    for ch in query.chars() {
        if ch.is_alphanumeric() {
            current.push(ch);
        } else if !current.is_empty() {
            push_fts_token(&mut out, &current);
            current.clear();
            count += 1;
            if count >= MAX_FTS_TOKENS {
                break;
            }
        }
    }
    if !current.is_empty() && count < MAX_FTS_TOKENS {
        push_fts_token(&mut out, &current);
    }

    (!out.is_empty()).then_some(out)
}

fn push_fts_token(out: &mut String, token: &str) {
    if !out.is_empty() {
        out.push(' ');
    }
    out.push('"');
    for ch in token.chars() {
        if ch == '"' {
            out.push_str("\"\"");
        } else {
            out.push(ch);
        }
    }
    out.push_str("\"*");
}

fn parse_priority_token(word: &str) -> Option<TaskPriority> {
    match word.to_ascii_lowercase().as_str() {
        "!high" | "p1" => Some(TaskPriority::High),
        "!med" | "!medium" | "p2" => Some(TaskPriority::Medium),
        "!low" | "p3" => Some(TaskPriority::Low),
        "!none" | "p4" => Some(TaskPriority::None),
        _ => None,
    }
}

fn parse_due_token(word: &str, today: CivilDate) -> Option<String> {
    let lower = word.to_ascii_lowercase();
    if lower == "today" || lower == "@today" {
        return Some(format_civil_date(today));
    }
    if lower == "tomorrow" || lower == "@tomorrow" {
        return Some(format_civil_date(add_days(today, 1)));
    }
    let date_candidate = word.strip_prefix("due:").unwrap_or(word);
    if is_valid_civil_date(date_candidate) {
        return Some(date_candidate.to_owned());
    }
    None
}

fn escape_yaml_double_quoted(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\t' => out.push_str("\\t"),
            '\n' | '\r' => out.push(' '),
            '\u{2028}' | '\u{2029}' => {
                let _ = write!(out, "\\u{:04x}", u32::from(ch));
            }
            c if c.is_control() => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            other => out.push(other),
        }
    }
    out
}

fn days_in_month(year: i32, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

fn civil_from_days(z: i64) -> CivilDate {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097).cast_unsigned();
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe.cast_signed() + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = i32::try_from(y + i64::from(m <= 2)).unwrap_or(1970);
    CivilDate {
        year,
        month: u32::try_from(m).unwrap_or(1),
        day: u32::try_from(d).unwrap_or(1),
    }
}

fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let y = i64::from(year) - i64::from(month <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400).cast_unsigned();
    let m = u64::from(month);
    let d = u64::from(day);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe.cast_signed() - 719_468
}
