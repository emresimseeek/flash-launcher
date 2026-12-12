//! Script command folder helpers: formatting outcomes into status-line text, sanitizing ANSI and
//! control characters, and formatting list descriptions and broken-script details.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use flash_plugin_check::{
    BrokenScript, DEFAULT_INLINE_REFRESH_SECS, ScriptArgument, ScriptFolderReport,
    check_script_folder, split_script_args,
};
use flash_plugin_host::{ScriptNotStarted, ScriptOutcome};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};

use super::installed::state_words;
use crate::abi::PluginState;
use crate::programs::cut_chars;
pub use crate::programs::{MESSAGE_CHARS, sanitize_line};
use crate::sync::lock;

/// What one read of a script folder gave.
pub type ScriptFolderRead = Result<Arc<ScriptFolderReport>, String>;

/// All script folders read so far, by folder key.
pub type ScriptFolders = HashMap<String, ScriptFolderRead>;

/// Reads a script folder from disk through `flash-plugin-check`.
pub fn read_script_folder(folder: &Path) -> ScriptFolderRead {
    check_script_folder(folder, false)
        .map(Arc::new)
        .map_err(|_| "the folder cannot be read".to_owned())
}

/// Formats the `description` field of a script folder in `flash_plugin_list`.
#[must_use]
pub fn format_script_description(runnable_count: usize) -> String {
    if runnable_count == 1 {
        "1 script command".to_owned()
    } else {
        format!("{runnable_count} script commands")
    }
}

/// Formats the `detail` field of a script folder from its broken scripts (never counting other-OS
/// scripts).
#[must_use]
pub fn format_broken_detail(broken: &[BrokenScript]) -> String {
    let Some(first) = broken.first() else {
        return String::new();
    };
    let extra = broken.len().saturating_sub(1);
    if extra == 0 {
        format!("{}: {}", first.file, first.reason)
    } else {
        format!("{}: {} and {extra} more", first.file, first.reason)
    }
}

/// Formats a [`ScriptOutcome`] into the one-line status message for `compact` script commands.
#[must_use]
pub fn format_script_outcome(outcome: &ScriptOutcome) -> String {
    match outcome {
        ScriptOutcome::Exited { code: 0, last_line } => {
            let clean = sanitize_line(last_line);
            if clean.is_empty() {
                "Done".to_owned()
            } else {
                clean
            }
        }
        ScriptOutcome::Exited { code, last_line } => {
            let clean = sanitize_line(last_line);
            if clean.is_empty() {
                format!("Failed with exit code {code}")
            } else {
                cut_chars(&format!("Failed: {clean}"), MESSAGE_CHARS)
            }
        }
        ScriptOutcome::TimedOut => "Stopped after 60 seconds".to_owned(),
        ScriptOutcome::Changed => state_words(PluginState::Changed, ""),
        ScriptOutcome::Busy => "Still running".to_owned(),
        ScriptOutcome::NotStarted(kind) => match kind {
            ScriptNotStarted::Missing => "Could not start: not found".to_owned(),
            ScriptNotStarted::Permission => "Could not start: no permission".to_owned(),
            ScriptNotStarted::UnsafeArgument => {
                "Could not start: the argument cannot be passed".to_owned()
            }
            ScriptNotStarted::Other => "Could not start".to_owned(),
        },
    }
}

#[derive(Debug, Default)]
struct InlineCacheEntry {
    output: String,
    refreshed_at_ms: i64,
    in_flight: bool,
}

/// RAM-only cache of live stdout lines for `inline` script commands, keyed by `stable_id`.
#[derive(Debug, Default)]
pub struct InlineOutputCache {
    entries: Mutex<HashMap<String, InlineCacheEntry>>,
}

impl InlineOutputCache {
    /// Returns `(cached_output, should_trigger_refresh)` for an `inline` script row.
    ///
    /// When the cache is missing or past `refresh_secs` and no run is in flight, marks the entry
    /// in flight and asks the caller to kick off a non-blocking background run.
    pub fn lookup(
        &self,
        stable_id: &str,
        refresh_secs: Option<u64>,
        now_ms: i64,
    ) -> (Option<String>, bool) {
        let refresh_ms = i64::try_from(
            refresh_secs
                .unwrap_or(DEFAULT_INLINE_REFRESH_SECS)
                .saturating_mul(1000),
        )
        .unwrap_or(i64::MAX);
        let mut guard = lock(&self.entries);
        let entry = guard.entry(stable_id.to_owned()).or_default();
        let cached = (!entry.output.is_empty()).then(|| entry.output.clone());
        let stale = entry.refreshed_at_ms == 0
            || now_ms.saturating_sub(entry.refreshed_at_ms) >= refresh_ms;
        let should_refresh = stale && !entry.in_flight;
        if should_refresh {
            entry.in_flight = true;
        }
        (cached, should_refresh)
    }

    /// Marks an `inline` script as actively refreshing (e.g., manual Enter activation).
    pub fn mark_in_flight(&self, stable_id: &str) {
        let mut guard = lock(&self.entries);
        let entry = guard.entry(stable_id.to_owned()).or_default();
        entry.in_flight = true;
    }

    /// Records a finished `inline` script outcome; returns `true` when the displayed line changed.
    pub fn record(&self, stable_id: &str, outcome: &ScriptOutcome, now_ms: i64) -> bool {
        let mut guard = lock(&self.entries);
        let entry = guard.entry(stable_id.to_owned()).or_default();
        entry.in_flight = false;
        entry.refreshed_at_ms = now_ms.max(1);
        if let ScriptOutcome::Exited { code: 0, last_line } = outcome {
            let clean = sanitize_line(last_line);
            let changed = entry.output != clean;
            entry.output = clean;
            return changed;
        }
        false
    }
}

/// Parses raw launcher input into positional script arguments (`$1..$3`), validating required
/// arguments and applying URL percent-encoding where requested. Returns `None` when a required
/// argument is missing.
#[must_use]
pub fn prepare_script_args(raw: &str, specs: &[ScriptArgument]) -> Option<Vec<String>> {
    if specs.is_empty() {
        return Some(Vec::new());
    }
    let tokens = split_script_args(raw, specs.len());
    let mut out = Vec::with_capacity(specs.len());
    for (idx, spec) in specs.iter().enumerate() {
        let val = tokens.get(idx).map_or("", String::as_str);
        if val.is_empty() {
            if !spec.optional {
                return None;
            }
            if idx + 1 < tokens.len() {
                out.push(String::new());
            }
            continue;
        }
        if spec.percent_encoded {
            out.push(utf8_percent_encode(val, NON_ALPHANUMERIC).to_string());
        } else {
            out.push(val.to_owned());
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outcome_words_and_ansi_sanitization() {
        assert_eq!(
            format_script_outcome(&ScriptOutcome::Exited {
                code: 0,
                last_line: "\x1b[32mSynced 4 files\x1b[0m\t".to_owned(),
            }),
            "Synced 4 files"
        );
        assert_eq!(
            format_script_outcome(&ScriptOutcome::Exited {
                code: 0,
                last_line: String::new(),
            }),
            "Done"
        );
        assert_eq!(
            format_script_outcome(&ScriptOutcome::Exited {
                code: 2,
                last_line: "disk full".to_owned(),
            }),
            "Failed: disk full"
        );
        assert_eq!(
            format_script_outcome(&ScriptOutcome::Exited {
                code: 2,
                last_line: String::new(),
            }),
            "Failed with exit code 2"
        );
        assert_eq!(
            format_script_outcome(&ScriptOutcome::TimedOut),
            "Stopped after 60 seconds"
        );
        assert_eq!(
            format_script_outcome(&ScriptOutcome::NotStarted(ScriptNotStarted::Missing)),
            "Could not start: not found"
        );
        assert_eq!(
            format_script_outcome(&ScriptOutcome::NotStarted(ScriptNotStarted::Permission)),
            "Could not start: no permission"
        );
        assert_eq!(
            format_script_outcome(&ScriptOutcome::NotStarted(ScriptNotStarted::UnsafeArgument)),
            "Could not start: the argument cannot be passed"
        );
        assert_eq!(format_script_outcome(&ScriptOutcome::Busy), "Still running");
        assert_eq!(
            format_script_outcome(&ScriptOutcome::Changed),
            "Changed since it was installed"
        );
        let long = "a".repeat(250);
        assert_eq!(sanitize_line(&long).chars().count(), 200);
    }
}
