//! Reads the system time zone, clock style and currency and hands them to `flash-core`.
//!
//! The core knows no system locale of its own: until it is told, every date, "Ends at" time and
//! `{date}` in a snippet is computed in UTC.

use std::cell::RefCell;
use std::process::Command;
use std::sync::{Arc, OnceLock};

use flash_core::{Core, HourCycle, Locale, MAX_TIME_ZONE_BYTES};
use gtk4::gio;
use gtk4::glib;
use gtk4::prelude::*;

/// Where systemd and glibc keep the time zone; `timedatectl` replaces this link.
const LOCALTIME_PATH: &str = "/etc/localtime";

thread_local! {
    static ZONE_MONITOR: RefCell<Option<gio::FileMonitor>> = const { RefCell::new(None) };
}

/// Clock style and currency of the running session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Regional {
    pub hour_cycle: HourCycle,
    pub currency: Option<String>,
}

/// Current IANA time zone, or `None` when the system names none.
pub fn time_zone_id() -> Option<String> {
    let id = glib::TimeZone::local().identifier().to_string();
    (!id.is_empty() && id.len() <= MAX_TIME_ZONE_BYTES).then_some(id)
}

/// Local time minus UTC in seconds, now.
pub fn utc_offset_secs() -> i32 {
    glib::DateTime::now_local()
        .ok()
        .and_then(|dt| i32::try_from(dt.utc_offset().as_seconds()).ok())
        .unwrap_or(0)
}

/// Clock style and currency; asked once, because a process keeps the locale it was started with.
pub fn regional() -> &'static Regional {
    static REGIONAL: OnceLock<Regional> = OnceLock::new();
    REGIONAL.get_or_init(|| {
        // glibc's own tool, because `nl_langinfo` and `localeconv` need unsafe code.
        match Command::new("locale")
            .args(["int_curr_symbol", "t_fmt"])
            .output()
        {
            Ok(out) if out.status.success() => {
                parse_regional(&String::from_utf8_lossy(&out.stdout))
            }
            Ok(out) => {
                eprintln!("flash-linux: `locale` failed with {}", out.status);
                parse_regional("")
            }
            Err(e) => {
                eprintln!("flash-linux: could not run `locale`: {e}");
                parse_regional("")
            }
        }
    })
}

/// Reads the two lines of `locale int_curr_symbol t_fmt`.
fn parse_regional(out: &str) -> Regional {
    let mut lines = out.lines();
    let currency = lines
        .next()
        .map(str::trim)
        .filter(|c| c.len() == 3 && c.bytes().all(|b| b.is_ascii_uppercase()))
        .map(str::to_owned);
    let hour_cycle = match lines.next() {
        Some(f) if ["%r", "%I", "%l", "%p"].iter().any(|t| f.contains(t)) => HourCycle::Twelve,
        Some(f) if !f.trim().is_empty() => HourCycle::TwentyFour,
        _ => HourCycle::Unknown,
    };
    Regional {
        hour_cycle,
        currency,
    }
}

/// Tells the core the locale now and again whenever the system time zone changes.
pub fn start(core: &Arc<Core>) {
    send(core);
    let monitor = match gio::File::for_path(LOCALTIME_PATH)
        .monitor_file(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE)
    {
        Ok(m) => m,
        Err(e) => {
            eprintln!("flash-linux: time zone changes are not followed: {e}");
            return;
        }
    };
    let core = Arc::clone(core);
    monitor.connect_changed(move |_, _, _, _| {
        send(&core);
        crate::plugins_ui::sync_plugin_env(&core, crate::theme::current_palette().dark);
    });
    ZONE_MONITOR.with(|slot| *slot.borrow_mut() = Some(monitor));
}

fn send(core: &Core) {
    let regional = regional();
    let locale = Locale {
        time_zone: time_zone_id(),
        hour_cycle: regional.hour_cycle,
        currency: regional.currency.clone(),
    };
    if let Err(e) = core.set_locale(&locale) {
        crate::panel::report_core_error("set_locale", &e);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_style_and_currency_follow_the_system_locale() {
        let us = parse_regional("USD \n%r\n");
        assert_eq!(us.hour_cycle, HourCycle::Twelve);
        assert_eq!(us.currency.as_deref(), Some("USD"));

        let tr = parse_regional("TRY \n%T\n");
        assert_eq!(tr.hour_cycle, HourCycle::TwentyFour);
        assert_eq!(tr.currency.as_deref(), Some("TRY"));

        let posix = parse_regional("\n%H:%M:%S\n");
        assert_eq!(posix.hour_cycle, HourCycle::TwentyFour);
        assert_eq!(posix.currency, None);
    }
}
