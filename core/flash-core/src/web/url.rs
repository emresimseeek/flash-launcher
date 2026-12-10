//! Pure URL check wrapper for the web panel, adding the shared hidden-panel keep duration.

use flash_http::{WebTargetKind, check_web_url};

use super::HIDDEN_PANEL_KEEP_MS;

/// Result of classifying one address for the web panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WebCheckResult {
    /// Whether the address loads in the panel, goes to the OS, or is refused.
    pub target: WebTargetKind,
    /// `WEB_CHECK_FLAG_*` bits.
    pub flags: u32,
    /// Byte offset of the host inside the input address (0 unless `Panel`).
    pub host_offset: u32,
    /// Byte length of the host inside the input address (0 unless `Panel`).
    pub host_len: u32,
    /// How long a hidden launcher may keep this page in milliseconds.
    pub keep_ms: u32,
}

/// Classifies one address for Flash's web panel. Pure, RAM-only, no logging.
#[must_use]
pub fn web_check(url: &str) -> WebCheckResult {
    let checked = check_web_url(url);
    let keep_ms = if checked.target == WebTargetKind::Panel {
        HIDDEN_PANEL_KEEP_MS
    } else {
        0
    };
    WebCheckResult {
        target: checked.target,
        flags: checked.flags,
        host_offset: u32::try_from(checked.host_offset).unwrap_or(0),
        host_len: u32::try_from(checked.host_len).unwrap_or(0),
        keep_ms,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flash_http::WEB_CHECK_FLAG_NOT_SECURE;
    use flash_plugin_protocol::limits::HIDDEN_PANEL_KEEP_SECS;

    #[test]
    fn web_check_keep_ms_follows_the_shared_constant() {
        let ok = web_check("https://example.com/docs");
        assert_eq!(ok.target, WebTargetKind::Panel);
        assert_eq!(ok.flags, 0);
        assert_eq!(
            ok.keep_ms,
            u32::try_from(HIDDEN_PANEL_KEEP_SECS * 1000).unwrap()
        );

        let local = web_check("http://127.0.0.1:8080/");
        assert_eq!(local.target, WebTargetKind::Panel);
        assert_eq!(local.flags, WEB_CHECK_FLAG_NOT_SECURE);
        assert_eq!(local.keep_ms, ok.keep_ms);

        let mail = web_check("mailto:user@example.com");
        assert_eq!(mail.target, WebTargetKind::Os);
        assert_eq!(mail.keep_ms, 0);

        let bad = web_check("javascript:alert(1)");
        assert_eq!(bad.target, WebTargetKind::Refused);
        assert_eq!(bad.keep_ms, 0);
    }
}
