//! A process-global log capture for tests that assert what is or is not logged.
//!
//! The core logs from its own threads (search, writer, watcher), which a thread-local
//! `with_default` subscriber would never see, so the capture is installed once per process as the
//! global default. nextest runs one test per process; under `cargo test` several tests share it,
//! so each test filters by its own marker (its thread, or a value it chose).

use std::fmt::Write as _;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::thread::ThreadId;

use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::subscriber::Interest;
use tracing::{Event, Metadata, Subscriber};

/// Every captured line with the thread that logged it.
pub(crate) struct Capture {
    lines: Mutex<Vec<(ThreadId, String)>>,
}

impl Capture {
    /// Every captured line, from every thread.
    pub(crate) fn all_lines(&self) -> Vec<String> {
        let lines = crate::sync::lock(&self.lines);
        lines.iter().map(|(_, l)| l.clone()).collect()
    }

    /// The lines the calling thread logged, in order, as `"LEVEL target: message field=value…"`.
    pub(crate) fn lines_of_this_thread(&self) -> Vec<String> {
        let me = std::thread::current().id();
        let lines = crate::sync::lock(&self.lines);
        lines
            .iter()
            .filter(|(t, _)| *t == me)
            .map(|(_, l)| l.clone())
            .collect()
    }
}

struct CaptureSubscriber {
    capture: &'static Capture,
    next_span: AtomicU64,
}

struct Line<'a>(&'a mut String);

impl Visit for Line<'_> {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            let _ = write!(self.0, " {value:?}");
        } else {
            let _ = write!(self.0, " {}={value:?}", field.name());
        }
    }
}

impl Subscriber for CaptureSubscriber {
    fn register_callsite(&self, _: &'static Metadata<'static>) -> Interest {
        Interest::always()
    }

    fn enabled(&self, _: &Metadata<'_>) -> bool {
        true
    }

    fn new_span(&self, _: &Attributes<'_>) -> Id {
        Id::from_u64(self.next_span.fetch_add(1, Ordering::Relaxed) + 1)
    }

    fn record(&self, _: &Id, _: &Record<'_>) {}

    fn record_follows_from(&self, _: &Id, _: &Id) {}

    fn event(&self, event: &Event<'_>) {
        let meta = event.metadata();
        let mut line = format!("{} {}:", meta.level(), meta.target());
        event.record(&mut Line(&mut line));
        let mut lines = crate::sync::lock(&self.capture.lines);
        lines.push((std::thread::current().id(), line));
    }

    fn enter(&self, _: &Id) {}

    fn exit(&self, _: &Id) {}
}

/// The process's capture, installed as the global subscriber on first use.
pub(crate) fn capture() -> &'static Capture {
    static CAPTURE: OnceLock<&'static Capture> = OnceLock::new();
    CAPTURE.get_or_init(|| {
        let capture: &'static Capture = Box::leak(Box::new(Capture {
            lines: Mutex::new(Vec::new()),
        }));
        // Fails only when another subscriber was set first; the test then sees no lines and fails
        // on its own assertion, which names the problem better than a panic here.
        let _ = tracing::subscriber::set_global_default(CaptureSubscriber {
            capture,
            next_span: AtomicU64::new(0),
        });
        capture
    })
}
