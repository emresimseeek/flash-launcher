//! File index scan scheduling, bounded inotify watching, and `org.freedesktop.FileManager1`
//! reveal over D-Bus. Matches `apps/mac/Flash/Sources/FlashKit/Files/ScanScheduler.swift`.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use flash_core::Core;
use flash_core::plugins::files::{
    FileChange, FileChangeKind, INDEX_FLAG_DISCARDED, INDEX_FLAG_STALE, IndexState, IndexStatus,
};
use gtk4::gio;
use gtk4::glib;
use gtk4::prelude::ToVariant;
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};

use crate::actions::spawn_xdg_open_url;

/// `ScanScheduler.swift`: `static let firstScanDelay = Duration.seconds(5)`.
pub const FIRST_SCAN_DELAY: Duration = Duration::from_secs(5);
/// `ScanScheduler.swift`: `static let staleDelay = Duration.seconds(2)`.
pub const STALE_DELAY: Duration = Duration::from_secs(2);
/// Hard cap on inotify directory watches so Flash never exhausts the user's kernel budget.
const MAX_WATCHES_HARD_CAP: usize = 65_536;
const WATCH_DEBOUNCE: Duration = Duration::from_millis(250);
const MAX_BATCH_CHANGES: usize = 256;
const DBUS_REVEAL_TIMEOUT_MS: i32 = 1500;

/// Pure decision returned by [`ScanScheduler`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanDecision {
    None,
    Schedule(Duration),
}

/// Decides when to ask `flash-core` for an index scan, ported from `ScanScheduler.swift`.
#[derive(Debug, Default)]
pub struct ScanScheduler {
    is_settled: bool,
    is_first_scan_owed: bool,
    is_load_pending: bool,
    is_scanning: bool,
}

impl ScanScheduler {
    pub fn new() -> Self {
        Self::default()
    }

    /// Call once startup settles (initial `apps_sync` complete).
    pub fn startup_settled(&mut self, status: IndexStatus) -> ScanDecision {
        self.is_settled = true;
        match status.state {
            IndexState::Loading => {
                self.is_load_pending = true;
                ScanDecision::None
            }
            IndexState::Empty => {
                self.is_first_scan_owed = true;
                ScanDecision::Schedule(FIRST_SCAN_DELAY)
            }
            _ if status.flags & INDEX_FLAG_STALE != 0 => ScanDecision::Schedule(STALE_DELAY),
            _ => ScanDecision::None,
        }
    }

    /// Feed every `Event::IndexProgress` status from the core.
    pub fn status_changed(&mut self, status: IndexStatus) -> ScanDecision {
        self.is_scanning = status.state == IndexState::Scanning;
        if self.is_load_pending && status.state != IndexState::Loading {
            self.is_load_pending = false;
            if status.state == IndexState::Empty && !self.is_first_scan_owed {
                self.is_first_scan_owed = true;
                return ScanDecision::Schedule(FIRST_SCAN_DELAY);
            }
        }
        if status.state == IndexState::Empty
            && status.flags & INDEX_FLAG_DISCARDED != 0
            && !self.is_first_scan_owed
        {
            self.is_first_scan_owed = true;
            return ScanDecision::Schedule(FIRST_SCAN_DELAY);
        }
        if status.state == IndexState::Ready && self.is_first_scan_owed {
            self.is_first_scan_owed = false;
        }
        if self.is_settled && status.flags & INDEX_FLAG_STALE != 0 && !self.is_scanning {
            return ScanDecision::Schedule(STALE_DELAY);
        }
        ScanDecision::None
    }

    /// Call when `[files]` settings change.
    pub fn settings_changed(&self) -> ScanDecision {
        if self.is_settled {
            ScanDecision::Schedule(STALE_DELAY)
        } else {
            ScanDecision::None
        }
    }
}

/// Manages scan scheduling and the bounded inotify watcher thread.
pub struct FilesHub {
    core: Arc<Core>,
    scheduler: ScanScheduler,
    pending_source: Option<glib::SourceId>,
    watcher_stop: Arc<AtomicBool>,
    pub watch_limit_hit: Arc<AtomicBool>,
    started: bool,
}

impl FilesHub {
    pub fn new(core: Arc<Core>) -> Self {
        Self {
            core,
            scheduler: ScanScheduler::new(),
            pending_source: None,
            watcher_stop: Arc::new(AtomicBool::new(false)),
            watch_limit_hit: Arc::new(AtomicBool::new(false)),
            started: false,
        }
    }

    pub fn start(&mut self) {
        if self.started {
            return;
        }
        self.started = true;
        if let Ok(status) = self.core.index_status() {
            let decision = self.scheduler.startup_settled(status);
            self.apply_decision(decision);
        }
        self.start_watcher_thread();
    }

    pub fn on_index_progress(&mut self, status: IndexStatus) {
        let decision = self.scheduler.status_changed(status);
        self.apply_decision(decision);
    }

    pub fn on_settings_changed(&mut self) {
        if self.started {
            self.watcher_stop.store(true, Ordering::Relaxed);
            self.watcher_stop = Arc::new(AtomicBool::new(false));
            self.watch_limit_hit.store(false, Ordering::Relaxed);
            self.start_watcher_thread();
        }
        let decision = self.scheduler.settings_changed();
        self.apply_decision(decision);
    }

    pub fn stop(&mut self) {
        self.watcher_stop.store(true, Ordering::Relaxed);
        if let Some(src) = self.pending_source.take() {
            src.remove();
        }
    }

    fn apply_decision(&mut self, decision: ScanDecision) {
        match decision {
            ScanDecision::None => {}
            ScanDecision::Schedule(delay) => {
                if let Some(src) = self.pending_source.take() {
                    src.remove();
                }
                let core = self.core.clone();
                let source = glib::timeout_add_local_once(delay, move || {
                    if let Err(err) = core.index_scan() {
                        crate::panel::report_core_error("index_scan", &err);
                    }
                });
                self.pending_source = Some(source);
            }
        }
    }

    fn start_watcher_thread(&self) {
        let core = self.core.clone();
        let stop = self.watcher_stop.clone();
        let limit_hit = self.watch_limit_hit.clone();
        if let Err(err) = thread::Builder::new()
            .name("flash-files-watch".to_owned())
            .spawn(move || {
                run_file_watcher(core, stop, limit_hit);
            })
        {
            eprintln!("flash-linux: failed to start file watcher thread: {err}");
        }
    }
}

/// Computes the watch limit as at most a quarter of `max_user_watches`, capped at 65,536.
pub fn compute_watch_budget(max_user_watches: usize) -> usize {
    (max_user_watches / 4).clamp(64, MAX_WATCHES_HARD_CAP)
}

fn read_inotify_limit() -> usize {
    fs::read_to_string("/proc/sys/fs/inotify/max_user_watches")
        .ok()
        .and_then(|s| s.trim().parse::<usize>().ok())
        .unwrap_or(65_536)
}

fn read_skip_rules(core: &Core) -> (HashSet<String>, bool) {
    let skip_list: HashSet<String> = core
        .setting_get("files.skip")
        .ok()
        .and_then(|raw| serde_json::from_str::<Vec<String>>(raw.trim()).ok())
        .unwrap_or_default()
        .into_iter()
        .map(|s| s.to_ascii_lowercase())
        .collect();
    let skip_hidden = core
        .setting_get("files.skip_hidden")
        .ok()
        .map(|raw| raw.trim() != "false")
        .unwrap_or(true);
    (skip_list, skip_hidden)
}

fn should_skip_dir_name(name: &str, skip_list: &HashSet<String>, skip_hidden: bool) -> bool {
    if skip_hidden && name.starts_with('.') {
        return true;
    }
    skip_list.contains(&name.to_ascii_lowercase())
}

fn run_file_watcher(core: Arc<Core>, stop: Arc<AtomicBool>, limit_hit: Arc<AtomicBool>) {
    let Ok(roots) = core.index_roots() else {
        return;
    };
    let root_paths: Vec<PathBuf> = roots.into_iter().map(|r| PathBuf::from(r.path)).collect();
    if root_paths.is_empty() {
        return;
    }

    let (skip_list, skip_hidden) = read_skip_rules(&core);
    let budget = compute_watch_budget(read_inotify_limit());
    let (tx, rx) = mpsc::channel();
    let Ok(mut watcher) = RecommendedWatcher::new(
        move |res: notify::Result<notify::Event>| {
            if let Ok(ev) = res {
                let _ = tx.send(ev);
            }
        },
        notify::Config::default(),
    ) else {
        return;
    };

    let mut watched = 0usize;
    for root in &root_paths {
        if stop.load(Ordering::Relaxed) {
            return;
        }
        if root.is_dir() {
            add_watches_bounded(
                &mut watcher,
                root,
                &skip_list,
                skip_hidden,
                budget,
                &mut watched,
                &stop,
                &limit_hit,
            );
        }
    }

    let mut pending: Vec<notify::Event> = Vec::new();
    while !stop.load(Ordering::Relaxed) {
        match rx.recv_timeout(Duration::from_secs(1)) {
            Ok(ev) => {
                pending.push(ev);
                let deadline = Instant::now() + WATCH_DEBOUNCE;
                while let Some(rem) = deadline.checked_duration_since(Instant::now()) {
                    match rx.recv_timeout(rem) {
                        Ok(more) => pending.push(more),
                        Err(_) => break,
                    }
                }
                flush_events(
                    &core,
                    &mut watcher,
                    &pending,
                    &skip_list,
                    skip_hidden,
                    budget,
                    &mut watched,
                    &limit_hit,
                );
                pending.clear();
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn add_watches_bounded(
    watcher: &mut RecommendedWatcher,
    dir: &Path,
    skip_list: &HashSet<String>,
    skip_hidden: bool,
    budget: usize,
    watched: &mut usize,
    stop: &AtomicBool,
    limit_hit: &AtomicBool,
) {
    if stop.load(Ordering::Relaxed) {
        return;
    }
    if *watched >= budget {
        limit_hit.store(true, Ordering::Relaxed);
        return;
    }
    if watcher.watch(dir, RecursiveMode::NonRecursive).is_err() {
        return;
    }
    *watched += 1;

    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if *watched >= budget {
            limit_hit.store(true, Ordering::Relaxed);
            return;
        }
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if !ft.is_dir() || ft.is_symlink() {
            continue;
        }
        let name = entry.file_name();
        if should_skip_dir_name(&name.to_string_lossy(), skip_list, skip_hidden) {
            continue;
        }
        add_watches_bounded(
            watcher,
            &entry.path(),
            skip_list,
            skip_hidden,
            budget,
            watched,
            stop,
            limit_hit,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn flush_events(
    core: &Core,
    watcher: &mut RecommendedWatcher,
    events: &[notify::Event],
    skip_list: &HashSet<String>,
    skip_hidden: bool,
    budget: usize,
    watched: &mut usize,
    limit_hit: &AtomicBool,
) {
    let mut owned: Vec<(FileChangeKind, bool, String, String)> = Vec::new();
    let mut need_rescan_all = false;

    for ev in events {
        if ev.need_rescan() {
            need_rescan_all = true;
            break;
        }
        match ev.kind {
            EventKind::Create(_) => {
                for p in &ev.paths {
                    let Some(s) = clean_path_str(p) else {
                        continue;
                    };
                    let meta = fs::symlink_metadata(p);
                    let is_dir = meta
                        .as_ref()
                        .is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink());
                    if is_dir
                        && let Some(name) = p.file_name()
                        && !should_skip_dir_name(&name.to_string_lossy(), skip_list, skip_hidden)
                    {
                        if *watched < budget {
                            if watcher.watch(p, RecursiveMode::NonRecursive).is_ok() {
                                *watched += 1;
                            }
                        } else {
                            limit_hit.store(true, Ordering::Relaxed);
                        }
                    }
                    owned.push((FileChangeKind::Created, is_dir, s, String::new()));
                }
            }
            EventKind::Remove(_) => {
                for p in &ev.paths {
                    let Some(s) = clean_path_str(p) else {
                        continue;
                    };
                    owned.push((FileChangeKind::Removed, false, s, String::new()));
                }
            }
            EventKind::Modify(notify::event::ModifyKind::Name(notify::event::RenameMode::Both))
                if ev.paths.len() == 2 =>
            {
                let (Some(old_s), Some(new_s)) =
                    (clean_path_str(&ev.paths[0]), clean_path_str(&ev.paths[1]))
                else {
                    continue;
                };
                let is_dir = fs::symlink_metadata(&ev.paths[1])
                    .is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink());
                owned.push((FileChangeKind::Renamed, is_dir, new_s, old_s));
            }
            EventKind::Modify(notify::event::ModifyKind::Name(_)) => {
                for p in &ev.paths {
                    let Some(s) = clean_path_str(p) else {
                        continue;
                    };
                    match fs::symlink_metadata(p) {
                        Ok(m) => owned.push((
                            FileChangeKind::Created,
                            m.is_dir() && !m.file_type().is_symlink(),
                            s,
                            String::new(),
                        )),
                        Err(_) => owned.push((FileChangeKind::Removed, false, s, String::new())),
                    }
                }
            }
            _ => {}
        }
    }

    if need_rescan_all {
        let change = FileChange {
            kind: FileChangeKind::RescanAll,
            is_dir: false,
            path: "",
            old_path: "",
        };
        if let Err(err) = core.files_changed(&[change], 0) {
            crate::panel::report_core_error("files_changed", &err);
        }
        return;
    }

    for chunk in owned.chunks(MAX_BATCH_CHANGES) {
        let batch: Vec<FileChange<'_>> = chunk
            .iter()
            .map(|(kind, is_dir, path, old_path)| FileChange {
                kind: *kind,
                is_dir: *is_dir,
                path: path.as_str(),
                old_path: old_path.as_str(),
            })
            .collect();
        if let Err(err) = core.files_changed(&batch, 0) {
            crate::panel::report_core_error("files_changed", &err);
        }
    }
}

fn clean_path_str(path: &Path) -> Option<String> {
    if !path.is_absolute() {
        return None;
    }
    let s = path.to_str()?;
    if s.split('/').any(|c| c == "." || c == "..") {
        return None;
    }
    Some(s.to_owned())
}

/// Reveals `path` in the default file manager via `org.freedesktop.FileManager1.ShowItems`,
/// falling back to opening the parent folder with `xdg-open`.
pub fn reveal_in_file_manager(path: &str) -> Result<(), String> {
    if reveal_via_dbus(path) {
        return Ok(());
    }
    let parent = Path::new(path)
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_owned());
    if spawn_xdg_open_url(&parent) {
        Ok(())
    } else {
        Err("Could not open containing folder.".to_owned())
    }
}

fn reveal_via_dbus(path: &str) -> bool {
    let Ok(conn) = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) else {
        return false;
    };
    let uri = path_to_file_uri(path);
    let params = (vec![uri], "").to_variant();
    conn.call_sync(
        Some("org.freedesktop.FileManager1"),
        "/org/freedesktop/FileManager1",
        "org.freedesktop.FileManager1",
        "ShowItems",
        Some(&params),
        None,
        gio::DBusCallFlags::NONE,
        DBUS_REVEAL_TIMEOUT_MS,
        gio::Cancellable::NONE,
    )
    .is_ok()
}

/// Formats an absolute filesystem path as a percent-encoded `file://` URI.
pub fn path_to_file_uri(path: &str) -> String {
    let mut out = String::with_capacity(path.len() + 8);
    out.push_str("file://");
    for &b in path.as_bytes() {
        let safe = b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.' | b'~');
        if safe {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(state: IndexState, flags: u32) -> IndexStatus {
        IndexStatus {
            state,
            cursor: 0,
            entries: 0,
            scanned: 0,
            skipped: 0,
            flags,
        }
    }

    #[test]
    fn scan_scheduler_matches_macos_transitions() {
        let mut s = ScanScheduler::new();
        assert_eq!(
            s.startup_settled(status(IndexState::Empty, 0)),
            ScanDecision::Schedule(FIRST_SCAN_DELAY)
        );
        assert_eq!(
            s.status_changed(status(IndexState::Ready, 0)),
            ScanDecision::None
        );
        assert_eq!(
            s.status_changed(status(IndexState::Ready, INDEX_FLAG_STALE)),
            ScanDecision::Schedule(STALE_DELAY)
        );
        assert_eq!(
            s.status_changed(status(IndexState::Scanning, INDEX_FLAG_STALE)),
            ScanDecision::None
        );
    }

    #[test]
    fn watch_budget_caps_and_file_uri_encodes() {
        assert_eq!(compute_watch_budget(524_288), 65_536);
        assert_eq!(compute_watch_budget(4_000), 1_000);
        assert_eq!(compute_watch_budget(100), 64);
        assert_eq!(
            path_to_file_uri("/home/user/My File #1.txt"),
            "file:///home/user/My%20File%20%231.txt"
        );
    }
}
