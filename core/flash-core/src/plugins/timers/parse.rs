//! Zero-allocation parser for timer and keep-awake queries. Runs on every root keystroke when
//! timers are enabled, so it works strictly over byte slices with no heap allocations.

/// Shortest allowed timer or timed keep-awake duration (1 second).
pub const MIN_TIMER_MS: i64 = 1_000;
/// Longest allowed timer or timed keep-awake duration (24 hours; longer waits are reminders).
pub const MAX_TIMER_MS: i64 = 24 * 3_600_000;
/// Longest timer label in UTF-8 bytes, truncated at a char boundary.
pub const MAX_TIMER_LABEL_BYTES: usize = 64;

/// A parsed root or Timers-scope query.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParsedQuery<'a> {
    /// Start a timer of `duration_ms` with an optional trimmed label.
    Timer {
        /// Duration in milliseconds, within [`MIN_TIMER_MS`]..=[`MAX_TIMER_MS`].
        duration_ms: i64,
        /// Optional label slice, at most [`MAX_TIMER_LABEL_BYTES`] bytes.
        label: &'a str,
    },
    /// Toggle keep awake, optionally for a bounded duration.
    KeepAwake {
        /// `None` means until stopped; `Some(ms)` is within [`MIN_TIMER_MS`]..=[`MAX_TIMER_MS`].
        duration_ms: Option<i64>,
    },
}

/// Parses a root query (`timer <dur> [label]`, `<dur> timer [label]`, `keep awake [<dur>]`,
/// `awake [<dur>]`). Returns `None` for bare durations or `"timer"` without a duration.
#[must_use]
pub fn parse_root_query(raw: &str) -> Option<ParsedQuery<'_>> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if let Some(rest) = strip_keyword(s, "timer") {
        let (duration_ms, tail) = parse_duration_prefix(rest, true)?;
        return Some(ParsedQuery::Timer {
            duration_ms,
            label: truncate_label(tail.trim()),
        });
    }
    if let Some(rest) = strip_two_keywords(s, "keep", "awake").or_else(|| strip_keyword(s, "awake"))
    {
        if rest.is_empty() {
            return Some(ParsedQuery::KeepAwake { duration_ms: None });
        }
        let (duration_ms, tail) = parse_duration_prefix(rest, false)?;
        if !tail.trim().is_empty() {
            return None;
        }
        return Some(ParsedQuery::KeepAwake {
            duration_ms: Some(duration_ms),
        });
    }
    // `<duration> timer [label]`
    if let Some((duration_ms, tail)) = parse_duration_prefix(s, false)
        && let Some(label_tail) = strip_keyword(tail.trim_start(), "timer")
    {
        return Some(ParsedQuery::Timer {
            duration_ms,
            label: truncate_label(label_tail.trim()),
        });
    }
    None
}

/// Parses a query inside the Timers scope: bare `<duration> [label]`, `timer <duration> [label]`,
/// or `<duration> timer [label]`.
#[must_use]
pub fn parse_scope_query(raw: &str) -> Option<(i64, &str)> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if let Some(rest) = strip_keyword(s, "timer") {
        let (duration_ms, tail) = parse_duration_prefix(rest, true)?;
        return Some((duration_ms, truncate_label(tail.trim())));
    }
    let (duration_ms, tail) = parse_duration_prefix(s, false)?;
    let tail = tail.trim_start();
    let label_src = strip_keyword(tail, "timer").unwrap_or(tail);
    Some((duration_ms, truncate_label(label_src.trim())))
}

/// Truncates `s` to at most [`MAX_TIMER_LABEL_BYTES`] bytes on a UTF-8 char boundary.
#[must_use]
pub fn truncate_label(s: &str) -> &str {
    if s.len() <= MAX_TIMER_LABEL_BYTES {
        return s;
    }
    let mut end = MAX_TIMER_LABEL_BYTES;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].trim_end()
}

fn strip_keyword<'a>(s: &'a str, kw: &str) -> Option<&'a str> {
    let bytes = s.as_bytes();
    let kw_bytes = kw.as_bytes();
    if bytes.len() < kw_bytes.len() {
        return None;
    }
    if !bytes[..kw_bytes.len()].eq_ignore_ascii_case(kw_bytes) {
        return None;
    }
    let rest = &s[kw_bytes.len()..];
    if rest.is_empty() {
        return Some("");
    }
    let first = rest.as_bytes()[0];
    if first.is_ascii_whitespace() {
        Some(rest.trim_start())
    } else {
        None
    }
}

fn strip_two_keywords<'a>(s: &'a str, first: &str, second: &str) -> Option<&'a str> {
    let after_first = strip_keyword(s, first)?;
    strip_keyword(after_first, second)
}

/// Parses one or more `<number><unit>` groups from the start of `s`.
/// When `allow_bare_minutes` is true and no unit follows the first number, it is treated as minutes.
fn parse_duration_prefix(s: &str, allow_bare_minutes: bool) -> Option<(i64, &str)> {
    let mut cur = s.trim_start();
    let mut total_ms: i64 = 0;
    let mut groups = 0_u32;

    loop {
        let after_ws = cur.trim_start();
        let Some((whole, frac, frac_scale, after_num)) = parse_number(after_ws) else {
            break;
        };
        let after_num_ws = after_num.trim_start();
        if let Some((unit_ms, after_unit)) = parse_unit(after_num_ws) {
            let group_ms = scaled_ms(whole, frac, frac_scale, unit_ms)?;
            total_ms = total_ms.checked_add(group_ms)?;
            groups += 1;
            cur = after_unit;
        } else if groups == 0 && allow_bare_minutes {
            // A bare number after `timer` means minutes, provided it ends at whitespace or EOL.
            if !after_num.is_empty() && !after_num.as_bytes()[0].is_ascii_whitespace() {
                return None;
            }
            let group_ms = scaled_ms(whole, frac, frac_scale, 60_000)?;
            total_ms = group_ms;
            groups = 1;
            cur = after_num;
            break;
        } else {
            break;
        }
    }

    if groups == 0 || !(MIN_TIMER_MS..=MAX_TIMER_MS).contains(&total_ms) {
        return None;
    }
    Some((total_ms, cur))
}

fn scaled_ms(whole: i64, frac: i64, frac_scale: i64, unit_ms: i64) -> Option<i64> {
    let whole_ms = whole.checked_mul(unit_ms)?;
    let frac_ms = if frac == 0 {
        0
    } else {
        // Round to nearest millisecond.
        let num = i128::from(frac).checked_mul(i128::from(unit_ms))?;
        let den = i128::from(frac_scale);
        i64::try_from((num + den / 2) / den).ok()?
    };
    whole_ms.checked_add(frac_ms)
}

/// Parses an unsigned decimal with `.` or `,` separator. Returns `(whole, frac, frac_scale, rest)`.
fn parse_number(s: &str) -> Option<(i64, i64, i64, &str)> {
    let bytes = s.as_bytes();
    let mut i = 0;
    let mut whole: i64 = 0;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        whole = whole
            .checked_mul(10)?
            .checked_add(i64::from(bytes[i] - b'0'))?;
        i += 1;
    }
    if i == 0 {
        return None;
    }
    let mut frac: i64 = 0;
    let mut scale: i64 = 1;
    if i < bytes.len() && (bytes[i] == b'.' || bytes[i] == b',') {
        let sep_idx = i;
        i += 1;
        let frac_start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            if scale < 1_000_000 {
                frac = frac * 10 + i64::from(bytes[i] - b'0');
                scale *= 10;
            }
            i += 1;
        }
        if i == frac_start {
            // Trailing separator without digits: do not consume it.
            i = sep_idx;
        }
    }
    Some((whole, frac, scale, &s[i..]))
}

/// Parses a duration unit word at the start of `s`, requiring a word boundary afterwards.
fn parse_unit(s: &str) -> Option<(i64, &str)> {
    let bytes = s.as_bytes();
    let mut len = 0;
    while len < bytes.len() && bytes[len].is_ascii_alphabetic() {
        len += 1;
    }
    if len == 0 {
        return None;
    }
    let word = &s[..len];
    let rest = &s[len..];
    // Next byte must be whitespace, digit (for `1h30m`), or end of string.
    if let Some(&next) = rest.as_bytes().first()
        && !next.is_ascii_whitespace()
        && !next.is_ascii_digit()
    {
        return None;
    }
    let ms = match_unit(word)?;
    Some((ms, rest))
}

fn match_unit(word: &str) -> Option<i64> {
    if word.eq_ignore_ascii_case("h")
        || word.eq_ignore_ascii_case("hr")
        || word.eq_ignore_ascii_case("hrs")
        || word.eq_ignore_ascii_case("hour")
        || word.eq_ignore_ascii_case("hours")
    {
        Some(3_600_000)
    } else if word.eq_ignore_ascii_case("m")
        || word.eq_ignore_ascii_case("min")
        || word.eq_ignore_ascii_case("mins")
        || word.eq_ignore_ascii_case("minute")
        || word.eq_ignore_ascii_case("minutes")
    {
        Some(60_000)
    } else if word.eq_ignore_ascii_case("s")
        || word.eq_ignore_ascii_case("sec")
        || word.eq_ignore_ascii_case("secs")
        || word.eq_ignore_ascii_case("second")
        || word.eq_ignore_ascii_case("seconds")
    {
        Some(1_000)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::{
        MAX_TIMER_LABEL_BYTES, MAX_TIMER_MS, MIN_TIMER_MS, ParsedQuery, parse_root_query,
        parse_scope_query,
    };

    #[test]
    fn parse_reads_units_groups_decimals_and_label() {
        let cases: &[(&str, Option<ParsedQuery<'_>>)] = &[
            (
                "timer 10m tea",
                Some(ParsedQuery::Timer {
                    duration_ms: 600_000,
                    label: "tea",
                }),
            ),
            (
                "timer 1h30m pasta",
                Some(ParsedQuery::Timer {
                    duration_ms: 5_400_000,
                    label: "pasta",
                }),
            ),
            (
                "timer 1 h 30 min",
                Some(ParsedQuery::Timer {
                    duration_ms: 5_400_000,
                    label: "",
                }),
            ),
            (
                "timer 25",
                Some(ParsedQuery::Timer {
                    duration_ms: 1_500_000,
                    label: "",
                }),
            ),
            (
                "timer 1,5h",
                Some(ParsedQuery::Timer {
                    duration_ms: 5_400_000,
                    label: "",
                }),
            ),
            (
                "timer 1.5h",
                Some(ParsedQuery::Timer {
                    duration_ms: 5_400_000,
                    label: "",
                }),
            ),
            (
                "10m timer tea",
                Some(ParsedQuery::Timer {
                    duration_ms: 600_000,
                    label: "tea",
                }),
            ),
            (
                "timer 45 seconds stretch",
                Some(ParsedQuery::Timer {
                    duration_ms: 45_000,
                    label: "stretch",
                }),
            ),
            (
                "keep awake",
                Some(ParsedQuery::KeepAwake { duration_ms: None }),
            ),
            (
                "keep awake 2h",
                Some(ParsedQuery::KeepAwake {
                    duration_ms: Some(7_200_000),
                }),
            ),
            (
                "awake 30m",
                Some(ParsedQuery::KeepAwake {
                    duration_ms: Some(1_800_000),
                }),
            ),
        ];
        for &(input, expected) in cases {
            assert_eq!(parse_root_query(input), expected, "input: {input:?}");
        }

        let long_label = format!("timer 5m {}", "a".repeat(80));
        let Some(ParsedQuery::Timer { label, .. }) = parse_root_query(&long_label) else {
            panic!("expected timer");
        };
        assert_eq!(label.len(), MAX_TIMER_LABEL_BYTES);
    }

    #[test]
    fn root_needs_the_timer_keyword_but_the_scope_does_not() {
        assert_eq!(parse_root_query("10m"), None);
        assert_eq!(parse_root_query("25m tea"), None);
        assert_eq!(parse_root_query("timer"), None);
        assert_eq!(parse_scope_query("25m"), Some((1_500_000, "")));
        assert_eq!(parse_scope_query("25m tea"), Some((1_500_000, "tea")));
        assert_eq!(parse_scope_query("timer 10m"), Some((600_000, "")));
    }

    #[test]
    fn durations_outside_the_bounds_are_no_row() {
        assert_eq!(parse_root_query("timer 0s"), None);
        assert_eq!(parse_root_query("timer 25h"), None);
        assert_eq!(parse_root_query("timer 24h1s"), None);
        assert_eq!(
            parse_root_query("timer 1s"),
            Some(ParsedQuery::Timer {
                duration_ms: MIN_TIMER_MS,
                label: "",
            })
        );
        assert_eq!(
            parse_root_query("timer 24h"),
            Some(ParsedQuery::Timer {
                duration_ms: MAX_TIMER_MS,
                label: "",
            })
        );
    }
}
