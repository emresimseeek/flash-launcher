//! A plugin's own log: `logs/plugins/<id with / as _>.<YYYY-MM-DD>.log`, written only while
//! developer mode is on, capped per UTC day, pruned when a day's file opens. Its lines never enter
//! Flash's log.

use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use crate::api::{HostClock, UtcNow};

/// The bytes one output stream (stderr, or `log` lines) kept inside the sliding rate window.
#[derive(Default)]
pub(crate) struct ByteRate {
    window: VecDeque<(Duration, usize)>,
    total: usize,
}

impl ByteRate {
    /// Counts `len` bytes at `now` when they fit the window's budget; false means drop them.
    pub(crate) fn admit(
        &mut self,
        now: Duration,
        len: usize,
        limits: &flash_plugin_protocol::Limits,
    ) -> bool {
        while let Some(&(at, bytes)) = self.window.front() {
            if now.saturating_sub(at) < limits.rate_window {
                break;
            }
            self.window.pop_front();
            self.total -= bytes;
        }
        if self.total + len > limits.stderr_bytes_per_window {
            return false;
        }
        self.window.push_back((now, len));
        self.total += len;
        true
    }
}

/// Minimum byte length of a secret value masked in developer-mode plugin logs; shorter values are
/// skipped so a single-character value does not redact unrelated output.
pub const MIN_MASK_SECRET_BYTES: usize = 8;
/// Maximum number of recently issued OAuth access tokens kept in RAM for log masking per plugin.
const MAX_MASKED_TOKENS: usize = 16;

/// The file a plugin's reader and stderr drain append to; a leaf lock, the one host lock held
/// across I/O (a local append).
pub struct PluginLog {
    dir: PathBuf,
    stem: String,
    day_cap: u64,
    days_kept: u32,
    on: Arc<AtomicBool>,
    open: Mutex<Option<OpenFile>>,
    secrets: Mutex<Vec<String>>,
    tokens: Mutex<Vec<String>>,
    /// Lines dropped by the day cap or a failed write.
    pub dropped: AtomicU64,
    /// Old files that could not be deleted.
    pub failed_deletes: AtomicU64,
}

struct OpenFile {
    file: File,
    date: (i32, u32, u32),
    bytes: u64,
}

/// Days since 1970-01-01 for a proleptic Gregorian date (Howard Hinnant's `days_from_civil`); the
/// prune compares file dates and needs nothing more.
fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let y = i64::from(year) - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = i64::from(month);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn parse_date(text: &str) -> Option<(i32, u32, u32)> {
    let mut parts = text.split('-');
    let (y, m, d) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() || y.len() != 4 || m.len() != 2 || d.len() != 2 {
        return None;
    }
    let date = (y.parse().ok()?, m.parse().ok()?, d.parse().ok()?);
    ((1..=12).contains(&date.1) && (1..=31).contains(&date.2)).then_some(date)
}

impl PluginLog {
    /// The log of plugin `id` under `dir`; writes only while `on` holds true.
    #[must_use]
    pub fn new(
        dir: PathBuf,
        id: &str,
        day_cap: u64,
        days_kept: u32,
        on: Arc<AtomicBool>,
    ) -> PluginLog {
        PluginLog {
            dir,
            stem: id.replace('/', "_"),
            day_cap,
            days_kept,
            on,
            open: Mutex::new(None),
            secrets: Mutex::new(Vec::new()),
            tokens: Mutex::new(Vec::new()),
            dropped: AtomicU64::new(0),
            failed_deletes: AtomicU64::new(0),
        }
    }

    /// Updates the secret values masked from future log lines (values shorter than
    /// [`MIN_MASK_SECRET_BYTES`] are ignored).
    pub fn set_secrets(&self, values: Vec<String>) {
        let filtered: Vec<String> = values
            .into_iter()
            .filter(|v| v.len() >= MIN_MASK_SECRET_BYTES)
            .collect();
        *self.secrets.lock().unwrap_or_else(PoisonError::into_inner) = filtered;
    }

    /// Records an issued OAuth access token to mask from future developer-mode log lines.
    pub fn add_masked_token(&self, token: &str) {
        if token.is_empty() {
            return;
        }
        let mut tokens = self.tokens.lock().unwrap_or_else(PoisonError::into_inner);
        if tokens.iter().any(|t| t == token) {
            return;
        }
        if tokens.len() >= MAX_MASKED_TOKENS {
            tokens.remove(0);
        }
        tokens.push(token.to_owned());
    }

    fn mask_text<'a>(&self, text: &'a str) -> std::borrow::Cow<'a, str> {
        let secrets = self.secrets.lock().unwrap_or_else(PoisonError::into_inner);
        let tokens = self.tokens.lock().unwrap_or_else(PoisonError::into_inner);
        if secrets.is_empty() && tokens.is_empty() {
            return std::borrow::Cow::Borrowed(text);
        }
        let mut out = text.to_owned();
        for secret in secrets.iter().chain(tokens.iter()) {
            if out.contains(secret.as_str()) {
                out = out.replace(secret.as_str(), "***");
            }
        }
        std::borrow::Cow::Owned(out)
    }

    /// Appends one entry, `HH:MM:SS.mmm <source> <text>`; off, it closes the file and writes nothing.
    pub fn write(&self, clock: &dyn HostClock, source: &str, text: &str) {
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        if !self.on.load(Ordering::Relaxed) {
            *open = None;
            return;
        }
        let masked = self.mask_text(text);
        let now = clock.utc_now();
        let date = (now.year, now.month, now.day);
        if open.as_ref().is_none_or(|f| f.date != date) {
            *open = self.open_day(now);
        }
        let Some(file) = open.as_mut() else {
            self.dropped.fetch_add(1, Ordering::Relaxed);
            return;
        };
        let ms = now.millis;
        let line = format!(
            "{:02}:{:02}:{:02}.{:03} {source} {masked}\n",
            ms / 3_600_000,
            ms / 60_000 % 60,
            ms / 1000 % 60,
            ms % 1000
        );
        let len = line.len() as u64;
        if file.bytes + len > self.day_cap || file.file.write_all(line.as_bytes()).is_err() {
            self.dropped.fetch_add(1, Ordering::Relaxed);
            return;
        }
        file.bytes += len;
    }

    fn open_day(&self, now: UtcNow) -> Option<OpenFile> {
        std::fs::create_dir_all(&self.dir).ok()?;
        self.prune(now);
        let path = self.dir.join(format!(
            "{}.{:04}-{:02}-{:02}.log",
            self.stem, now.year, now.month, now.day
        ));
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .ok()?;
        let bytes = file.metadata().map_or(0, |m| m.len());
        Some(OpenFile {
            file,
            date: (now.year, now.month, now.day),
            bytes,
        })
    }

    /// Deletes every plugin's file dated `days_kept` or more days before today, so today and the
    /// days before it stay; a name that does not parse is left alone.
    fn prune(&self, now: UtcNow) {
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return;
        };
        let today = days_from_civil(now.year, now.month, now.day);
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            let Some(rest) = name.strip_suffix(".log") else {
                continue;
            };
            let Some((_, date)) = rest.rsplit_once('.') else {
                continue;
            };
            let Some((y, m, d)) = parse_date(date) else {
                continue;
            };
            if today - days_from_civil(y, m, d) >= i64::from(self.days_kept)
                && std::fs::remove_file(entry.path()).is_err()
            {
                self.failed_deletes.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn day_numbers_follow_the_calendar() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(
            days_from_civil(2000, 3, 1) - days_from_civil(2000, 2, 28),
            2
        );
        assert_eq!(
            days_from_civil(2026, 11, 29) - days_from_civil(2026, 11, 22),
            7
        );
        assert_eq!(
            days_from_civil(2027, 1, 1) - days_from_civil(2026, 12, 31),
            1
        );
    }

    #[test]
    fn only_dates_parse() {
        assert_eq!(parse_date("2026-11-29"), Some((2026, 11, 29)));
        for bad in ["2026-13-01", "26-11-29", "2026-11", "x", "2026-11-29-1"] {
            assert_eq!(parse_date(bad), None, "{bad}");
        }
    }

    #[test]
    fn secrets_of_eight_bytes_or_more_are_masked_in_dev_mode() {
        struct FixedClock;
        impl HostClock for FixedClock {
            fn now(&self) -> std::time::Duration {
                std::time::Duration::ZERO
            }
            fn utc_now(&self) -> UtcNow {
                UtcNow {
                    year: 2026,
                    month: 12,
                    day: 5,
                    millis: 1000,
                }
            }
            fn real_wait(&self, _: Option<std::time::Duration>) -> Option<std::time::Duration> {
                None
            }
        }
        let dir = flash_testkit::Scratch::new("host", "plog-mask");
        let on = Arc::new(AtomicBool::new(true));
        let log = PluginLog::new(
            dir.path().to_path_buf(),
            "you/demo",
            64 * 1024,
            7,
            Arc::clone(&on),
        );
        log.set_secrets(vec!["12345678".to_owned(), "short77".to_owned()]);
        log.write(&FixedClock, "stderr", "token=12345678 short=short77");
        let file = dir.path().join("you_demo.2026-12-05.log");
        let content = std::fs::read_to_string(&file).unwrap();
        assert!(content.contains("token=***"), "{content}");
        assert!(!content.contains("12345678"), "{content}");
        assert!(content.contains("short=short77"), "{content}");

        let off = Arc::new(AtomicBool::new(false));
        let dir_off = flash_testkit::Scratch::new("host", "plog-off");
        let log_off = PluginLog::new(dir_off.path().to_path_buf(), "you/demo", 64 * 1024, 7, off);
        log_off.write(&FixedClock, "stderr", "not written");
        assert!(!dir_off.path().join("you_demo.2026-12-05.log").exists());
    }

    #[test]
    fn issued_tokens_are_masked_in_dev_mode_and_survive_set_secrets() {
        struct FixedClock;
        impl HostClock for FixedClock {
            fn now(&self) -> std::time::Duration {
                std::time::Duration::ZERO
            }
            fn utc_now(&self) -> UtcNow {
                UtcNow {
                    year: 2026,
                    month: 12,
                    day: 5,
                    millis: 2000,
                }
            }
            fn real_wait(&self, _: Option<std::time::Duration>) -> Option<std::time::Duration> {
                None
            }
        }
        let dir = flash_testkit::Scratch::new("host", "plog-oauth-mask");
        let on = Arc::new(AtomicBool::new(true));
        let log = PluginLog::new(dir.path().to_path_buf(), "you/oauth", 64 * 1024, 7, on);
        log.add_masked_token("access_tok_secret_99");
        log.set_secrets(vec!["setting_secret_42".to_owned()]);
        log.write(
            &FixedClock,
            "stderr",
            "Bearer access_tok_secret_99 key=setting_secret_42 visible=ok",
        );
        let file = dir.path().join("you_oauth.2026-12-05.log");
        let content = std::fs::read_to_string(&file).unwrap();
        assert!(
            content.contains("Bearer *** key=*** visible=ok"),
            "{content}"
        );
        assert!(!content.contains("access_tok_secret_99"), "{content}");
        assert!(!content.contains("setting_secret_42"), "{content}");
    }
}
