//! The rules: what makes an identifier, an implicit member or a number a hard-coded UI value.

use super::context::{
    callee, enclosing_call, in_layout_call, is_in_geometry_argument, is_leading_dot,
    is_metric_name, is_set_to_signed_number, open_parens,
};
use super::lex::{Tok, Token, ident, is_punct, is_sign, number};
use super::words::{
    ADAPTER_BUILDERS, COLOR_CALLS, COLOR_TYPES, CONVERSIONS, FONT_CALLS, FONT_TYPES,
    GEOMETRY_LABELS, LAYOUT_MODIFIERS, METRIC_PROPERTIES, NAMED_STYLES, NOT_COLOURS, SYMBOL_SCALES,
    SYSTEM_FONTS, SYSTEM_SIZE_MODIFIERS, TEXT_STYLES, WEIGHTS,
};

/// The largest number that is a step or a half (`i + 1`, `width / 2`) rather than a metric, so an
/// offset, a product or a metric expression with only such numbers passes.
const MAX_STEP_COUNT: f64 = 2.0;

/// What the identifier rules ask about the identifier at one index, worked out once.
pub(super) struct IdentAt<'a> {
    pub(super) i: usize,
    pub(super) name: &'a str,
    pub(super) line: usize,
    pub(super) prev: Option<&'a Token>,
    pub(super) next: Option<&'a Token>,
    /// The identifier after a `.` that follows this one: `Font.headline` and `NSFont.Weight.bold`
    /// name a member of a type, not an implicit member.
    pub(super) member: Option<&'a str>,
    /// `name = 12`: set to a non-zero number, not compared with one.
    pub(super) is_set_to_number: bool,
}

impl<'a> IdentAt<'a> {
    pub(super) fn new(tokens: &'a [Token], i: usize, name: &'a str) -> IdentAt<'a> {
        let next = tokens.get(i + 1);
        IdentAt {
            i,
            name,
            line: tokens[i].line,
            prev: i.checked_sub(1).and_then(|p| tokens.get(p)),
            next,
            member: if is_punct(next, '.') {
                ident(tokens.get(i + 2))
            } else {
                None
            },
            is_set_to_number: is_punct(next, '=')
                && !is_punct(tokens.get(i + 2), '=')
                && number(tokens.get(i + 2)).is_some_and(|v| v != 0.0),
        }
    }
}

/// The tokens inside the parentheses that open at `open`, nested ones included.
fn tokens_in_call(tokens: &[Token], open: usize) -> impl Iterator<Item = &Token> {
    let mut depth = 0usize;
    tokens[open..]
        .iter()
        .take_while(move |inner| match inner.tok {
            Tok::Punct('(') => {
                depth += 1;
                true
            }
            Tok::Punct(')') => {
                depth -= 1;
                depth > 0
            }
            _ => true,
        })
}

/// The findings of an identifier: colours built in place, metric properties and constants set to
/// numbers, layout modifiers with numbers, and named font weights.
pub(super) fn ident_rules(tokens: &[Token], at: &IdentAt<'_>, add: &mut dyn FnMut(usize, String)) {
    let IdentAt {
        i,
        name,
        line,
        prev,
        next,
        is_set_to_number,
        ..
    } = *at;
    if name.ends_with("Color")
        && is_punct(next, '=')
        && !is_punct(tokens.get(i + 2), '=')
        && is_leading_dot(tokens, i + 2)
        && ident(tokens.get(i + 3)).is_some_and(|m| m != "clear")
    {
        add(
            line,
            format!("{name} set to a system colour; use a token colour"),
        );
    }
    if is_metric_name(name) && (is_set_to_number || is_set_to_signed_number(tokens, i)) {
        add(line, format!("{name} set to a number; use a token"));
    }
    if matches!(name, "fontWeight" | "bold") && is_punct(prev, '.') && is_punct(next, '(') {
        add(
            line,
            format!(".{name}() sets a weight by name; use a token font"),
        );
    }
    if COLOR_TYPES.contains(&name) && (is_punct(next, '.') || is_punct(next, '(')) {
        add(
            line,
            format!("a colour built in place ({name}); use the token adapter"),
        );
    }
    if name == "withAlphaComponent" {
        add(
            line,
            "a colour with its own alpha; use a token colour".to_owned(),
        );
    }
    if METRIC_PROPERTIES.contains(&name) && is_set_to_number {
        add(line, format!("{name} set to a number; use a token"));
    }
    if CONVERSIONS.contains(&name) && is_punct(prev, ':') && is_set_to_number {
        add(line, "a CGFloat constant; use a token".to_owned());
    }
    if LAYOUT_MODIFIERS.contains(&name) && is_punct(prev, '.') && is_punct(next, '(') {
        for inner in tokens_in_call(tokens, i + 1) {
            if matches!(inner.tok, Tok::Num(v) if v != 0.0) {
                add(inner.line, format!(".{name} with a number; use a token"));
            }
        }
    }
    if name == "weight"
        && is_punct(next, ':')
        && is_leading_dot(tokens, i + 2)
        && ident(tokens.get(i + 3)).is_some_and(|w| WEIGHTS.contains(&w) || w == "init")
    {
        add(line, "a font weight by name; use a token weight".to_owned());
    }
}

/// The findings of an identifier that names a system font, size, style or weight.
pub(super) fn system_style_rules(at: &IdentAt<'_>, add: &mut dyn FnMut(usize, String)) {
    let IdentAt {
        name,
        line,
        prev,
        next,
        member,
        ..
    } = *at;
    if name == "Font" && member.is_some_and(|m| TEXT_STYLES.contains(&m)) {
        add(line, "a text style by name; use a token font".to_owned());
    }
    if name == "Weight" && member.is_some_and(|m| WEIGHTS.contains(&m)) {
        add(line, "a font weight by name; use a token weight".to_owned());
    }
    if SYSTEM_FONTS.contains(&name) && is_punct(prev, '.') {
        add(
            line,
            format!("the system font or size .{name}; use a token font"),
        );
    }
    if SYSTEM_SIZE_MODIFIERS.contains(&name) && is_punct(prev, '.') && is_punct(next, '(') {
        add(
            line,
            format!(".{name}() picks a system size; use a token size"),
        );
    }
}

/// The findings of an identifier that sets a position, returns or computes a literal metric, or
/// declares a floating-point constant.
pub(super) fn metric_literal_rules(
    tokens: &[Token],
    at: &IdentAt<'_>,
    add: &mut dyn FnMut(usize, String),
) {
    let IdentAt {
        i,
        name,
        line,
        prev,
        next,
        is_set_to_number,
        ..
    } = *at;
    // `frame.origin.x = 16` and `insets.top = 8`: a position or inset set to a number.
    if matches!(name, "x" | "y" | "top" | "left" | "bottom" | "right")
        && is_punct(prev, '.')
        && (is_set_to_number || is_set_to_signed_number(tokens, i))
    {
        add(line, format!(".{name} set to a number; use a token"));
    }
    // `var rowHeight: CGFloat { 38 }`: a computed metric that returns a literal.
    if CONVERSIONS.contains(&name) && is_punct(next, '{') {
        let sign = usize::from(is_sign(tokens.get(i + 2)));
        if number(tokens.get(i + 2 + sign)).is_some_and(|v| v != 0.0)
            && is_punct(tokens.get(i + 3 + sign), '}')
        {
            add(line, format!("a {name} that returns a number; use a token"));
        }
    }
    // `return 38.0`: a floating-point literal handed back is a metric like a constant set to one.
    if name == "return" {
        let sign = usize::from(is_sign(next));
        let value = tokens.get(i + 1 + sign);
        if value.is_some_and(|t| t.is_float && t.line == line)
            && number(value).is_some_and(|v| v != 0.0)
        {
            add(
                line,
                "a floating-point literal returned; use a token".to_owned(),
            );
        }
    }
    if (is_metric_name(name) || METRIC_PROPERTIES.contains(&name))
        && is_set_from_a_literal(tokens, at)
    {
        add(line, format!("{name} set to a number; use a token"));
    }
    // `let side = 12.0`: a floating-point constant is a metric unless the allow list says not.
    if matches!(name, "let" | "var") && is_punct(tokens.get(i + 2), '=') {
        let sign = usize::from(is_sign(tokens.get(i + 3)));
        let value = tokens.get(i + 3 + sign);
        if ident(tokens.get(i + 1)).is_some()
            && value.is_some_and(|t| t.is_float)
            && number(value).is_some_and(|v| v != 0.0)
        {
            add(line, "a floating-point constant; use a token".to_owned());
        }
    }
}

/// `rowHeight = compact ? 40 : 58`: the identifier is set from an expression that holds a literal
/// over a step count. The statement ends with its line.
fn is_set_from_a_literal(tokens: &[Token], at: &IdentAt<'_>) -> bool {
    let IdentAt { i, line, next, .. } = *at;
    let is_typed_set = is_punct(next, ':')
        && ident(tokens.get(i + 2)).is_some()
        && is_punct(tokens.get(i + 3), '=')
        && !is_punct(tokens.get(i + 4), '=');
    let is_plain_set = is_punct(next, '=') && !is_punct(tokens.get(i + 2), '=');
    if !is_typed_set && !is_plain_set {
        return false;
    }
    let start = if is_typed_set { i + 4 } else { i + 2 };
    let statement: Vec<&Token> = tokens[start.min(tokens.len())..]
        .iter()
        .take_while(|t| t.line == line && t.tok != Tok::Punct(';') && t.tok != Tok::Punct('{'))
        .collect();
    // A divisor makes a share of a size (`width / 3`), which these rules leave alone.
    statement.iter().enumerate().any(|(k, t)| {
        matches!(t.tok, Tok::Num(v) if v > MAX_STEP_COUNT)
            && !(k >= 1 && statement[k - 1].tok == Tok::Punct('/'))
    })
}

/// The findings of an identifier that builds a colour, font or weight some way other than a
/// literal argument: the adapter's own builders and colour type, colour literals and mixes,
/// weights from raw values, a system size set as a property, and aliases of the style types.
pub(super) fn builder_rules(
    tokens: &[Token],
    at: &IdentAt<'_>,
    add: &mut dyn FnMut(usize, String),
) {
    let IdentAt {
        i,
        name,
        line,
        prev,
        next,
        member,
        ..
    } = *at;
    // The generated type is internal to the app, so any file could build a colour from it.
    if name == "FlashThemedColor" {
        add(
            line,
            "the token colour type outside the adapter; use a FlashColor or FlashStyle role"
                .to_owned(),
        );
    }
    if member.is_some_and(|m| ADAPTER_BUILDERS.contains(&(name, m))) {
        add(
            line,
            format!("{name} builder used outside the adapter; use a named role"),
        );
    }
    if name == "colorLiteral" && is_punct(prev, '#') {
        add(line, "a colour literal; use a token colour".to_owned());
    }
    if name == "blended" && is_punct(prev, '.') && is_punct(next, '(') {
        add(
            line,
            "a colour mixed in place; use a token colour".to_owned(),
        );
    }
    // `NSFont.Weight(rawValue: 0.3)`: a weight from a number.
    if name == "Weight" && is_punct(next, '(') {
        add(
            line,
            "a font weight from a number; use a token weight".to_owned(),
        );
    }
    // `ofSize: 0` asks for the system's default size, the same as `systemFontSize`.
    if name == "ofSize" && is_punct(next, ':') && number(tokens.get(i + 2)) == Some(0.0) {
        add(
            line,
            "the system font size (ofSize: 0); use a token font".to_owned(),
        );
    }
    // `.system(size: s, design: .monospaced)`: the tokens' family is the system font only.
    if name == "design"
        && is_punct(next, ':')
        && is_leading_dot(tokens, i + 2)
        && enclosing_call(tokens, i).is_some_and(|call| FONT_CALLS.contains(&call))
    {
        add(
            line,
            "a font design by name; the tokens' family is the system font".to_owned(),
        );
    }
    if SYSTEM_SIZE_MODIFIERS.contains(&name)
        && is_punct(next, '=')
        && !is_punct(tokens.get(i + 2), '=')
    {
        add(
            line,
            format!("{name} set picks a system size; use a token size"),
        );
    }
    if name == "typealias"
        && is_punct(tokens.get(i + 2), '=')
        && ident(tokens.get(i + 3))
            .is_some_and(|t| COLOR_TYPES.contains(&t) || FONT_TYPES.contains(&t))
    {
        add(
            line,
            "an alias of a colour or font type hides it from this scan; use the type's name"
                .to_owned(),
        );
    }
}

/// The findings of an implicit member at `i`: system colours and text styles.
pub(super) fn dot_rules(tokens: &[Token], i: usize, add: &mut dyn FnMut(usize, String)) {
    let Some(member) = ident(tokens.get(i + 1)) else {
        return;
    };
    let line = tokens[i].line;
    // `.systemRed` counts only where a colour goes: `.systemProcess` is an Apple event target.
    let is_system_named = member
        .strip_prefix("system")
        .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_uppercase()));
    let is_named = (NAMED_STYLES.contains(&member) || is_system_named)
        && enclosing_call(tokens, i).is_some_and(|call| COLOR_CALLS.contains(&call));
    let is_system = member.ends_with("Color") && !NOT_COLOURS.contains(&member);
    if is_named || is_system {
        add(
            line,
            format!("the system colour .{member}; use a token colour"),
        );
    }
    let calls: Vec<&str> = open_parens(tokens, i)
        .into_iter()
        .filter_map(|paren| callee(tokens, paren))
        .collect();
    if TEXT_STYLES.contains(&member) && calls.iter().any(|c| FONT_CALLS.contains(c)) {
        add(line, format!("the text style .{member}; use a token font"));
    }
    if SYMBOL_SCALES.contains(&member) && calls.first().is_some_and(|c| *c == "SymbolConfiguration")
    {
        add(
            line,
            format!("the symbol scale .{member}; use a token size"),
        );
    }
    if WEIGHTS.contains(&member) && calls.first().is_some_and(|c| *c == "weight") {
        add(
            line,
            format!("the font weight .{member}; use a token weight"),
        );
    }
}

/// The findings of the number at `i`: a geometry argument, or an offset added to a layout
/// expression.
pub(super) fn number_rules(
    tokens: &[Token],
    i: usize,
    value: f64,
    add: &mut dyn FnMut(usize, String),
) {
    let line = tokens[i].line;
    let is_signed = i >= 1 && is_sign(tokens.get(i - 1));
    // `label: 12` or `label: -12`.
    let back = if is_signed { i - 1 } else { i };
    if back >= 2
        && is_punct(tokens.get(back - 1), ':')
        && ident(tokens.get(back - 2)).is_some_and(|l| GEOMETRY_LABELS.contains(&l))
    {
        add(
            line,
            "a size or position as a number; use a token".to_owned(),
        );
    }
    // `height: fallback ?? 24` and `height: compact ? 40 : 58`: a literal anywhere in a geometry
    // argument.
    let is_divisor = i >= 1 && is_punct(tokens.get(i - 1), '/');
    if value > MAX_STEP_COUNT && !is_divisor && is_in_geometry_argument(tokens, i) {
        add(
            line,
            "a size or position as a number; use a token".to_owned(),
        );
    }
    // `bounds.width - 10`: an offset added to a layout expression.
    if is_signed
        && value > MAX_STEP_COUNT
        && i >= 2
        && matches!(
            tokens[i - 2].tok,
            Tok::Ident(_) | Tok::Num(_) | Tok::Punct(')' | ']')
        )
    {
        add(line, "an offset as a number; use a token".to_owned());
    }
    // `10 + bounds.width`: the same offset written first. A product's or quotient's number belongs
    // to that operation, not to the sum.
    let is_before_operator = matches!(
        tokens.get(i + 1),
        Some(Token {
            tok: Tok::Punct('+' | '-'),
            is_spaced: true,
            ..
        })
    ) && tokens.get(i + 2).is_some_and(|t| t.is_spaced)
        && !(i >= 1 && (is_punct(tokens.get(i - 1), '*') || is_punct(tokens.get(i - 1), '/')));
    if is_before_operator && value > MAX_STEP_COUNT {
        add(line, "an offset as a number; use a token".to_owned());
    }
    // `RowLayout.centred(24, in: row)` and `NSMakeSize(300, 200)`: an unlabelled layout argument.
    let is_unlabelled = back >= 1
        && (is_punct(tokens.get(back - 1), '(') || is_punct(tokens.get(back - 1), ','))
        && (is_punct(tokens.get(i + 1), ',') || is_punct(tokens.get(i + 1), ')'));
    if is_unlabelled && in_layout_call(tokens, i) {
        add(
            line,
            "a size or position as a number; use a token".to_owned(),
        );
    }
    // `height += 28` and `rows * 40`: a metric added in place or scaled by a count.
    let is_compound = i >= 2
        && is_punct(tokens.get(i - 1), '=')
        && (is_punct(tokens.get(i - 2), '+') || is_punct(tokens.get(i - 2), '-'));
    let is_product = i >= 1 && is_punct(tokens.get(i - 1), '*');
    if (is_compound || is_product) && value > MAX_STEP_COUNT {
        add(
            line,
            "a metric as a number in arithmetic; use a token".to_owned(),
        );
    }
}
