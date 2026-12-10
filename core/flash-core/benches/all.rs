//! Combined Criterion bench runner for all `flash-core` benchmarks so `flash-core` links once
//! under fat-LTO instead of once per file.

#[path = "../../flash-search/benches/support/mod.rs"]
#[expect(dead_code, reason = "shared corpus helpers used across bench modules")]
mod support;

#[path = "../../flash-search/benches/support/typing.rs"]
#[expect(dead_code, reason = "shared typing helpers used by snippets bench")]
mod typing;

#[path = "../../flash-index/tests/support/mod.rs"]
#[expect(dead_code, reason = "shared file tree generator used by files bench")]
mod tree_support;

#[path = "core_support/mod.rs"]
mod core_support;

mod calc;
mod calc_history;
mod clipboard;
mod devtools;
mod files;
mod home;
mod keystroke;
mod menu_items;
mod open_windows;
mod plugins;
mod ranking;
mod result_block;
mod settings;
mod snippets;
mod sys;
mod text;
mod windows;

fn filters() -> Vec<String> {
    const VALUE_FLAGS: &[&str] = &[
        "--baseline",
        "--baseline-lenient",
        "--color",
        "--confidence-level",
        "--load-baseline",
        "--measurement-time",
        "--noise-threshold",
        "--output-format",
        "--plotting-backend",
        "--profile-time",
        "--sample-size",
        "--save-baseline",
        "--significance-level",
        "--warm-up-time",
        "-c",
        "-n",
        "-s",
    ];
    let mut out = Vec::new();
    let mut skip_next = false;
    for arg in std::env::args().skip(1) {
        if skip_next {
            skip_next = false;
            continue;
        }
        if VALUE_FLAGS.contains(&arg.as_str()) {
            skip_next = true;
            continue;
        }
        if arg.starts_with('-') {
            continue;
        }
        out.push(arg);
    }
    out
}

fn matches_filters(groups: &[&str], filters: &[String]) -> bool {
    if filters.is_empty() || filters.iter().any(|f| !f.contains('/')) {
        return true;
    }
    filters
        .iter()
        .any(|f| groups.iter().any(|group| f.contains(&format!("{group}/"))))
}

type Suite = (&'static [&'static str], fn());

fn main() {
    let active_filters = filters();
    let suites: &[Suite] = &[
        (&["result_block"], result_block::benches),
        (&["core"], keystroke::benches),
        (&["core"], ranking::benches),
        (&["settings"], settings::benches),
        (&["calc"], calc::benches),
        (&["clipboard"], clipboard::benches),
        (&["files"], files::benches),
        (&["snippets"], snippets::benches),
        (&["home"], home::benches),
        (&["plugins"], plugins::benches),
        (&["processes", "audio", "timers"], sys::benches),
        (&["text", "core"], text::benches),
        (&["windows"], windows::benches),
        (&["devtools"], devtools::benches),
        (&["open_windows"], open_windows::benches),
        (&["menu_items"], menu_items::benches),
        (&["calc_history"], calc_history::benches),
    ];
    for &(groups, run) in suites {
        if matches_filters(groups, &active_filters) {
            run();
        }
    }
    criterion::Criterion::default()
        .configure_from_args()
        .final_summary();
}
