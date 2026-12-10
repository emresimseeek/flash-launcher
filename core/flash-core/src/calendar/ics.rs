//! RFC 5545 iCalendar reader for `CalDAV` `VEVENT` resources.
//!
//! Unfolds CRLF/LF continuation lines first, enforces strict byte, line, nesting, and component
//! caps, unescapes `TEXT` properties, and extracts `VEVENT` fields for the calendar model.

use thiserror::Error;

use crate::clock::{CivilDate, days_from_civil};
use crate::plugins::calculator::zones::{instant_of, zone_by_id};

use super::model::ICS_RESOURCE_BYTES;

/// Maximum unfolded iCalendar content-line length in bytes (64 KiB).
pub const ICS_LINE_BYTES: usize = 64 * 1024;
/// Maximum component nesting depth (`VCALENDAR` -> `VEVENT` -> `VALARM` etc.).
pub const ICS_DEPTH: usize = 8;
/// Maximum components allowed in one iCalendar resource.
pub const ICS_COMPONENTS: usize = 1000;

/// Failure parsing an iCalendar resource.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum IcsError {
    /// Resource exceeded [`ICS_RESOURCE_BYTES`].
    #[error("icalendar resource exceeds size limit")]
    TooLarge,
    /// Input was not valid UTF-8.
    #[error("icalendar resource is not valid utf-8")]
    InvalidUtf8,
    /// Unfolded line exceeded [`ICS_LINE_BYTES`].
    #[error("icalendar line exceeds length limit")]
    LineTooLong,
    /// Component nesting exceeded [`ICS_DEPTH`].
    #[error("icalendar nesting too deep")]
    TooDeep,
    /// Total components exceeded [`ICS_COMPONENTS`].
    #[error("icalendar component count exceeds limit")]
    TooManyComponents,
    /// Syntax error or mismatched `BEGIN`/`END`.
    #[error("malformed icalendar resource")]
    Malformed,
}

/// One parsed RFC 5545 content line (`NAME;PARAM=VAL:VALUE`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentLine {
    /// Uppercased property name (e.g. `"DTSTART"`, `"SUMMARY"`).
    pub name: String,
    /// Parameters as `(UPPER_NAME, values)` pairs.
    pub params: Vec<(String, Vec<String>)>,
    /// Raw property value (not TEXT-unescaped).
    pub value: String,
}

impl ContentLine {
    /// Returns the first value of parameter `name` (ASCII case-insensitive).
    #[must_use]
    pub fn param(&self, name: &str) -> Option<&str> {
        self.params
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .and_then(|(_, vals)| vals.first())
            .map(String::as_str)
    }

    /// Returns the RFC 5545 TEXT-unescaped value (`\\`, `\;`, `\,`, `\n`/`\N`).
    #[must_use]
    pub fn unescaped_text(&self) -> String {
        unescape_text(&self.value)
    }
}

/// One parsed iCalendar component tree (`VCALENDAR`, `VEVENT`, `VALARM`, ...).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IcsComponent {
    /// Uppercased component name.
    pub name: String,
    /// Direct properties of this component.
    pub props: Vec<ContentLine>,
    /// Nested child components.
    pub children: Vec<IcsComponent>,
}

impl IcsComponent {
    /// Returns the first property matching `name` (ASCII case-insensitive).
    #[must_use]
    pub fn prop(&self, name: &str) -> Option<&ContentLine> {
        self.props
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(name))
    }

    /// Iterates all properties matching `name` (ASCII case-insensitive).
    pub fn props_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a ContentLine> {
        self.props
            .iter()
            .filter(move |p| p.name.eq_ignore_ascii_case(name))
    }
}

/// Parsed date or date-time value from an iCalendar property (`DTSTART`, `DTEND`, `RECURRENCE-ID`, `EXDATE`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IcsDateTime {
    /// All-day `VALUE=DATE` (`YYYY-MM-DD`).
    Date(CivilDate),
    /// Resolved UTC Unix timestamp in seconds, plus optional original wall-clock TZID for repeats.
    DateTime {
        /// Instant in Unix seconds.
        unix_s: i64,
        /// Optional IANA `TZID` parameter when present.
        tzid: Option<String>,
        /// True when the source value ended in `Z`.
        is_utc: bool,
    },
}

/// Parses an iCalendar resource byte slice into its root component(s).
pub fn parse_ics(bytes: &[u8]) -> Result<Vec<IcsComponent>, IcsError> {
    if bytes.len() > ICS_RESOURCE_BYTES {
        return Err(IcsError::TooLarge);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| IcsError::InvalidUtf8)?;
    let lines = unfold_lines(text)?;
    let mut stack: Vec<IcsComponent> = Vec::new();
    let mut roots: Vec<IcsComponent> = Vec::new();
    let mut total_components = 0_usize;

    for raw in lines {
        if raw.is_empty() {
            continue;
        }
        let line = parse_content_line(&raw)?;
        if line.name == "BEGIN" {
            let comp_name = line.value.trim().to_ascii_uppercase();
            if comp_name.is_empty() {
                return Err(IcsError::Malformed);
            }
            total_components += 1;
            if total_components > ICS_COMPONENTS {
                return Err(IcsError::TooManyComponents);
            }
            if stack.len() + 1 > ICS_DEPTH {
                return Err(IcsError::TooDeep);
            }
            stack.push(IcsComponent {
                name: comp_name,
                props: Vec::new(),
                children: Vec::new(),
            });
        } else if line.name == "END" {
            let end_name = line.value.trim().to_ascii_uppercase();
            let Some(finished) = stack.pop() else {
                return Err(IcsError::Malformed);
            };
            if finished.name != end_name {
                return Err(IcsError::Malformed);
            }
            if let Some(parent) = stack.last_mut() {
                parent.children.push(finished);
            } else {
                roots.push(finished);
            }
        } else if let Some(top) = stack.last_mut() {
            top.props.push(line);
        } else {
            return Err(IcsError::Malformed);
        }
    }
    if !stack.is_empty() {
        return Err(IcsError::Malformed);
    }
    Ok(roots)
}

/// Unfolds RFC 5545 folded lines (CRLF or bare LF followed by a single space or horizontal tab).
fn unfold_lines(text: &str) -> Result<Vec<String>, IcsError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut out: Vec<String> = Vec::new();
    for raw_line in text.split('\n') {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        if let Some(cont) = line.strip_prefix(' ').or_else(|| line.strip_prefix('\t')) {
            if let Some(prev) = out.last_mut() {
                if prev.len() + cont.len() > ICS_LINE_BYTES {
                    return Err(IcsError::LineTooLong);
                }
                prev.push_str(cont);
            } else {
                return Err(IcsError::Malformed);
            }
        } else {
            if line.len() > ICS_LINE_BYTES {
                return Err(IcsError::LineTooLong);
            }
            out.push(line.to_owned());
        }
    }
    Ok(out)
}

/// Parses one unfolded RFC 5545 content line into name, parameters, and value.
fn parse_content_line(line: &str) -> Result<ContentLine, IcsError> {
    let bytes = line.as_bytes();
    let mut in_quote = false;
    let mut colon_pos = None;
    for (idx, &b) in bytes.iter().enumerate() {
        match b {
            b'"' => in_quote = !in_quote,
            b':' if !in_quote => {
                colon_pos = Some(idx);
                break;
            }
            _ => {}
        }
    }
    let colon = colon_pos.ok_or(IcsError::Malformed)?;
    let head = &line[..colon];
    let value = line[colon + 1..].to_owned();
    let parts = split_unquoted(head, b';');
    let name = parts
        .first()
        .map(|s| s.trim().to_ascii_uppercase())
        .filter(|s| !s.is_empty())
        .ok_or(IcsError::Malformed)?;
    let mut params = Vec::new();
    for part in parts.iter().skip(1) {
        let Some((k, v)) = part.split_once('=') else {
            continue;
        };
        let key = k.trim().to_ascii_uppercase();
        let vals = split_unquoted(v, b',')
            .into_iter()
            .map(|item| {
                let trimmed = item.trim();
                trimmed
                    .strip_prefix('"')
                    .and_then(|s| s.strip_suffix('"'))
                    .unwrap_or(trimmed)
                    .to_owned()
            })
            .collect();
        params.push((key, vals));
    }
    Ok(ContentLine {
        name,
        params,
        value,
    })
}

fn split_unquoted(input: &str, sep: u8) -> Vec<&str> {
    let mut out = Vec::new();
    let mut in_quote = false;
    let mut start = 0;
    for (idx, b) in input.bytes().enumerate() {
        if b == b'"' {
            in_quote = !in_quote;
        } else if b == sep && !in_quote {
            out.push(&input[start..idx]);
            start = idx + 1;
        }
    }
    out.push(&input[start..]);
    out
}

/// Unescapes an RFC 5545 TEXT value (`\\`, `\;`, `\,`, `\n`, `\N`).
#[must_use]
pub fn unescape_text(raw: &str) -> String {
    if !raw.contains('\\') {
        return raw.to_owned();
    }
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('n' | 'N') => out.push('\n'),
                Some('\\') | None => out.push('\\'),
                Some(',') => out.push(','),
                Some(';') => out.push(';'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
            }
        } else {
            out.push(ch);
        }
    }
    out
}

/// Parses an iCalendar `DATE` (`YYYYMMDD`) or `DATE-TIME` (`YYYYMMDDTHHMMSS[Z]`) property.
#[must_use]
pub fn parse_ics_datetime(line: &ContentLine, fallback_tz: Option<&str>) -> Option<IcsDateTime> {
    let value_type = line.param("VALUE");
    let tzid = line.param("TZID").map(str::to_owned);
    parse_ics_datetime_raw(
        line.value.trim(),
        value_type,
        tzid.as_deref().or(fallback_tz),
    )
}

/// Parses a single raw iCalendar date or date-time token.
#[must_use]
pub fn parse_ics_datetime_raw(
    raw: &str,
    value_type: Option<&str>,
    tzid: Option<&str>,
) -> Option<IcsDateTime> {
    let s = raw.trim();
    if value_type.is_some_and(|v| v.eq_ignore_ascii_case("DATE")) || s.len() == 8 {
        let d = parse_basic_date(s)?;
        return Some(IcsDateTime::Date(d));
    }
    if s.len() < 15 || s.as_bytes().get(8) != Some(&b'T') {
        return None;
    }
    let d = parse_basic_date(&s[..8])?;
    let hour: u32 = s.get(9..11)?.parse().ok()?;
    let minute: u32 = s.get(11..13)?.parse().ok()?;
    let second: u32 = s.get(13..15)?.parse().ok()?;
    if hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    let clamped_sec = second.min(59);
    let is_utc = s.ends_with('Z') || s.ends_with('z');
    if is_utc {
        let days = days_from_civil(d.year, d.month, d.day);
        let unix_s = days * 86_400
            + i64::from(hour) * 3_600
            + i64::from(minute) * 60
            + i64::from(clamped_sec);
        return Some(IcsDateTime::DateTime {
            unix_s,
            tzid: None,
            is_utc: true,
        });
    }
    if let Some(tz_name) = tzid
        && let Some(zone) = zone_by_id(tz_name)
        && let Some(unix_s) = instant_of(&zone, d.year, d.month, d.day, hour, minute, clamped_sec)
    {
        return Some(IcsDateTime::DateTime {
            unix_s,
            tzid: Some(tz_name.to_owned()),
            is_utc: false,
        });
    }
    // Floating time or unrecognised TZID falls back to UTC wall-clock conversion.
    let days = days_from_civil(d.year, d.month, d.day);
    let unix_s =
        days * 86_400 + i64::from(hour) * 3_600 + i64::from(minute) * 60 + i64::from(clamped_sec);
    Some(IcsDateTime::DateTime {
        unix_s,
        tzid: tzid.map(str::to_owned),
        is_utc: false,
    })
}

fn parse_basic_date(s: &str) -> Option<CivilDate> {
    if s.len() != 8 || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let year: i32 = s[0..4].parse().ok()?;
    let month: u32 = s[4..6].parse().ok()?;
    let day: u32 = s[6..8].parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let round = super::model::civil_from_days(days_from_civil(year, month, day));
    if round.year == year && round.month == month && round.day == day {
        Some(round)
    } else {
        None
    }
}

/// Parses an RFC 5545 `DURATION` (e.g. `PT1H30M`, `P1D`, `P1W`) into signed seconds.
#[must_use]
pub fn parse_ics_duration_secs(raw: &str) -> Option<i64> {
    let s = raw.trim();
    let (sign, rest) = if let Some(r) = s.strip_prefix('-') {
        (-1_i64, r)
    } else if let Some(r) = s.strip_prefix('+') {
        (1_i64, r)
    } else {
        (1_i64, s)
    };
    let rest = rest.strip_prefix('P')?;
    let mut total: i64 = 0;
    let mut in_time = false;
    let mut num: Option<i64> = None;
    let mut saw_any = false;
    for b in rest.bytes() {
        match b {
            b'T' => {
                if num.is_some() {
                    return None;
                }
                in_time = true;
            }
            b'0'..=b'9' => {
                let d = i64::from(b - b'0');
                num = Some(num.unwrap_or(0).checked_mul(10)?.checked_add(d)?);
            }
            b'W' if !in_time => {
                let n = num.take()?;
                total = total.checked_add(n.checked_mul(7 * 86_400)?)?;
                saw_any = true;
            }
            b'D' if !in_time => {
                let n = num.take()?;
                total = total.checked_add(n.checked_mul(86_400)?)?;
                saw_any = true;
            }
            b'H' if in_time => {
                let n = num.take()?;
                total = total.checked_add(n.checked_mul(3_600)?)?;
                saw_any = true;
            }
            b'M' if in_time => {
                let n = num.take()?;
                total = total.checked_add(n.checked_mul(60)?)?;
                saw_any = true;
            }
            b'S' if in_time => {
                let n = num.take()?;
                total = total.checked_add(n)?;
                saw_any = true;
            }
            _ => return None,
        }
    }
    if num.is_some() || !saw_any {
        return None;
    }
    total.checked_mul(sign)
}
