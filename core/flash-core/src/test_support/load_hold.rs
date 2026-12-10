//! Holds the start-up Load of one index folder until the test releases it, so a test can order
//! calls before the loaded index is published. Keyed by folder: other cores in the process run.

use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

#[derive(Default)]
struct HoldState {
    held: Vec<PathBuf>,
    waiting: Vec<PathBuf>,
}

static STATE: Mutex<HoldState> = Mutex::new(HoldState {
    held: Vec::new(),
    waiting: Vec::new(),
});
static CHANGED: Condvar = Condvar::new();

fn key(dir: &Path) -> PathBuf {
    std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf())
}

pub(crate) fn hold(dir: &Path) {
    crate::sync::lock(&STATE).held.push(key(dir));
}

pub(crate) fn release(dir: &Path) {
    let key = key(dir);
    crate::sync::lock(&STATE).held.retain(|d| *d != key);
    CHANGED.notify_all();
}

pub(crate) fn wait(dir: &Path) {
    let key = key(dir);
    let mut state = crate::sync::lock(&STATE);
    if state.held.contains(&key) {
        state.waiting.push(key.clone());
        CHANGED.notify_all();
        while state.held.contains(&key) {
            state = CHANGED.wait(state).unwrap_or_else(PoisonError::into_inner);
        }
        if let Some(pos) = state.waiting.iter().position(|d| *d == key) {
            state.waiting.remove(pos);
        }
        CHANGED.notify_all();
    }
}

pub(crate) fn wait_until_waiting(dir: &Path, timeout: Duration) -> bool {
    let key = key(dir);
    let deadline = Instant::now() + timeout;
    let mut state = crate::sync::lock(&STATE);
    while !state.waiting.contains(&key) {
        let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
            return false;
        };
        let (next, _) = CHANGED
            .wait_timeout(state, remaining)
            .unwrap_or_else(PoisonError::into_inner);
        state = next;
    }
    true
}
