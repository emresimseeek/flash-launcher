//! One-shot script command execution helpers: platform command building, streaming last-line
//! capture, and spawn error classification.

use std::ffi::OsString;
use std::io::{self, Read};
use std::path::Path;

use crate::api::{ScriptNotStarted, SpawnSpec};

/// Maximum concurrent script runs in one host.
pub const MAX_SCRIPT_RUNS: usize = 8;

/// Maximum bytes retained for a single stdout line; the rest of the line is drained.
pub const LAST_LINE_BYTES: usize = 4 * 1024;

/// Streams `reader` to EOF and returns at most the last `max_bytes` of stdout as UTF-8.
pub fn read_tail_bytes(mut reader: impl Read, max_bytes: usize) -> String {
    let mut ring: std::collections::VecDeque<u8> = std::collections::VecDeque::new();
    let mut buf = [0_u8; 8 * 1024];
    loop {
        let n = match reader.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        if n >= max_bytes {
            ring.clear();
            ring.extend(&buf[n - max_bytes..n]);
        } else {
            let overflow = ring.len().saturating_add(n).saturating_sub(max_bytes);
            ring.drain(..overflow);
            ring.extend(&buf[..n]);
        }
    }
    let bytes: Vec<u8> = ring.into_iter().collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Builds the OS [`SpawnSpec`] for running `<folder>/<file>` with optional `argument` in `cwd`.
#[must_use]
pub fn build_script_spec(
    folder: &Path,
    file: &str,
    argument: Option<&str>,
    cwd: &Path,
) -> SpawnSpec {
    let args: Vec<String> = argument.map(str::to_owned).into_iter().collect();
    build_script_spec_args(folder, file, &args, cwd)
}

/// Builds the OS [`SpawnSpec`] for running `<folder>/<file>` with positional `arguments` in `cwd`.
#[must_use]
pub fn build_script_spec_args(
    folder: &Path,
    file: &str,
    arguments: &[String],
    cwd: &Path,
) -> SpawnSpec {
    let script_path = folder.join(file);
    #[cfg(windows)]
    {
        let ext = script_path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("");
        if ext.eq_ignore_ascii_case("ps1") {
            let mut args = vec![
                OsString::from("-NoLogo"),
                OsString::from("-NoProfile"),
                OsString::from("-NonInteractive"),
                OsString::from("-ExecutionPolicy"),
                OsString::from("Bypass"),
                OsString::from("-File"),
                script_path.into_os_string(),
            ];
            for arg in arguments {
                args.push(OsString::from(arg));
            }
            return SpawnSpec {
                program: std::path::PathBuf::from("powershell.exe"),
                args,
                cwd: cwd.to_path_buf(),
            };
        }
        // `.cmd` and `.bat` run directly as the program so Rust escapes arguments by cmd.exe rules
        // and rejects unsafe arguments at spawn.
        let args = arguments.iter().map(OsString::from).collect();
        SpawnSpec {
            program: script_path,
            args,
            cwd: cwd.to_path_buf(),
        }
    }
    #[cfg(not(windows))]
    {
        let args = arguments.iter().map(OsString::from).collect();
        SpawnSpec {
            program: script_path,
            args,
            cwd: cwd.to_path_buf(),
        }
    }
}

/// Classifies a spawn `io::Error` into [`ScriptNotStarted`].
#[must_use]
pub fn classify_spawn_error(err: &io::Error) -> ScriptNotStarted {
    match err.kind() {
        io::ErrorKind::NotFound => ScriptNotStarted::Missing,
        io::ErrorKind::PermissionDenied => ScriptNotStarted::Permission,
        io::ErrorKind::InvalidInput => ScriptNotStarted::UnsafeArgument,
        _ => ScriptNotStarted::Other,
    }
}

/// Streams `reader` to EOF and returns the last non-empty line, keeping at most
/// [`LAST_LINE_BYTES`] of any line.
pub fn read_last_non_empty_line(mut reader: impl Read) -> String {
    let mut last_non_empty: Vec<u8> = Vec::new();
    let mut current: Vec<u8> = Vec::new();
    let mut buf = [0_u8; 8 * 1024];

    loop {
        let n = match reader.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        for &byte in &buf[..n] {
            if byte == b'\n' {
                commit_line(&mut current, &mut last_non_empty);
            } else if current.len() < LAST_LINE_BYTES {
                current.push(byte);
            }
        }
    }
    commit_line(&mut current, &mut last_non_empty);
    String::from_utf8_lossy(&last_non_empty).into_owned()
}

fn commit_line(current: &mut Vec<u8>, last_non_empty: &mut Vec<u8>) {
    if current.last() == Some(&b'\r') {
        current.pop();
    }
    if !current.iter().all(u8::is_ascii_whitespace) {
        last_non_empty.clear();
        last_non_empty.extend_from_slice(current);
    }
    current.clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_last_non_empty_line_and_caps_long_line_at_4k() {
        let mut input = Vec::new();
        for _ in 0..1024 {
            input.extend_from_slice(b"filler line of output\n");
        }
        input.extend_from_slice(b"final real line\r\n   \n\n");
        assert_eq!(
            read_last_non_empty_line(input.as_slice()),
            "final real line"
        );

        let long_line = vec![b'x'; 10 * 1024];
        let kept = read_last_non_empty_line(long_line.as_slice());
        assert_eq!(kept.len(), LAST_LINE_BYTES);
        assert!(kept.bytes().all(|b| b == b'x'));
    }
}
