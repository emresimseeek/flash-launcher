//! Tag validation, normalization and Turkish-folded deduplication for snippets and quicklinks.

use flash_search::fold;

use crate::error::Error;

/// Maximum tags per snippet or quicklink, keeping one row's tag list short enough for one line.
pub const MAX_TAGS: usize = 8;
/// Maximum Unicode scalars in a single tag label.
pub const MAX_TAG_CHARS: usize = 32;

/// Validates and normalizes an LF-joined tag string.
///
/// Empty lines are dropped, each tag is trimmed, control characters and tags longer than
/// [`MAX_TAG_CHARS`] scalars are refused, duplicates under Turkish case folding keep the first
/// spelling, and more than [`MAX_TAGS`] distinct tags are refused.
pub fn normalize_tags(raw: &str, field: &'static str) -> Result<String, Error> {
    if raw.is_empty() {
        return Ok(String::new());
    }
    let mut kept: Vec<&str> = Vec::new();
    let mut folded: Vec<String> = Vec::new();
    for line in raw.split('\n') {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        check_single_tag(trimmed, field)?;
        let key = fold(trimmed);
        if folded.iter().any(|existing| existing == &key) {
            continue;
        }
        if kept.len() >= MAX_TAGS {
            return Err(Error::InvalidArgument { what: field });
        }
        kept.push(trimmed);
        folded.push(key);
    }
    Ok(kept.join("\n"))
}

/// Validates and normalizes an iterator of tag strings (used by importers).
pub fn normalize_tag_list<'a>(
    tags: impl IntoIterator<Item = &'a str>,
    field: &'static str,
) -> Result<String, Error> {
    let mut kept: Vec<&str> = Vec::new();
    let mut folded: Vec<String> = Vec::new();
    for raw in tags {
        if raw.contains('\n') {
            return Err(Error::InvalidArgument { what: field });
        }
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        check_single_tag(trimmed, field)?;
        let key = fold(trimmed);
        if folded.iter().any(|existing| existing == &key) {
            continue;
        }
        if kept.len() >= MAX_TAGS {
            return Err(Error::InvalidArgument { what: field });
        }
        kept.push(trimmed);
        folded.push(key);
    }
    Ok(kept.join("\n"))
}

/// Validates a single tag filter value from a search request and returns its folded form, or
/// `None` when empty.
pub fn parse_tag_filter(raw: &str) -> Result<Option<String>, Error> {
    if raw.contains('\n') {
        return Err(Error::InvalidArgument { what: "tag" });
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    check_single_tag(trimmed, "tag")?;
    Ok(Some(fold(trimmed)))
}

/// Returns the folded tags stored in an LF-joined `tags` column.
#[must_use]
pub fn folded_tags(stored: &str) -> Vec<String> {
    if stored.is_empty() {
        return Vec::new();
    }
    stored
        .split('\n')
        .filter(|t| !t.is_empty())
        .map(fold)
        .collect()
}

fn check_single_tag(tag: &str, field: &'static str) -> Result<(), Error> {
    if tag.chars().any(char::is_control) || tag.chars().count() > MAX_TAG_CHARS {
        return Err(Error::InvalidArgument { what: field });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        MAX_TAG_CHARS, MAX_TAGS, folded_tags, normalize_tag_list, normalize_tags, parse_tag_filter,
    };
    use crate::error::ErrorKind;

    #[test]
    fn tags_are_trimmed_folded_and_capped() {
        let got = normalize_tags("  Work \nwork\nİstanbul\nistanbul\n", "snippet tags").unwrap();
        assert_eq!(got, "Work\nİstanbul");

        let eight = (1..=MAX_TAGS)
            .map(|i| format!("t{i}"))
            .collect::<Vec<_>>()
            .join("\n");
        assert_eq!(normalize_tags(&eight, "snippet tags").unwrap(), eight);

        let nine = (1..=MAX_TAGS + 1)
            .map(|i| format!("t{i}"))
            .collect::<Vec<_>>()
            .join("\n");
        let err = normalize_tags(&nine, "snippet tags").unwrap_err();
        assert_eq!(err.kind(), ErrorKind::InvalidArgument);

        let too_long = "a".repeat(MAX_TAG_CHARS + 1);
        assert_eq!(
            normalize_tags(&too_long, "quicklink tags")
                .unwrap_err()
                .kind(),
            ErrorKind::InvalidArgument
        );

        assert_eq!(
            normalize_tags("bad\x07tag", "snippet tags")
                .unwrap_err()
                .kind(),
            ErrorKind::InvalidArgument
        );

        assert_eq!(
            normalize_tag_list(["a\nb"], "snippet tags")
                .unwrap_err()
                .kind(),
            ErrorKind::InvalidArgument
        );
    }

    #[test]
    fn tag_filter_folds_and_validates() {
        assert_eq!(parse_tag_filter("  ").unwrap(), None);
        assert_eq!(
            parse_tag_filter("  İstanbul ").unwrap(),
            Some("istanbul".into())
        );
        assert_eq!(
            parse_tag_filter(&"x".repeat(MAX_TAG_CHARS + 1))
                .unwrap_err()
                .kind(),
            ErrorKind::InvalidArgument
        );
        assert_eq!(
            parse_tag_filter("a\nb").unwrap_err().kind(),
            ErrorKind::InvalidArgument
        );
        assert_eq!(folded_tags("Work\nDev"), vec!["work", "dev"]);
    }
}
