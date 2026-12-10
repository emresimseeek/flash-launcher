//! HTML allowlist, dropped-element table, and hidden-element detection.

/// Returns true when an element and all of its descendants must be dropped completely.
#[must_use]
pub fn is_dropped_subtree(tag: &str) -> bool {
    matches!(
        tag,
        "script"
            | "style"
            | "head"
            | "title"
            | "template"
            | "noscript"
            | "iframe"
            | "frame"
            | "frameset"
            | "object"
            | "embed"
            | "applet"
            | "svg"
            | "math"
            | "canvas"
            | "video"
            | "audio"
            | "picture"
            | "source"
            | "track"
            | "form"
            | "input"
            | "button"
            | "select"
            | "textarea"
            | "option"
            | "map"
            | "area"
            | "link"
            | "meta"
            | "base"
            | "param"
            | "dialog"
    )
}

/// Returns true when an HTML tag is a void element (never has a closing tag).
#[must_use]
pub fn is_void_tag(tag: &str) -> bool {
    matches!(
        tag,
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}

/// Returns true when attributes hide the element (`hidden` attribute or `style` declaring
/// `display: none` with any case or spacing).
#[must_use]
pub fn is_hidden_by_attrs(attrs: &[(String, String)]) -> bool {
    for (name, value) in attrs {
        if name == "hidden" {
            return true;
        }
        if name == "style" && has_display_none(value) {
            return true;
        }
    }
    false
}

fn has_display_none(style: &str) -> bool {
    for decl in style.split(';') {
        let Some((prop, val)) = decl.split_once(':') else {
            continue;
        };
        if prop.trim().eq_ignore_ascii_case("display") {
            let first_word = val.split_whitespace().next().unwrap_or("");
            let clean = first_word.trim_end_matches("!important");
            if clean.eq_ignore_ascii_case("none") {
                return true;
            }
        }
    }
    false
}

/// Finds the first attribute matching `key` (already lowercased by tokenizer).
#[must_use]
pub fn attr<'a>(attrs: &'a [(String, String)], key: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}
