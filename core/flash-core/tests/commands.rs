//! Commands set v1: `tests/search/commands-v1.toml` through `Core::new`
//! and the public API. Every failing case is printed with its query, expectation and the first
//! rows seen; the test fails at the end if any case failed.

#[expect(dead_code, reason = "shared integration test helpers")]
mod common;

use std::sync::Arc;

use flash_core::abi::RecordKind;
use flash_core::settings::{Table, Value};
use flash_core::{CoreClock, CoreConfig, DecimalSeparator, HourCycle, Locale};

use crate::common::{Live, Row, corpus, load_set, str_of};

fn kind_number(name: &str) -> u16 {
    let kind = match name {
        "app" => RecordKind::App,
        "command" => RecordKind::Command,
        "calc" => RecordKind::Calc,
        "quicklink" => RecordKind::Quicklink,
        "settings_pane" => RecordKind::SettingsPane,
        "timer" => RecordKind::Timer,
        other => panic!("unknown kind {other:?}"),
    };
    kind as u16
}

fn setup(file: &Table, extra_commands: bool, settings_panes: bool) -> Live {
    let setup = file.get("setup").unwrap_or_else(|| panic!("no [setup]"));
    let sep = match str_of(setup, "decimal_separator") {
        Some(",") => DecimalSeparator::Comma,
        _ => DecimalSeparator::Dot,
    };
    let live = if extra_commands || settings_panes {
        let label = if settings_panes { "panes" } else { "extra" };
        let dir = flash_testkit::held("commands-v1", label);
        let live = Live::start_with(CoreConfig {
            data_dir: dir,
            decimal_separator: sep,
            media_commands: extra_commands,
            app_commands: extra_commands,
            hidden_files_command: extra_commands,
            dark_mode_command: extra_commands,
            processes: extra_commands,
            audio_devices: extra_commands,
            timers: extra_commands,
            selected_text: extra_commands,
            windows: extra_commands,
            open_windows: extra_commands,
            menu_items: extra_commands,
            screenshots: extra_commands,
            contacts: extra_commands,
            reminders: extra_commands,
            app_notes: extra_commands,
            app_note_create: extra_commands,
            emoji: extra_commands,
            small_wins: extra_commands,
            settings_panes,
            ..CoreConfig::default()
        });
        if extra_commands {
            live.core
                .setting_set("contacts.enabled", "true")
                .unwrap_or_else(|e| panic!("contacts.enabled: {e}"));
            live.core
                .setting_set("reminders.enabled", "true")
                .unwrap_or_else(|e| panic!("reminders.enabled: {e}"));
            live.core
                .setting_set("app_notes.enabled", "true")
                .unwrap_or_else(|e| panic!("app_notes.enabled: {e}"));
        }
        let mut apps = corpus();
        if settings_panes && cfg!(target_os = "windows") {
            apps.push(flash_core::AppRecord {
                launch: "camera".to_owned(),
                stable_id: "camera".to_owned(),
                name: "Camera".to_owned(),
                alt_names: Vec::new(),
                reveal_path: String::new(),
                icon_key: String::new(),
                modified_ms: 0,
            });
        }
        live.core
            .apps_sync(&apps)
            .unwrap_or_else(|e| panic!("sync: {e}"));
        live
    } else {
        Live::start("commands-v1", sep)
    };
    for link in setup
        .get("quicklink")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let name = str_of(link, "name").unwrap_or_default();
        let url = str_of(link, "url_template").unwrap_or_default();
        live.core
            .quicklink_add(name, url)
            .unwrap_or_else(|e| panic!("quicklink {name:?}: {e}"));
    }
    for alias in setup
        .get("aliases")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let key = str_of(alias, "item_key").unwrap_or_default();
        let name = str_of(alias, "alias").unwrap_or_default();
        live.core
            .alias_add(key, name)
            .unwrap_or_else(|e| panic!("alias {name:?}: {e}"));
    }
    live
}

fn check(case: &Value, rows: &[Row]) -> Result<(), String> {
    if !cfg!(any(target_os = "macos", target_os = "windows"))
        && str_of(case, "kind") == Some("settings_pane")
    {
        let pane_kind = kind_number("settings_pane");
        if rows.iter().any(|r| r.kind == pane_kind) {
            return Err("unexpected settings_pane row on this OS".to_owned());
        }
        return Ok(());
    }
    let first = rows.first();
    if let Some(not) = str_of(case, "not_kind") {
        return match first {
            Some(row) if row.kind == kind_number(not) => Err(format!("first row is a {not}")),
            _ => Ok(()),
        };
    }
    let Some(row) = first else {
        return Err("no rows".to_owned());
    };
    // System command titles follow the OS, so a case may name the Windows title apart.
    let top = if cfg!(target_os = "windows") {
        str_of(case, "top_windows").or_else(|| str_of(case, "top"))
    } else {
        str_of(case, "top")
    };
    if let Some(top) = top
        && row.title != top
    {
        return Err(format!("first title {:?}, want {top:?}", row.title));
    }
    if let Some(kind) = str_of(case, "kind")
        && row.kind != kind_number(kind)
    {
        return Err(format!("first kind {}, want {kind}", row.kind));
    }
    if let Some(second) = str_of(case, "second") {
        let got = rows.get(1).map_or("", |r| r.title.as_str());
        if got != second {
            return Err(format!("second title {got:?}, want {second:?}"));
        }
    }
    if let Some(accessory) = str_of(case, "accessory")
        && row.accessory != accessory
    {
        return Err(format!("accessory {:?}, want {accessory:?}", row.accessory));
    }
    let present_kind = str_of(case, "present_kind").map(kind_number);
    if let Some(present) = str_of(case, "present") {
        let found = rows
            .iter()
            .any(|r| r.title == present && present_kind.is_none_or(|k| r.kind == k));
        if !found {
            return Err(format!("missing expected row {present:?}"));
        }
    }
    if let Some(present_list) = case.get("present").and_then(Value::as_array) {
        for item in present_list {
            let wanted = item.as_str().unwrap_or_default();
            let found = rows
                .iter()
                .any(|r| r.title == wanted && present_kind.is_none_or(|k| r.kind == k));
            if !found {
                return Err(format!("missing expected row {wanted:?}"));
            }
        }
    }
    Ok(())
}

fn needs_extra_commands(case: &Value) -> bool {
    [
        "media_commands",
        "app_commands",
        "hidden_files_command",
        "dark_mode_command",
        "processes",
        "audio_devices",
        "timers",
        "selected_text",
        "windows",
        "open_windows",
        "menu_items",
        "screenshots",
        "contacts",
        "reminders",
        "app_notes",
        "emoji",
    ]
    .iter()
    .any(|key| case.get(key).and_then(Value::as_bool).unwrap_or(false))
}

fn needs_settings_panes(case: &Value) -> bool {
    case.get("settings_panes")
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

fn has_locale_override(case: &Value) -> bool {
    case.get("clock_ms").is_some()
        || case.get("time_zone").is_some()
        || case.get("hour_cycle").is_some()
}

fn setup_with_locale(file: &Table, case: &Value, index: usize) -> Live {
    let setup_tbl = file.get("setup").unwrap_or_else(|| panic!("no [setup]"));
    let sep = match str_of(setup_tbl, "decimal_separator") {
        Some(",") => DecimalSeparator::Comma,
        _ => DecimalSeparator::Dot,
    };
    let dir = flash_testkit::held("commands-v1", &format!("locale-{index}"));
    let clock = case
        .get("clock_ms")
        .and_then(Value::as_integer)
        .map(|ms| Arc::new(CoreClock::fixed(ms)));
    let live = Live::start_with(CoreConfig {
        data_dir: dir,
        decimal_separator: sep,
        clock,
        ..CoreConfig::default()
    });
    live.core
        .apps_sync(&corpus())
        .unwrap_or_else(|e| panic!("sync: {e}"));
    let tz = str_of(case, "time_zone").map(str::to_owned);
    let hour_cycle = case
        .get("hour_cycle")
        .and_then(Value::as_integer)
        .and_then(|v| u32::try_from(v).ok())
        .and_then(HourCycle::from_raw)
        .unwrap_or(HourCycle::Unknown);
    if tz.is_some() || hour_cycle != HourCycle::Unknown {
        live.core
            .set_locale(&Locale {
                time_zone: tz,
                hour_cycle,
                currency: None,
            })
            .unwrap_or_else(|e| panic!("set_locale: {e}"));
    }
    live
}

#[test]
fn commands_v1() {
    let file = load_set("commands-v1.toml");
    let live = setup(&file, false, false);
    let extra = setup(&file, true, false);
    let panes = setup(&file, true, true);
    let cases = file
        .get("case")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("no [[case]] entries"));
    let mut failures = Vec::new();
    for (idx, case) in cases.iter().enumerate() {
        if case
            .get("mac_only")
            .and_then(Value::as_bool)
            .unwrap_or(false)
            && !cfg!(target_os = "macos")
        {
            continue;
        }
        if case
            .get("windows_only")
            .and_then(Value::as_bool)
            .unwrap_or(false)
            && !cfg!(target_os = "windows")
        {
            continue;
        }
        if case
            .get("app_notes")
            .and_then(Value::as_bool)
            .unwrap_or(false)
            && cfg!(target_os = "linux")
        {
            continue;
        }
        let query = str_of(case, "query").unwrap_or_else(|| panic!("case without query"));
        // `is_linux_command` omits `system.show_desktop` and `system.toggle_hidden_files`.
        if cfg!(target_os = "linux") && matches!(query, "desk" | "hidden") {
            continue;
        }
        let block = if has_locale_override(case) {
            let custom = setup_with_locale(&file, case, idx);
            custom.search(query)
        } else if needs_settings_panes(case) {
            panes.search(query)
        } else if needs_extra_commands(case) {
            extra.search(query)
        } else {
            live.search(query)
        };
        if let Err(why) = check(case, &block.rows) {
            let top: Vec<&str> = block
                .rows
                .iter()
                .take(3)
                .map(|r| r.title.as_str())
                .collect();
            failures.push(format!("  {query:?}: {why}; first rows {top:?}"));
        }
    }
    assert!(
        failures.is_empty(),
        "{}/{} commands cases passed:\n{}",
        cases.len() - failures.len(),
        cases.len(),
        failures.join("\n")
    );
    assert!(cases.len() >= 12);
}
