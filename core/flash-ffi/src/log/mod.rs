//! The process-wide log file.
//!
//! Logging is the one global in the bridge: tracing allows one subscriber per process, and every
//! core in the process writes into it. The app ends it with `flash_log_shutdown` on quit:
//! a static is never dropped, so only that call writes out the lines still queued.
//!
//! The subscriber and the file writer are our own, to spare two third-party crates: a level
//! filter, a bounded background queue, daily files, seven kept, on `tracing` + `tracing-core`
//! alone.

mod subscriber;
mod writer;

use std::path::Path;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};

use flash_core::Error;
use tracing::Level;

use crate::boundary::{boundary, boundary_void, str_arg};
use crate::types::{FlashError, FlashLogLevel, FlashLogSource, FlashStatus};

use self::subscriber::{LogSubscriber, OFF, rank};
use self::writer::Writer;

struct LogState {
    // The subscriber reads it on every event; changes go through `set_level` only.
    level: &'static AtomicU8,
    writer: &'static Writer,
    // True until `flash_log_shutdown`; held across every level change, so a developer-mode switch
    // racing a shutdown can never turn the level back up.
    is_open: Mutex<bool>,
    // The level given to `flash_log_init`; developer mode off returns to it.
    base: u8,
}

static LOG: OnceLock<LogState> = OnceLock::new();
// Serialises the first init so two racing callers cannot both try to install a subscriber.
static INIT: Mutex<()> = Mutex::new(());

fn level_arg(level: u32) -> Result<FlashLogLevel, Error> {
    FlashLogLevel::from_u32(level).ok_or(Error::InvalidArgument { what: "level" })
}

fn source_arg(source: u32) -> Result<FlashLogSource, Error> {
    FlashLogSource::from_u32(source).ok_or(Error::InvalidArgument { what: "source" })
}

fn level_rank(level: FlashLogLevel) -> u8 {
    rank(match level {
        FlashLogLevel::Error => Level::ERROR,
        FlashLogLevel::Warn => Level::WARN,
        FlashLogLevel::Info => Level::INFO,
        FlashLogLevel::Debug => Level::DEBUG,
        FlashLogLevel::Trace => Level::TRACE,
    })
}

/// Stores the new level and lets every callsite ask again, because callsites cache whether
/// they are on (the same rebuild tracing-subscriber's reload layer does).
fn set_level(state: &LogState, level: u8) {
    state.level.store(level, Ordering::Relaxed);
    tracing_core::callsite::rebuild_interest_cache();
}

fn init(dir: &Path, level: FlashLogLevel) -> Result<(), Error> {
    let _serial = INIT.lock().unwrap_or_else(PoisonError::into_inner);
    if LOG.get().is_some() {
        return Ok(());
    }
    std::fs::create_dir_all(dir).map_err(|source| Error::Io {
        context: "creating the log folder",
        source,
    })?;
    let writer = Writer::start(dir).map_err(|source| Error::Io {
        context: "starting the log writer",
        source,
    })?;
    // Leaked on purpose: the subscriber is global for the rest of the process, and so are these.
    let writer: &'static Writer = Box::leak(Box::new(writer));
    let base = level_rank(level);
    let level: &'static AtomicU8 = Box::leak(Box::new(AtomicU8::new(base)));
    if let Err(err) = tracing::subscriber::set_global_default(LogSubscriber::new(level, writer)) {
        writer.stop();
        return Err(Error::Internal {
            message: format!("a global tracing subscriber is already set: {err}"),
        });
    }
    // Cannot fail: INIT is held and LOG was empty above.
    let _ = LOG.set(LogState {
        level,
        writer,
        is_open: Mutex::new(true),
        base,
    });
    Ok(())
}

/// Applies `core.developer_mode` to the process-wide level: debug detail when on, the
/// `flash_log_init` level when off. A no-op before init and after `flash_log_shutdown`. With two
/// cores the last call wins, because the log is one per process.
pub(crate) fn set_developer_mode(is_on: bool) {
    let Some(state) = LOG.get() else {
        return;
    };
    let is_open = state.is_open.lock().unwrap_or_else(PoisonError::into_inner);
    if !*is_open {
        return;
    }
    // An init level already more detailed than debug (trace) is never lowered.
    let level = if is_on {
        state.base.max(rank(Level::DEBUG))
    } else {
        state.base
    };
    set_level(state, level);
}

fn shutdown() {
    let Some(state) = LOG.get() else {
        return;
    };
    {
        let mut is_open = state.is_open.lock().unwrap_or_else(PoisonError::into_inner);
        if !*is_open {
            return;
        }
        // Turned off first: later events are then skipped at the filter instead of queued for a
        // writer that is gone.
        set_level(state, OFF);
        *is_open = false;
    }
    // Writes out every queued line; waits at most about one second.
    state.writer.stop();
}

/// Starts the process-wide log file in `log_dir` (created if missing) at `level` (a `FlashLogLevel`).
///
/// Files are named `flash.YYYY-MM-DD.log`, one per day, the last 7 kept. The first successful call
/// wins; later calls return `FLASH_STATUS_OK` and change nothing. Errors: empty or non-UTF-8
/// `log_dir` or an unknown level is `FLASH_STATUS_INVALID_ARGUMENT`; folder or file failures are
/// `FLASH_STATUS_IO`; a subscriber installed by someone else is `FLASH_STATUS_INTERNAL`.
/// The arguments are checked before the log state, so those statuses hold before, during and
/// after the log runs. Thread-safe.
///
/// # Safety
/// `log_dir` must be NULL or readable for `log_dir_len` bytes; `out_err` must be NULL or valid
/// for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_log_init(
    log_dir: *const u8,
    log_dir_len: usize,
    level: u32,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees `log_dir_len` readable bytes.
        let dir = unsafe { str_arg(log_dir, log_dir_len, "log_dir") }?;
        if dir.is_empty() {
            return Err(Error::InvalidArgument { what: "log_dir" });
        }
        let level = level_arg(level)?;
        init(Path::new(dir), level)
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Writes out every queued log line, then stops the log for the rest of the process.
///
/// Call it once when the app quits, after its last `flash_log` and after freeing its cores, so
/// the last lines reach the file that "Copy diagnostics" sends. It blocks until the queue is
/// written (at most about one second). Later `flash_log` calls return `FLASH_STATUS_OK` and drop
/// the line; a later `flash_log_init` returns `FLASH_STATUS_OK` and changes nothing. A no-op
/// before `flash_log_init` and on every call after the first. Thread-safe.
#[unsafe(no_mangle)]
pub extern "C" fn flash_log_shutdown() {
    boundary_void("flash_log_shutdown", shutdown);
}

macro_rules! emit {
    ($target:literal, $level:expr, $msg:expr) => {
        match $level {
            FlashLogLevel::Error => tracing::event!(target: $target, Level::ERROR, "{}", $msg),
            FlashLogLevel::Warn => tracing::event!(target: $target, Level::WARN, "{}", $msg),
            FlashLogLevel::Info => tracing::event!(target: $target, Level::INFO, "{}", $msg),
            FlashLogLevel::Debug => tracing::event!(target: $target, Level::DEBUG, "{}", $msg),
            FlashLogLevel::Trace => tracing::event!(target: $target, Level::TRACE, "{}", $msg),
        }
    };
}

/// Writes one line from the app (or the core) into the shared log.
///
/// `level` is a `FlashLogLevel`, `source` a `FlashLogSource`; unknown values or a non-UTF-8
/// message are `FLASH_STATUS_INVALID_ARGUMENT`. Before `flash_log_init` the line is dropped and
/// the call returns `FLASH_STATUS_OK`. Never pass clipboard, snippet or typed text.
/// The arguments are checked before the log state, so an unknown value is
/// `FLASH_STATUS_INVALID_ARGUMENT` even before `flash_log_init` or after `flash_log_shutdown`.
/// Thread-safe.
///
/// # Safety
/// `msg` must be NULL or readable for `msg_len` bytes; `out_err` must be NULL or valid for
/// writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_log(
    level: u32,
    source: u32,
    msg: *const u8,
    msg_len: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        let level = level_arg(level)?;
        let source = source_arg(source)?;
        // SAFETY: the caller guarantees `msg_len` readable bytes.
        let msg = unsafe { str_arg(msg, msg_len, "msg") }?;
        // tracing targets are static per call site, hence one arm per source.
        match source {
            FlashLogSource::Core => emit!("flash::core", level, msg),
            FlashLogSource::MacApp => emit!("flash::mac", level, msg),
            FlashLogSource::WindowsApp => emit!("flash::windows", level, msg),
        }
        Ok(())
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}
