//! The process-wide `tracing` subscriber, our own to spare a third-party crate: a level filter
//! that changes live, and one plain-text line per event in the shape tracing-subscriber's default
//! format had.

use std::fmt::Write as _;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use flash_core::clock::{CivilDate, civil_date};
use tracing_core::field::{Field, Visit};
use tracing_core::span::{Attributes, Id, Record};
use tracing_core::subscriber::{Interest, Subscriber};
use tracing_core::{Event, Level, LevelFilter, Metadata};

use super::writer::Writer;

/// No line passes.
pub(super) const OFF: u8 = 0;

/// The filter value of `level`: higher lets more detail through.
pub(super) fn rank(level: Level) -> u8 {
    match level {
        Level::ERROR => 1,
        Level::WARN => 2,
        Level::INFO => 3,
        Level::DEBUG => 4,
        Level::TRACE => 5,
    }
}

fn filter_of(value: u8) -> LevelFilter {
    match value {
        OFF => LevelFilter::OFF,
        r if r == rank(Level::ERROR) => LevelFilter::ERROR,
        r if r == rank(Level::WARN) => LevelFilter::WARN,
        r if r == rank(Level::INFO) => LevelFilter::INFO,
        r if r == rank(Level::DEBUG) => LevelFilter::DEBUG,
        _ => LevelFilter::TRACE,
    }
}

/// A UTC instant to the microsecond, as the line prints it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Stamp {
    /// Microseconds since the Unix epoch.
    pub(super) micros: i64,
}

const MICROS_PER_DAY: i64 = 86_400_000_000;
// Timestamp (27 bytes), padded level (6 bytes), separators and trailing newline.
const LINE_PREFIX_BYTES: usize = 48;

impl Stamp {
    pub(super) fn now() -> Stamp {
        let micros = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_micros()).unwrap_or(i64::MAX));
        Stamp { micros }
    }

    /// The UTC calendar date: the day file the line belongs to.
    pub(super) fn date(self) -> CivilDate {
        civil_date(self.micros.div_euclid(1000))
    }

    /// `YYYY-MM-DDTHH:MM:SS.ffffffZ`.
    fn write(self, out: &mut String) {
        let CivilDate {
            year: y,
            month: m,
            day: d,
        } = self.date();
        let in_day = self.micros.rem_euclid(MICROS_PER_DAY);
        let secs = in_day / 1_000_000;
        let _ = write!(
            out,
            "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:06}Z",
            secs / 3600,
            secs / 60 % 60,
            secs % 60,
            in_day % 1_000_000
        );
    }
}

/// One log line without its newline: `"{ts} {level:>5} {target}: {message}{fields}"`, where
/// `fields` is already written as ` name=value` pairs.
pub(super) fn format_line(
    stamp: Stamp,
    level: &str,
    target: &str,
    message: &str,
    fields: &str,
) -> String {
    let mut line =
        String::with_capacity(LINE_PREFIX_BYTES + target.len() + message.len() + fields.len());
    stamp.write(&mut line);
    let _ = write!(line, " {level:>5} {target}: {message}{fields}");
    line
}

/// Collects an event's message and fields, one event always one line.
#[derive(Default)]
struct Fields {
    message: String,
    rest: String,
}

/// Writes `text` with `\n` and `\r` escaped, so a field can never start a new line.
fn push_escaped(out: &mut String, text: &str) {
    for c in text.chars() {
        match c {
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c => out.push(c),
        }
    }
}

impl Visit for Fields {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        // `%x` records a value whose Debug is its Display, `?x` its Debug, and a plain string
        // goes through `record_str`'s default, which quotes it; the message prints verbatim.
        let text = format!("{value:?}");
        if field.name() == "message" {
            push_escaped(&mut self.message, &text);
        } else {
            self.rest.push(' ');
            self.rest.push_str(field.name());
            self.rest.push('=');
            push_escaped(&mut self.rest, &text);
        }
    }
}

/// The line of one event at `stamp`, with its trailing newline.
pub(super) fn event_line(stamp: Stamp, event: &Event<'_>) -> String {
    let mut fields = Fields::default();
    event.record(&mut fields);
    let meta = event.metadata();
    let mut line = format_line(
        stamp,
        meta.level().as_str(),
        meta.target(),
        &fields.message,
        &fields.rest,
    );
    line.push('\n');
    line
}

/// The global subscriber. The level is read on every event and callsite check, so a change is
/// one store plus an interest rebuild ([`tracing_core::callsite::rebuild_interest_cache`]).
pub(super) struct LogSubscriber {
    pub(super) level: &'static AtomicU8,
    pub(super) writer: &'static Writer,
    next_span: AtomicU64,
}

impl LogSubscriber {
    pub(super) fn new(level: &'static AtomicU8, writer: &'static Writer) -> LogSubscriber {
        LogSubscriber {
            level,
            writer,
            next_span: AtomicU64::new(0),
        }
    }

    fn passes(&self, level: Level) -> bool {
        rank(level) <= self.level.load(Ordering::Relaxed)
    }
}

impl Subscriber for LogSubscriber {
    fn register_callsite(&self, meta: &'static Metadata<'static>) -> Interest {
        if self.passes(*meta.level()) {
            Interest::always()
        } else {
            Interest::never()
        }
    }

    fn enabled(&self, meta: &Metadata<'_>) -> bool {
        self.passes(*meta.level())
    }

    fn max_level_hint(&self) -> Option<LevelFilter> {
        Some(filter_of(self.level.load(Ordering::Relaxed)))
    }

    // The core uses no spans; ids only have to be unique and non-zero.
    fn new_span(&self, _: &Attributes<'_>) -> Id {
        Id::from_u64(self.next_span.fetch_add(1, Ordering::Relaxed) + 1)
    }

    fn record(&self, _: &Id, _: &Record<'_>) {}

    fn record_follows_from(&self, _: &Id, _: &Id) {}

    fn event(&self, event: &Event<'_>) {
        let stamp = Stamp::now();
        self.writer.send(stamp.date(), event_line(stamp, event));
    }

    fn enter(&self, _: &Id) {}

    fn exit(&self, _: &Id) {}
}

#[cfg(test)]
mod tests {
    use super::{Stamp, format_line, push_escaped};

    fn ts(micros: i64) -> String {
        let mut out = String::new();
        Stamp { micros }.write(&mut out);
        out
    }

    #[test]
    fn utc_dates_and_times_of_day() {
        assert_eq!(ts(0), "1970-01-01T00:00:00.000000Z");
        // 2000-02-29T12:00:00Z, a leap day of a century leap year.
        assert_eq!(ts(951_825_600_000_000), "2000-02-29T12:00:00.000000Z");
        let last = 1_795_651_199_999_999;
        assert_eq!(ts(last), "2026-11-25T23:59:59.999999Z");
        assert_eq!(
            Stamp { micros: last }.date(),
            super::CivilDate {
                year: 2026,
                month: 11,
                day: 25
            }
        );
        // The next microsecond rolls the day, and the file with it.
        assert_eq!(ts(last + 1), "2026-11-26T00:00:00.000000Z");
        assert_eq!(
            Stamp { micros: last + 1 }.date(),
            super::CivilDate {
                year: 2026,
                month: 11,
                day: 26
            }
        );
    }

    #[test]
    fn a_line_has_the_default_format() {
        let line = format_line(
            Stamp {
                micros: 1_795_593_600_123_456,
            },
            "WARN",
            "flash::core",
            "duplicate app records skipped",
            " skipped=2 kind=Timeout name=\"apps\"",
        );
        assert_eq!(
            line,
            "2026-11-25T08:00:00.123456Z  WARN flash::core: duplicate app records skipped skipped=2 kind=Timeout name=\"apps\""
        );
    }

    #[test]
    fn newlines_are_escaped() {
        let mut out = String::new();
        push_escaped(&mut out, "two\nlines\r\n");
        assert_eq!(out, "two\\nlines\\r\\n");
    }
}

#[cfg(test)]
mod event_tests {
    use std::sync::{Arc, Mutex};

    use tracing_core::span::{Attributes, Id, Record};
    use tracing_core::subscriber::{Interest, Subscriber};
    use tracing_core::{Event, Metadata};

    use super::{Stamp, event_line};

    /// Formats each event at a fixed instant, on this thread only.
    struct Grab(Arc<Mutex<Vec<String>>>);

    impl Subscriber for Grab {
        fn register_callsite(&self, _: &'static Metadata<'static>) -> Interest {
            Interest::always()
        }
        fn enabled(&self, _: &Metadata<'_>) -> bool {
            true
        }
        fn new_span(&self, _: &Attributes<'_>) -> Id {
            Id::from_u64(1)
        }
        fn record(&self, _: &Id, _: &Record<'_>) {}
        fn record_follows_from(&self, _: &Id, _: &Id) {}
        fn event(&self, event: &Event<'_>) {
            let stamp = Stamp {
                micros: 1_795_593_600_123_456,
            };
            self.0.lock().unwrap().push(event_line(stamp, event));
        }
        fn enter(&self, _: &Id) {}
        fn exit(&self, _: &Id) {}
    }

    #[test]
    fn an_event_is_one_line_with_display_debug_and_quoted_string_fields() {
        let lines = Arc::new(Mutex::new(Vec::new()));
        tracing::subscriber::with_default(Grab(Arc::clone(&lines)), || {
            let kind = "Timeout";
            tracing::warn!(target: "flash::core", count = %5, kind = ?kind, name = "apps\nx", "two\nlines\r");
        });
        let lines = lines.lock().unwrap();
        assert_eq!(
            lines.as_slice(),
            [
                "2026-11-25T08:00:00.123456Z  WARN flash::core: two\\nlines\\r count=5 kind=\"Timeout\" name=\"apps\\nx\"\n"
            ]
        );
    }
}
