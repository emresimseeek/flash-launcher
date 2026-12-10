//! Regex literal, character class, and AST parser for the linear-time Thompson NFA engine.

/// Maximum accepted regex pattern byte length.
pub const MAX_PATTERN_BYTES: usize = 512;
/// Maximum explicit repetition count in `{n}` or `{n,m}` quantifiers.
pub(super) const MAX_REPEAT_BOUND: usize = 32;
/// Maximum nested group depth while parsing a pattern.
const MAX_GROUP_DEPTH: usize = 32;
/// Maximum number of explicit capturing groups `$1..=$16`.
pub const MAX_CAPTURES: usize = 16;

/// Parsed regex flags from `/pattern/flags`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RegexFlags(u8);

impl RegexFlags {
    const GLOBAL: u8 = 1 << 0;
    const CASE_INSENSITIVE: u8 = 1 << 1;
    const MULTILINE: u8 = 1 << 2;
    const DOT_ALL: u8 = 1 << 3;

    /// Builds flags from explicit `global` and `case_insensitive` toggles.
    #[must_use]
    pub const fn from_parts(global: bool, case_insensitive: bool) -> Self {
        let mut bits = 0_u8;
        if global {
            bits |= Self::GLOBAL;
        }
        if case_insensitive {
            bits |= Self::CASE_INSENSITIVE;
        }
        Self(bits)
    }

    /// `g`: find all non-overlapping matches instead of stopping at the first.
    #[must_use]
    pub const fn global(self) -> bool {
        self.0 & Self::GLOBAL != 0
    }

    /// `i`: case-insensitive character matching.
    #[must_use]
    pub const fn case_insensitive(self) -> bool {
        self.0 & Self::CASE_INSENSITIVE != 0
    }

    /// `m`: `^` and `$` also match after/before `\n`.
    #[must_use]
    pub const fn multiline(self) -> bool {
        self.0 & Self::MULTILINE != 0
    }

    /// `s`: `.` also matches `\n`.
    #[must_use]
    pub const fn dot_all(self) -> bool {
        self.0 & Self::DOT_ALL != 0
    }

    /// Canonical lowercase flag summary string (e.g. `"g, i"`).
    #[must_use]
    pub fn summary(self) -> String {
        let mut parts = Vec::new();
        if self.global() {
            parts.push("g");
        }
        if self.case_insensitive() {
            parts.push("i");
        }
        if self.multiline() {
            parts.push("m");
        }
        if self.dot_all() {
            parts.push("s");
        }
        parts.join(", ")
    }
}

/// Regex syntax or limit error with 0-based byte offset within the pattern.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegexError {
    /// 0-based byte offset inside the pattern (or literal input).
    pub pos: usize,
    /// Human-readable diagnostic.
    pub message: String,
}

/// One regex match over UTF-8 byte offsets in the sample text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegexMatch {
    /// Inclusive UTF-8 start byte offset in sample text.
    pub start: usize,
    /// Exclusive UTF-8 end byte offset in sample text.
    pub end: usize,
    /// Captured substring (without matched prefix), one entry per `$1..$N`.
    pub groups: Vec<Option<String>>,
}

/// Parses `/pattern/[flags] sample_text` into `(pattern, flags, sample_text)`.
pub fn parse_regex_literal(raw: &str) -> Result<(&str, RegexFlags, &str), RegexError> {
    let trimmed = raw.trim_start();
    if !trimmed.starts_with('/') {
        return Err(RegexError {
            pos: 0,
            message: "regex literal must start with '/'".to_owned(),
        });
    }
    let bytes = trimmed.as_bytes();
    let mut i = 1_usize;
    let mut in_class = false;
    let mut close_at = None;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\\' {
            i = i.saturating_add(2);
            continue;
        }
        if b == b'[' && !in_class {
            in_class = true;
        } else if b == b']' && in_class {
            in_class = false;
        } else if b == b'/' && !in_class {
            close_at = Some(i);
            break;
        }
        i += 1;
    }
    let Some(end_slash) = close_at else {
        return Err(RegexError {
            pos: trimmed.len(),
            message: "unterminated '/' regex literal".to_owned(),
        });
    };
    let pattern = &trimmed[1..end_slash];
    let after = &trimmed[end_slash + 1..];
    let flag_end = after
        .find(|c: char| c.is_whitespace())
        .unwrap_or(after.len());
    let flag_str = &after[..flag_end];
    let mut flags = RegexFlags::default();
    for (offset, ch) in flag_str.char_indices() {
        match ch {
            'g' => flags.0 |= RegexFlags::GLOBAL,
            'i' => flags.0 |= RegexFlags::CASE_INSENSITIVE,
            'm' => flags.0 |= RegexFlags::MULTILINE,
            's' => flags.0 |= RegexFlags::DOT_ALL,
            _ => {
                return Err(RegexError {
                    pos: end_slash + 1 + offset,
                    message: format!("unknown flag '{ch}' (supported: g, i, m, s)"),
                });
            }
        }
    }
    let sample = after[flag_end..]
        .strip_prefix(' ')
        .unwrap_or(after[flag_end..].trim_start());
    Ok((pattern, flags, sample))
}

#[derive(Debug, Clone)]
pub(super) enum Shorthand {
    Digit,
    NonDigit,
    Word,
    NonWord,
    Space,
    NonSpace,
}

#[derive(Debug, Clone)]
pub(super) enum CharMatcher {
    Literal(char),
    Any {
        dot_all: bool,
    },
    Shorthand(Shorthand),
    Class {
        negated: bool,
        ranges: Vec<(char, char)>,
        shorthands: Vec<Shorthand>,
    },
}

impl CharMatcher {
    pub(super) fn matches(&self, ch: char, case_insensitive: bool) -> bool {
        match self {
            CharMatcher::Literal(expected) => eq_char(*expected, ch, case_insensitive),
            CharMatcher::Any { dot_all } => *dot_all || ch != '\n',
            CharMatcher::Shorthand(s) => match_shorthand(s, ch),
            CharMatcher::Class {
                negated,
                ranges,
                shorthands,
            } => {
                let mut hit = shorthands.iter().any(|s| match_shorthand(s, ch));
                if !hit {
                    hit = ranges
                        .iter()
                        .any(|&(lo, hi)| in_range(ch, lo, hi, case_insensitive));
                }
                if *negated { !hit } else { hit }
            }
        }
    }
}

fn eq_char(a: char, b: char, case_insensitive: bool) -> bool {
    if a == b {
        return true;
    }
    if !case_insensitive {
        return false;
    }
    if a.is_ascii() && b.is_ascii() {
        a.eq_ignore_ascii_case(&b)
    } else {
        a.to_lowercase().eq(b.to_lowercase())
    }
}

fn in_range(ch: char, lo: char, hi: char, case_insensitive: bool) -> bool {
    if ch >= lo && ch <= hi {
        return true;
    }
    if !case_insensitive {
        return false;
    }
    let ch_low = ch.to_ascii_lowercase();
    let lo_low = lo.to_ascii_lowercase();
    let hi_low = hi.to_ascii_lowercase();
    if ch.is_ascii()
        && lo.is_ascii()
        && hi.is_ascii()
        && lo_low <= hi_low
        && ch_low >= lo_low
        && ch_low <= hi_low
    {
        return true;
    }
    for c in ch.to_lowercase() {
        let lo_l = lo.to_lowercase().next().unwrap_or(lo);
        let hi_l = hi.to_lowercase().next().unwrap_or(hi);
        if lo_l <= hi_l && c >= lo_l && c <= hi_l {
            return true;
        }
    }
    false
}

fn match_shorthand(s: &Shorthand, ch: char) -> bool {
    match s {
        Shorthand::Digit => ch.is_ascii_digit(),
        Shorthand::NonDigit => !ch.is_ascii_digit(),
        Shorthand::Word => ch.is_ascii_alphanumeric() || ch == '_',
        Shorthand::NonWord => !(ch.is_ascii_alphanumeric() || ch == '_'),
        Shorthand::Space => ch.is_whitespace(),
        Shorthand::NonSpace => !ch.is_whitespace(),
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) enum Anchor {
    Start,
    End,
    WordBoundary,
    NonWordBoundary,
}

#[derive(Debug, Clone)]
pub(super) enum Ast {
    Empty,
    Atom(CharMatcher),
    Anchor(Anchor),
    Concat(Vec<Ast>),
    Alt(Vec<Ast>),
    Group {
        index: Option<usize>,
        inner: Box<Ast>,
    },
    Repeat {
        inner: Box<Ast>,
        min: usize,
        max: Option<usize>,
        greedy: bool,
    },
}

pub(super) fn parse_pattern(pattern: &str, flags: RegexFlags) -> Result<(Ast, usize), RegexError> {
    if pattern.len() > MAX_PATTERN_BYTES {
        return Err(RegexError {
            pos: MAX_PATTERN_BYTES,
            message: format!("pattern exceeds {MAX_PATTERN_BYTES} bytes"),
        });
    }
    let mut parser = Parser {
        src: pattern,
        pos: 0,
        flags,
        captures: 0,
        depth: 0,
    };
    let ast = parser.parse_alt()?;
    if parser.pos < pattern.len() {
        return Err(RegexError {
            pos: parser.pos,
            message: "unexpected trailing token".to_owned(),
        });
    }
    Ok((ast, parser.captures))
}

struct Parser<'a> {
    src: &'a str,
    pos: usize,
    flags: RegexFlags,
    captures: usize,
    depth: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<char> {
        self.src[self.pos..].chars().next()
    }

    fn advance(&mut self) -> Option<char> {
        let ch = self.peek()?;
        self.pos += ch.len_utf8();
        Some(ch)
    }

    fn syntax_error(pos: usize, msg: impl Into<String>) -> RegexError {
        RegexError {
            pos,
            message: msg.into(),
        }
    }

    fn parse_alt(&mut self) -> Result<Ast, RegexError> {
        let mut branches = vec![self.parse_concat()?];
        while self.peek() == Some('|') {
            self.advance();
            branches.push(self.parse_concat()?);
        }
        if branches.len() == 1 {
            Ok(branches.pop().unwrap_or(Ast::Empty))
        } else {
            Ok(Ast::Alt(branches))
        }
    }

    fn parse_concat(&mut self) -> Result<Ast, RegexError> {
        let mut items = Vec::new();
        while let Some(ch) = self.peek() {
            if ch == '|' || ch == ')' {
                break;
            }
            items.push(self.parse_quantified()?);
        }
        match items.len() {
            0 => Ok(Ast::Empty),
            1 => Ok(items.pop().unwrap_or(Ast::Empty)),
            _ => Ok(Ast::Concat(items)),
        }
    }

    fn parse_quantified(&mut self) -> Result<Ast, RegexError> {
        let item_pos = self.pos;
        let mut node = self.parse_atom()?;
        if let Some(ch) = self.peek() {
            let bounds = match ch {
                '*' => {
                    self.advance();
                    Some((0, None))
                }
                '+' => {
                    self.advance();
                    Some((1, None))
                }
                '?' => {
                    self.advance();
                    Some((0, Some(1)))
                }
                '{' => self.try_parse_braced_quantifier()?,
                _ => None,
            };
            if let Some((min, max)) = bounds {
                if matches!(node, Ast::Anchor(_)) {
                    return Err(Self::syntax_error(
                        item_pos,
                        "quantifier cannot follow an anchor",
                    ));
                }
                let greedy = if self.peek() == Some('?') {
                    self.advance();
                    false
                } else {
                    true
                };
                if let Some(next) = self.peek() {
                    let is_chained = match next {
                        '*' | '+' | '?' => true,
                        '{' => {
                            let save = self.pos;
                            let res = self.try_parse_braced_quantifier()?;
                            self.pos = save;
                            res.is_some()
                        }
                        _ => false,
                    };
                    if is_chained {
                        return Err(Self::syntax_error(
                            self.pos,
                            "chained quantifiers are not supported",
                        ));
                    }
                }
                node = Ast::Repeat {
                    inner: Box::new(node),
                    min,
                    max,
                    greedy,
                };
            }
        }
        Ok(node)
    }

    fn try_parse_braced_quantifier(
        &mut self,
    ) -> Result<Option<(usize, Option<usize>)>, RegexError> {
        let save = self.pos;
        self.advance(); // consume '{'
        let Some(min) = self.read_uint() else {
            self.pos = save;
            return Ok(None);
        };
        let max = match self.peek() {
            Some('}') => {
                self.advance();
                Some(min)
            }
            Some(',') => {
                self.advance();
                if self.peek() == Some('}') {
                    self.advance();
                    None
                } else if let Some(upper) = self.read_uint() {
                    if self.peek() != Some('}') {
                        self.pos = save;
                        return Ok(None);
                    }
                    self.advance();
                    if upper < min {
                        return Err(Self::syntax_error(
                            save,
                            "quantifier max is smaller than min",
                        ));
                    }
                    Some(upper)
                } else {
                    self.pos = save;
                    return Ok(None);
                }
            }
            _ => {
                self.pos = save;
                return Ok(None);
            }
        };
        if min > MAX_REPEAT_BOUND || max.is_some_and(|m| m > MAX_REPEAT_BOUND) {
            return Err(Self::syntax_error(
                save,
                format!("repetition count exceeds limit ({MAX_REPEAT_BOUND})"),
            ));
        }
        Ok(Some((min, max)))
    }

    fn read_uint(&mut self) -> Option<usize> {
        let start = self.pos;
        let mut val = 0_usize;
        while let Some(ch) = self.peek() {
            let Some(digit) = ch.to_digit(10) else {
                break;
            };
            self.advance();
            val = val.saturating_mul(10).saturating_add(digit as usize);
        }
        (self.pos > start).then_some(val)
    }

    fn parse_atom(&mut self) -> Result<Ast, RegexError> {
        let pos = self.pos;
        let Some(ch) = self.advance() else {
            return Err(Self::syntax_error(pos, "unexpected end of pattern"));
        };
        match ch {
            '*' | '+' | '?' => Err(Self::syntax_error(
                pos,
                format!("nothing to repeat before '{ch}'"),
            )),
            ')' => Err(Self::syntax_error(pos, "unmatched closing ')'")),
            '^' => Ok(Ast::Anchor(Anchor::Start)),
            '$' => Ok(Ast::Anchor(Anchor::End)),
            '.' => Ok(Ast::Atom(CharMatcher::Any {
                dot_all: self.flags.dot_all(),
            })),
            '(' => self.parse_group(pos),
            '[' => self.parse_class(pos),
            '\\' => self.parse_escape(pos),
            literal => Ok(Ast::Atom(CharMatcher::Literal(literal))),
        }
    }

    fn parse_group(&mut self, open_pos: usize) -> Result<Ast, RegexError> {
        if self.depth >= MAX_GROUP_DEPTH {
            return Err(Self::syntax_error(open_pos, "group nesting exceeds limit"));
        }
        self.depth += 1;
        let index = if self.src[self.pos..].starts_with("?:") {
            self.pos += 2;
            None
        } else if self.src[self.pos..].starts_with('?') {
            return Err(Self::syntax_error(self.pos, "unsupported group modifier"));
        } else {
            if self.captures >= MAX_CAPTURES {
                return Err(Self::syntax_error(
                    open_pos,
                    format!("more than {MAX_CAPTURES} capture groups"),
                ));
            }
            self.captures += 1;
            Some(self.captures)
        };
        let inner = self.parse_alt()?;
        if self.peek() != Some(')') {
            return Err(Self::syntax_error(open_pos, "unclosed '(' group"));
        }
        self.advance();
        self.depth -= 1;
        Ok(Ast::Group {
            index,
            inner: Box::new(inner),
        })
    }

    fn parse_escape(&mut self, slash_pos: usize) -> Result<Ast, RegexError> {
        let Some(ch) = self.advance() else {
            return Err(Self::syntax_error(slash_pos, "trailing '\\' in pattern"));
        };
        match ch {
            'd' => Ok(Ast::Atom(CharMatcher::Shorthand(Shorthand::Digit))),
            'D' => Ok(Ast::Atom(CharMatcher::Shorthand(Shorthand::NonDigit))),
            'w' => Ok(Ast::Atom(CharMatcher::Shorthand(Shorthand::Word))),
            'W' => Ok(Ast::Atom(CharMatcher::Shorthand(Shorthand::NonWord))),
            's' => Ok(Ast::Atom(CharMatcher::Shorthand(Shorthand::Space))),
            'S' => Ok(Ast::Atom(CharMatcher::Shorthand(Shorthand::NonSpace))),
            'b' => Ok(Ast::Anchor(Anchor::WordBoundary)),
            'B' => Ok(Ast::Anchor(Anchor::NonWordBoundary)),
            'n' => Ok(Ast::Atom(CharMatcher::Literal('\n'))),
            'r' => Ok(Ast::Atom(CharMatcher::Literal('\r'))),
            't' => Ok(Ast::Atom(CharMatcher::Literal('\t'))),
            other => Ok(Ast::Atom(CharMatcher::Literal(other))),
        }
    }

    fn parse_class(&mut self, open_pos: usize) -> Result<Ast, RegexError> {
        let negated = if self.peek() == Some('^') {
            self.advance();
            true
        } else {
            false
        };
        let mut ranges = Vec::new();
        let mut shorthands = Vec::new();
        let mut first = true;
        while let Some(ch) = self.peek() {
            if ch == ']' && !first {
                self.advance();
                return Ok(Ast::Atom(CharMatcher::Class {
                    negated,
                    ranges,
                    shorthands,
                }));
            }
            first = false;
            match self.read_class_item()? {
                ClassItem::Single(lo) => {
                    if self.peek() == Some('-') && !self.src[self.pos + 1..].starts_with(']') {
                        let range_pos = self.pos;
                        self.advance(); // '-'
                        match self.read_class_item()? {
                            ClassItem::Single(hi) => {
                                if hi < lo {
                                    return Err(Self::syntax_error(
                                        range_pos,
                                        "character range out of order",
                                    ));
                                }
                                ranges.push((lo, hi));
                            }
                            ClassItem::Shorthand(_) => {
                                return Err(Self::syntax_error(
                                    range_pos,
                                    "invalid character class range",
                                ));
                            }
                        }
                    } else {
                        ranges.push((lo, lo));
                    }
                }
                ClassItem::Shorthand(sh) => shorthands.push(sh),
            }
        }
        Err(Self::syntax_error(open_pos, "unclosed '[' character class"))
    }

    fn read_class_item(&mut self) -> Result<ClassItem, RegexError> {
        let pos = self.pos;
        let Some(ch) = self.advance() else {
            return Err(Self::syntax_error(pos, "unclosed character class"));
        };
        if ch != '\\' {
            return Ok(ClassItem::Single(ch));
        }
        let Some(esc) = self.advance() else {
            return Err(Self::syntax_error(pos, "trailing '\\' in character class"));
        };
        Ok(match esc {
            'd' => ClassItem::Shorthand(Shorthand::Digit),
            'D' => ClassItem::Shorthand(Shorthand::NonDigit),
            'w' => ClassItem::Shorthand(Shorthand::Word),
            'W' => ClassItem::Shorthand(Shorthand::NonWord),
            's' => ClassItem::Shorthand(Shorthand::Space),
            'S' => ClassItem::Shorthand(Shorthand::NonSpace),
            'n' => ClassItem::Single('\n'),
            'r' => ClassItem::Single('\r'),
            't' => ClassItem::Single('\t'),
            other => ClassItem::Single(other),
        })
    }
}

enum ClassItem {
    Single(char),
    Shorthand(Shorthand),
}
