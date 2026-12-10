//! Grammar and evaluation for random numbers, coin flips, dice rolls and password length keywords.

use std::fmt::Write;

use super::password::{PASSWORD_MAX_LEN, PASSWORD_MIN_LEN};
use super::random::{ByteSource, draw_i64_range, draw_u64_below};

/// Default upper bound for the title-matched Random Number row (1..=100).
pub const RANDOM_DEFAULT_MAX: i64 = 100;
/// Maximum number of dice in one roll so the roll breakdown fits a single subtitle.
pub const DICE_MAX_COUNT: u32 = 100;
/// Maximum number of sides per die, covering standard tabletop dice up to d1000.
pub const DICE_MAX_SIDES: u32 = 1000;
/// Maximum character length of a dice roll breakdown subtitle before truncation with "…".
pub const DICE_SUBTITLE_MAX_CHARS: usize = 120;

/// Parsed keyword query with an explicit argument for the `devtools` plugin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum KeywordQuery {
    /// `random N` or `random A B` (or `rand ...`).
    Random { min: i64, max: i64 },
    /// `NdM`, `dM`, `dice NdM`, or `roll NdM`.
    Dice { count: u32, sides: u32 },
    /// `password N`, `pw N`, or `pwgen N`.
    Password { len: usize },
}

/// Parses a keyword-with-argument query or standalone dice notation (`2d6`, `d20`).
///
/// Bare keywords (`random`, `rand`, `dice`, `roll`, `password`, `pw`, `pwgen`) return `None` so
/// they fall through to normal title matching and never outrank apps like Passwords.
#[must_use]
pub(crate) fn parse_keyword_query(raw: &str) -> Option<KeywordQuery> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some((count, sides)) = parse_dice_spec(trimmed) {
        return Some(KeywordQuery::Dice { count, sides });
    }
    let split_at = trimmed.find(char::is_whitespace)?;
    let keyword = &trimmed[..split_at];
    let rest = trimmed[split_at..].trim();
    if rest.is_empty() {
        return None;
    }
    if keyword.eq_ignore_ascii_case("random") || keyword.eq_ignore_ascii_case("rand") {
        let (min, max) = parse_random_args(rest)?;
        return Some(KeywordQuery::Random { min, max });
    }
    if keyword.eq_ignore_ascii_case("dice") || keyword.eq_ignore_ascii_case("roll") {
        let (count, sides) = parse_dice_spec(rest)?;
        return Some(KeywordQuery::Dice { count, sides });
    }
    if keyword.eq_ignore_ascii_case("password")
        || keyword.eq_ignore_ascii_case("pw")
        || keyword.eq_ignore_ascii_case("pwgen")
    {
        let len = parse_password_len(rest)?;
        return Some(KeywordQuery::Password { len });
    }
    None
}

fn parse_random_args(rest: &str) -> Option<(i64, i64)> {
    let mut parts = rest.split_whitespace();
    let first = parts.next()?.parse::<i64>().ok()?;
    match parts.next() {
        None => (first >= 1).then_some((1, first)),
        Some(second_str) => {
            if parts.next().is_some() {
                return None;
            }
            let second = second_str.parse::<i64>().ok()?;
            (first <= second).then_some((first, second))
        }
    }
}

/// Parses `NdM` or `dM` (case-insensitive `d`) with `N` in `1..=DICE_MAX_COUNT` and `M` in
/// `2..=DICE_MAX_SIDES`.
#[must_use]
pub(crate) fn parse_dice_spec(token: &str) -> Option<(u32, u32)> {
    let d_pos = token.find(['d', 'D'])?;
    let count_str = &token[..d_pos];
    let sides_str = &token[d_pos + 1..];
    if sides_str.is_empty() || !sides_str.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let count = if count_str.is_empty() {
        1
    } else {
        if !count_str.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        count_str.parse::<u32>().ok()?
    };
    let sides = sides_str.parse::<u32>().ok()?;
    if !(1..=DICE_MAX_COUNT).contains(&count) || !(2..=DICE_MAX_SIDES).contains(&sides) {
        return None;
    }
    Some((count, sides))
}

fn parse_password_len(rest: &str) -> Option<usize> {
    if rest.is_empty() || !rest.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let len = rest.parse::<usize>().ok()?;
    (PASSWORD_MIN_LEN..=PASSWORD_MAX_LEN)
        .contains(&len)
        .then_some(len)
}

/// Flips a fair coin.
pub(crate) fn flip_coin(src: &mut impl ByteSource) -> &'static str {
    if draw_u64_below(src, 2) == 0 {
        "Heads"
    } else {
        "Tails"
    }
}

/// Rolls `count` dice of `sides` faces each, writing the `"NdM: r1 + r2"` subtitle (truncated at
/// `DICE_SUBTITLE_MAX_CHARS` with `"…"`) into `subtitle_out`, and returning the total.
pub(crate) fn roll_dice(
    src: &mut impl ByteSource,
    count: u32,
    sides: u32,
    subtitle_out: &mut String,
) -> u64 {
    subtitle_out.clear();
    let _ = write!(subtitle_out, "{count}d{sides}: ");
    let mut total: u64 = 0;
    let max_face = i64::from(sides);
    for i in 0..count {
        let face = draw_i64_range(src, 1, max_face);
        total += u64::try_from(face).unwrap_or(0);
        if i > 0 {
            subtitle_out.push_str(" + ");
        }
        let _ = write!(subtitle_out, "{face}");
    }
    truncate_chars(subtitle_out, DICE_SUBTITLE_MAX_CHARS);
    total
}

fn truncate_chars(text: &mut String, max_chars: usize) {
    if let Some((byte_idx, _)) = text.char_indices().nth(max_chars) {
        text.truncate(byte_idx);
        text.push('…');
    }
}

#[cfg(test)]
mod tests {
    use super::{KeywordQuery, flip_coin, parse_keyword_query, roll_dice};
    use crate::devtools::random::tests::TEST_KEY;
    use crate::devtools::random::{RandomStream, draw_i64_range};

    #[test]
    fn keyword_grammar_accepts_and_refuses_expected_inputs() {
        let accepted = [
            ("random 6", KeywordQuery::Random { min: 1, max: 6 }),
            ("rand 1 6", KeywordQuery::Random { min: 1, max: 6 }),
            ("random -5 5", KeywordQuery::Random { min: -5, max: 5 }),
            (
                "random 9223372036854775807 9223372036854775807",
                KeywordQuery::Random {
                    min: i64::MAX,
                    max: i64::MAX,
                },
            ),
            (
                "random -9223372036854775808 9223372036854775807",
                KeywordQuery::Random {
                    min: i64::MIN,
                    max: i64::MAX,
                },
            ),
            ("2d6", KeywordQuery::Dice { count: 2, sides: 6 }),
            (
                "d20",
                KeywordQuery::Dice {
                    count: 1,
                    sides: 20,
                },
            ),
            (
                "D20",
                KeywordQuery::Dice {
                    count: 1,
                    sides: 20,
                },
            ),
            ("dice 2d6", KeywordQuery::Dice { count: 2, sides: 6 }),
            (
                "roll d20",
                KeywordQuery::Dice {
                    count: 1,
                    sides: 20,
                },
            ),
            (
                "100d1000",
                KeywordQuery::Dice {
                    count: 100,
                    sides: 1000,
                },
            ),
            ("password 32", KeywordQuery::Password { len: 32 }),
            ("pw 8", KeywordQuery::Password { len: 8 }),
            ("pwgen 128", KeywordQuery::Password { len: 128 }),
        ];
        for (input, expected) in accepted {
            assert_eq!(parse_keyword_query(input), Some(expected), "input: {input}");
        }

        let refused = [
            "",
            "   ",
            "random",
            "rand",
            "dice",
            "roll",
            "password",
            "pw",
            "pwgen",
            "0d6",
            "101d6",
            "d1",
            "d1001",
            "2d6 extra",
            "dice 0d6",
            "roll 2d6 3d6",
            "random 0",
            "random -1",
            "random 5 1",
            "random x",
            "random 1 2 3",
            "random 9223372036854775808",
            "random -9223372036854775809 0",
            "password 7",
            "password 129",
            "password -8",
            "password abc",
            "password 16 extra",
        ];
        for input in refused {
            assert_eq!(parse_keyword_query(input), None, "should refuse: {input}");
        }
    }

    #[test]
    fn pinned_first_three_query_values_under_test_key() {
        let stream = RandomStream::new(TEST_KEY);
        let mut r1 = stream.row_reader(1, "random", "1..=6");
        let mut r2 = stream.row_reader(2, "random", "1..=6");
        let mut r3 = stream.row_reader(3, "random", "1..=6");
        let nums = [
            draw_i64_range(&mut r1, 1, 6),
            draw_i64_range(&mut r2, 1, 6),
            draw_i64_range(&mut r3, 1, 6),
        ];
        assert_eq!(nums, [2, 3, 1]);

        let coins = [
            flip_coin(&mut stream.row_reader(1, "coin", "")),
            flip_coin(&mut stream.row_reader(2, "coin", "")),
            flip_coin(&mut stream.row_reader(3, "coin", "")),
        ];
        assert_eq!(coins, ["Tails", "Heads", "Tails"]);

        let mut sub1 = String::new();
        let mut sub2 = String::new();
        let mut sub3 = String::new();
        let rolls = [
            (
                roll_dice(&mut stream.row_reader(1, "dice", "2d6"), 2, 6, &mut sub1),
                sub1,
            ),
            (
                roll_dice(&mut stream.row_reader(2, "dice", "2d6"), 2, 6, &mut sub2),
                sub2,
            ),
            (
                roll_dice(&mut stream.row_reader(3, "dice", "2d6"), 2, 6, &mut sub3),
                sub3,
            ),
        ];
        assert_eq!(
            rolls,
            [
                (6, "2d6: 4 + 2".to_owned()),
                (5, "2d6: 1 + 4".to_owned()),
                (7, "2d6: 6 + 1".to_owned()),
            ]
        );
    }

    #[test]
    fn hundred_dice_subtitle_is_truncated_with_ellipsis() {
        let stream = RandomStream::new(TEST_KEY);
        let mut sub = String::new();
        let total = roll_dice(&mut stream.row_reader(1, "dice", "100d6"), 100, 6, &mut sub);
        assert!((100..=600).contains(&total));
        assert!(sub.ends_with('…'));
        assert_eq!(sub.chars().count(), 121);
    }
}
