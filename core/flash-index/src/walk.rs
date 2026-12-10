//! The portable folder walk: `std::fs::read_dir` on a few threads that share
//! one stack of folders still to read.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use crate::blocked::Blocked;
use crate::build::Builder;
use crate::error::IndexError;
use crate::format::{DIR, PACKAGE, SYMLINK};
use crate::le::to_u32;
use crate::qos::{Pace, Priority};
use crate::view::MAX_DEPTH;

/// Interval at which a helper parked by low priority re-checks whether priority rose.
const LOW_PRIORITY_RECHECK: Duration = Duration::from_millis(50);

/// Folder extensions macOS shows as one document or app: listed as leaves, never entered.
pub const PACKAGE_EXTENSIONS: [&str; 32] = [
    "app",
    "bundle",
    "framework",
    "plugin",
    "kext",
    "xpc",
    "appex",
    "photoslibrary",
    "musiclibrary",
    "tvlibrary",
    "xcodeproj",
    "xcworkspace",
    "playground",
    "rtfd",
    "pages",
    "numbers",
    "key",
    "scptd",
    "pkg",
    "mpkg",
    // Each conforms to com.apple.package on macOS (UTType, directory supertype), so Finder shows it
    // as one file; walking into a result bundle or an archive filled root lists with its insides.
    "xcresult",
    "xcarchive",
    "dSYM",
    "doccarchive",
    "mlmodelc",
    "mlpackage",
    "sparsebundle",
    "xcappdata",
    "qlgenerator",
    "mdimporter",
    "prefPane",
    "saver",
];

/// What the walk and change events skip.
#[derive(Debug, Clone, Default)]
pub struct WalkRules {
    /// Folder names never entered, compared without ASCII case.
    pub skip: Vec<String>,
    /// Skip folders whose name starts with a dot.
    pub skips_hidden: bool,
    /// Folders listed but never entered, and roots never read.
    pub blocked: Blocked,
    /// Files and folders never listed and never entered.
    pub exclude: Blocked,
    /// Roots listed and never read, compared exactly: their volume is absent, and their entries
    /// come from the index the walk replaces.
    pub unread_roots: Vec<String>,
    /// The priority every walking thread follows; `None` leaves the threads as they are.
    pub pace: Option<Arc<Pace>>,
    /// Optional cap on recorded entries; once reached, the walk stops and sets
    /// [`WalkCounters::truncated`], returning the entries collected so far.
    pub max_entries: Option<u32>,
    /// A folder name whose read fails as a cloud folder's would with downloads off, so tests can
    /// see that refusal counted (never set in the app).
    #[doc(hidden)]
    pub test_refuse: Option<String>,
    /// Runs before each folder below a root is read, told whether a helper reads it, so a test can
    /// hold a walk at a point it chooses (never set in the app).
    #[doc(hidden)]
    pub test_hook: Option<TestHook>,
}

/// A test's hook into the walk; see [`WalkRules::test_hook`].
#[doc(hidden)]
#[derive(Clone)]
pub struct TestHook(pub Arc<dyn Fn(bool) + Send + Sync>);

impl std::fmt::Debug for TestHook {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("TestHook")
    }
}

impl WalkRules {
    /// True when a folder called `name` is never entered (a skip name or, with `skip_hidden`, a
    /// dot-folder).
    #[must_use]
    pub fn skips_dir(&self, name: &str) -> bool {
        (self.skips_hidden && name.starts_with('.'))
            || self.skip.iter().any(|s| s.eq_ignore_ascii_case(name))
    }
}

/// True when a folder called `name` is a package leaf.
#[must_use]
pub fn is_package(name: &str) -> bool {
    Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            PACKAGE_EXTENSIONS
                .iter()
                .any(|p| p.eq_ignore_ascii_case(ext))
        })
}

/// Live counts of a walk, read by progress notices (counts only, never names).
#[derive(Debug, Default)]
pub struct WalkCounters {
    /// Entries recorded so far.
    pub scanned: AtomicU64,
    /// Names that are not UTF-8, folders that could not be read and roots that are gone.
    pub skipped: AtomicU64,
    /// True when the walk stopped early because [`WalkRules::max_entries`] was reached.
    pub truncated: AtomicBool,
}

const NO_TEMP: u32 = u32::MAX;

// A folder's children are read only below this depth, so a listed path never has more than
// MAX_DEPTH names under its root.
const READ_BELOW: usize = MAX_DEPTH - 1;

#[derive(Debug, Clone, Copy, Default)]
struct EntryMeta {
    mtime_ns: i64,
    size_bytes: u64,
}

#[derive(Debug, Clone, Copy)]
struct Rec {
    temp: u32,
    parent: u32,
    off: u32,
    len: u16,
    flags: u16,
    mtime_ns: i64,
    size_bytes: u64,
}

#[derive(Default)]
struct Local {
    names: String,
    recs: Vec<Rec>,
    git_repo_temps: Vec<u32>,
}

/// A folder still to read. Its temporary id is taken when its parent lists it, before any child
/// of it is recorded, so `assemble` always meets a parent first.
struct Folder {
    path: PathBuf,
    temp: u32,
    depth: usize,
    is_root: bool,
}

struct Stack {
    folders: Vec<Folder>,
    // Workers holding a folder they have not finished; with an empty stack and none busy, no
    // more folders can appear.
    busy: usize,
    has_quit: bool,
    // Threads inside a condvar wait, so a test can order its calls without sleeping.
    #[cfg(test)]
    waiting: usize,
}

struct Shared<'a> {
    stack: Mutex<Stack>,
    // Wakes a helper parked by a low priority: no notice reaches it when the priority rises, so it
    // looks again this often.
    park: Duration,
    wake: Condvar,
    next_temp: AtomicU32,
    rules: &'a WalkRules,
    cancel: &'a AtomicBool,
    counters: &'a WalkCounters,
    cancelled: AtomicBool,
}

impl Shared<'_> {
    fn lock(&self) -> MutexGuard<'_, Stack> {
        self.stack.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn cancelled(&self) -> bool {
        if self.cancel.load(Ordering::Relaxed) {
            self.cancelled.store(true, Ordering::Relaxed);
            self.lock().has_quit = true;
            self.wake.notify_all();
            return true;
        }
        false
    }

    fn is_low_priority(&self) -> bool {
        self.rules
            .pace
            .as_ref()
            .is_some_and(|p| p.get() == Priority::Low)
    }

    fn wait_counted<'a>(
        &self,
        mut stack: MutexGuard<'a, Stack>,
        timeout: Option<Duration>,
    ) -> MutexGuard<'a, Stack> {
        #[cfg(test)]
        {
            stack.waiting += 1;
        }
        stack = match timeout {
            Some(dur) => {
                self.wake
                    .wait_timeout(stack, dur)
                    .unwrap_or_else(PoisonError::into_inner)
                    .0
            }
            None => self
                .wake
                .wait(stack)
                .unwrap_or_else(PoisonError::into_inner),
        };
        #[cfg(test)]
        {
            stack.waiting -= 1;
        }
        stack
    }

    // Hands in the folders the caller found in its last folder and takes the next one; `None`
    // once every folder is read or the walk was cancelled. One lock per folder read: the
    // read_dir calls around it cost far more.
    fn next(&self, found: &mut Vec<Folder>, finished_one: bool, is_helper: bool) -> Option<Folder> {
        let mut stack = self.lock();
        if finished_one {
            stack.busy -= 1;
        }
        let added = found.len();
        stack.folders.append(found);
        // Every waiter, even for one folder: at low priority a woken helper parks again, so a
        // single wake could miss the caller, the one thread that may take it.
        if added > 0 {
            self.wake.notify_all();
        }
        loop {
            if stack.has_quit {
                return None;
            }
            // Checked before a helper parks: at low priority the last folder may be a helper's,
            // and only this check ends the walk.
            if stack.folders.is_empty() && stack.busy == 0 {
                stack.has_quit = true;
                self.wake.notify_all();
                return None;
            }
            // At low priority one thread walks: a helper finishes its folder and parks until the
            // priority rises or the walk ends.
            if is_helper && self.is_low_priority() {
                stack = self.wait_counted(stack, Some(self.park));
                continue;
            }
            if let Some(folder) = stack.folders.pop() {
                stack.busy += 1;
                return Some(folder);
            }
            stack = self.wait_counted(stack, None);
        }
    }

    fn skip(&self) {
        self.counters.skipped.fetch_add(1, Ordering::Relaxed);
    }

    fn hit_cap(&self) -> bool {
        self.counters.truncated.load(Ordering::Relaxed)
    }

    fn record(
        &self,
        local: &mut Local,
        temp: u32,
        parent: u32,
        name: &str,
        flags: u16,
        meta: EntryMeta,
    ) -> bool {
        if let Some(cap) = self.rules.max_entries {
            let prev = self.counters.scanned.fetch_add(1, Ordering::Relaxed);
            if prev >= u64::from(cap) {
                self.counters.scanned.fetch_sub(1, Ordering::Relaxed);
                self.counters.truncated.store(true, Ordering::Relaxed);
                self.lock().has_quit = true;
                self.wake.notify_all();
                return false;
            }
        } else {
            self.counters.scanned.fetch_add(1, Ordering::Relaxed);
        }
        let Ok(len) = u16::try_from(name.len()) else {
            self.skip();
            return true;
        };
        let off = to_u32(local.names.len());
        local.names.push_str(name);
        local.recs.push(Rec {
            temp,
            parent,
            off,
            len,
            flags,
            mtime_ns: meta.mtime_ns,
            size_bytes: meta.size_bytes,
        });
        true
    }

    // Takes a folder off the stack before any helper exists. Helpers started first could take
    // every folder of a small tree, and the caller would then never set its priority, so
    // `assemble`, which runs on it afterwards, would run at the thread's starting class.
    fn claim(&self) -> Option<Folder> {
        let mut stack = self.lock();
        let folder = stack.folders.pop()?;
        stack.busy += 1;
        Some(folder)
    }

    // One worker: reads `first` (already counted as busy), then folders until none are left. The
    // caller's thread is a worker too. Always disables cloud-file materialization on this thread
    // regardless of whether a `Pace` is configured.
    fn work(&self, is_helper: bool, first: Option<Folder>) -> Local {
        crate::qos::with_materialization_off(|| {
            let mut local = Local::default();
            let mut found = Vec::new();
            let mut finished_one = false;
            let mut applied = None;
            let mut claimed = first;
            while let Some(folder) = claimed
                .take()
                .or_else(|| self.next(&mut found, finished_one, is_helper))
            {
                finished_one = true;
                if let Some(pace) = &self.rules.pace {
                    // One relaxed load per folder: a change reaches a running walk at the next folder.
                    let now = pace.get();
                    if applied != Some(now) {
                        pace.apply_to_current_thread(now);
                        applied = Some(now);
                    }
                    pace.note(is_helper);
                }
                if !folder.is_root
                    && let Some(hook) = &self.rules.test_hook
                {
                    (hook.0)(is_helper);
                }
                self.read(&folder, &mut local, &mut found);
            }
            local
        })
    }

    fn push_subfolder(&self, folder: &Folder, name: &str, temp: u32, found: &mut Vec<Folder>) {
        let depth = folder.depth + 1;
        if depth >= READ_BELOW {
            return;
        }
        let path = folder.path.join(name);
        // A blocked folder stays a row; opening it could raise a system prompt.
        let is_blocked = !self.rules.blocked.is_empty()
            && path
                .to_str()
                .is_some_and(|p| self.rules.blocked.is_blocked(p));
        if is_blocked {
            return;
        }
        found.push(Folder {
            path,
            temp,
            depth,
            is_root: false,
        });
    }

    // Records the entries of `folder` and collects its sub-folders into `found`. Only the entry's
    // own type is used (no stat per entry): a link is a leaf and never followed.
    fn read(&self, folder: &Folder, local: &mut Local, found: &mut Vec<Folder>) {
        if self.cancelled() {
            return;
        }
        let refused = self
            .rules
            .test_refuse
            .as_deref()
            .is_some_and(|name| folder.path.file_name().is_some_and(|n| n == name));
        let read = if refused {
            None
        } else {
            fs::read_dir(&folder.path).ok()
        };
        let Some(entries) = read else {
            // An unreadable or vanished folder: counted, never fatal; it stays listed.
            self.skip();
            return;
        };
        for entry in entries {
            if self.cancelled() || self.hit_cap() {
                return;
            }
            let Ok(entry) = entry else {
                self.skip();
                continue;
            };
            let os_name = entry.file_name();
            let Some(name) = os_name.to_str() else {
                self.skip();
                continue;
            };
            if !self.rules.exclude.is_empty() {
                let path = folder.path.join(name);
                if path
                    .to_str()
                    .is_some_and(|p| self.rules.exclude.is_blocked(p))
                {
                    continue;
                }
            }
            let Ok(kind) = entry.file_type() else {
                self.skip();
                continue;
            };
            if name == ".git" && folder.temp != NO_TEMP {
                local.git_repo_temps.push(folder.temp);
            }
            if kind.is_symlink() {
                let meta = entry_meta(&entry, false);
                if !self.record(local, NO_TEMP, folder.temp, name, SYMLINK, meta) {
                    return;
                }
            } else if !kind.is_dir() {
                let meta = entry_meta(&entry, true);
                if !self.record(local, NO_TEMP, folder.temp, name, 0, meta) {
                    return;
                }
            } else if self.rules.skips_dir(name) {
                // Skipped folders are a rule, not a failure: neither listed nor counted.
            } else if is_package(name) {
                let meta = entry_meta(&entry, false);
                if !self.record(local, NO_TEMP, folder.temp, name, PACKAGE, meta) {
                    return;
                }
            } else {
                let temp = self.next_temp.fetch_add(1, Ordering::Relaxed);
                if !self.record(local, temp, folder.temp, name, DIR, EntryMeta::default()) {
                    return;
                }
                self.push_subfolder(folder, name, temp, found);
            }
        }
    }
}

/// Walks `roots` (absolute, already expanded) with `threads` workers and returns the entries as
/// a [`Builder`] whose ids are made canonical by `finish`, so the thread interleaving never
/// shows in the file. Our rules are checked once per folder, so a skipped folder is never
/// entered. Symlinks below a root are leaves, packages are leaves, names that are not UTF-8,
/// unreadable folders and missing roots are counted as skipped; a root that is a link to a
/// folder is walked, one that is a file lists nothing. One thread walks on the caller's thread.
/// [`IndexError::Cancelled`] once `cancel` is set.
pub fn walk(
    roots: &[String],
    rules: &WalkRules,
    threads: usize,
    cancel: &AtomicBool,
    counters: &WalkCounters,
) -> Result<Builder, IndexError> {
    let mut builder = Builder::new(roots);
    if roots.is_empty() {
        return Ok(builder);
    }
    let mut folders = Vec::with_capacity(roots.len());
    crate::qos::with_materialization_off(|| {
        for (i, root) in roots.iter().enumerate() {
            // A blocked root is listed and never read: not even its metadata, which could prompt. A
            // root on an absent volume is listed the same way, and counts nothing.
            if rules.blocked.covers(root)
                || rules.exclude.covers(root)
                || rules.unread_roots.iter().any(|r| r == root)
            {
                continue;
            }
            // A root is named on purpose, so a link there is followed; everything below is not.
            match fs::metadata(root) {
                Ok(meta) if meta.is_dir() => folders.push(Folder {
                    path: PathBuf::from(root),
                    temp: u32::try_from(i).unwrap_or(NO_TEMP),
                    depth: 0,
                    is_root: true,
                }),
                Ok(_) => {}
                Err(_) => {
                    counters.skipped.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
    });
    // Roots read first come off the top of the stack; reversing keeps config order.
    folders.reverse();
    let shared = Shared {
        park: LOW_PRIORITY_RECHECK,
        stack: Mutex::new(Stack {
            folders,
            busy: 0,
            has_quit: false,
            #[cfg(test)]
            waiting: 0,
        }),
        wake: Condvar::new(),
        next_temp: AtomicU32::new(u32::try_from(roots.len()).unwrap_or(NO_TEMP)),
        rules,
        cancel,
        counters,
        cancelled: AtomicBool::new(false),
    };
    let locals = if threads <= 1 {
        vec![shared.work(false, None)]
    } else {
        let first = shared.claim();
        std::thread::scope(|scope| {
            let helpers: Vec<_> = (1..threads)
                .filter_map(|_| {
                    std::thread::Builder::new()
                        .name("flash-walk".to_owned())
                        .spawn_scoped(scope, || shared.work(true, None))
                        .ok()
                })
                .collect();
            // A helper that could not start leaves its share to the others.
            let mut locals = vec![shared.work(false, first)];
            for helper in helpers {
                locals.push(
                    helper
                        .join()
                        .unwrap_or_else(|panic| std::panic::resume_unwind(panic)),
                );
            }
            locals
        })
    };
    if shared.cancelled.load(Ordering::Relaxed) || cancel.load(Ordering::Relaxed) {
        return Err(IndexError::Cancelled);
    }
    let temps = shared.next_temp.load(Ordering::Relaxed) as usize;
    assemble(&mut builder, &locals, roots.len(), temps);
    Ok(builder)
}

// Adds what the workers recorded to `builder`, folders first in the order they were visited.
fn name_of<'a>(local: &'a Local, rec: &Rec) -> &'a str {
    let start = rec.off as usize;
    local
        .names
        .get(start..start + usize::from(rec.len))
        .unwrap_or("")
}

fn assemble(builder: &mut Builder, locals: &[Local], roots: usize, temps: usize) {
    let mut ids = vec![u32::MAX; temps];
    for (i, id) in ids.iter_mut().enumerate().take(roots) {
        *id = to_u32(i);
    }
    let (entries, bytes) = locals
        .iter()
        .fold((0, 0), |(e, b), l| (e + l.recs.len(), b + l.names.len()));
    builder.reserve(entries, bytes);
    // A folder's temporary id is taken when it is visited, before its children exist, so adding
    // folders by temporary id always finds the parent already added.
    let mut dirs: Vec<(usize, usize)> = Vec::new();
    for (l, local) in locals.iter().enumerate() {
        for (r, rec) in local.recs.iter().enumerate() {
            if rec.temp != NO_TEMP {
                dirs.push((l, r));
            }
        }
    }
    dirs.sort_unstable_by_key(|&(l, r)| locals[l].recs[r].temp);
    for (l, r) in dirs {
        let rec = locals[l].recs[r];
        let parent = ids.get(rec.parent as usize).copied().unwrap_or(u32::MAX);
        if parent == u32::MAX {
            continue;
        }
        if let Some(id) = builder.add_with_meta(
            parent,
            name_of(&locals[l], &rec),
            rec.flags,
            rec.mtime_ns,
            rec.size_bytes,
        ) && let Some(slot) = ids.get_mut(rec.temp as usize)
        {
            *slot = id;
        }
    }
    for local in locals {
        for rec in local.recs.iter().filter(|r| r.temp == NO_TEMP) {
            let parent = ids.get(rec.parent as usize).copied().unwrap_or(u32::MAX);
            if parent != u32::MAX {
                builder.add_with_meta(
                    parent,
                    name_of(local, rec),
                    rec.flags,
                    rec.mtime_ns,
                    rec.size_bytes,
                );
            }
        }
    }
    for local in locals {
        for &temp in &local.git_repo_temps {
            if let Some(&id) = ids.get(temp as usize)
                && id != u32::MAX
            {
                builder.mark_git_repo(id);
            }
        }
    }
}

fn entry_meta(entry: &fs::DirEntry, read_size: bool) -> EntryMeta {
    let Ok(meta) = entry.metadata() else {
        return EntryMeta::default();
    };
    let mtime_ns = meta.modified().map_or(0, crate::mtime::system_time_to_ns);
    EntryMeta {
        mtime_ns,
        size_bytes: if read_size { meta.len() } else { 0 },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    fn low_rules() -> WalkRules {
        WalkRules {
            pace: Some(Arc::new(Pace::new(Priority::Low))),
            ..WalkRules::default()
        }
    }

    fn shared<'a>(
        rules: &'a WalkRules,
        cancel: &'a AtomicBool,
        counters: &'a WalkCounters,
        busy: usize,
    ) -> Shared<'a> {
        shared_parked(rules, cancel, counters, busy, LOW_PRIORITY_RECHECK)
    }

    fn shared_parked<'a>(
        rules: &'a WalkRules,
        cancel: &'a AtomicBool,
        counters: &'a WalkCounters,
        busy: usize,
        park: Duration,
    ) -> Shared<'a> {
        Shared {
            stack: Mutex::new(Stack {
                folders: Vec::new(),
                busy,
                has_quit: false,
                waiting: 0,
            }),
            park,
            wake: Condvar::new(),
            next_temp: AtomicU32::new(1),
            rules,
            cancel,
            counters,
            cancelled: AtomicBool::new(false),
        }
    }

    fn folder() -> Folder {
        Folder {
            path: PathBuf::from("unused"),
            temp: 1,
            depth: 1,
            is_root: false,
        }
    }

    // A stuck call must fail the test, not hang it: after the deadline the walk is ended from
    // outside so the scoped thread can be joined.
    const DEADLINE: Duration = Duration::from_secs(5);

    fn end_from_outside(shared: &Shared<'_>) {
        shared.lock().has_quit = true;
        shared.wake.notify_all();
    }

    #[test]
    fn a_helper_finishing_the_last_folder_at_low_priority_ends_the_walk() {
        let (rules, cancel, counters) =
            (low_rules(), AtomicBool::new(false), WalkCounters::default());
        let shared = shared(&rules, &cancel, &counters, 1);
        let (tx, rx) = mpsc::channel();
        let ended = std::thread::scope(|scope| {
            scope.spawn(|| {
                let _ = tx.send(shared.next(&mut Vec::new(), true, true).is_none());
            });
            let ended = rx.recv_timeout(DEADLINE);
            if ended.is_err() {
                end_from_outside(&shared);
            }
            ended
        });
        assert_eq!(
            ended,
            Ok(true),
            "the helper parked with nothing left to read"
        );
        assert!(shared.lock().has_quit, "the walk ended itself");
        assert!(
            shared.next(&mut Vec::new(), false, false).is_none(),
            "the caller sees the end at once"
        );
    }

    // Waits until `count` threads are inside a condvar wait.
    fn wait_for_waiters(shared: &Shared<'_>, count: usize) {
        let deadline = std::time::Instant::now() + DEADLINE;
        while shared.lock().waiting < count {
            assert!(
                std::time::Instant::now() < deadline,
                "never {count} waiters"
            );
            std::thread::yield_now();
        }
    }

    // A helper parked first, then the caller waiting, then a folder handed in: one wake would go
    // to the parked helper, which parks again, and leave the caller waiting with the folder there.
    // The long park keeps the helper first in line for that wake.
    #[test]
    fn a_folder_handed_in_at_low_priority_reaches_the_caller() {
        let (rules, cancel, counters) =
            (low_rules(), AtomicBool::new(false), WalkCounters::default());
        let shared = shared_parked(&rules, &cancel, &counters, 3, Duration::from_secs(60));
        let (tx, rx) = mpsc::channel();
        let got = std::thread::scope(|scope| {
            let parked = scope.spawn(|| shared.next(&mut Vec::new(), true, true).is_none());
            wait_for_waiters(&shared, 1);
            let caller = scope.spawn(|| {
                let got = shared.next(&mut Vec::new(), true, false).is_some();
                let _ = tx.send(got);
                // The caller reads that folder and finds nothing below it: the walk ends.
                shared.next(&mut Vec::new(), got, false).is_none()
            });
            wait_for_waiters(&shared, 2);
            let handing = scope.spawn(|| shared.next(&mut vec![folder()], true, true).is_none());
            let got = rx.recv_timeout(DEADLINE);
            if got.is_err() {
                end_from_outside(&shared);
            }
            assert!(caller.join().unwrap(), "the caller saw the end");
            assert!(
                parked.join().unwrap() && handing.join().unwrap(),
                "both helpers saw the end"
            );
            got
        });
        assert_eq!(got, Ok(true), "the caller took the folder");
    }

    #[test]
    fn the_walk_stops_at_its_entry_cap() {
        let dir = flash_testkit::Scratch::new("flash-index", "walk_entry_cap");
        for i in 0..20 {
            std::fs::write(dir.path().join(format!("note_{i:02}.md")), "body").unwrap();
        }
        let rules = WalkRules {
            max_entries: Some(5),
            ..WalkRules::default()
        };
        let cancel = AtomicBool::new(false);
        let counters = WalkCounters::default();
        let roots = vec![dir.path().to_str().unwrap().to_owned()];
        let builder = walk(&roots, &rules, 1, &cancel, &counters).unwrap();
        assert!(counters.truncated.load(Ordering::Relaxed));
        assert_eq!(counters.scanned.load(Ordering::Relaxed), 5);
        // 1 root + 5 capped files.
        assert_eq!(builder.len(), 6);
    }

    #[test]
    fn the_index_walk_has_no_cap() {
        let dir = flash_testkit::Scratch::new("flash-index", "walk_no_cap");
        for i in 0..12 {
            std::fs::write(dir.path().join(format!("file_{i:02}.txt")), "x").unwrap();
        }
        let rules = WalkRules::default();
        assert!(rules.max_entries.is_none());
        let cancel = AtomicBool::new(false);
        let counters = WalkCounters::default();
        let roots = vec![dir.path().to_str().unwrap().to_owned()];
        let builder = walk(&roots, &rules, 1, &cancel, &counters).unwrap();
        assert!(!counters.truncated.load(Ordering::Relaxed));
        assert_eq!(counters.scanned.load(Ordering::Relaxed), 12);
        assert_eq!(builder.len(), 13);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn walk_disables_dataless_materialization_without_pace() {
        let dir = flash_testkit::Scratch::new("flash-index", "walk_dataless_no_pace");
        let sub = dir.path().join("vault");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(sub.join("note.md"), "hi").unwrap();

        let observed = Arc::new(Mutex::new(Vec::<i32>::new()));
        let observed_bg = Arc::clone(&observed);
        let rules = WalkRules {
            pace: None,
            test_hook: Some(TestHook(Arc::new(move |_| {
                observed_bg
                    .lock()
                    .unwrap()
                    .push(crate::qos::current_thread_dataless());
            }))),
            ..WalkRules::default()
        };
        let before = crate::qos::current_thread_dataless();
        let cancel = AtomicBool::new(false);
        let counters = WalkCounters::default();
        let roots = vec![dir.path().to_str().unwrap().to_owned()];
        let _ = walk(&roots, &rules, 1, &cancel, &counters).unwrap();

        let seen = observed.lock().unwrap();
        assert!(!seen.is_empty(), "expected hook to run on subfolder");
        assert!(
            seen.iter().all(|&p| p == crate::qos::DATALESS_OFF),
            "expected DATALESS_OFF during unpaced walk, got {seen:?}"
        );
        assert_eq!(crate::qos::current_thread_dataless(), before);
    }
}
