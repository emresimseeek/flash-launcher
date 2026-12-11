use std::path::PathBuf;

use super::{
    Paths, budgets, check_tokens, clear_estimates, estimates_dir, freeze, freeze_update,
    misses_path, non_blank_lines, read_median_ns, record_gate, retry_misses, run_budgets,
    stale_report, sweep, tokens,
};

fn target(name: &str) -> PathBuf {
    flash_testkit::held("xtask", name)
}

fn write_estimate(target: &std::path::Path, id: &str, median: f64) {
    let dir = estimates_dir(target, id);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("estimates.json"),
        format!("{{\"median\":{{\"point_estimate\":{median}}}}}"),
    )
    .unwrap();
}

fn token_root(name: &str) -> Paths {
    let root = target(name);
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../design/tokens");
    let dest = root.join("design/tokens");
    std::fs::create_dir_all(&dest).unwrap();
    for entry in std::fs::read_dir(&source).unwrap() {
        let entry = entry.unwrap();
        std::fs::copy(entry.path(), dest.join(entry.file_name())).unwrap();
    }
    let tokens = tokens::load(&dest).unwrap();
    for (path, text) in tokens::render(&tokens) {
        let file = root.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }
    Paths {
        core: root.join("core"),
        target: root.join("target"),
        root,
    }
}

#[test]
fn the_token_check_passes_fresh_files() {
    check_tokens(&token_root("tokens-fresh")).unwrap();
}

// A Windows checkout with core.autocrlf holds the same blob with CRLF line ends.
#[test]
fn the_token_check_passes_crlf_files() {
    let paths = token_root("tokens-crlf");
    let first = paths.root.join(tokens::OUTPUTS[0]);
    let text = std::fs::read_to_string(&first).unwrap();
    std::fs::write(&first, text.replace('\n', "\r\n")).unwrap();
    check_tokens(&paths).unwrap();
}

#[test]
fn the_token_check_fails_an_edited_file() {
    let paths = token_root("tokens-edited");
    let first = paths.root.join(tokens::OUTPUTS[0]);
    let text = std::fs::read_to_string(&first).unwrap();
    std::fs::write(&first, format!("{text}// edited by hand\n")).unwrap();
    let err = check_tokens(&paths).unwrap_err().to_string();
    assert!(err.contains(tokens::OUTPUTS[0]), "{err}");
}

#[test]
fn a_stale_or_missing_mac_app_copy_fails_the_token_check() {
    let paths = token_root("tokens-mac-copy");
    let copy = paths.root.join(tokens::MAC_APP_COPY);
    let generated = std::fs::read_to_string(paths.root.join(tokens::OUTPUTS[0])).unwrap();
    assert_eq!(std::fs::read_to_string(&copy).unwrap(), generated);

    let stale = generated.replace("0xFF6363", "0xFF6362");
    assert_ne!(
        stale, generated,
        "token fixture must contain dark accent hex"
    );
    std::fs::write(&copy, stale).unwrap();
    let err = check_tokens(&paths).unwrap_err().to_string();
    assert!(err.contains(tokens::MAC_APP_COPY), "{err}");

    std::fs::remove_file(&copy).unwrap();
    let err = check_tokens(&paths).unwrap_err().to_string();
    assert!(err.contains(tokens::MAC_APP_COPY), "{err}");
}

/// A scratch target with estimates for `g/missed` and `g/kept` and a misses file naming the
/// first.
fn target_with_a_miss(name: &str) -> PathBuf {
    let target = target(name);
    write_estimate(&target, "g/missed", 500.0);
    write_estimate(&target, "g/kept", 50.0);
    std::fs::write(
        misses_path(&target),
        budgets::render_misses(&["g/missed".to_owned()]),
    )
    .unwrap();
    target
}

#[test]
fn a_retry_deletes_only_the_missed_estimates() {
    let target = target_with_a_miss("retry-deletes");
    retry_misses(&target).unwrap();
    assert_eq!(read_median_ns(&target, "g/missed").unwrap(), None);
    assert_eq!(read_median_ns(&target, "g/kept").unwrap(), Some(50.0));
}

#[test]
fn a_retry_prints_the_filter_of_the_missed_ids() {
    let target = target_with_a_miss("retry-filter");
    assert_eq!(
        retry_misses(&target).unwrap(),
        budgets::retry_filter(&["g/missed".to_owned()])
    );
}

/// A scratch repository budgeting `g/a` and `g/b` at 100 ns each, its target holding estimates
/// of 500 ns and 50 ns: `g/a` is over its budget.
fn budgets_with_one_over(name: &str) -> Paths {
    let target = target(name);
    let root = target.join("repo");
    std::fs::create_dir_all(root.join("tests/budgets")).unwrap();
    std::fs::write(
        root.join("tests/budgets/budgets.toml"),
        "[[budget]]\nid = \"g/a\"\nmax_median_ns = 100\n\n[[budget]]\nid = \"g/b\"\nmax_median_ns = 100\n",
    )
    .unwrap();
    write_estimate(&target, "g/a", 500.0);
    write_estimate(&target, "g/b", 50.0);
    Paths {
        core: root.join("core"),
        root,
        target,
    }
}

#[test]
fn a_failed_check_names_the_id_over_its_budget() {
    let paths = budgets_with_one_over("over-budget");
    assert_eq!(
        run_budgets(&paths, false).unwrap_err().to_string(),
        "budget gate failed:\ng/a: median 500 ns is over the budget 100 ns"
    );
}

#[test]
fn a_failed_check_writes_the_misses_file() {
    let paths = budgets_with_one_over("misses-file");
    assert!(run_budgets(&paths, false).is_err());
    let misses = std::fs::read_to_string(misses_path(&paths.target)).unwrap();
    assert_eq!(non_blank_lines(&misses), vec!["g/a".to_owned()]);
}

#[test]
fn a_clean_check_removes_the_misses_file() {
    let paths = budgets_with_one_over("misses-removed");
    assert!(run_budgets(&paths, false).is_err());
    write_estimate(&paths.target, "g/a", 60.0);
    run_budgets(&paths, false).unwrap();
    assert!(
        !misses_path(&paths.target).exists(),
        "a clean check leaves no stale list"
    );
}

fn kept_and_renamed() -> Vec<budgets::Budget> {
    budgets::parse_budgets(
        "[[budget]]\nid = \"g/kept\"\nmax_median_ns = 100\n\n[[budget]]\nid = \"g/renamed\"\nmax_median_ns = 100\n",
        "macos",
    )
    .unwrap()
}

#[test]
fn an_estimate_from_an_earlier_run_does_not_count() {
    let target = target("stale");
    let budgets = kept_and_renamed();
    write_estimate(&target, "g/kept", 50.0);
    write_estimate(&target, "g/renamed", 50.0);
    assert_eq!(read_median_ns(&target, "g/renamed").unwrap(), Some(50.0));

    clear_estimates(&target, &budgets).unwrap();
    // The bench run that follows only produces `g/kept`; `g/renamed` stopped running.
    write_estimate(&target, "g/kept", 60.0);

    assert_eq!(read_median_ns(&target, "g/kept").unwrap(), Some(60.0));
    assert_eq!(read_median_ns(&target, "g/renamed").unwrap(), None);
}

#[test]
fn clearing_with_nothing_left_to_clear_succeeds() {
    let target = target("clear-twice");
    let budgets = kept_and_renamed();
    clear_estimates(&target, &budgets).unwrap();
    clear_estimates(&target, &budgets).unwrap();
    assert_eq!(read_median_ns(&target, "g/kept").unwrap(), None);
}

const HEADER: &str = "FlashStatus flash_search(const struct FlashCore *core);\n";
const BINDINGS: &str =
    "        internal static extern FlashStatus flash_search(FlashCore* core);\n";

// `freeze --update` reads the frozen C# declarations the way `freeze --check` does, so a blank
// line in exports.txt is no removed declaration for either.
#[test]
fn update_and_check_both_skip_a_blank_line_in_the_frozen_exports() {
    let root = target("freeze-blank-line");
    let paths = Paths {
        core: root.join("core"),
        target: root.join("target"),
        root,
    };
    let exports = format!("\n{}", freeze::exports_text(BINDINGS));
    std::fs::create_dir_all(paths.header().parent().unwrap()).unwrap();
    std::fs::create_dir_all(paths.bindings().parent().unwrap()).unwrap();
    std::fs::create_dir_all(paths.abi()).unwrap();
    std::fs::write(paths.header(), HEADER).unwrap();
    std::fs::write(paths.bindings(), BINDINGS).unwrap();
    std::fs::write(paths.abi().join("flash.h"), HEADER).unwrap();
    std::fs::write(paths.abi().join("exports.txt"), &exports).unwrap();
    assert_eq!(
        freeze::check(&freeze::Snapshot {
            frozen_header: HEADER,
            frozen_exports: &exports,
            header: HEADER,
            bindings: BINDINGS,
            anchor: None,
        }),
        freeze::Verdict::Clean {
            anchor: freeze::AnchorState::NoneOnMain
        }
    );
    freeze_update(&paths).unwrap();
}

#[test]
fn non_blank_lines_trims_and_skips_empty_lines() {
    assert_eq!(non_blank_lines("a\n\n  b \n\t\n"), vec!["a", "b"]);
}

// `gen --check` compares the header and the C# bindings this way too.
#[test]
fn a_committed_file_with_crlf_line_ends_is_not_stale() {
    let file = target("stale-crlf").join("flash.h");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "int a;\r\nint b;\r\n").unwrap();
    assert_eq!(stale_report(&file, b"int a;\nint b;\n"), None);
}

#[test]
fn a_committed_file_that_differs_is_stale_with_its_first_difference() {
    let file = target("stale-edit").join("flash.h");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "int a;\nint c;\n").unwrap();
    assert_eq!(
        stale_report(&file, b"int a;\nint b;\n").as_deref(),
        Some(
            "committed: 2 lines, generated: 2 lines; first difference at line 2:\n  committed: int c;\n  generated: int b;"
        )
    );
}

#[test]
fn an_unfinished_message_stream_writes_no_record() {
    let target = target("sweep-record");
    let unit = serde_json::json!({
        "reason": "compiler-artifact",
        "filenames": [target.join("debug/build/flash-core/aa11/out/x.rmeta").display().to_string()],
        "fresh": true,
    })
    .to_string();

    assert!(record_gate(&target, "1", &unit).is_err());
    assert!(!target.join(sweep::RECORD).exists());

    record_gate(
        &target,
        "1",
        &format!("{unit}\n{{\"reason\":\"flash-sweep-complete\"}}"),
    )
    .unwrap();
    assert!(target.join(sweep::RECORD).exists());
}
