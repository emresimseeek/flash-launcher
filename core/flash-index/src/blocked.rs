//! Folders the app cannot read without a system prompt. The walk never opens, stats or lists a
//! blocked folder or anything below it, and change events there are skipped before the disk is
//! touched; the folder's own entry stays listed, so its name is still found.
//!
//! Paths compare as one folder whatever their case and separator spelling, since APFS and NTFS
//! ignore case by default and Windows takes both separators. The comparison folds on the fly, so
//! a check allocates nothing.

use std::path::is_separator;

/// A sorted list of blocked absolute paths, deduplicated by their folded spelling.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Blocked {
    paths: Vec<String>,
    /// Pre-folded spellings in the same sorted order as `paths`, so `is_blocked` binary-searches
    /// without re-folding every stored entry on each directory entry during a walk.
    folded: Vec<String>,
}

fn folded(s: &str) -> impl Iterator<Item = char> + '_ {
    s.chars()
        .map(|c| if is_separator(c) { '/' } else { c })
        .flat_map(char::to_lowercase)
}

fn trimmed(path: &str) -> &str {
    let mut p = path;
    while p.len() > 1 && p.ends_with(is_separator) && !p[..p.len() - 1].ends_with(':') {
        p = &p[..p.len() - 1];
    }
    p
}

/// True when `a` and `b` name the same folder by the folded comparison.
#[must_use]
pub fn same_folder(a: &str, b: &str) -> bool {
    folded(trimmed(a)).eq(folded(trimmed(b)))
}

/// True when `path` is `folder` or lies below it, by the folded comparison.
#[must_use]
pub fn at_or_below(path: &str, folder: &str) -> bool {
    let folder = trimmed(folder);
    let mut p = folded(path);
    let mut last = None;
    for c in folded(folder) {
        if p.next() != Some(c) {
            return false;
        }
        last = Some(c);
    }
    // "/" or "C:\" holds everything that starts with it.
    last == Some('/') || matches!(p.next(), None | Some('/'))
}

impl Blocked {
    /// The list of `paths`, trailing separators trimmed, sorted and deduplicated.
    #[must_use]
    pub fn new<I: IntoIterator<Item = String>>(paths: I) -> Blocked {
        let mut pairs: Vec<(String, String)> = paths
            .into_iter()
            .map(|p| {
                let t = trimmed(&p).to_owned();
                let f: String = folded(&t).collect();
                (t, f)
            })
            .collect();
        pairs.sort_by(|a, b| a.1.cmp(&b.1));
        pairs.dedup_by(|a, b| a.1 == b.1);
        let (paths, folded) = pairs.into_iter().unzip();
        Blocked { paths, folded }
    }

    /// True when nothing is blocked.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.paths.is_empty()
    }

    /// The blocked paths, sorted by their folded spelling.
    #[must_use]
    pub fn paths(&self) -> &[String] {
        &self.paths
    }

    /// True when `path` is a blocked path itself.
    #[must_use]
    pub fn is_blocked(&self, path: &str) -> bool {
        if self.folded.is_empty() {
            return false;
        }
        let target = trimmed(path);
        self.folded
            .binary_search_by(|b| b.chars().cmp(folded(target)))
            .is_ok()
    }

    /// True when `path` is a blocked path or lies below one.
    #[must_use]
    pub fn covers(&self, path: &str) -> bool {
        self.paths.iter().any(|b| at_or_below(path, b))
    }
}

#[cfg(test)]
mod tests {
    use super::{Blocked, at_or_below, same_folder};

    // Built with the OS separator, so the same cases hold on macOS and Windows.
    fn p(parts: &[&str]) -> String {
        let sep = std::path::MAIN_SEPARATOR_STR;
        let root = if cfg!(windows) { "C:" } else { "" };
        format!("{root}{sep}{}", parts.join(sep))
    }

    #[test]
    fn folded_spellings_name_one_folder() {
        assert!(same_folder(
            &p(&["Users", "me", "Desktop"]),
            &p(&["users", "ME", "desktop"])
        ));
        assert!(same_folder(
            &p(&["a", "b"]),
            &format!("{}{}", p(&["a", "b"]), std::path::MAIN_SEPARATOR)
        ));
        assert!(!same_folder(&p(&["a", "b"]), &p(&["a", "bc"])));
    }

    #[test]
    fn below_needs_a_separator_after_the_folder() {
        let desk = p(&["Users", "me", "Desktop"]);
        assert!(at_or_below(&desk, &desk));
        assert!(at_or_below(&p(&["Users", "me", "Desktop", "x.txt"]), &desk));
        assert!(at_or_below(&p(&["users", "me", "DESKTOP", "x"]), &desk));
        assert!(!at_or_below(&p(&["Users", "me", "Desktop2"]), &desk));
        assert!(!at_or_below(&p(&["Users", "me"]), &desk));
        assert!(
            at_or_below(&p(&["Users"]), &p(&[""])),
            "the volume root holds everything"
        );
    }

    /// `b`, `A`, `a` and `b` with a trailing separator.
    fn four_spellings_of_two_paths() -> Blocked {
        Blocked::new([
            p(&["b"]),
            p(&["A"]),
            p(&["a"]),
            format!("{}{}", p(&["b"]), std::path::MAIN_SEPARATOR),
        ])
    }

    // Folded case and a trailing separator make one path; the stable sort keeps the spelling given
    // first.
    #[test]
    fn the_list_is_sorted_and_deduplicated() {
        assert_eq!(
            four_spellings_of_two_paths().paths(),
            [p(&["A"]), p(&["b"])]
        );
    }

    #[test]
    fn a_listed_path_blocks_any_spelling_of_itself_and_covers_what_is_below_it() {
        let list = four_spellings_of_two_paths();
        assert!(list.is_blocked(&p(&["a"])));
        assert!(list.covers(&p(&["B", "c"])));
        assert!(!list.covers(&p(&["c"])));
    }

    #[test]
    fn the_default_list_is_empty() {
        assert!(Blocked::default().is_empty());
    }
}
