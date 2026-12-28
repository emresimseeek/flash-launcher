//! Desktop reminder notifications for calendar events.
//! Tracks sent event keys so each upcoming occurrence notifies at most once.

use std::cell::RefCell;
use std::collections::HashSet;

use crate::calendar::decode::CalEvent;
use crate::calendar::model;
use crate::notifications;

thread_local! {
    static SENT_REMINDERS: RefCell<HashSet<(String, i64)>> = RefCell::new(HashSet::new());
}

/// Checks upcoming non-all-day, non-declined events and sends one desktop notification per
/// occurrence entering the `[0, upcoming_minutes]` window.
pub fn notify_upcoming(events: &[CalEvent], upcoming_minutes: i64) {
    if upcoming_minutes <= 0 {
        return;
    }
    let now_s = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let offset_s = model::local_utc_offset_secs();
    let window_s = upcoming_minutes * 60;

    for ev in events {
        if ev.is_all_day() || ev.is_declined() {
            continue;
        }
        let delta = ev.start_s - now_s;
        if !(0..=window_s).contains(&delta) {
            continue;
        }
        let key = (ev.item_key.clone(), ev.start_s);
        let is_new = SENT_REMINDERS.with(|s| s.borrow_mut().insert(key));
        if !is_new {
            continue;
        }
        let (_, mins) = model::unix_to_day_mins(ev.start_s, offset_s);
        let time_str = model::format_hm(mins);
        let summary = if ev.title.is_empty() {
            "Upcoming Event"
        } else {
            ev.title.as_str()
        };
        let mins_left = (delta + 59) / 60;
        let body = if ev.location.is_empty() {
            format!("Starts in {mins_left} min ({time_str})")
        } else {
            format!(
                "Starts in {mins_left} min ({time_str}) \u{00B7} {}",
                ev.location
            )
        };
        send_reminder(summary, &body);
    }
}

/// Sends one reminder from a thread of its own, so a slow notification server never holds the UI.
fn send_reminder(summary: &str, body: &str) {
    let summary = summary.to_owned();
    let body = body.to_owned();
    std::thread::spawn(move || {
        if let Err(e) = notifications::send_notification(
            0,
            &summary,
            &body,
            notifications::EXPIRE_SERVER_DEFAULT,
        ) {
            eprintln!("flash-linux: calendar reminder: {e}");
        }
    });
}
