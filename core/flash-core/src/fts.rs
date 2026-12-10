//! Shared FTS5 query builder used by clipboard history and screenshot text search.

use flash_search::FoldedQuery;

/// Minimum chars in the final FTS5 token before adding `*`: a 1-char prefix merges every matching
/// doclist before yielding the first row, so no checkpoint could cut it.
const MIN_PREFIX_CHARS: usize = 2;

/// Writes the FTS5 query for `folded` into `out`: every atom with an alphanumeric char is quoted
/// with its `"` doubled, so no FTS5 syntax (`AND`, `:`, `-`, `*`, `^`) can leak in, and `*`
/// follows the last one. Returns `false` when nothing is left to ask, or when the last token of
/// the last kept atom is a single char (unicode61 splits `e-m` into `e` and `m`, and `*` binds to
/// `m` only): a one-char prefix merges every matching doclist before the first row, so no
/// checkpoint could cut it, and the RAM phase already covers one-letter queries.
pub(crate) fn build_query(folded: &FoldedQuery, out: &mut String) -> bool {
    out.clear();
    let mut last_chars = 0_usize;
    for atom in folded.atoms() {
        let tail = last_token_chars(atom);
        if tail == 0 {
            continue;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push('"');
        for c in atom.chars() {
            if c == '"' {
                out.push('"');
            }
            out.push(c);
        }
        out.push('"');
        last_chars = tail;
    }
    if out.is_empty() || last_chars < MIN_PREFIX_CHARS {
        out.clear();
        return false;
    }
    out.push('*');
    true
}

/// Chars of the last alphanumeric run in `atom`, which unicode61 makes its last token; trailing
/// symbols are skipped (`inv*` ends in `inv`). 0 when the atom has no alphanumeric char.
fn last_token_chars(atom: &str) -> usize {
    let mut run = 0_usize;
    let mut last = 0_usize;
    for c in atom.chars() {
        if c.is_alphanumeric() {
            run += 1;
            last = run;
        } else {
            run = 0;
        }
    }
    last
}

#[cfg(test)]
mod tests {
    use flash_search::FoldedQuery;

    use super::build_query;

    fn fts(raw: &str) -> Option<String> {
        let mut q = FoldedQuery::new();
        q.set(raw);
        let mut out = String::from("junk");
        build_query(&q, &mut out).then_some(out)
    }

    #[test]
    fn every_atom_is_quoted_and_the_last_is_a_prefix() {
        assert_eq!(
            fts("invoice march").as_deref(),
            Some("\"invoice\" \"march\"*")
        );
        assert_eq!(fts("İnv").as_deref(), Some("\"inv\"*"));
    }

    #[test]
    fn syntax_stays_literal() {
        assert_eq!(
            fts("say \"hi\"").as_deref(),
            Some("\"say\" \"\"\"hi\"\"\"*")
        );
        assert_eq!(
            fts("this AND that").as_deref(),
            Some("\"this\" \"and\" \"that\"*")
        );
        assert_eq!(fts("body:foo").as_deref(), Some("\"body:foo\"*"));
        assert_eq!(fts("-foo").as_deref(), Some("\"-foo\"*"));
        assert_eq!(fts("inv*").as_deref(), Some("\"inv*\"*"));
        assert_eq!(fts("!^bar").as_deref(), Some("\"!^bar\"*"));
    }

    #[test]
    fn query_without_alphanumeric_atoms_asks_nothing() {
        assert_eq!(fts("++ --"), None);
        assert_eq!(fts(""), None);
    }

    #[test]
    fn query_with_one_char_last_atom_asks_nothing() {
        assert_eq!(fts("c++"), None, "one alphanumeric char");
        assert_eq!(fts("invoice m"), None);
        // unicode61 splits an atom at symbols, and the `*` binds only to its last token.
        assert_eq!(fts("e-m"), None);
        assert_eq!(fts("a.b"), None);
    }

    #[test]
    fn symbol_only_atoms_are_dropped_and_multi_char_tokens_are_kept() {
        assert_eq!(fts("e-ma").as_deref(), Some("\"e-ma\"*"));
        assert_eq!(
            fts("ab ++").as_deref(),
            Some("\"ab\"*"),
            "symbol-only atoms are dropped"
        );
    }
}
