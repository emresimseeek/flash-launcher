//! One-pass character, word and line counting for the text scope.

use unicode_normalization::char::is_combining_mark;

/// The four counts computed in a single pass over the input text.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct TextCounts {
    /// User-perceived characters.
    pub(crate) chars: usize,
    /// User-perceived characters whose first scalar is not Unicode `White_Space`.
    pub(crate) chars_no_space: usize,
    /// Maximal non-whitespace runs containing at least one alphanumeric character.
    pub(crate) words: usize,
    /// Lines (0 for empty text; trailing line break does not add an extra line).
    pub(crate) lines: usize,
}

/// Computes all four counts in one pass over `text`.
#[must_use]
pub(crate) fn count_all(text: &str) -> TextCounts {
    if text.is_empty() {
        return TextCounts::default();
    }
    let mut chars = 0usize;
    let mut chars_no_space = 0usize;
    let mut words = 0usize;
    let mut newlines = 0usize;

    let mut has_prev = false;
    let mut prev_was_cr = false;
    let mut prev_was_zwj = false;
    let mut regional_run = 0usize;
    let mut in_word = false;
    let mut word_has_alnum = false;

    for c in text.chars() {
        if c == '\n' {
            newlines += 1;
        }
        // Word tracking: maximal non-whitespace runs with at least one alphanumeric scalar.
        if c.is_whitespace() {
            if in_word {
                if word_has_alnum {
                    words += 1;
                }
                in_word = false;
                word_has_alnum = false;
            }
        } else {
            in_word = true;
            if c.is_alphanumeric() {
                word_has_alnum = true;
            }
        }

        // User-perceived character boundaries.
        let is_ri = is_regional_indicator(c);
        let joins_prev = has_prev
            && (prev_was_zwj
                || (prev_was_cr && c == '\n')
                || is_combining_mark(c)
                || c == '\u{200D}'
                || is_variation_selector(c)
                || is_emoji_modifier(c)
                || is_tag_char(c)
                || (is_ri && regional_run % 2 == 1));

        if !joins_prev {
            chars += 1;
            if !c.is_whitespace() {
                chars_no_space += 1;
            }
        }

        if is_ri {
            regional_run = usize::from(!joins_prev);
        } else {
            regional_run = 0;
        }
        prev_was_zwj = c == '\u{200D}';
        prev_was_cr = c == '\r';
        has_prev = true;
    }

    if in_word && word_has_alnum {
        words += 1;
    }

    let trailing_break = text.ends_with('\n');
    let lines = newlines + 1 - usize::from(trailing_break);

    TextCounts {
        chars,
        chars_no_space,
        words,
        lines,
    }
}

const fn is_variation_selector(c: char) -> bool {
    matches!(c, '\u{FE00}'..='\u{FE0F}' | '\u{E0100}'..='\u{E01EF}')
}

const fn is_emoji_modifier(c: char) -> bool {
    matches!(c, '\u{1F3FB}'..='\u{1F3FF}')
}

const fn is_tag_char(c: char) -> bool {
    matches!(c, '\u{E0020}'..='\u{E007F}')
}

const fn is_regional_indicator(c: char) -> bool {
    matches!(c, '\u{1F1E6}'..='\u{1F1FF}')
}
