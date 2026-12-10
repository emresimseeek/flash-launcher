//! The embedded TypeScript runner and its file under `plugins/runner/`.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};

/// The runner's text, embedded at build time.
pub const RUNNER: &str = include_str!("../../../sdk/runner/runner.mts");

/// 64-bit FNV-1a, computed at build time; the file name only has to change when the text does.
#[must_use]
pub const fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut i = 0;
    while i < bytes.len() {
        hash ^= bytes[i] as u64;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
        i += 1;
    }
    hash
}

/// The runner's hash, named in its file.
pub const RUNNER_HASH: u64 = fnv1a64(RUNNER.as_bytes());

/// Writes the runner into `dir` as `<16 hex>.mts` (a temporary file, then a rename) unless it is
/// already there, and deletes older runner files. Returns its path.
pub fn write_runner(dir: &Path) -> io::Result<PathBuf> {
    // One writer at a time in this process; the temporary name is per call too, so two cores that
    // share a data folder never rename each other's half-written file.
    static WRITING: Mutex<()> = Mutex::new(());
    static CALLS: AtomicU64 = AtomicU64::new(0);
    let _writing = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
    std::fs::create_dir_all(dir)?;
    let name = format!("{RUNNER_HASH:016x}.mts");
    let path = dir.join(&name);
    if std::fs::read(&path).is_ok_and(|bytes| bytes == RUNNER.as_bytes()) {
        return Ok(path);
    }
    let call = CALLS.fetch_add(1, Ordering::Relaxed);
    let tmp = dir.join(format!("{name}.{}-{call}.tmp", std::process::id()));
    std::fs::write(&tmp, RUNNER)?;
    std::fs::rename(&tmp, &path)?;
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let other = entry.file_name();
            let other = other.to_string_lossy();
            if other.ends_with(".mts") && other != name {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn many_writers_at_once_all_get_the_file() {
        let scratch = flash_testkit::Scratch::new("plugin-runner", "race");
        let dir = scratch.path().join("runner");
        let handles: Vec<_> = (0..8)
            .map(|_| {
                let dir = dir.clone();
                std::thread::spawn(move || write_runner(&dir).map_err(|e| e.to_string()))
            })
            .collect();
        for handle in handles {
            let path = handle.join().unwrap().unwrap();
            assert_eq!(std::fs::read_to_string(path).unwrap(), RUNNER);
        }
    }

    #[test]
    fn fnv1a_matches_its_reference_values() {
        assert_eq!(fnv1a64(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a64(b"a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(fnv1a64(b"foobar"), 0x8594_4171_f739_67e8);
    }
}
