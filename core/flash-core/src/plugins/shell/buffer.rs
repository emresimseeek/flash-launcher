//! Bounded line buffer for live shell command output.
//!
//! Stores all lines in one contiguous `String` plus a `Vec<u32>` of line start offsets so
//! searching over up to 10,000 lines touches a single allocation and publishes immutable `Arc`
//! snapshots to the search thread.

use flash_plugin_host::RunOutcome;

use crate::programs::{format_duration_words, strip_ansi_and_controls};

/// Maximum lines kept in the output buffer: well past what a launcher list scrolls, keeping RAM
/// bounded alongside the 1 MiB byte cap.
pub const MAX_OUTPUT_LINES: usize = 10_000;

/// Maximum UTF-8 bytes kept per output line before the rest of the line is dropped.
pub const OUTPUT_LINE_BYTES: usize = 4 * 1024;

/// Lifecycle state of the output buffer's run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunState {
    /// Currently executing.
    Running,
    /// Exited with code 0 after `duration_ms`.
    Succeeded {
        /// Elapsed wall time in milliseconds.
        duration_ms: u64,
    },
    /// Exited with a non-zero exit code.
    Failed {
        /// Process exit code.
        code: i32,
    },
    /// Killed on Unix by a signal.
    Signalled {
        /// Signal number.
        signal: i32,
    },
    /// Killed after exceeding the 5-minute deadline.
    TimedOut,
    /// Failed to start.
    NotStarted,
    /// Refused because the runner already had 4 concurrent programs.
    Busy,
    /// Stopped because the scope was left or a newer run replaced it.
    Cancelled,
}

impl RunState {
    /// Builds a [`RunState`] from a completed [`RunOutcome`].
    #[must_use]
    pub fn from_outcome(outcome: RunOutcome, duration_ms: u64) -> Self {
        match outcome {
            RunOutcome::Exited(0) | RunOutcome::OutputCapped => Self::Succeeded { duration_ms },
            RunOutcome::Exited(code) => Self::Failed { code },
            RunOutcome::Signalled(signal) => Self::Signalled { signal },
            RunOutcome::TimedOut => Self::TimedOut,
            RunOutcome::NotStarted => Self::NotStarted,
            RunOutcome::Cancelled => Self::Cancelled,
        }
    }

    /// Formats the status row subtitle, appending `" · Output cut"` when truncated.
    #[must_use]
    pub fn subtitle(self, is_cut: bool) -> String {
        let base = match self {
            Self::Running => "Running…".to_owned(),
            Self::Succeeded { duration_ms } => {
                format!("Done in {}", format_duration_words(duration_ms))
            }
            Self::Failed { code } => format!("Failed with exit code {code}"),
            Self::Signalled { signal } => format!("Stopped by signal {signal}"),
            Self::TimedOut => "Stopped after 5 minutes".to_owned(),
            Self::NotStarted => "Could not start: not found".to_owned(),
            Self::Busy => "Could not start: Flash is already running 4 programs".to_owned(),
            Self::Cancelled => "Stopped".to_owned(),
        };
        if is_cut {
            format!("{base} \u{b7} Output cut")
        } else {
            base
        }
    }
}

/// Immutable snapshot read by the search thread without locks.
#[derive(Debug, Clone)]
pub struct OutputSnapshot {
    /// The command that produced this output.
    pub command: String,
    /// Current lifecycle state of the run.
    pub state: RunState,
    /// True when output hit the line cap, byte cap, or line-length cap.
    pub is_cut: bool,
    /// Contiguous UTF-8 text of all committed lines (no `\n` delimiters).
    text: String,
    /// Byte offsets of each line's start in `text`, plus `text.len()` as a sentinel at the end.
    starts: Vec<u32>,
}

impl OutputSnapshot {
    /// An empty idle snapshot.
    #[must_use]
    pub fn empty() -> Self {
        Self {
            command: String::new(),
            state: RunState::Running,
            is_cut: false,
            text: String::new(),
            starts: vec![0],
        }
    }

    /// Number of lines in this snapshot.
    #[must_use]
    pub fn line_count(&self) -> usize {
        self.starts.len().saturating_sub(1)
    }

    /// Returns line `index` without trailing newline.
    #[must_use]
    pub fn line(&self, index: usize) -> Option<&str> {
        let start = *self.starts.get(index)? as usize;
        let end = *self.starts.get(index + 1)? as usize;
        self.text.get(start..end)
    }

    /// Joins every line with `\n` for "Copy All Output".
    #[must_use]
    pub fn all_text(&self) -> String {
        let count = self.line_count();
        if count == 0 {
            return String::new();
        }
        let mut out = String::with_capacity(self.text.len() + count);
        for i in 0..count {
            if i > 0 {
                out.push('\n');
            }
            if let Some(line) = self.line(i) {
                out.push_str(line);
            }
        }
        out
    }
}

/// Mutable line accumulator owned by the shell plugin and fed from the runner thread.
#[derive(Debug)]
pub struct OutputBuffer {
    command: String,
    state: RunState,
    is_cut: bool,
    text: String,
    starts: Vec<u32>,
    current: Vec<u8>,
    saw_cr: bool,
    stopped_growing: bool,
}

impl OutputBuffer {
    /// Starts a fresh running buffer for `command`.
    #[must_use]
    pub fn new(command: String) -> Self {
        Self {
            command,
            state: RunState::Running,
            is_cut: false,
            text: String::new(),
            starts: vec![0],
            current: Vec::new(),
            saw_cr: false,
            stopped_growing: false,
        }
    }

    /// Feeds raw bytes from the child process, splitting at LF/CRLF and resetting the active line
    /// on lone CR.
    pub fn push_bytes(&mut self, bytes: &[u8]) {
        if self.stopped_growing {
            return;
        }
        for &byte in bytes {
            if self.stopped_growing {
                break;
            }
            if byte == b'\n' {
                self.saw_cr = false;
                self.commit_current();
            } else if byte == b'\r' {
                self.saw_cr = true;
            } else {
                if self.saw_cr {
                    // Lone CR (not followed by LF): overwrite the current line.
                    self.current.clear();
                    self.saw_cr = false;
                }
                if self.current.len() < OUTPUT_LINE_BYTES {
                    self.current.push(byte);
                } else {
                    self.is_cut = true;
                }
            }
        }
    }

    /// Marks the run finished, flushing any trailing partial line.
    pub fn finish(&mut self, outcome: RunOutcome, duration_ms: u64) {
        if !self.current.is_empty() && !self.stopped_growing {
            self.commit_current();
        }
        if outcome == RunOutcome::OutputCapped {
            self.is_cut = true;
        }
        self.state = RunState::from_outcome(outcome, duration_ms);
    }

    /// Marks the run busy (concurrent limit reached).
    pub fn mark_busy(&mut self) {
        self.state = RunState::Busy;
    }

    /// Produces an immutable snapshot including any in-progress partial line.
    #[must_use]
    pub fn snapshot(&self) -> OutputSnapshot {
        let mut text = self.text.clone();
        let mut starts = self.starts.clone();
        if !self.current.is_empty() && starts.len().saturating_sub(1) < MAX_OUTPUT_LINES {
            let clean = clean_line_bytes(
                &self.current,
                self.current.len() == OUTPUT_LINE_BYTES && self.is_cut,
            );
            text.push_str(&clean);
            starts.push(u32::try_from(text.len()).unwrap_or(u32::MAX));
        }
        OutputSnapshot {
            command: self.command.clone(),
            state: self.state,
            is_cut: self.is_cut,
            text,
            starts,
        }
    }

    fn commit_current(&mut self) {
        let line_count = self.starts.len().saturating_sub(1);
        if line_count >= MAX_OUTPUT_LINES {
            self.is_cut = true;
            self.stopped_growing = true;
            self.current.clear();
            return;
        }
        let clean = clean_line_bytes(
            &self.current,
            self.current.len() == OUTPUT_LINE_BYTES && self.is_cut,
        );
        self.current.clear();
        self.text.push_str(&clean);
        self.starts
            .push(u32::try_from(self.text.len()).unwrap_or(u32::MAX));
    }
}

fn trim_trailing_incomplete_utf8(raw: &[u8]) -> &[u8] {
    let len = raw.len();
    if len == 0 || raw[len - 1] < 0x80 {
        return raw;
    }
    let min_start = len.saturating_sub(4);
    let mut lead = len - 1;
    while lead > min_start && (raw[lead] & 0xC0) == 0x80 {
        lead -= 1;
    }
    let first = raw[lead];
    let expected = match first.leading_ones() {
        2 => 2,
        3 => 3,
        4 => 4,
        _ => return raw,
    };
    if len - lead < expected {
        &raw[..lead]
    } else {
        raw
    }
}

fn clean_line_bytes(raw: &[u8], truncated: bool) -> String {
    let trimmed = if truncated {
        trim_trailing_incomplete_utf8(raw)
    } else {
        raw
    };
    let lossy = String::from_utf8_lossy(trimmed);
    let clean = strip_ansi_and_controls(&lossy);
    if clean.len() <= OUTPUT_LINE_BYTES {
        return clean;
    }
    let mut end = OUTPUT_LINE_BYTES;
    while end > 0 && !clean.is_char_boundary(end) {
        end -= 1;
    }
    clean[..end].to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_split_at_lf_and_crlf() {
        let mut buf = OutputBuffer::new("echo".into());
        buf.push_bytes(b"one\ntwo\r\nthree\n");
        let snap = buf.snapshot();
        assert_eq!(snap.line_count(), 3);
        assert_eq!(snap.line(0), Some("one"));
        assert_eq!(snap.line(1), Some("two"));
        assert_eq!(snap.line(2), Some("three"));
        assert_eq!(snap.all_text(), "one\ntwo\nthree");
    }

    #[test]
    fn a_lone_cr_starts_the_line_over() {
        let mut buf = OutputBuffer::new("progress".into());
        buf.push_bytes(b"10%\r50%\r100%\n");
        let snap = buf.snapshot();
        assert_eq!(snap.line_count(), 1);
        assert_eq!(snap.line(0), Some("100%"));
    }

    #[test]
    fn ansi_escapes_are_removed() {
        let mut buf = OutputBuffer::new("ls".into());
        buf.push_bytes(b"\x1b[32mgreen\x1b[0m\tplain\n");
        let snap = buf.snapshot();
        assert_eq!(snap.line(0), Some("greenplain"));
    }

    #[test]
    fn output_stops_at_the_line_and_byte_caps() {
        let mut buf = OutputBuffer::new("seq".into());
        for i in 0..=MAX_OUTPUT_LINES + 5 {
            buf.push_bytes(format!("L{i}\n").as_bytes());
        }
        let snap = buf.snapshot();
        assert_eq!(snap.line_count(), MAX_OUTPUT_LINES);
        assert!(snap.is_cut);
        assert!(snap.state.subtitle(snap.is_cut).ends_with("Output cut"));

        let mut buf2 = OutputBuffer::new("cat".into());
        buf2.finish(RunOutcome::OutputCapped, 300);
        let snap2 = buf2.snapshot();
        assert!(snap2.is_cut);
        assert_eq!(
            snap2.state.subtitle(snap2.is_cut),
            "Done in 0.3 s \u{b7} Output cut"
        );
    }

    #[test]
    fn long_lines_are_cut_on_a_char_boundary() {
        let mut buf = OutputBuffer::new("wide".into());
        let line = "ğ".repeat(OUTPUT_LINE_BYTES);
        buf.push_bytes(line.as_bytes());
        buf.push_bytes(b"\n");
        let snap = buf.snapshot();
        assert!(snap.is_cut);
        let kept = snap.line(0).unwrap();
        assert!(kept.len() <= OUTPUT_LINE_BYTES);
        assert!(kept.chars().all(|c| c == 'ğ'));
    }

    #[test]
    fn utf8_straddling_line_cap_cuts_cleanly_without_replacement_char() {
        // 4094 ASCII bytes + 4-byte emoji straddling the 4096-byte cap.
        let mut buf = OutputBuffer::new("emoji".into());
        let mut raw = vec![b'a'; OUTPUT_LINE_BYTES - 2];
        raw.extend_from_slice("😀".as_bytes());
        raw.push(b'\n');
        buf.push_bytes(&raw);
        let snap = buf.snapshot();
        assert!(snap.is_cut);
        let kept = snap.line(0).unwrap();
        assert_eq!(kept.len(), OUTPUT_LINE_BYTES - 2);
        assert!(!kept.contains('\u{FFFD}'));

        // 4095 ASCII bytes + 2-byte char straddling the 4096-byte cap.
        let mut buf2 = OutputBuffer::new("accent".into());
        let mut raw2 = vec![b'b'; OUTPUT_LINE_BYTES - 1];
        raw2.extend_from_slice("é".as_bytes());
        raw2.push(b'\n');
        buf2.push_bytes(&raw2);
        let snap2 = buf2.snapshot();
        assert!(snap2.is_cut);
        let kept2 = snap2.line(0).unwrap();
        assert_eq!(kept2.len(), OUTPUT_LINE_BYTES - 1);
        assert!(!kept2.contains('\u{FFFD}'));
    }

    #[test]
    fn the_status_row_follows_the_run_state() {
        assert_eq!(RunState::Running.subtitle(false), "Running…");
        assert_eq!(
            RunState::Succeeded { duration_ms: 300 }.subtitle(false),
            "Done in 0.3 s"
        );
        assert_eq!(
            RunState::Succeeded {
                duration_ms: 12_400
            }
            .subtitle(false),
            "Done in 12 s"
        );
        assert_eq!(
            RunState::Failed { code: 1 }.subtitle(false),
            "Failed with exit code 1"
        );
        assert_eq!(
            RunState::TimedOut.subtitle(false),
            "Stopped after 5 minutes"
        );
        assert_eq!(
            RunState::NotStarted.subtitle(false),
            "Could not start: not found"
        );
        assert_eq!(
            RunState::Busy.subtitle(false),
            "Could not start: Flash is already running 4 programs"
        );
    }
}
