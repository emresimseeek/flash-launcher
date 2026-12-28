//! The Rust scenario player: plays `tests/scenarios/*.json` through the
//! `extern "C"` exports exactly as an app does.

pub mod bridge;
pub mod builders;
pub mod faults;
pub mod format;
pub mod player;
pub mod plugins;
pub mod raw;
pub mod recorder;
pub mod spec_list;

use std::path::{Path, PathBuf};

/// The repository root, from this crate's manifest.
pub fn repo() -> PathBuf {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    manifest
        .parent()
        .and_then(Path::parent)
        .map_or_else(|| manifest.to_path_buf(), Path::to_path_buf)
}

/// The area files.
pub const AREAS: [&str; 41] = [
    "apps",
    "home",
    "actions",
    "ranking",
    "calculator",
    "commands",
    "shortcuts",
    "clipboard",
    "snippets",
    "files",
    "settings",
    "persistence",
    "concurrency",
    "shutdown",
    "cancellation",
    "misuse",
    "faults",
    "fallbacks",
    "plugins",
    "scripts",
    "processes",
    "audio",
    "timers",
    "text",
    "windows",
    "root",
    "devtools",
    "open_windows",
    "keys",
    "menu_items",
    "links",
    "lookups",
    "projects",
    "account",
    "contacts",
    "reminders",
    "app_notes",
    "emoji",
    "small_wins",
    "notes",
    "pack16_a",
];

/// `clipboard.ignored_apps` as the scenario files spell its default.
const MAC_IGNORED_APPS: &str = r#"[\"com.apple.Passwords\", \"com.apple.keychainaccess\"]"#;
const LINUX_IGNORED_APPS: &str =
    r#"[\"org.keepassxc.KeePassXC\", \"Bitwarden\", \"com.bitwarden.desktop\", \"1Password\"]"#;

pub fn load_area(area: &str) -> Result<format::File, String> {
    let path = repo().join("tests/scenarios").join(format!("{area}.json"));
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    // The default follows the password managers of the system; the shared file holds the macOS one.
    let text = if cfg!(target_os = "linux") {
        text.replace(MAC_IGNORED_APPS, LINUX_IGNORED_APPS)
    } else {
        text
    };
    let file = format::load(&text, &format!("{area}.json"))?;
    if file.area != area {
        return Err(format!("{area}.json says area {:?}", file.area));
    }
    Ok(file)
}

/// Plays every scenario of `area` (or only `FLASH_SCENARIO`) and fails with every failing name.
pub fn play_area(area: &str) {
    let file = load_area(area).unwrap_or_else(|e| panic!("{e}"));
    let only = std::env::var("FLASH_SCENARIO").ok();
    let repo = repo();
    let mut failures = Vec::new();
    let mut played = 0;
    for scenario in &file.scenarios {
        if only.as_deref().is_some_and(|o| o != scenario.name) {
            continue;
        }
        played += 1;
        let started = std::time::Instant::now();
        // Keep per-OS Linux expectations here without altering the shared JSON schema parsed
        // strictly by Swift and C#.
        let linux_override: Option<format::Scenario> = if cfg!(target_os = "linux") {
            linux_scenario_override(&scenario.name).map(|json| {
                serde_json::from_str(json)
                    .unwrap_or_else(|e| panic!("linux {} override: {e}", scenario.name))
            })
        } else {
            None
        };
        let active = linux_override.as_ref().unwrap_or(scenario);
        let mut p = player::Player::new(active, &repo);
        let result = p.play();
        drop(p);
        eprintln!(
            "{}{} {:?} {}",
            scenario.name,
            if scenario.review { " (review)" } else { "" },
            started.elapsed(),
            if result.is_ok() { "ok" } else { "FAILED" }
        );
        if let Err(e) = result {
            failures.push(format!("{}: {e}", scenario.name));
        }
    }
    assert!(
        only.is_some() || played == file.scenarios.len(),
        "not every scenario of {area} was played"
    );
    assert!(
        failures.is_empty(),
        "{} of {played} scenarios failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

fn linux_scenario_override(name: &str) -> Option<&'static str> {
    match name {
        "commands.settings_panes" => Some(
            r#"{"name":"commands.settings_panes","doc":"Linux has no settings panes yet.","review":true,"steps":[{"op":"start","settings_panes":true},{"op":"search","text":"bluet","blocks":1,"expect":{"absent_kinds":["settings_pane"]}}]}"#,
        ),
        "commands.new_rows_need_their_flags" => Some(
            r#"{"name":"commands.new_rows_need_their_flags","doc":"Media, app and hidden-files system commands stay absent unless their opt-in config flags are set; Linux omits show_desktop, unhide_all_apps and toggle_hidden_files.","review":true,"steps":[{"op":"start"},{"op":"search","text":"volume up","blocks":1,"expect":{"absent_kinds":["command"]}},{"op":"search","text":"show desktop","blocks":1,"expect":{"absent_kinds":["command"]}},{"op":"search","text":"toggle hidden files","blocks":1,"expect":{"absent_kinds":["command"]}},{"op":"free"},{"op":"start","media_commands":true,"app_commands":true,"hidden_files_command":true},{"op":"command_list","expect":{"count":22}},{"op":"search","text":"volume up","blocks":1,"expect":{"rows":[{"kind":"command","plugin":5}]}},{"op":"search","text":"show desktop","blocks":1,"expect":{"absent_kinds":["command"]}},{"op":"search","text":"toggle hidden files","blocks":1,"expect":{"absent_kinds":["command"]}}]}"#,
        ),
        "actions.app_row_lists_app_actions" => Some(
            r#"{"name":"actions.app_row_lists_app_actions","doc":"Linux omits HideApp, ShowInfo and UninstallApp from app row actions.","review":true,"steps":[{"op":"start","app_actions":true},{"op":"apps_sync","fixture":"apps-small"},{"op":"search","text":"safari","blocks":1},{"op":"row_actions","title":"Safari","expect":{"actions":[[1,0,1,0,0],[1,1,1,1,0],[15,0,81,10,4],[18,0,82,1,4],[16,0,81,14,6],[2,0,80,3,0],[7,0,0,0,0],[8,0,0,0,0],[10,0,67,3,0],[20,0,0,0,0],[19,0,67,5,0]]}}]}"#,
        ),
        "actions.app_without_file_lists_no_path_entries" => Some(
            r#"{"name":"actions.app_without_file_lists_no_path_entries","doc":"Linux omits HideApp from app row actions even without a reveal_path.","review":true,"steps":[{"op":"start","app_actions":true},{"op":"apps_sync","apps":[{"stable_id":"com.example.Packaged","name":"Packaged Tool","launch":"com.example.Packaged","reveal_path":""}]},{"op":"search","text":"packaged tool","blocks":1},{"op":"row_actions","title":"Packaged Tool","expect":{"actions":[[1,0,1,0,0],[15,0,81,10,4],[18,0,82,1,4],[16,0,81,14,6],[2,0,80,3,0],[7,0,0,0,0],[8,0,0,0,0],[10,0,67,3,0],[20,0,0,0,0]]}}]}"#,
        ),
        "actions.file_row_lists_file_actions" => Some(
            r#"{"name":"actions.file_row_lists_file_actions","doc":"Linux omits Share from extended file actions while keeping Open in Terminal for folders.","review":true,"tree":{"files":["notes.txt","docs/inner.txt"]},"steps":[{"op":"start","file_actions":true},{"op":"index_scan"},{"op":"wait_event","kind":"index_progress","match":{"state":"ready"}},{"op":"search","text":"notes.txt","scope":"files","blocks":1},{"op":"row_actions","title":"notes.txt","expect":{"actions":[[1,0,1,0,0],[1,1,1,1,0],[24,0,79,5,0],[13,0,89,1,0],[14,0,67,3,0],[27,0,68,1,0],[25,0,0,0,0],[29,0,0,0,0]]}},{"op":"search","text":"docs","scope":"files","blocks":1},{"op":"row_actions","title":"docs","expect":{"actions":[[1,0,1,0,0],[1,1,1,1,0],[24,0,79,5,0],[13,0,89,1,0],[14,0,67,3,0],[26,0,0,0,0],[27,0,68,1,0],[25,0,0,0,0],[29,0,0,0,0]]}}]}"#,
        ),
        "open_windows.minimized_lists_no_minimize" => Some(
            r#"{"name":"open_windows.minimized_lists_no_minimize","doc":"Linux omits Minimize and Hide App and lists Enter Full Screen, Maximize and Close.","review":true,"steps":[{"op":"start","open_windows":true},{"op":"open_windows_set","records":[["w1","Draft","TextEdit","com.apple.TextEdit",125]]},{"op":"search","scope":"open_windows","text":"","blocks":1},{"op":"row_actions","title":"Draft","expect":{"actions":[[1,0,1,0,0],[36,0,70,9,0],[37,0,77,3,0],[38,0,87,3,0]]}}]}"#,
        ),
        _ => None,
    }
}

/// Decodes a hex string.
pub fn hex(s: &str) -> Result<Vec<u8>, String> {
    if !s.len().is_multiple_of(2) {
        return Err(format!("odd hex {s:?}"));
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).map_err(|e| format!("hex {s:?}: {e}")))
        .collect()
}
