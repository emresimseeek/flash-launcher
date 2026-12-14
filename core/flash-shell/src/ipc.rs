//! The versioned stdio protocol between Flash.exe (the host) and this helper: one JSON object per
//! line (NDJSON), each carrying `"t"` (its type) and `"v"` (the protocol version).
//!
//! Nothing here panics on input: a line that is too long, not JSON, of another version or of an
//! unknown type is reported as a [`ReadError`] and the stream goes on with the next line. Messages
//! never carry window titles, file contents or user text; `fault` carries only a code.

use std::io::{self, BufRead, Write};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The protocol version both sides write on every line and require on every line they read.
pub const PROTOCOL_VERSION: u64 = 1;

/// The longest line either side accepts. `config` carries a settings snapshot, which stays far
/// below this; anything longer is a broken or hostile writer, and buffering it would let that
/// writer grow the helper without bound.
pub const MAX_LINE_BYTES: usize = 256 * 1024;

const UTF8_BOM: &[u8] = b"\xEF\xBB\xBF";

/// What Flash.exe sends the helper.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum HostMessage {
    /// The full settings and theme snapshot, idempotent, sent after the handshake and after every
    /// change. `journal` is the taskbar recovery journal the helper must use.
    Config {
        /// The recovery journal's absolute path (`<Data>\taskbar-hidden.json`).
        #[serde(default)]
        journal: Option<String>,
        /// The shell settings (see `dock::config` for the shape the dock reads).
        #[serde(default)]
        settings: Value,
        /// The host started the watchdog; only then may the helper hide the native taskbar.
        #[serde(default)]
        watchdog: bool,
    },
    /// Island activity (dictation phase, timer, media, device levels), opaque to the protocol layer.
    Activity {
        /// The activity snapshot.
        #[serde(default)]
        activity: Value,
    },
    /// Game mode turned on or off.
    GameMode {
        /// Whether game mode is on.
        on: bool,
    },
    /// Give the native taskbar back now (state and visibility), whatever the helper holds.
    RestoreTaskbar,
    /// A liveness probe; the helper answers with `pong` carrying the same `seq`.
    Ping {
        /// Echoed in the answer.
        seq: u64,
    },
    /// Restore everything the helper changed, then exit.
    Quit,
}

/// What the helper sends Flash.exe.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum HelperMessage {
    /// The first line the helper writes.
    Hello {
        /// The helper's process id.
        pid: u32,
    },
    /// The helper applied the first `config`.
    Ready {
        /// The surfaces the helper runs.
        surfaces: Vec<String>,
    },
    /// The answer to `ping`.
    Pong {
        /// The `seq` of the `ping`.
        seq: u64,
    },
    /// A user action Flash.exe carries out (open the launcher, a media command, ...).
    Action {
        /// The action's name.
        name: String,
        /// The action's arguments.
        #[serde(default)]
        args: Value,
    },
    /// A settings change made in a surface (pins, order); Flash.exe persists it and echoes `config`.
    SettingsPatch {
        /// The changed settings.
        patch: Value,
    },
    /// What the helper holds of the native shell.
    State {
        /// Whether the helper holds the native taskbar hidden.
        taskbar_hidden: bool,
        /// The work-area strip the helper reserves, in physical pixels (0: none).
        appbar_px: u32,
        /// The surfaces the helper runs.
        surfaces: Vec<String>,
        /// How far below the top of the primary monitor the top bar and the resting island reach,
        /// in physical pixels (0: neither shows), so Flash.exe can place its own pills below them.
        #[serde(default)]
        top_px: u32,
    },
    /// Something went wrong; a code only, never a title, path or name.
    Fault {
        /// What went wrong.
        code: FaultCode,
    },
}

/// The faults the helper reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FaultCode {
    /// A line was not a JSON object.
    MalformedLine,
    /// A line was longer than [`MAX_LINE_BYTES`].
    LineTooLong,
    /// A line carried another protocol version.
    UnsupportedVersion,
    /// A line carried a type this helper does not know.
    UnknownMessage,
    /// The recovery journal could not be written, so nothing was hidden.
    JournalUnwritable,
    /// A restore did not verify; the journal is kept for the next try.
    RestoreIncomplete,
    /// Explorer did not answer in time; nothing was sent to it.
    ExplorerHung,
    /// A taskbar request came before `config` named the journal.
    NotConfigured,
}

/// Why a line could not be read as a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadError {
    /// Longer than [`MAX_LINE_BYTES`]; the rest of the line was skipped.
    TooLong,
    /// Not UTF-8 JSON, not an object, or without a type.
    Malformed,
    /// A `"v"` other than [`PROTOCOL_VERSION`], or none.
    UnsupportedVersion,
    /// A well-formed line of a type this side does not know.
    UnknownType,
    /// The stream failed; the reader stops.
    Io(io::ErrorKind),
}

impl ReadError {
    /// The fault code reported for this error.
    #[must_use]
    pub fn fault(self) -> FaultCode {
        match self {
            Self::TooLong => FaultCode::LineTooLong,
            Self::Malformed | Self::Io(_) => FaultCode::MalformedLine,
            Self::UnsupportedVersion => FaultCode::UnsupportedVersion,
            Self::UnknownType => FaultCode::UnknownMessage,
        }
    }
}

/// Reads newline-terminated lines with a hard length cap. A final line without a newline still
/// counts; blank lines are skipped; a trailing `\r` is dropped.
pub struct LineReader<R> {
    inner: R,
    max: usize,
    line: Vec<u8>,
    first: bool,
}

impl<R: BufRead> LineReader<R> {
    /// A reader that accepts lines up to [`MAX_LINE_BYTES`].
    pub fn new(inner: R) -> Self {
        Self::with_limit(inner, MAX_LINE_BYTES)
    }

    /// A reader that accepts lines up to `max` bytes (not counting the newline).
    pub fn with_limit(inner: R, max: usize) -> Self {
        Self {
            inner,
            max,
            line: Vec::new(),
            first: true,
        }
    }

    /// The next non-blank line, `None` at the end of the stream.
    pub fn next_line(&mut self) -> Option<Result<&[u8], ReadError>> {
        loop {
            match self.fill_line() {
                Ok(LineEnd::Eof) => return None,
                Ok(LineEnd::Overflow) => return Some(Err(ReadError::TooLong)),
                Ok(LineEnd::Line) => {
                    // Some writers (Windows PowerShell's stdin) open the stream with a UTF-8 byte order mark.
                    if std::mem::take(&mut self.first) && self.line.starts_with(UTF8_BOM) {
                        self.line.drain(..UTF8_BOM.len());
                    }
                    if self.line.last() == Some(&b'\r') {
                        self.line.pop();
                    }
                    if self.line.iter().all(u8::is_ascii_whitespace) {
                        continue;
                    }
                    return Some(Ok(&self.line));
                }
                Err(kind) => return Some(Err(ReadError::Io(kind))),
            }
        }
    }

    /// The next message, `None` at the end of the stream.
    pub fn next_message<T: DeserializeOwned>(&mut self) -> Option<Result<T, ReadError>> {
        self.next_line().map(|line| line.and_then(decode))
    }

    fn fill_line(&mut self) -> Result<LineEnd, io::ErrorKind> {
        self.line.clear();
        let mut overflow = false;
        loop {
            let available = match self.inner.fill_buf() {
                Ok(bytes) => bytes,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e.kind()),
            };
            if available.is_empty() {
                return Ok(if overflow {
                    LineEnd::Overflow
                } else if self.line.is_empty() {
                    LineEnd::Eof
                } else {
                    LineEnd::Line
                });
            }
            let newline = available.iter().position(|&b| b == b'\n');
            let chunk = &available[..newline.unwrap_or(available.len())];
            if !overflow {
                if self.line.len() + chunk.len() > self.max {
                    overflow = true;
                    self.line.clear();
                } else {
                    self.line.extend_from_slice(chunk);
                }
            }
            let used = newline.map_or(available.len(), |at| at + 1);
            self.inner.consume(used);
            if newline.is_some() {
                return Ok(if overflow {
                    LineEnd::Overflow
                } else {
                    LineEnd::Line
                });
            }
        }
    }
}

enum LineEnd {
    Line,
    Overflow,
    Eof,
}

/// Decodes one line (without its newline) as a message of the current protocol version.
pub fn decode<T: DeserializeOwned>(line: &[u8]) -> Result<T, ReadError> {
    let value: Value = serde_json::from_slice(line).map_err(|_| ReadError::Malformed)?;
    let Value::Object(map) = value else {
        return Err(ReadError::Malformed);
    };
    if !matches!(map.get("t"), Some(Value::String(_))) {
        return Err(ReadError::Malformed);
    }
    if map.get("v").and_then(Value::as_u64) != Some(PROTOCOL_VERSION) {
        return Err(ReadError::UnsupportedVersion);
    }
    serde_json::from_value(Value::Object(map)).map_err(|e| {
        // A known type with bad fields is malformed; an unknown tag is a newer peer's message.
        if e.to_string().starts_with("unknown variant") {
            ReadError::UnknownType
        } else {
            ReadError::Malformed
        }
    })
}

/// Encodes a message as one line with `"v"` set and the newline appended.
pub fn encode<T: Serialize>(message: &T) -> io::Result<Vec<u8>> {
    let value = serde_json::to_value(message).map_err(io::Error::other)?;
    let Value::Object(mut map) = value else {
        return Err(io::Error::other("a protocol message must be a JSON object"));
    };
    map.insert("v".to_owned(), Value::from(PROTOCOL_VERSION));
    let mut line = serde_json::to_vec(&Value::Object(map)).map_err(io::Error::other)?;
    line.push(b'\n');
    Ok(line)
}

/// Writes one message and flushes, so the peer sees it at once.
pub fn write_message<W: Write, T: Serialize>(out: &mut W, message: &T) -> io::Result<()> {
    out.write_all(&encode(message)?)?;
    out.flush()
}

#[cfg(test)]
#[path = "ipc_tests.rs"]
mod tests;
