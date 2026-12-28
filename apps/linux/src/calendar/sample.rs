//! Made-up calendar data used solely by `--calendar-host --calendar-sample` for visual checks.

use flash_core::calendar::{
    CALENDAR_EVENT_FLAG_HAS_ATTENDEES, CALENDAR_EVENT_FLAG_INVITATION,
    CALENDAR_EVENT_FLAG_NEEDS_RESPONSE, CALENDAR_EVENT_FLAG_ORGANIZER, CALENDAR_FLAG_DEFAULT,
    CALENDAR_FLAG_SHOWN, CALENDAR_FLAG_WRITABLE, CalendarAccountState, CalendarProvider,
};

use crate::calendar::decode::{CalAccount, CalEvent, CalSource};
use crate::calendar::model::{self, DayDate};

pub fn make_sample() -> (Vec<CalAccount>, Vec<CalSource>, Vec<CalEvent>, DayDate, i64) {
    let offset_s = model::local_utc_offset_secs();
    let today = DayDate::new(2026, 12, 11);
    let now_mins = 10 * 60 + 42;
    let mon = today.week_start_monday();

    let accounts = vec![
        CalAccount {
            account_id: 1,
            provider: CalendarProvider::Icloud,
            state: CalendarAccountState::Connected,
            reason: 0,
            host_status: 0,
            synced_at: 0,
            address: "you@example.com".to_owned(),
            authorize_url: String::new(),
            status_line: String::new(),
        },
        CalAccount {
            account_id: 2,
            provider: CalendarProvider::Icloud,
            state: CalendarAccountState::Connected,
            reason: 0,
            host_status: 0,
            synced_at: 0,
            address: "Personal".to_owned(),
            authorize_url: String::new(),
            status_line: String::new(),
        },
    ];

    let sources = vec![
        CalSource {
            account_id: 1,
            calendar_id: 10,
            flags: CALENDAR_FLAG_SHOWN | CALENDAR_FLAG_DEFAULT | CALENDAR_FLAG_WRITABLE,
            name: "Work".to_owned(),
            color_hex: "#4C8BF5".to_owned(),
        },
        CalSource {
            account_id: 1,
            calendar_id: 11,
            flags: CALENDAR_FLAG_SHOWN | CALENDAR_FLAG_WRITABLE,
            name: "Team".to_owned(),
            color_hex: "#8B5CF6".to_owned(),
        },
        CalSource {
            account_id: 1,
            calendar_id: 12,
            flags: CALENDAR_FLAG_SHOWN | CALENDAR_FLAG_WRITABLE,
            name: "Focus".to_owned(),
            color_hex: "#F59E0B".to_owned(),
        },
        CalSource {
            account_id: 2,
            calendar_id: 20,
            flags: CALENDAR_FLAG_SHOWN | CALENDAR_FLAG_WRITABLE,
            name: "Personal".to_owned(),
            color_hex: "#10B981".to_owned(),
        },
        CalSource {
            account_id: 2,
            calendar_id: 21,
            flags: CALENDAR_FLAG_SHOWN,
            name: "Birthdays".to_owned(),
            color_hex: "#EC4899".to_owned(),
        },
    ];

    let mk = |id: &str,
              acc: u64,
              cal: u64,
              cal_name: &str,
              color: &str,
              day_off: i64,
              s_m: i64,
              e_m: i64,
              title: &str,
              loc: &str,
              join: &str,
              notes: &str,
              flags: u32| {
        let d = mon.add_days(day_off);
        CalEvent {
            account_id: acc,
            calendar_id: cal,
            start_s: model::day_mins_to_unix(d, s_m, offset_s),
            end_s: model::day_mins_to_unix(d, e_m, offset_s),
            flags,
            response: 0,
            item_key: id.to_owned(),
            title: title.to_owned(),
            calendar_name: cal_name.to_owned(),
            color_hex: color.to_owned(),
            location: loc.to_owned(),
            notes: notes.to_owned(),
            join_url: join.to_owned(),
            web_url: String::new(),
            start_date: d.iso(),
            end_date: d.iso(),
        }
    };

    let mut events = Vec::new();
    for d in 0..5 {
        events.push(mk(
            &format!("standup-{d}"),
            1,
            10,
            "Work",
            "#4C8BF5",
            d,
            9 * 60,
            9 * 60 + 25,
            "Daily Standup",
            "",
            "https://meet.google.com/abc-defg-hij",
            "Quick status sync across engineering.",
            CALENDAR_EVENT_FLAG_ORGANIZER,
        ));
    }
    events.push(mk(
        "design-sync",
        1,
        11,
        "Team",
        "#8B5CF6",
        1,
        9 * 60,
        9 * 60 + 50,
        "Design Sync",
        "Studio B",
        "",
        "",
        0,
    ));
    events.push(mk(
        "hiring-sync",
        1,
        10,
        "Work",
        "#4C8BF5",
        3,
        9 * 60 + 15,
        9 * 60 + 55,
        "Hiring Sync",
        "",
        "https://zoom.us/j/123456789",
        "",
        0,
    ));
    events.push(mk(
        "roadmap",
        1,
        11,
        "Team",
        "#8B5CF6",
        0,
        11 * 60,
        12 * 60,
        "Roadmap Review",
        "Room 4",
        "https://meet.google.com/roa-dmap-rev",
        "Milestones and staffing for the first quarter.",
        CALENDAR_EVENT_FLAG_HAS_ATTENDEES
            | CALENDAR_EVENT_FLAG_INVITATION
            | CALENDAR_EVENT_FLAG_NEEDS_RESPONSE,
    ));
    events.push(mk(
        "critique",
        1,
        11,
        "Team",
        "#8B5CF6",
        2,
        10 * 60,
        11 * 60 + 30,
        "Design Critique",
        "Studio A",
        "",
        "Review Linux calendar grid spacing and contrast.",
        0,
    ));
    events.push(mk(
        "copy-review",
        1,
        10,
        "Work",
        "#4C8BF5",
        2,
        10 * 60 + 30,
        11 * 60 + 30,
        "Copy Review",
        "",
        "",
        "",
        0,
    ));
    events.push(mk(
        "budget",
        1,
        12,
        "Focus",
        "#F59E0B",
        3,
        13 * 60,
        14 * 60,
        "Budget Planning",
        "",
        "https://meet.google.com/bud-getp-lan",
        "",
        0,
    ));
    events.push(mk(
        "lunch",
        2,
        20,
        "Personal",
        "#10B981",
        4,
        12 * 60 + 30,
        13 * 60 + 30,
        "Lunch with Rob",
        "Oak Cafe",
        "",
        "",
        0,
    ));
    events.push(mk(
        "climbing",
        2,
        20,
        "Personal",
        "#10B981",
        5,
        10 * 60,
        11 * 60 + 15,
        "Climbing",
        "North Wall Gym",
        "",
        "",
        0,
    ));
    events.push(mk(
        "focus",
        1,
        12,
        "Focus",
        "#F59E0B",
        0,
        14 * 60,
        16 * 60,
        "Focus Time",
        "",
        "",
        "Deep work block.",
        0,
    ));
    events.push(mk(
        "one-on-one",
        2,
        20,
        "Personal",
        "#10B981",
        1,
        14 * 60,
        14 * 60 + 45,
        "1:1 with Elif",
        "",
        "https://meet.google.com/one-onon-eee",
        "Sync on release readiness and open issues.",
        CALENDAR_EVENT_FLAG_HAS_ATTENDEES
            | CALENDAR_EVENT_FLAG_INVITATION
            | CALENDAR_EVENT_FLAG_NEEDS_RESPONSE,
    ));
    events.push(mk(
        "weekly-sync",
        1,
        10,
        "Work",
        "#4C8BF5",
        4,
        15 * 60,
        16 * 60,
        "Weekly Team Sync",
        "Main Hall",
        "https://meet.google.com/wek-team-syn",
        "Weekly demos, risks, and next week priorities.",
        CALENDAR_EVENT_FLAG_HAS_ATTENDEES | CALENDAR_EVENT_FLAG_ORGANIZER,
    ));

    (accounts, sources, events, today, now_mins)
}
