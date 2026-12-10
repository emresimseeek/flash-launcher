//! Where a token stands: the call it sits in, the argument label it belongs to, the name it sets.

use super::lex::{Tok, Token, ident, is_punct, is_sign, number};
use super::words::{GEOMETRY_LABELS, LAYOUT_CALLS, LAYOUT_RECEIVERS, METRIC_WORDS};

/// Whether the `.` at `i` starts an implicit member (`= .labelColor`, `cond ? .a : .b`), not a
/// member access on a value (`field.textColor`, `value?.name`, a modifier on its own line).
pub(super) fn is_leading_dot(tokens: &[Token], i: usize) -> bool {
    let Some(dot) = tokens.get(i) else {
        return false;
    };
    if dot.tok != Tok::Punct('.') {
        return false;
    }
    match i.checked_sub(1).and_then(|p| tokens.get(p)).map(|t| &t.tok) {
        None => true,
        Some(Tok::Ident(name)) => matches!(name.as_str(), "return" | "case" | "in"),
        // An optional chain is written without a space, a ternary's branch with one.
        Some(Tok::Punct('?')) => dot.is_spaced,
        Some(Tok::Punct(c)) => matches!(c, '(' | '[' | ',' | ':' | '=' | '{'),
        Some(Tok::Num(_)) => false,
    }
}

/// The indexes of the `(` still open at token `i`, nearest first, up to the statement's start.
pub(super) fn open_parens(tokens: &[Token], i: usize) -> Vec<usize> {
    let mut out = Vec::new();
    let mut depth = 0usize;
    for back in (0..i).rev() {
        match tokens[back].tok {
            Tok::Punct(')') => depth += 1,
            Tok::Punct('(') if depth == 0 => out.push(back),
            Tok::Punct('(') => depth -= 1,
            Tok::Punct('{' | '}' | ';') => break,
            _ => {}
        }
    }
    out
}

/// The function called by the `(` at `paren`, if an identifier names it.
pub(super) fn callee(tokens: &[Token], paren: usize) -> Option<&str> {
    ident(paren.checked_sub(1).and_then(|p| tokens.get(p)))
}

/// The function whose argument list holds token `i`: the identifier before the nearest `(` that
/// is still open there.
pub(super) fn enclosing_call(tokens: &[Token], i: usize) -> Option<&str> {
    open_parens(tokens, i)
        .first()
        .and_then(|&paren| callee(tokens, paren))
}

/// Whether the nearest call around token `i` takes layout numbers: a geometry constructor, or a
/// function on a layout helper type.
pub(super) fn in_layout_call(tokens: &[Token], i: usize) -> bool {
    let Some(&paren) = open_parens(tokens, i).first() else {
        return false;
    };
    let Some(name) = callee(tokens, paren) else {
        return false;
    };
    let receiver = paren
        .checked_sub(3)
        .filter(|&r| is_punct(tokens.get(r + 1), '.'))
        .and_then(|r| ident(tokens.get(r)));
    LAYOUT_CALLS.contains(&name)
        || receiver.is_some_and(|r| LAYOUT_RECEIVERS.iter().any(|end| r.ends_with(end)))
}

pub(super) fn is_metric_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    METRIC_WORDS.iter().any(|w| lower.ends_with(w))
}

/// `name = -12`: a sign, then a non-zero number.
pub(super) fn is_set_to_signed_number(tokens: &[Token], i: usize) -> bool {
    is_punct(tokens.get(i + 1), '=')
        && is_sign(tokens.get(i + 2))
        && number(tokens.get(i + 3)).is_some_and(|v| v != 0.0)
}

/// Whether token `i` sits in an argument whose label is a geometry label, at any depth of its own
/// expression: walks back to the `,` or `(` that starts the argument.
pub(super) fn is_in_geometry_argument(tokens: &[Token], i: usize) -> bool {
    let mut depth = 0usize;
    for back in (0..i).rev() {
        match tokens[back].tok {
            Tok::Punct(')' | ']') => depth += 1,
            Tok::Punct('(' | '[') if depth > 0 => depth -= 1,
            Tok::Punct('(' | '[' | '{' | '}' | ';') => return false,
            Tok::Punct(',') if depth == 0 => return false,
            Tok::Punct(':') if depth == 0 => {
                // A ternary's `:` has a value before it; a label's has the label and then `(` or `,`.
                let label = back.checked_sub(1).and_then(|p| ident(tokens.get(p)));
                let opener = back.checked_sub(2).map(|p| &tokens[p].tok);
                if label.is_some_and(|l| GEOMETRY_LABELS.contains(&l))
                    && matches!(opener, Some(Tok::Punct('(' | ',')))
                {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}
