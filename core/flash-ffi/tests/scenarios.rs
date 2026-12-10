//! The scenario tests: one test per area file, the name-list pin and the
//! negative loader fixtures. `FLASH_SCENARIO=<name>` plays one scenario only.
#![expect(
    clippy::many_single_char_names,
    clippy::struct_field_names,
    clippy::ref_option,
    clippy::match_same_arms,
    clippy::format_push_string,
    clippy::assigning_clones,
    clippy::needless_range_loop,
    reason = "scenario player deserialises JSON step fields directly"
)]

mod scenario_player;

use scenario_player::{AREAS, format, load_area, play_area, repo, spec_list::SPEC_LIST};

macro_rules! area {
    ($($name:ident => $area:literal),* $(,)?) => {
        $(#[test]
        fn $name() {
            play_area($area);
        })*
    };
}

area! {
    scenarios_apps => "apps",
    scenarios_home => "home",
    scenarios_actions => "actions",
    scenarios_ranking => "ranking",
    scenarios_calculator => "calculator",
    scenarios_commands => "commands",
    scenarios_shortcuts => "shortcuts",
    scenarios_clipboard => "clipboard",
    scenarios_snippets => "snippets",
    scenarios_files => "files",
    scenarios_settings => "settings",
    scenarios_persistence => "persistence",
    scenarios_concurrency => "concurrency",
    scenarios_shutdown => "shutdown",
    scenarios_cancellation => "cancellation",
    scenarios_misuse => "misuse",
    scenarios_faults => "faults",
    scenarios_fallbacks => "fallbacks",
    scenarios_plugins => "plugins",
    scenarios_scripts => "scripts",
    scenarios_processes => "processes",
    scenarios_audio => "audio",
    scenarios_timers => "timers",
    scenarios_text => "text",
    scenarios_windows => "windows",
    scenarios_root => "root",
    scenarios_devtools => "devtools",
    scenarios_open_windows => "open_windows",
    scenarios_keys => "keys",
    scenarios_menu_items => "menu_items",
    scenarios_links => "links",
    scenarios_lookups => "lookups",
    scenarios_projects => "projects",
    scenarios_account => "account",
    scenarios_contacts => "contacts",
    scenarios_reminders => "reminders",
    scenarios_app_notes => "app_notes",
    scenarios_emoji => "emoji",
    scenarios_small_wins => "small_wins",
    scenarios_notes => "notes",
    scenarios_pack16_a => "pack16_a",
}

#[test]
fn scenario_names_are_the_pinned_list() {
    let mut found = Vec::new();
    for area in AREAS {
        let file = load_area(area).unwrap();
        for s in &file.scenarios {
            let class = if format::is_rust_only(s) { "R" } else { "3L" };
            found.push((s.name.clone(), class.to_owned()));
        }
    }
    let mut names: Vec<&String> = found.iter().map(|(n, _)| n).collect();
    names.sort();
    let before = names.len();
    names.dedup();
    assert_eq!(
        names.len(),
        before,
        "scenario names are unique across files"
    );
    found.sort();
    let mut want: Vec<(String, String)> = SPEC_LIST
        .iter()
        .map(|(n, c)| ((*n).to_owned(), (*c).to_owned()))
        .collect();
    want.sort();
    let missing: Vec<_> = want.iter().filter(|w| !found.contains(w)).collect();
    let extra: Vec<_> = found.iter().filter(|f| !want.contains(f)).collect();
    assert!(
        missing.is_empty() && extra.is_empty(),
        "missing {missing:?}\nnot in the pinned list {extra:?}"
    );
    // The empty window added ten, the commands two, the shortcuts one, the missing-path
    // rescan one, the expand switch one, the row actions seven, file search five and the reveal
    // path and the row-action shortcut list three, the index roots three, and the fallback rows
    // nine with the home commands one, the installed plugins nine, the extended actions,
    // exclude, clip pins/filter and media/app/hidden-files commands ten, nested rescans one,
    // settings panes one, processes/audio/timers seven, text sixteen, windows five, calculator
    // units/bases/rem three, root controls four, devtools six, open windows three, keys one,
    // snippet templates six, menu items three, calculator dates/timezones three, links three,
    // lookups one, calculator history four, projects two, dark mode two, account six, contacts three,
    // reminders five, app_notes four, emoji three, small_wins four, notes three, and pack16_a four.
    assert_eq!(want.iter().filter(|(_, c)| c == "3L").count(), 317);
    assert_eq!(want.iter().filter(|(_, c)| c == "R").count(), 27);
}

#[test]
fn bad_fixtures_fail_the_load() {
    let dir = repo().join("tests/scenarios/fixtures");
    let mut seen = 0;
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if !name.starts_with("bad-") {
            continue;
        }
        seen += 1;
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(format::load(&text, &name).is_err(), "{name} loaded");
    }
    assert!(seen >= 4, "{seen} bad fixtures");
}
