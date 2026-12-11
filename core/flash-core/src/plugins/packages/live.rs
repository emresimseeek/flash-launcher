//! Live streaming output buffer for active Homebrew install/upgrade runs.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use flash_plugin_host::{ChunkSink, RunOutcome, RunResult};

use crate::programs::last_non_empty_clean_line;
use crate::search::Shared;
use crate::sync::lock;

const MAX_LIVE_LINES: usize = 8;
const MAX_LINE_BYTES: usize = 240;
const CHUNK_PUBLISH_INTERVAL: Duration = Duration::from_millis(100);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PackageOpKind {
    InstallFormula,
    InstallCask,
    UpgradeFormula,
    UpgradeCask,
    UpgradeAll,
}

#[derive(Debug, Clone)]
pub(super) struct PendingOp {
    pub(super) stable_id: String,
    pub(super) kind: PackageOpKind,
    pub(super) name: String,
    pub(super) brew_path: PathBuf,
}

impl PendingOp {
    pub(super) fn busy_text(&self) -> String {
        match self.kind {
            PackageOpKind::InstallFormula | PackageOpKind::InstallCask => {
                format!("Homebrew is busy: installing {}", self.name)
            }
            PackageOpKind::UpgradeFormula | PackageOpKind::UpgradeCask => {
                format!("Homebrew is busy: upgrading {}", self.name)
            }
            PackageOpKind::UpgradeAll => "Homebrew is busy: upgrading all packages".to_owned(),
        }
    }

    pub(super) fn done_message(&self, result: &RunResult) -> String {
        match result.outcome {
            RunOutcome::Exited(0) => match self.kind {
                PackageOpKind::InstallFormula | PackageOpKind::InstallCask => {
                    format!("Installed {}", self.name)
                }
                PackageOpKind::UpgradeFormula | PackageOpKind::UpgradeCask => {
                    format!("Upgraded {}", self.name)
                }
                PackageOpKind::UpgradeAll => "Upgraded your Homebrew packages".to_owned(),
            },
            RunOutcome::TimedOut => {
                let mins = if self.kind == PackageOpKind::UpgradeAll {
                    60
                } else {
                    30
                };
                format!("{} failed: Stopped after {mins} minutes", self.verb_noun())
            }
            RunOutcome::NotStarted => {
                format!("{} failed: Could not start: not found", self.verb_noun())
            }
            _ => {
                let line = last_non_empty_clean_line(&result.output);
                if line.is_empty() {
                    if let RunOutcome::Exited(code) = result.outcome {
                        format!("{} failed with exit code {code}", self.verb_noun())
                    } else {
                        format!("{} failed", self.verb_noun())
                    }
                } else {
                    format!("{} failed: {line}", self.verb_noun())
                }
            }
        }
    }

    fn verb_noun(&self) -> &'static str {
        match self.kind {
            PackageOpKind::InstallFormula | PackageOpKind::InstallCask => "Install",
            PackageOpKind::UpgradeFormula
            | PackageOpKind::UpgradeCask
            | PackageOpKind::UpgradeAll => "Upgrade",
        }
    }
}

/// Holds recent stdout/stderr lines of an active package operation and its last completion notice.
pub(super) struct LiveOpOutput {
    active_op: Option<String>,
    partial: String,
    lines: Vec<String>,
    done_message: Option<String>,
    last_publish: Instant,
}

impl Default for LiveOpOutput {
    fn default() -> Self {
        Self {
            active_op: None,
            partial: String::new(),
            lines: Vec::new(),
            done_message: None,
            last_publish: Instant::now(),
        }
    }
}

impl LiveOpOutput {
    pub(super) fn begin(
        shared: &Arc<Mutex<Self>>,
        op_id: String,
        search: &Arc<Shared>,
    ) -> ChunkSink {
        {
            let mut st = lock(shared);
            st.active_op = Some(op_id.clone());
            st.partial.clear();
            st.lines.clear();
            st.done_message = None;
            st.last_publish = Instant::now();
        }
        let shared_ref = Arc::clone(shared);
        let search_ref = Arc::clone(search);
        ChunkSink::new(move |chunk| {
            let mut st = lock(&shared_ref);
            if st.active_op.as_deref() != Some(op_id.as_str()) {
                return;
            }
            st.push_chunk(chunk);
            if st.last_publish.elapsed() >= CHUNK_PUBLISH_INTERVAL {
                st.last_publish = Instant::now();
                drop(st);
                search_ref.mark_stale();
            }
        })
    }

    pub(super) fn finish(shared: &Arc<Mutex<Self>>, op_id: &str, message: Option<String>) {
        let mut st = lock(shared);
        if st.active_op.as_deref() == Some(op_id) {
            st.active_op = None;
            st.flush_partial();
            st.done_message = message.filter(|m| !m.is_empty());
        }
    }

    pub(super) fn clear_finished(shared: &Arc<Mutex<Self>>) {
        let mut st = lock(shared);
        if st.active_op.is_none() {
            st.done_message = None;
            st.lines.clear();
            st.partial.clear();
        }
    }

    pub(super) fn snapshot(shared: &Arc<Mutex<Self>>) -> (Vec<String>, Option<String>) {
        let st = lock(shared);
        let mut out = st.lines.clone();
        let trimmed = clean_line(&st.partial);
        if !trimmed.is_empty() {
            out.push(trimmed);
            if out.len() > MAX_LIVE_LINES {
                out.remove(0);
            }
        }
        (out, st.done_message.clone())
    }

    fn push_chunk(&mut self, bytes: &[u8]) {
        let text = String::from_utf8_lossy(bytes);
        for ch in text.chars() {
            match ch {
                '\n' | '\r' => self.flush_partial(),
                _ if self.partial.len() < MAX_LINE_BYTES * 2 => self.partial.push(ch),
                _ => {}
            }
        }
    }

    fn flush_partial(&mut self) {
        let cleaned = clean_line(&self.partial);
        self.partial.clear();
        if cleaned.is_empty() {
            return;
        }
        if self.lines.last().is_some_and(|prev| prev == &cleaned) {
            return;
        }
        self.lines.push(cleaned);
        if self.lines.len() > MAX_LIVE_LINES {
            let excess = self.lines.len() - MAX_LIVE_LINES;
            self.lines.drain(..excess);
        }
    }
}

fn clean_line(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len().min(MAX_LINE_BYTES));
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for next in chars.by_ref() {
                    if ('@'..='~').contains(&next) {
                        break;
                    }
                }
            }
            continue;
        }
        if c.is_control() {
            continue;
        }
        if out.len() + c.len_utf8() > MAX_LINE_BYTES {
            break;
        }
        out.push(c);
    }
    out.trim().to_owned()
}
