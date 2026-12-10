//! Scratch folders for tests. Dev-only: no crate in the shipped tree may depend
//! on this one (`just release-deps-check`).
//!
//! Every folder is removed when its guard drops, unwinding included. A folder left by a killed
//! process is swept by the next process that uses the same area, but only once nothing holds its
//! owner lock, so parallel nextest processes (one per test) never delete each other's folders.
#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::fs::{File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

/// A folder younger than this is never swept: it may belong to a process that has not yet taken
/// its lock (the lock is taken before the final name exists, so this is a second guard only).
const YOUNG: Duration = Duration::from_secs(10);
/// Folders from builds before the lock existed have no owner file; they go by age alone.
const LOCKLESS_AGE: Duration = Duration::from_mins(30);
const KEEP_VAR: &str = "FLASH_KEEP_SCRATCH";

static NEXT: AtomicU64 = AtomicU64::new(0);
static SWEPT: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// `core/target/test-tmp`, the one place test folders live. Built without `..`, because file change
/// paths must be clean absolute paths (flash.h `FlashFileChange`).
#[must_use]
pub fn root() -> PathBuf {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    manifest
        .parent()
        .unwrap_or(manifest)
        .join("target")
        .join("test-tmp")
}

/// One test folder, `core/target/test-tmp/<area>/<name>-<pid>-<n>`, removed on drop.
#[derive(Debug)]
pub struct Scratch {
    path: PathBuf,
    area_dir: PathBuf,
    base: String,
    // Held for the guard's whole life; the OS drops it when the process dies, even under kill -9,
    // which is how the sweep tells a dead owner from a live one.
    lock: Option<File>,
}

impl Scratch {
    /// Creates a fresh, empty folder. Panics if the folder cannot be made: a test cannot run
    /// without it.
    #[must_use]
    pub fn new(area: &str, name: &str) -> Scratch {
        let area_dir = root().join(area);
        std::fs::create_dir_all(&area_dir)
            .unwrap_or_else(|e| panic!("cannot create {}: {e}", area_dir.display()));
        sweep_once(area, &area_dir);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let base = format!("{name}-{}-{n}", std::process::id());
        let path = area_dir.join(&base);
        let _ = std::fs::remove_dir_all(&path);
        let lock = create_locked(&area_dir, &base, &path);
        Scratch {
            path,
            area_dir,
            base,
            lock: Some(lock),
        }
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl AsRef<Path> for Scratch {
    fn as_ref(&self) -> &Path {
        &self.path
    }
}

impl std::ops::Deref for Scratch {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.path
    }
}

fn create_locked(area_dir: &Path, base: &str, path: &Path) -> File {
    // The lock sits beside the folder, not in it: a test folder is often a core's data dir, whose
    // listing tests check, and Windows cannot rename a folder that holds an open file. It
    // is taken before the folder exists, so no process ever sees a folder that looks dead.
    let lock = lock_file(&sibling_owner(area_dir, base));
    std::fs::create_dir(path).unwrap_or_else(|e| panic!("cannot create {}: {e}", path.display()));
    lock
}

fn sibling_owner(area_dir: &Path, base: &str) -> PathBuf {
    area_dir.join(format!(".{base}.owner"))
}

fn lock_file(path: &Path) -> File {
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
        .unwrap_or_else(|e| panic!("cannot create {}: {e}", path.display()));
    file.try_lock()
        .unwrap_or_else(|e| panic!("cannot lock {}: {e}", path.display()));
    file
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let owner = sibling_owner(&self.area_dir, &self.base);
        if std::env::var_os(KEEP_VAR).is_some_and(|v| v == "1") {
            let kept = self.area_dir.join(format!(".kept-{}", self.base));
            let _ = std::fs::remove_dir_all(&kept);
            if std::fs::rename(&self.path, &kept).is_ok() {
                eprintln!("{KEEP_VAR}=1: kept {}", kept.display());
            }
        } else {
            let _ = std::fs::remove_dir_all(&self.path);
        }
        drop(self.lock.take());
        let _ = std::fs::remove_file(owner);
    }
}

/// The first `Scratch::new` of each area in a process sweeps that area.
fn sweep_once(area: &str, area_dir: &Path) {
    let mut swept = SWEPT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if swept.iter().any(|a| a == area) {
        return;
    }
    swept.push(area.to_owned());
    drop(swept);
    sweep(area_dir, SystemTime::now());
}

/// Removes every folder of `area_dir` whose owner is gone: its lock `.<name>.owner` can be taken,
/// or it has no lock and is older than 30 minutes. Dot names (`.kept-*`, the lock files) and
/// folders younger than 10 seconds are left alone.
pub fn sweep(area_dir: &Path, now: SystemTime) {
    let Ok(entries) = std::fs::read_dir(area_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.is_dir() {
            continue;
        }
        let age = meta
            .modified()
            .ok()
            .and_then(|m| now.duration_since(m).ok())
            .unwrap_or_default();
        if age < YOUNG {
            continue;
        }
        let owner = sibling_owner(area_dir, name);
        let gone = match OpenOptions::new().write(true).open(&owner) {
            Ok(file) => match file.try_lock() {
                Ok(()) => true,
                Err(TryLockError::WouldBlock | TryLockError::Error(_)) => false,
            },
            Err(_) => age > LOCKLESS_AGE,
        };
        if gone {
            let _ = std::fs::remove_dir_all(&path);
            let _ = std::fs::remove_file(&owner);
        }
    }
}

thread_local! {
    static HELD: RefCell<Vec<Scratch>> = const { RefCell::new(Vec::new()) };
}

/// A fresh `Scratch` kept until the calling thread ends, for test helpers that hand out a plain
/// path. libtest runs each test on its own thread, so the folder lives exactly as long as the test
/// (restarts included) and is removed when the test thread finishes, passed or failed.
#[must_use]
pub fn held(area: &str, name: &str) -> PathBuf {
    let scratch = Scratch::new(area, name);
    let path = scratch.path().to_path_buf();
    HELD.with(|held| held.borrow_mut().push(scratch));
    path
}

/// The newest folder `held(area, name)` gave this thread, if any.
#[must_use]
pub fn held_path(area: &str, name: &str) -> Option<PathBuf> {
    let prefix = format!("{name}-{}-", std::process::id());
    let area_dir = root().join(area);
    HELD.with(|held| {
        held.borrow()
            .iter()
            .rev()
            .find(|s| {
                s.area_dir == area_dir
                    && s.base
                        .strip_prefix(&prefix)
                        .is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit()))
            })
            .map(|s| s.path.clone())
    })
}

/// Seeded `SplitMix64` generator shared across tests and benches so corpora stay repeatable
/// without pulling in `rand`.
#[derive(Debug, Clone)]
pub struct SplitMix64(u64);

impl SplitMix64 {
    /// Starts a stream from `seed`.
    #[must_use]
    pub const fn new(seed: u64) -> Self {
        Self(seed)
    }

    /// Returns the next 64-bit value in the stream.
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Returns a number in `0..n` (or `0` when `n == 0`).
    pub fn below(&mut self, n: usize) -> usize {
        usize::try_from(self.next_u64() % (n as u64).max(1)).unwrap_or(0)
    }

    /// Picks one entry from a non-empty slice.
    pub fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[self.below(items.len())]
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader};
    use std::process::{Command, Stdio};

    use super::*;

    const CHILD_VAR: &str = "FLASH_TESTKIT_CHILD";

    fn backdate(path: &Path, by: Duration) {
        let mut options = std::fs::OpenOptions::new();
        // Windows needs the right to write attributes for a new time, and opens a folder only with
        // FILE_FLAG_BACKUP_SEMANTICS; a plain read open is enough on Unix.
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            const FILE_WRITE_ATTRIBUTES: u32 = 0x100;
            const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
            options
                .access_mode(FILE_WRITE_ATTRIBUTES)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS);
        }
        #[cfg(not(windows))]
        options.read(true);
        let file = options.open(path).unwrap();
        file.set_modified(SystemTime::now() - by).unwrap();
    }

    /// Runs `child_creates_and_exits` in a fresh process of this test binary; returns the folder
    /// it printed.
    fn child(area: &str, keep: bool) -> PathBuf {
        let mut cmd = Command::new(std::env::current_exe().unwrap());
        cmd.args(["--exact", "tests::child_creates_and_exits", "--nocapture"])
            .env(CHILD_VAR, area)
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        if keep {
            cmd.env(KEEP_VAR, "1");
        } else {
            cmd.env_remove(KEEP_VAR);
        }
        let mut proc = cmd.spawn().unwrap();
        let out = proc.stdout.take().unwrap();
        // Every line is read: closing the pipe early would make the child's later prints fail.
        let lines: Vec<String> = BufReader::new(out).lines().map_while(Result::ok).collect();
        let line = lines
            .iter()
            .find_map(|l| l.strip_prefix("scratch=").map(PathBuf::from));
        assert!(proc.wait().unwrap().success());
        line.unwrap()
    }

    /// Only does something when started by `child`: makes a folder and leaves the process in the
    /// way the variable says (exit without drop, or a normal drop).
    #[test]
    fn child_creates_and_exits() {
        let Some(area) = std::env::var_os(CHILD_VAR) else {
            return;
        };
        let area = area.to_str().unwrap().to_owned();
        let scratch = Scratch::new(&area, "child");
        println!("scratch={}", scratch.path().display());
        if std::env::var_os(KEEP_VAR).is_some() {
            drop(scratch);
            return;
        }
        // Like a killed test: no destructor runs, the OS releases the lock.
        std::process::exit(0);
    }

    #[test]
    fn drop_removes_the_folder() {
        let s = Scratch::new("testkit", "drop");
        std::fs::write(s.path().join("f"), b"x").unwrap();
        let path = s.path().to_path_buf();
        assert!(path.is_dir());
        drop(s);
        assert!(!path.exists());
    }

    #[test]
    fn drop_runs_while_unwinding() {
        let path = std::thread::spawn(|| {
            let s = Scratch::new("testkit", "unwind");
            let path = s.path().to_path_buf();
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
                let _s = s;
                panic!("test failure");
            }));
            assert!(r.is_err());
            path
        })
        .join()
        .unwrap();
        assert!(!path.exists());
    }

    #[test]
    fn a_dead_owners_folder_is_swept() {
        let area = "testkit-dead";
        let path = child(area, false);
        assert!(
            path.is_dir(),
            "the child exited without removing its folder"
        );
        backdate(&path, Duration::from_mins(1));
        sweep(&root().join(area), SystemTime::now());
        assert!(!path.exists());
    }

    #[test]
    fn a_live_owners_folder_is_kept() {
        let s = Scratch::new("testkit-live", "live");
        backdate(s.path(), Duration::from_hours(1));
        sweep(&root().join("testkit-live"), SystemTime::now());
        assert!(s.path().is_dir());
    }

    #[test]
    fn lockless_folders_go_by_age() {
        let area_dir = root().join("testkit-lockless");
        let old = area_dir.join(format!("old-{}", std::process::id()));
        let young = area_dir.join(format!("young-{}", std::process::id()));
        for d in [&old, &young] {
            let _ = std::fs::remove_dir_all(d);
            std::fs::create_dir_all(d).unwrap();
        }
        backdate(&old, Duration::from_mins(31));
        backdate(&young, Duration::from_mins(20));
        sweep(&area_dir, SystemTime::now());
        assert!(!old.exists());
        assert!(young.is_dir());
        std::fs::remove_dir_all(&young).unwrap();
    }

    #[test]
    fn a_young_dead_folder_waits() {
        let area = "testkit-young";
        let path = child(area, false);
        sweep(&root().join(area), SystemTime::now());
        assert!(path.is_dir(), "younger than 10 s, so left alone");
        backdate(&path, Duration::from_mins(1));
        sweep(&root().join(area), SystemTime::now());
        assert!(!path.exists());
    }

    #[test]
    fn keep_renames_to_a_dot_name_the_sweep_ignores() {
        let area = "testkit-keep";
        let path = child(area, true);
        assert!(!path.exists());
        let kept = path.parent().unwrap().join(format!(
            ".kept-{}",
            path.file_name().unwrap().to_str().unwrap()
        ));
        assert!(kept.is_dir());
        backdate(&kept, Duration::from_hours(1));
        sweep(&root().join(area), SystemTime::now());
        assert!(kept.is_dir());
        std::fs::remove_dir_all(&kept).unwrap();
    }

    #[test]
    fn held_lives_until_the_thread_ends() {
        let (path, found) = std::thread::spawn(|| {
            let path = held("testkit", "held");
            let found = held_path("testkit", "held");
            assert!(path.is_dir());
            (path, found)
        })
        .join()
        .unwrap();
        assert_eq!(found.as_deref(), Some(path.as_path()));
        assert!(!path.exists());
    }
}
