//! Edit distance of typo-tier hits: inside the Typo tier the candidate
//! nearest to what was typed ranks first, so "chorme" finds Google Chrome before an app that only
//! shares scattered letters with it.
//!
//! The distance is restricted Damerau-Levenshtein (optimal string alignment): insert, delete,
//! substitute and a swap of two neighbours each cost 1. It is measured over Unicode scalars
//! against the best-matching word prefix of the key, on fixed stack buffers.

use crate::query::FoldedQuery;

/// Atoms longer than this are not measured; their distance is [`UNMEASURED`].
const MAX_ATOM_CHARS: usize = 64;
/// The longest window compared with an atom: one char more than the atom.
const MAX_WINDOW_CHARS: usize = MAX_ATOM_CHARS + 1;
/// The distance of an atom that cannot be measured, and the cap of every sum.
pub(crate) const UNMEASURED: u8 = u8::MAX;

#[cfg(test)]
thread_local! {
    // Lets tests prove the distance runs only for typo-tier candidates.
    pub(crate) static CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The query's distance to `key`: the sum over its atoms, saturating at [`UNMEASURED`].
pub(crate) fn query_distance(q: &FoldedQuery, key: &str, word_starts: u64) -> u8 {
    q.atoms().fold(0_u8, |sum, atom| {
        sum.saturating_add(distance(atom, key, word_starts))
    })
}

/// The OSA distance of `atom` to the nearest window of `key`: for every word start `s` of the
/// key (bit `s` of `word_starts`, byte 0 always included) the key's first n-1, n or n+1 chars
/// from `s`, where n is the atom's length in chars, clipped at the key's end and never empty.
/// [`UNMEASURED`] when the atom is over 64 chars or no window exists.
pub(crate) fn distance(atom: &str, key: &str, word_starts: u64) -> u8 {
    #[cfg(test)]
    CALLS.with(|c| c.set(c.get() + 1));
    let mut a = ['\0'; MAX_ATOM_CHARS];
    let mut n = 0;
    for c in atom.chars() {
        let Some(slot) = a.get_mut(n) else {
            return UNMEASURED;
        };
        *slot = c;
        n += 1;
    }
    let a = &a[..n];
    if n == 0 || key.is_empty() {
        return if n == 0 { 0 } else { UNMEASURED };
    }
    let mut best = UNMEASURED;
    let mut bits = word_starts | 1;
    while bits != 0 {
        let at = bits.trailing_zeros() as usize;
        bits &= bits - 1;
        let Some(rest) = key.get(at..) else {
            continue;
        };
        let mut b = ['\0'; MAX_WINDOW_CHARS];
        let mut m = 0;
        for (slot, c) in b.iter_mut().zip(rest.chars().take(n + 1)) {
            *slot = c;
            m += 1;
        }
        if let Some(window) = b.get(..m)
            && let Some(d) = nearest_prefix(a, window)
        {
            best = best.min(d);
        }
    }
    best
}

/// The smallest OSA distance between `a` (n chars) and the prefixes of `b` of n-1, n and n+1
/// chars, each clipped to `b`'s length and never empty. `None` when `b` is empty.
fn nearest_prefix(a: &[char], b: &[char]) -> Option<u8> {
    let m = b.len();
    if m == 0 {
        return None;
    }
    let n = a.len();
    let last = osa_row(a, b);
    [n.saturating_sub(1), n, n + 1]
        .into_iter()
        .map(|len| len.clamp(1, m))
        .filter_map(|len| last.get(len).copied())
        .min()
}

/// The OSA distances of `a` to every prefix of `b` (entry j is `b`'s first j chars). One DP over
/// all of `b` gives them all in its last row. Three rows of at most 66 entries, on the stack;
/// values stay below 2 * 66, so `u8` never overflows.
fn osa_row(a: &[char], b: &[char]) -> [u8; MAX_WINDOW_CHARS + 1] {
    let m = b.len().min(MAX_WINDOW_CHARS);
    let mut rows = [[0_u8; MAX_WINDOW_CHARS + 1]; 3];
    for (j, cell) in rows[0].iter_mut().enumerate().take(m + 1) {
        *cell = to_u8_saturating(j);
    }
    for i in 1..=a.len() {
        let (cur, prev, prev2) = (i % 3, (i + 2) % 3, (i + 1) % 3);
        rows[cur][0] = to_u8_saturating(i);
        for j in 1..=m {
            let cost = u8::from(a[i - 1] != b[j - 1]);
            let mut d = (rows[prev][j] + 1)
                .min(rows[cur][j - 1] + 1)
                .min(rows[prev][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d = d.min(rows[prev2][j - 2] + 1);
            }
            rows[cur][j] = d;
        }
    }
    rows[a.len() % 3]
}

fn to_u8_saturating(n: usize) -> u8 {
    u8::try_from(n).unwrap_or(UNMEASURED)
}

#[cfg(test)]
mod tests {
    use super::{UNMEASURED, distance, osa_row, query_distance};
    use crate::query::FoldedQuery;
    use crate::test_support::key_set;

    fn key(title: &str) -> (String, u64) {
        let set = key_set(&[title]);
        (set.key(0).to_owned(), set.word_starts(0))
    }

    fn d(atom: &str, title: &str) -> u8 {
        let (k, ws) = key(title);
        distance(atom, &k, ws)
    }

    #[test]
    fn a_transposition_costs_one() {
        assert_eq!(d("chorme", "Chrome"), 1);
        assert_eq!(d("chorme", "Google Chrome"), 1);
        assert_eq!(d("slakc", "Slack"), 1);
        assert_eq!(d("chrome", "Google Chrome"), 0);
    }

    #[test]
    fn it_is_osa_not_unrestricted_damerau() {
        // OSA cannot edit a swapped pair again; unrestricted Damerau gives ca -> ac -> abc = 2.
        let a: Vec<char> = "ca".chars().collect();
        let b: Vec<char> = "abc".chars().collect();
        assert_eq!(osa_row(&a, &b)[3], 3);
        // Against word prefixes the nearest window is "a" (one delete).
        assert_eq!(d("ca", "abc"), 1);
    }

    #[test]
    fn windows_are_one_char_shorter_or_longer() {
        // "telegarm" against "telegram" (n), a dropped char against "slack" (n+1).
        assert_eq!(d("telegarm", "Telegram"), 1);
        assert_eq!(d("slck", "Slack"), 1);
        assert_eq!(d("slacks", "Slack"), 1);
    }

    #[test]
    fn an_empty_window_or_key_is_unmeasured() {
        assert_eq!(distance("abcd", "", 1), UNMEASURED);
        // A word-start bit past the end of the key gives no window; byte 0 still does.
        assert_eq!(distance("abcd", "abcd", 1 << 40), 0);
        assert_eq!(distance("", "abcd", 1), 0);
    }

    #[test]
    fn a_key_shorter_than_the_atom_is_compared_whole() {
        assert_eq!(d("chrome", "Ch"), 4);
    }

    #[test]
    fn an_atom_over_64_chars_is_unmeasured() {
        let long = "a".repeat(65);
        assert_eq!(distance(&long, &long, 1), UNMEASURED);
        let max = "a".repeat(64);
        assert_eq!(distance(&max, &max, 1), 0);
    }

    #[test]
    fn non_ascii_counts_scalars_not_bytes() {
        // "ş" and "s" are one substitution, not two bytes.
        assert_eq!(distance("şeker", "seker", 1), 1);
        assert_eq!(distance("çağrı", "çarğı", 1), 1);
    }

    #[test]
    fn prefixes_start_at_camel_word_starts() {
        assert_eq!(d("charm", "PyCharm"), 0);
        assert_eq!(d("chram", "PyCharm"), 1);
    }

    #[test]
    fn a_query_sums_its_atoms() {
        let (k, ws) = key("Google Chrome");
        let mut q = FoldedQuery::new();
        q.set("gogle chorme");
        assert_eq!(query_distance(&q, &k, ws), 2);
        q.set("google chrome");
        assert_eq!(query_distance(&q, &k, ws), 0);
    }

    #[test]
    fn sums_saturate() {
        let long = "a".repeat(65);
        let mut q = FoldedQuery::new();
        q.set(&format!("{long} {long}"));
        assert_eq!(query_distance(&q, "b", 1), UNMEASURED);
    }
}
