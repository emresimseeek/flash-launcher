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

pub fn load_area(area: &str) -> Result<format::File, String> {
    let path = repo().join("tests/scenarios").join(format!("{area}.json"));
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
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
        let mut p = player::Player::new(scenario, &repo);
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
