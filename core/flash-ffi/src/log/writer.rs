//! The log file writer, our own to spare a third-party crate: one background thread fed by a
//! bounded queue, daily files named by the UTC date, the newest seven kept.
//!
//! Logging must never block or slow the thread that logs, so a full queue drops the line
//! and counts it, and the writer reports the count in a line of its own before its next write.

use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::{BufWriter, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use flash_core::clock::CivilDate;

use super::subscriber::{Stamp, format_line};

/// The queue bound: tracing-appender's default, so a burst behaves as it did before.
pub(super) const QUEUE_LINES: usize = 128_000;
/// Capacity retained after a burst drains so idle logging keeps a few kilobytes instead of
/// holding a pre-allocated ring of all [`QUEUE_LINES`] slots.
const IDLE_QUEUE_CAP: usize = 256;
/// Dated files kept in the log folder: one week covers a user's bug report without growing
/// unboundedly.
pub(super) const KEPT_DAY_FILES: usize = 7;
/// How long shutdown waits for the queue to be written, in total: short enough that quit never
/// feels hung even on a stalled disk.
pub(super) const SHUTDOWN_WAIT: Duration = Duration::from_secs(1);

const LOG_PREFIX: &str = "flash.";
const LOG_SUFFIX: &str = ".log";

/// What the queue carries.
pub(super) struct Msg {
    /// UTC date of the line.
    date: CivilDate,
    /// Formatted log line.
    text: String,
}

struct QueueState {
    items: VecDeque<Msg>,
    stopping: bool,
}

/// Bounded FIFO queue that grows lazily from zero capacity so idle processes do not dirty
/// megabytes of unused ring slots at launch.
struct LogQueue {
    bound: usize,
    state: Mutex<QueueState>,
    ready: Condvar,
}

impl LogQueue {
    fn new(bound: usize) -> Self {
        Self {
            bound,
            state: Mutex::new(QueueState {
                items: VecDeque::new(),
                stopping: false,
            }),
            ready: Condvar::new(),
        }
    }
}

/// The sending side, shared by every logging thread.
pub(super) struct Writer {
    queue: Arc<LogQueue>,
    dropped: Arc<AtomicU64>,
    is_stopping: Arc<AtomicBool>,
    done: Mutex<Option<(Receiver<()>, JoinHandle<()>)>>,
}

impl Writer {
    /// Starts the `flash-log` thread over `dir`, deleting dated files beyond [`KEPT_DAY_FILES`] first.
    pub(super) fn start(dir: &Path) -> std::io::Result<Writer> {
        Writer::spawn(dir, QUEUE_LINES, None)
    }

    /// `hold` keeps the thread from reading until it receives (or its sender drops), so a test
    /// can fill the queue first.
    fn spawn(dir: &Path, bound: usize, hold: Option<Receiver<()>>) -> std::io::Result<Writer> {
        retain(dir);
        let queue = Arc::new(LogQueue::new(bound));
        let worker_queue = Arc::clone(&queue);
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let dropped = Arc::new(AtomicU64::new(0));
        let is_stopping = Arc::new(AtomicBool::new(false));
        let mut thread = Thread {
            dir: dir.to_owned(),
            open: None,
            dropped: Arc::clone(&dropped),
        };
        let join = std::thread::Builder::new()
            .name("flash-log".to_owned())
            .spawn(move || {
                if let Some(hold) = hold {
                    let _ = hold.recv();
                }
                thread.run(&worker_queue);
                let _ = done_tx.send(());
            })?;
        Ok(Writer {
            queue,
            dropped,
            is_stopping,
            done: Mutex::new(Some((done_rx, join))),
        })
    }

    /// Queues one line; a full queue or a stopped writer drops it and counts it.
    pub(super) fn send(&self, date: CivilDate, text: String) {
        if self.is_stopping.load(Ordering::Acquire) {
            return;
        }
        let mut state = self
            .queue
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if state.stopping {
            return;
        }
        if state.items.len() >= self.queue.bound {
            drop(state);
            self.dropped.fetch_add(1, Ordering::Relaxed);
            return;
        }
        let was_empty = state.items.is_empty();
        state.items.push_back(Msg { date, text });
        drop(state);
        if was_empty {
            self.queue.ready.notify_one();
        }
    }

    /// Writes out every queued line and ends the thread, waiting at most [`SHUTDOWN_WAIT`] in
    /// total. Never blocks on a stalled writer or a full queue.
    pub(super) fn stop(&self) {
        let Some((done, join)) = self
            .done
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
        else {
            return;
        };
        self.is_stopping.store(true, Ordering::Release);
        {
            let mut state = self
                .queue
                .state
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            state.stopping = true;
        }
        self.queue.ready.notify_one();
        match done.recv_timeout(SHUTDOWN_WAIT) {
            Ok(()) | Err(RecvTimeoutError::Disconnected) => {
                let _ = join.join();
            }
            // Detached: a writer stuck on a slow disk must not hold up quit.
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        self.is_stopping.store(true, Ordering::Release);
        {
            let mut state = self
                .queue
                .state
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            state.stopping = true;
        }
        self.queue.ready.notify_one();
    }
}

/// The writer thread's own state.
struct Thread {
    dir: PathBuf,
    open: Option<(CivilDate, BufWriter<File>)>,
    dropped: Arc<AtomicU64>,
}

impl Thread {
    fn next_msg(&mut self, queue: &LogQueue) -> Option<Msg> {
        {
            let mut state = queue.state.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(msg) = state.items.pop_front() {
                return Some(msg);
            }
            if state.items.capacity() > IDLE_QUEUE_CAP {
                state.items.shrink_to(IDLE_QUEUE_CAP);
            }
            if state.stopping {
                return None;
            }
        }
        // Flushed outside the queue lock whenever the queue runs dry, so a reader sees lines
        // promptly and logging threads never block on disk I/O.
        self.flush();
        let mut state = queue.state.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            if let Some(msg) = state.items.pop_front() {
                return Some(msg);
            }
            if state.stopping {
                return None;
            }
            // Blocks with no timeout: an idle log costs no wake-ups.
            state = queue
                .ready
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    fn run(&mut self, queue: &LogQueue) {
        while let Some(msg) = self.next_msg(queue) {
            self.write(msg.date, &msg.text);
        }
        self.flush();
    }

    fn write(&mut self, date: CivilDate, text: &str) {
        let dropped = self.dropped.swap(0, Ordering::Relaxed);
        if dropped > 0 {
            // A count only; the lost lines' text is gone.
            let mut line = format_line(
                Stamp::now(),
                "WARN",
                "flash::core",
                "log lines dropped",
                &format!(" dropped={dropped}"),
            );
            line.push('\n');
            if !self.write_raw(date, &line) {
                self.dropped.fetch_add(dropped, Ordering::Relaxed);
            }
        }
        if !self.write_raw(date, text) {
            self.dropped.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Writes `text` into the file of `date`, rolling to it first. False when the line was lost;
    /// the next line opens the file again.
    fn write_raw(&mut self, date: CivilDate, text: &str) -> bool {
        if self.open.as_ref().is_none_or(|(d, _)| *d != date) {
            self.flush();
            self.open = None;
            let path = self.dir.join(file_name(date));
            let Ok(file) = OpenOptions::new().create(true).append(true).open(path) else {
                return false;
            };
            self.open = Some((date, BufWriter::new(file)));
            retain(&self.dir);
        }
        let Some((_, file)) = self.open.as_mut() else {
            return false;
        };
        if file.write_all(text.as_bytes()).is_err() {
            self.open = None;
            return false;
        }
        true
    }

    fn flush(&mut self) {
        if let Some((_, file)) = self.open.as_mut()
            && file.flush().is_err()
        {
            self.open = None;
        }
    }
}

/// `flash.YYYY-MM-DD.log`, the name tracing-appender's daily rotation used.
pub(super) fn file_name(date: CivilDate) -> String {
    format!(
        "{LOG_PREFIX}{:04}-{:02}-{:02}{LOG_SUFFIX}",
        date.year, date.month, date.day
    )
}

/// Whether `name` is exactly a dated log file name; nothing else in the folder is ever deleted.
fn is_dated(name: &str) -> bool {
    let Some(middle) = name
        .strip_prefix(LOG_PREFIX)
        .and_then(|s| s.strip_suffix(LOG_SUFFIX))
    else {
        return false;
    };
    let b = middle.as_bytes();
    b.len() == "YYYY-MM-DD".len()
        && b[0..4].iter().all(u8::is_ascii_digit)
        && b[4] == b'-'
        && b[5..7].iter().all(u8::is_ascii_digit)
        && b[7] == b'-'
        && b[8..10].iter().all(u8::is_ascii_digit)
}

/// Deletes the oldest dated files beyond [`KEPT_DAY_FILES`]; a file that cannot be deleted stays.
fn retain(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut dated: Vec<String> = entries
        .filter_map(Result::ok)
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| is_dated(n))
        .collect();
    if dated.len() <= KEPT_DAY_FILES {
        return;
    }
    // The date is the only varying part of the name, so name order is date order.
    dated.sort_unstable();
    for name in &dated[..dated.len() - KEPT_DAY_FILES] {
        let _ = std::fs::remove_file(dir.join(name));
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use flash_core::clock::CivilDate;

    use super::{KEPT_DAY_FILES, Writer, file_name, retain};

    fn date(year: i32, month: u32, day: u32) -> CivilDate {
        CivilDate { year, month, day }
    }

    fn temp_dir(name: &str) -> PathBuf {
        flash_testkit::held("log-writer", name)
    }

    fn names(dir: &std::path::Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn retention_keeps_the_newest_seven_and_every_other_file() {
        let dir = temp_dir("retention");
        for day in 1..=9 {
            std::fs::write(dir.join(file_name(date(2026, 11, day))), b"x").unwrap();
        }
        std::fs::write(dir.join("notes.txt"), b"mine").unwrap();
        std::fs::write(dir.join("flash.log.bak"), b"mine").unwrap();
        retain(&dir);
        let kept = names(&dir);
        let dated: Vec<&String> = kept
            .iter()
            .filter(|n| n.starts_with("flash.2026"))
            .collect();
        assert_eq!(dated.len(), KEPT_DAY_FILES);
        assert_eq!(dated[0], &file_name(date(2026, 11, 3)));
        assert!(kept.contains(&"notes.txt".to_owned()));
        assert!(kept.contains(&"flash.log.bak".to_owned()));
    }

    #[test]
    fn a_full_queue_drops_and_reports_one_count() {
        let dir = temp_dir("drops");
        let (release, hold) = std::sync::mpsc::channel();
        let writer = Writer::spawn(&dir, 4, Some(hold)).unwrap();
        for i in 0..10 {
            writer.send(date(2026, 11, 25), format!("line {i}\n"));
        }
        release.send(()).unwrap();
        writer.stop();
        let text = std::fs::read_to_string(dir.join(file_name(date(2026, 11, 25)))).unwrap();
        let drops: Vec<&str> = text.lines().filter(|l| l.contains("dropped")).collect();
        assert_eq!(drops.len(), 1, "{text}");
        assert!(
            drops[0].ends_with("WARN flash::core: log lines dropped dropped=6"),
            "{text}"
        );
        assert_eq!(text.lines().filter(|l| l.starts_with("line ")).count(), 4);
    }

    #[test]
    fn lines_of_two_utc_dates_land_in_two_files() {
        let dir = temp_dir("roll");
        let writer = Writer::spawn(&dir, 16, None).unwrap();
        writer.send(date(2026, 11, 25), "late\n".to_owned());
        writer.send(date(2026, 11, 26), "early\n".to_owned());
        writer.stop();
        assert_eq!(
            std::fs::read_to_string(dir.join(file_name(date(2026, 11, 25)))).unwrap(),
            "late\n"
        );
        assert_eq!(
            std::fs::read_to_string(dir.join(file_name(date(2026, 11, 26)))).unwrap(),
            "early\n"
        );
    }

    #[test]
    fn stop_writes_everything_queued() {
        let dir = temp_dir("stop-flushes");
        let writer = Writer::spawn(&dir, 4096, None).unwrap();
        for i in 0..2000 {
            writer.send(date(2026, 11, 25), format!("line {i}\n"));
        }
        writer.stop();
        let text = std::fs::read_to_string(dir.join(file_name(date(2026, 11, 25)))).unwrap();
        assert_eq!(text.lines().count(), 2000);
    }

    #[test]
    fn lines_sent_after_stop_are_dropped() {
        let dir = temp_dir("stop-drops");
        let writer = Writer::spawn(&dir, 16, None).unwrap();
        writer.send(date(2026, 11, 25), "before\n".to_owned());
        writer.stop();
        writer.send(date(2026, 11, 25), "after\n".to_owned());
        writer.stop();
        let text = std::fs::read_to_string(dir.join(file_name(date(2026, 11, 25)))).unwrap();
        assert_eq!(text, "before\n");
    }

    #[test]
    fn dropping_writer_without_stop_signals_thread_to_exit() {
        let dir = temp_dir("drop-exits");
        let writer = Writer::spawn(&dir, 16, None).unwrap();
        let (done, join) = writer
            .done
            .lock()
            .unwrap()
            .take()
            .expect("writer holds done handle");
        writer.send(date(2026, 11, 25), "on-drop\n".to_owned());
        drop(writer);
        done.recv_timeout(super::SHUTDOWN_WAIT)
            .expect("flash-log thread should exit when Writer drops");
        join.join().unwrap();
        let text = std::fs::read_to_string(dir.join(file_name(date(2026, 11, 25)))).unwrap();
        assert_eq!(text, "on-drop\n");
    }
}
