//! Compiles active Flash Focus session URL patterns into browser `set_focus_rules` payloads.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::focus::state::{FocusMode, FocusSession, FocusStatus};

use super::privacy::extract_host;

/// Hard cap on compiled Focus domains pushed to browser extensions.
pub const MAX_FOCUS_DOMAINS: usize = 256;

/// Compiled Focus website blocking rule set sent to connected browsers via `set_focus_rules`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FocusRulesPayload {
    /// True only while a Focus session is actively running and `[browser].focus_website_blocking`
    /// is enabled.
    pub active: bool,
    /// `"block"` or `"allow"`.
    pub mode: String,
    /// Normalized lowercase hostnames (capped at 256).
    pub domains: Vec<String>,
}

impl Default for FocusRulesPayload {
    fn default() -> Self {
        Self::inactive()
    }
}

impl FocusRulesPayload {
    /// Inactive rule set that clears all dynamic browser blocking rules.
    #[must_use]
    pub fn inactive() -> Self {
        Self {
            active: false,
            mode: "block".to_owned(),
            domains: Vec::new(),
        }
    }
}

/// Normalizes a single Focus URL or domain pattern to a lowercase hostname.
#[must_use]
pub fn normalize_focus_domain(raw: &str) -> Option<String> {
    let host = extract_host(raw)?;
    let stripped = host.strip_prefix("www.").unwrap_or(&host);
    if stripped.is_empty() || !stripped.contains('.') {
        // Allow localhost explicitly, reject bare non-domain words.
        if stripped == "localhost" {
            return Some(stripped.to_owned());
        }
        return None;
    }
    Some(stripped.to_owned())
}

/// Compiles `session` into a [`FocusRulesPayload`].
///
/// Only [`FocusStatus::Active`] produces `active: true`; `Paused`, `Snoozed`, `Idle`, or
/// disabled `[browser].focus_website_blocking` immediately produce an inactive clear payload.
#[must_use]
pub fn compile_focus_rules(
    session: Option<&FocusSession>,
    blocking_enabled: bool,
) -> FocusRulesPayload {
    if !blocking_enabled {
        return FocusRulesPayload::inactive();
    }
    let Some(session) = session else {
        return FocusRulesPayload::inactive();
    };
    if session.status != FocusStatus::Active {
        return FocusRulesPayload::inactive();
    }

    let mut set = BTreeSet::new();
    for raw in &session.urls {
        if set.len() >= MAX_FOCUS_DOMAINS {
            break;
        }
        if let Some(domain) = normalize_focus_domain(raw) {
            set.insert(domain);
        }
    }

    let mode = match session.mode {
        FocusMode::Block => "block",
        FocusMode::Allow => "allow",
    };

    // In Block mode with zero valid domains, nothing needs blocking; in Allow mode, an active
    // session with domains restricts browsing to that allowlist (if domains is empty, stay inactive
    // so the user is never accidentally locked out of the entire web).
    if set.is_empty() {
        return FocusRulesPayload::inactive();
    }

    FocusRulesPayload {
        active: true,
        mode: mode.to_owned(),
        domains: set.into_iter().collect(),
    }
}
