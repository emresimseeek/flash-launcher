//! Quicklink URL/path classification, home expansion, and Open With target extraction.

use std::path::Path;

use percent_encoding::utf8_percent_encode;

use super::quicklinks::{MAX_URL_BYTES, PLACEHOLDER, check_url};
use crate::devtools::url::UNRESERVED_ENCODE_SET;
use crate::error::Error;

/// `flash_link_target` / `FlashQuicklinkRenderRecord.kind` value for a URL.
pub const QUICKLINK_LINK_KIND_URL: u32 = 1;
/// `flash_link_target` / `FlashQuicklinkRenderRecord.kind` value for a file or folder path.
pub const QUICKLINK_LINK_KIND_PATH: u32 = 2;
/// `FlashQuicklinkRecordV2.flags` bit: `open_with` names no installed app.
pub const QUICKLINK_FLAG_APP_MISSING: u32 = 1;

/// Whether a quicklink target is a URL or a filesystem path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuicklinkLinkKind {
    /// A URL with an RFC 3986 scheme.
    Url,
    /// An absolute, `~`-rooted, drive, or UNC filesystem path.
    Path,
}

impl QuicklinkLinkKind {
    /// ABI constant for this kind.
    #[must_use]
    pub const fn code(self) -> u32 {
        match self {
            Self::Url => QUICKLINK_LINK_KIND_URL,
            Self::Path => QUICKLINK_LINK_KIND_PATH,
        }
    }
}

/// Output of `Core::link_target`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkTarget {
    /// [`QUICKLINK_LINK_KIND_URL`] or [`QUICKLINK_LINK_KIND_PATH`].
    pub kind: u32,
    /// Scheme with colon (`"https:"`) for a URL, or expanded path prefix for a path.
    pub target: String,
}

/// Output of `Core::render_quicklink`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedQuicklink {
    /// The rendered URL, or the path with `~` expanded.
    pub link: String,
    /// The Open With app's launch value; empty without `TEXT_RECORDS` or when the app is missing.
    pub launch: String,
    /// [`QUICKLINK_LINK_KIND_URL`] or [`QUICKLINK_LINK_KIND_PATH`].
    pub kind: u32,
    /// Where a rendered web quicklink opens (`0` = default browser, `1` = Flash web panel).
    pub opens_in: u32,
    /// True when opening this URL quicklink should prefer focusing an existing matching tab.
    pub prefer_existing_tab: bool,
}

/// True when `s` has the Windows drive-letter shape (`C:\...` or `C:/...`).
#[must_use]
pub fn is_drive_path(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'\\' | b'/')
}

/// True when `s` starts with `/`, `~/`, `~\`, or `\\`.
fn is_unambiguous_path(s: &str) -> bool {
    s.starts_with('/') || s.starts_with("~/") || s.starts_with("~\\") || s.starts_with("\\\\")
}

/// Validates a path link: non-empty, within [`MAX_URL_BYTES`], no control characters (spaces ok).
fn check_path(link: &str) -> Result<(), Error> {
    if link.is_empty() || link.len() > MAX_URL_BYTES || link.chars().any(char::is_control) {
        return Err(Error::InvalidArgument {
            what: "quicklink link",
        });
    }
    Ok(())
}

/// Validates a quicklink link (URL or path, independent of `TEXT_RECORDS`).
pub fn check_link(link: &str) -> Result<(), Error> {
    if is_unambiguous_path(link) || is_drive_path(link) {
        return check_path(link);
    }
    check_url(link).map_err(|_| Error::InvalidArgument {
        what: "quicklink link",
    })
}

/// Classifies `link` as URL or path. When `drive_is_path` is true (`TEXT_RECORDS` enabled),
/// one-letter drive shapes (`C:\x`, `c:/x`) classify as paths; otherwise they classify as URLs.
pub fn classify_link(link: &str, drive_is_path: bool) -> Result<QuicklinkLinkKind, Error> {
    if is_unambiguous_path(link) || (drive_is_path && is_drive_path(link)) {
        check_path(link)?;
        return Ok(QuicklinkLinkKind::Path);
    }
    check_url(link).map_err(|_| Error::InvalidArgument {
        what: "quicklink link",
    })?;
    Ok(QuicklinkLinkKind::Url)
}

/// Expands a leading `~/` or `~\` against `home_dir`.
#[must_use]
pub fn expand_home(path: &str, home_dir: &Path) -> String {
    if let Some(rest) = path.strip_prefix("~/").or_else(|| path.strip_prefix("~\\")) {
        let base = home_dir.to_string_lossy();
        let sep = if path.starts_with("~\\") { '\\' } else { '/' };
        if base.ends_with(['/', '\\']) {
            format!("{base}{rest}")
        } else {
            format!("{base}{sep}{rest}")
        }
    } else {
        path.to_owned()
    }
}

/// Expands `{query}` in `template` according to `kind` (percent-encoding only for URLs) and
/// expands `~` for path links.
#[must_use]
pub fn expand_for_kind(
    template: &str,
    arg: &str,
    kind: QuicklinkLinkKind,
    home_dir: &Path,
) -> String {
    match kind {
        QuicklinkLinkKind::Url => {
            let encoded = utf8_percent_encode(arg, UNRESERVED_ENCODE_SET).to_string();
            template.replace(PLACEHOLDER, &encoded)
        }
        QuicklinkLinkKind::Path => {
            let replaced = template.replace(PLACEHOLDER, arg);
            expand_home(&replaced, home_dir)
        }
    }
}

/// Returns `(kind, target)` for `flash_link_target` without reading disk or rendering placeholders:
/// for a URL, its scheme with colon (`"https:"`); for a path, the `~`-expanded path cut after the
/// last separator before the first `{` (or the whole expanded path when it holds no `{`).
pub fn link_target(
    link: &str,
    drive_is_path: bool,
    home_dir: &Path,
) -> Result<(u32, String), Error> {
    let kind =
        classify_link(link, drive_is_path).map_err(|_| Error::InvalidArgument { what: "link" })?;
    let target = match kind {
        QuicklinkLinkKind::Url => {
            let colon = link
                .find(':')
                .ok_or(Error::InvalidArgument { what: "link" })?;
            link[..=colon].to_owned()
        }
        QuicklinkLinkKind::Path => {
            let expanded = expand_home(link, home_dir);
            if let Some(brace) = expanded.find('{') {
                let prefix = &expanded[..brace];
                match prefix.rfind(['/', '\\']) {
                    Some(0) => prefix[..1].to_owned(),
                    Some(sep) => prefix[..sep].to_owned(),
                    None => prefix.to_owned(),
                }
            } else {
                expanded
            }
        }
    };
    Ok((kind.code(), target))
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{
        QUICKLINK_LINK_KIND_PATH, QUICKLINK_LINK_KIND_URL, QuicklinkLinkKind, check_link,
        classify_link, expand_for_kind, link_target,
    };

    #[test]
    fn links_classify_as_url_or_path() {
        assert_eq!(
            classify_link("https://example.com/{query}", true).unwrap(),
            QuicklinkLinkKind::Url
        );
        assert_eq!(
            classify_link("mailto:a@b.com", true).unwrap(),
            QuicklinkLinkKind::Url
        );
        assert_eq!(
            classify_link("file:///Users/a/b", true).unwrap(),
            QuicklinkLinkKind::Url
        );
        for p in [
            "/Users/a/my folder",
            "~/Projects/app",
            "~\\Projects",
            "C:\\Users\\a",
            "c:/Users/a",
            "\\\\server\\share\\file",
        ] {
            assert_eq!(
                classify_link(p, true).unwrap(),
                QuicklinkLinkKind::Path,
                "{p}"
            );
            assert!(check_link(p).is_ok());
        }
        assert!(classify_link("/bad\x07path", true).is_err());
        assert!(classify_link("not a link", true).is_err());
    }

    #[test]
    fn the_drive_shape_is_a_path_only_with_the_bit() {
        assert_eq!(
            classify_link("C:\\Users\\a", false).unwrap(),
            QuicklinkLinkKind::Url
        );
        assert_eq!(
            classify_link("C:\\Users\\a", true).unwrap(),
            QuicklinkLinkKind::Path
        );
        assert!(check_link("C:\\Users\\a").is_ok());
    }

    #[test]
    fn link_target_names_the_scheme_or_the_path() {
        let home = Path::new("/Users/ayse");
        assert_eq!(
            link_target("https://example.com/?q={query}", true, home).unwrap(),
            (QUICKLINK_LINK_KIND_URL, "https:".into())
        );
        assert_eq!(
            link_target("~/Projects/{argument name=\"repo\"}", true, home).unwrap(),
            (QUICKLINK_LINK_KIND_PATH, "/Users/ayse/Projects".into())
        );
        assert_eq!(
            link_target("~/Notes/todo.md", true, home).unwrap(),
            (QUICKLINK_LINK_KIND_PATH, "/Users/ayse/Notes/todo.md".into())
        );
        assert!(link_target("bad link", true, home).is_err());
    }

    #[test]
    fn path_expansion_does_not_percent_encode() {
        let home = Path::new("/Users/ayse");
        assert_eq!(
            expand_for_kind(
                "~/Docs/{query}",
                "my file.txt",
                QuicklinkLinkKind::Path,
                home
            ),
            "/Users/ayse/Docs/my file.txt"
        );
    }
}
