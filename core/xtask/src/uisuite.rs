//! `cargo xtask ui-suite <tree>`: whether `just check` runs the Mac real-app suite (`mac-ui-test`).
//! Default `just check` relies on the headless `mac-test` suite (including real-Core in-process UI
//! flow tests) so normal checks never hijack the screen, keyboard or mouse. `FLASH_FORCE_UI=1`
//! (`just release-check` and release tags) forces the full real-app suite; `just mac-ui-os` runs
//! the lean OS-hook / latency / pixel subset on demand. Path classification and justfile item
//! tracking remain here so release tooling and tests stay pinned to the real-app suite's inputs.

use std::collections::BTreeMap;

/// The stamp file in the git directory, next to the gate's own `flash-check-pass`: the tree id of
/// the last green real-app run on this machine.
pub const STAMP: &str = "flash-check-ui-pass";

/// Folders the app, its build or the suite read. They are matched before the folders the suite
/// does not depend on, so the bridge header and its frozen copy count although the rest of
/// `core/flash-ffi` does not.
const UI_DIRS: &[&str] = &[
    // The app, its core wrapper with the module map, and the suite itself.
    "apps/mac/",
    // Tokens, generated code and icons: the app's copy, mac-app's icons and the look steps' reads.
    "design/",
    // The header the wrapper compiles against, and its frozen copy.
    "core/flash-ffi/include/",
    "core/flash-ffi/abi/",
    // The shared scenarios and fixtures, which the Mac packages' tests read; the suite reads none
    // of them today, but they describe the app's behaviour too closely to skip it on a change.
    "tests/scenarios/",
    // The deployment target of the library the app links and of the app itself.
    "core/.cargo/",
];

const UI_FILES: &[&str] = &[
    // mac-app copies this version's section into the bundle as its release notes.
    "CHANGELOG.md",
    // The app's version and the release profile of the library it links.
    "core/Cargo.toml",
    // The compiler of that library.
    "rust-toolchain.toml",
];

/// What the suite does not depend on: the core crates' sources and lock file, which their own
/// gates test, the Windows app, and the repository's prose, hooks and lint settings.
const NOT_UI_DIRS: &[&str] = &[
    "apps/windows/",
    "core/flash-core/",
    "core/flash-ffi/",
    "core/flash-index/",
    "core/flash-search/",
    "core/flash-store/",
    "core/flash-testkit/",
    "core/flash-types/",
    "core/xtask/",
    "core/.config/",
    "tests/budgets/",
    "tests/search/",
    ".github/",
    ".githooks/",
];

const NOT_UI_FILES: &[&str] = &[
    "core/Cargo.lock",
    "core/cbindgen.toml",
    "core/clippy.toml",
    ".editorconfig",
    ".gitattributes",
    ".gitignore",
    ".swift-format",
    "AGENTS.md",
    "ARCHITECTURE.md",
    "CODE_OF_CONDUCT.md",
    "CONTRIBUTING.md",
    "DEVELOPMENT.md",
    "LICENSE",
    "NOTICE",
    "README.md",
    "SECURITY.md",
    "cliff.toml",
    "deny.toml",
];

/// The recipes file, where only the items the suite's run reads count.
pub const JUSTFILE: &str = "justfile";

/// The justfile items a real-app run reads: the recipes that build and run it, the gate that
/// decides whether it runs, and the setting and variables they use. A test checks the list
/// against the justfile, so a variable a UI recipe starts to use cannot be left out.
const UI_JUSTFILE_ITEMS: &[&str] = &[
    "set shell",
    "cargo_target",
    "xcframework_dir",
    "xcframework_ffi_args",
    "mac_helpers_args",
    "mac_pkg",
    "mac_app",
    "mac_ui_steps",
    "mac_ui_os_steps",
    "xcframework",
    "mac-app",
    "_mac-sign",
    "mac-ui-os",
    "mac-ui-test",
    "_wait-for-quiet",
    "_gate",
];

/// What a changed path means for the suite.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathKind {
    /// The suite depends on it.
    Ui,
    /// The suite does not depend on it.
    NotUi,
    /// The justfile: it counts only when one of the suite's items changed.
    Justfile,
}

/// Classifies a repository-relative path with `/` separators.
pub fn classify(path: &str) -> PathKind {
    if path == JUSTFILE {
        return PathKind::Justfile;
    }
    if UI_FILES.contains(&path) || UI_DIRS.iter().any(|dir| path.starts_with(dir)) {
        return PathKind::Ui;
    }
    if NOT_UI_FILES.contains(&path) || NOT_UI_DIRS.iter().any(|dir| path.starts_with(dir)) {
        return PathKind::NotUi;
    }
    PathKind::Ui
}

/// The first change the suite depends on, as the words of the reason the gate prints. `justfile`
/// gives the old and new justfile text and is only asked when the justfile is among the changes.
pub fn first_change<S: AsRef<str>>(
    changed: &[S],
    justfile: impl FnOnce() -> (Option<String>, Option<String>),
) -> Option<String> {
    let mut justfile_changed = false;
    for path in changed {
        match classify(path.as_ref()) {
            PathKind::Ui => return Some(path.as_ref().to_owned()),
            PathKind::Justfile => justfile_changed = true,
            PathKind::NotUi => {}
        }
    }
    if !justfile_changed {
        return None;
    }
    let (old, new) = justfile();
    changed_ui_item(old.as_deref(), new.as_deref()).map(|item| format!("the justfile's {item}"))
}

/// The first of the suite's justfile items whose text differs between `old` and `new`. A justfile
/// that cannot be read counts as changed.
fn changed_ui_item(old: Option<&str>, new: Option<&str>) -> Option<String> {
    let (Some(old), Some(new)) = (old, new) else {
        return Some("whole text".to_owned());
    };
    let old = items(old);
    let new = items(new);
    UI_JUSTFILE_ITEMS
        .iter()
        .find(|name| old.get(**name) != new.get(**name))
        .map(|name| (*name).to_owned())
}

/// The text of every top-level justfile item by name: its attribute lines, its first line and its
/// indented body, without trailing blank lines. Comments above an item are left out, so rewording
/// one does not rerun the suite. Items that share a name (one recipe per OS) are joined.
fn items(text: &str) -> BTreeMap<String, String> {
    let mut found: BTreeMap<String, String> = BTreeMap::new();
    let mut attributes = String::new();
    let mut current: Option<(String, String)> = None;
    for line in text.lines() {
        let indented = line.starts_with([' ', '\t']);
        if indented || line.trim().is_empty() {
            if let Some((_, body)) = current.as_mut() {
                body.push_str(line);
                body.push('\n');
            }
            continue;
        }
        if let Some((name, body)) = current.take() {
            join(&mut found, name, &body);
        }
        if line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            attributes.push_str(line);
            attributes.push('\n');
            continue;
        }
        let mut body = std::mem::take(&mut attributes);
        body.push_str(line);
        body.push('\n');
        current = Some((item_name(line), body));
    }
    if let Some((name, body)) = current {
        join(&mut found, name, &body);
    }
    found
}

fn join(found: &mut BTreeMap<String, String>, name: String, body: &str) {
    let text = found.entry(name).or_default();
    if !text.is_empty() {
        text.push('\n');
    }
    text.push_str(body.trim_end());
}

/// The name of the item a top-level line starts: `set <setting>`, a variable, an alias, or a
/// recipe (without its `@`).
fn item_name(line: &str) -> String {
    let word_end = |text: &str| {
        text.find(|c: char| c.is_whitespace() || c == ':')
            .unwrap_or(text.len())
    };
    for keyword in ["set ", "alias ", "export ", "import ", "mod "] {
        if let Some(rest) = line.strip_prefix(keyword) {
            let rest = rest.trim_start();
            let name = &rest[..word_end(rest)];
            return if keyword == "export " {
                name.to_owned()
            } else {
                format!("{keyword}{name}")
            };
        }
    }
    let line = line.strip_prefix('@').unwrap_or(line);
    line[..word_end(line)].to_owned()
}

/// Why the suite runs or is skipped; `render` is the line the gate reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Run(String),
    Skip(String),
}

impl Verdict {
    pub fn render(&self) -> String {
        match self {
            Verdict::Run(reason) => format!("run {reason}"),
            Verdict::Skip(reason) => format!("skip {reason}"),
        }
    }
}

/// What the gate knows about the last green run.
pub enum LastRun<'a> {
    /// No stamp: the suite never passed on this machine, or its stamp was removed.
    None,
    /// The stamped tree, and the paths that differ from it to the tree being checked (or why git
    /// could not list them: the stamped tree may have been pruned).
    Stamped {
        tree: &'a str,
        changed: Result<Vec<String>, String>,
    },
}

/// The decision for `just check`: default runs skip the screen-hijacking real-app suite in favor
/// of headless `mac-test`; `FLASH_FORCE_UI=1` (`just release-check`) always runs it.
pub fn decide(forced: bool) -> Verdict {
    if forced {
        return Verdict::Run("because FLASH_FORCE_UI is set".to_owned());
    }
    Verdict::Skip(
        "default check runs headless mac-test; run 'just mac-ui-os' for OS smoke or 'just release-check' / FLASH_FORCE_UI=1 for the full real-app suite"
            .to_owned(),
    )
}

/// Change-based verdict (`cargo xtask ui-suite --changed <tree>`): whether any real-app dependency
/// changed since `last`.
pub fn decide_on_change(
    forced: bool,
    last: LastRun<'_>,
    justfile: impl FnOnce() -> (Option<String>, Option<String>),
) -> Verdict {
    if forced {
        return Verdict::Run("because FLASH_FORCE_UI is set".to_owned());
    }
    let LastRun::Stamped { tree, changed } = last else {
        return Verdict::Run("because no green run is recorded on this machine".to_owned());
    };
    let short = &tree[..tree.len().min(12)];
    match changed {
        Err(why) => Verdict::Run(format!(
            "because git cannot compare with the last green run's tree {short} ({why})"
        )),
        Ok(changed) => match first_change(&changed, justfile) {
            Some(what) => Verdict::Run(format!(
                "because {what} changed since the last green run (tree {short})"
            )),
            None => Verdict::Skip(format!(
                "no path it depends on changed since its last green run (tree {short})"
            )),
        },
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::{
        LastRun, PathKind, UI_JUSTFILE_ITEMS, Verdict, changed_ui_item, classify, decide,
        decide_on_change, first_change, item_name, items,
    };

    fn no_justfile() -> (Option<String>, Option<String>) {
        panic!("the justfile is only read when it changed")
    }

    #[test]
    fn the_mac_app_design_and_bridge_interface_count() {
        for path in [
            "apps/mac/Flash/Sources/FlashKit/Launcher/SearchSession.swift",
            "apps/mac/Flash/Tests/FlashUITests/RealAppScenarios.swift",
            "apps/mac/Flash/Bundle/Info.plist",
            "apps/mac/FlashCore/Sources/FlashCore/Core.swift",
            "apps/mac/FlashCore/module/module.modulemap",
            "design/tokens/size.tokens.json",
            "design/generated/FlashTokens.swift",
            "design/icon/svg/flash-glyph.svg",
            "core/flash-ffi/include/flash.h",
            "core/flash-ffi/abi/v1/exports.txt",
            "core/flash-ffi/abi/check.c",
            "tests/scenarios/files.json",
            "tests/scenarios/fixtures/apps-small.json",
            "core/.cargo/config.toml",
            "CHANGELOG.md",
            "core/Cargo.toml",
            "rust-toolchain.toml",
        ] {
            assert_eq!(classify(path), PathKind::Ui, "{path}");
        }
    }

    #[test]
    fn core_sources_windows_and_repository_files_do_not_count() {
        for path in [
            "core/flash-core/src/lib.rs",
            "core/flash-ffi/src/lib.rs",
            "core/flash-ffi/tests/scenarios.rs",
            "core/flash-ffi/Cargo.toml",
            "core/flash-index/src/walk.rs",
            "core/flash-search/src/matcher/mod.rs",
            "core/flash-store/src/lib.rs",
            "core/flash-testkit/src/lib.rs",
            "core/flash-types/src/lib.rs",
            "core/xtask/src/uisuite.rs",
            "core/.config/nextest.toml",
            "core/Cargo.lock",
            "core/cbindgen.toml",
            "core/clippy.toml",
            "apps/windows/Flash.App/LauncherWindow.xaml",
            "apps/windows/flash.slnx",
            "tests/budgets/budgets.toml",
            "tests/search/cases-v1.toml",
            ".github/dependabot.yml",
            ".githooks/pre-push",
            ".editorconfig",
            ".gitattributes",
            ".gitignore",
            ".swift-format",
            "ARCHITECTURE.md",
            "CONTRIBUTING.md",
            "DEVELOPMENT.md",
            "NOTICE",
            "README.md",
            "cliff.toml",
            "deny.toml",
        ] {
            assert_eq!(classify(path), PathKind::NotUi, "{path}");
        }
    }

    #[test]
    fn a_path_no_list_names_counts() {
        for path in [
            "core/flash-plugins/src/lib.rs",
            "core/flash-ffi-extra/src/lib.rs",
            "core/rustfmt.toml",
            "tests/players/run.json",
            "apps/linux/main.rs",
            "apps/mac",
            "GOVERNANCE.md",
            "Makefile",
        ] {
            assert_eq!(classify(path), PathKind::Ui, "{path}");
        }
    }

    #[test]
    fn the_justfile_is_its_own_kind() {
        assert_eq!(classify("justfile"), PathKind::Justfile);
        assert_eq!(classify("apps/mac/justfile"), PathKind::Ui);
    }

    #[test]
    fn the_first_counted_path_is_the_reason() {
        let changed = [
            "README.md",
            "core/flash-core/src/lib.rs",
            "design/tokens/color.tokens.json",
            "apps/mac/Flash/Package.swift",
        ];
        assert_eq!(
            first_change(&changed, no_justfile),
            Some("design/tokens/color.tokens.json".to_owned())
        );
        assert_eq!(
            first_change(
                &["core/flash-core/src/lib.rs", "DEVELOPMENT.md"],
                no_justfile
            ),
            None
        );
        assert_eq!(first_change::<&str>(&[], no_justfile), None);
    }

    const JUSTFILE: &str = "\
set shell := [\"bash\", \"-c\"]

# Where cargo puts its output.
cargo_target := `echo target`
mac_pkg := \"apps/mac/Flash\"

[working-directory: 'core']
lint:
    cargo clippy

# Builds the app.
mac-app: xcframework
    swift build {{mac_pkg}}

xcframework:
    cargo build --release

[macos]
_platform-gate: lint
    echo mac

[windows]
_platform-gate:
    echo windows

@quiet arg=\"x\":
    echo {{arg}}
";

    #[test]
    fn items_hold_attributes_and_bodies_but_not_comments() {
        let found = items(JUSTFILE);
        assert_eq!(
            found.keys().map(String::as_str).collect::<Vec<_>>(),
            [
                "_platform-gate",
                "cargo_target",
                "lint",
                "mac-app",
                "mac_pkg",
                "quiet",
                "set shell",
                "xcframework"
            ]
        );
        assert_eq!(
            found["lint"],
            "[working-directory: 'core']\nlint:\n    cargo clippy"
        );
        assert_eq!(
            found["mac-app"],
            "mac-app: xcframework\n    swift build {{mac_pkg}}"
        );
        assert_eq!(
            found["_platform-gate"],
            "[macos]\n_platform-gate: lint\n    echo mac\n[windows]\n_platform-gate:\n    echo windows"
        );
    }

    #[test]
    fn item_names_follow_the_first_line() {
        assert_eq!(item_name("set shell := [\"bash\"]"), "set shell");
        assert_eq!(item_name("export FLASH := \"1\""), "FLASH");
        assert_eq!(item_name("alias c := check"), "alias c");
        assert_eq!(item_name("mac_pkg := \"apps/mac/Flash\""), "mac_pkg");
        assert_eq!(item_name("mac-ui-test: mac-app"), "mac-ui-test");
        assert_eq!(item_name("_wait-for-quiet who:"), "_wait-for-quiet");
        assert_eq!(item_name("@quiet arg=\"x\":"), "quiet");
    }

    #[test]
    fn only_the_suites_items_make_a_justfile_change_count() {
        let edited = |from: &str, to: &str| {
            let new = JUSTFILE.replace(from, to);
            assert_ne!(new, JUSTFILE, "{from}");
            changed_ui_item(Some(JUSTFILE), Some(&new))
        };
        assert_eq!(edited("cargo clippy", "cargo clippy --all"), None);
        assert_eq!(edited("# Builds the app.", "# Builds Flash.app."), None);
        assert_eq!(edited("echo windows", "echo win"), None);
        assert_eq!(
            edited("swift build {{mac_pkg}}", "swift build -c release"),
            Some("mac-app".to_owned())
        );
        assert_eq!(
            edited("mac-app: xcframework", "[no-cd]\nmac-app: xcframework"),
            Some("mac-app".to_owned())
        );
        assert_eq!(
            edited("\"apps/mac/Flash\"", "\"apps/mac/App\""),
            Some("mac_pkg".to_owned())
        );
        assert_eq!(
            edited(
                "set shell := [\"bash\", \"-c\"]",
                "set shell := [\"zsh\", \"-c\"]"
            ),
            Some("set shell".to_owned())
        );
        assert_eq!(
            edited("xcframework:\n    cargo build --release\n", ""),
            Some("xcframework".to_owned())
        );
        assert_eq!(
            changed_ui_item(None, Some(JUSTFILE)),
            Some("whole text".to_owned())
        );
        assert_eq!(changed_ui_item(Some(JUSTFILE), Some(JUSTFILE)), None);
    }

    #[test]
    fn a_justfile_change_is_read_only_when_listed_and_named_in_the_reason() {
        let new = JUSTFILE.replace("swift build", "swift build -v");
        let reason = first_change(&["README.md", "justfile"], || {
            (Some(JUSTFILE.to_owned()), Some(new.clone()))
        });
        assert_eq!(reason, Some("the justfile's mac-app".to_owned()));
        let reason = first_change(&["justfile"], || {
            (
                Some(JUSTFILE.to_owned()),
                Some(JUSTFILE.replace("clippy", "fmt")),
            )
        });
        assert_eq!(reason, None);
    }

    /// The items a recipe reads: its dependencies, the variables it interpolates and the recipes
    /// its body runs through `just`.
    fn references(text: &str, known: &BTreeSet<String>) -> BTreeSet<String> {
        let mut found = BTreeSet::new();
        let header = text
            .lines()
            .find(|line| !line.starts_with('['))
            .unwrap_or_default();
        if let Some((_, deps)) = header.split_once(':') {
            found.extend(deps.split_whitespace().map(str::to_owned));
        }
        for piece in text.split("{{").skip(1) {
            let name: String = piece
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
                .collect();
            found.insert(name);
        }
        for line in text.lines() {
            let words: Vec<&str> = line.split_whitespace().collect();
            for pair in words.windows(2) {
                let caller = pair[0].trim_matches('"');
                if caller == "just" || caller.ends_with("{{justfile()}}") {
                    found.insert(pair[1].to_owned());
                }
            }
        }
        found.retain(|name| known.contains(name));
        found
    }

    #[test]
    fn ui_items_cover_what_the_suite_reads() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let text = std::fs::read_to_string(root.join("justfile")).unwrap();
        let all = items(&text);
        let known: BTreeSet<String> = all.keys().cloned().collect();
        let listed: BTreeSet<String> = UI_JUSTFILE_ITEMS.iter().map(|s| (*s).to_owned()).collect();
        let missing: Vec<&String> = listed.difference(&known).collect();
        assert!(missing.is_empty(), "not in the justfile: {missing:?}");

        let mut todo = vec![
            "mac-ui-test".to_owned(),
            "mac-ui-os".to_owned(),
            "mac-app".to_owned(),
        ];
        let mut reached = BTreeSet::new();
        while let Some(name) = todo.pop() {
            if !reached.insert(name.clone()) {
                continue;
            }
            todo.extend(references(&all[&name], &known));
        }
        let unlisted: Vec<&String> = reached.difference(&listed).collect();
        assert!(
            unlisted.is_empty(),
            "the suite reads these justfile items, add them to UI_JUSTFILE_ITEMS: {unlisted:?}"
        );
    }

    #[test]
    fn force_wins_over_any_stamp() {
        let last = LastRun::Stamped {
            tree: "abc",
            changed: Ok(Vec::new()),
        };
        assert_eq!(
            decide(true),
            Verdict::Run("because FLASH_FORCE_UI is set".to_owned())
        );
        assert_eq!(
            decide_on_change(true, last, no_justfile),
            Verdict::Run("because FLASH_FORCE_UI is set".to_owned())
        );
    }

    #[test]
    fn default_check_skips_real_app_suite_for_headless_mac_test() {
        let verdict = decide(false);
        assert!(
            matches!(verdict, Verdict::Skip(ref why) if why.contains("mac-test") && why.contains("mac-ui-os")),
            "{verdict:?}"
        );
    }

    #[test]
    fn no_stamp_or_an_unreadable_tree_runs_the_suite() {
        assert_eq!(
            decide_on_change(false, LastRun::None, no_justfile),
            Verdict::Run("because no green run is recorded on this machine".to_owned())
        );
        let last = LastRun::Stamped {
            tree: "0123456789abcdef0123",
            changed: Err("bad object".to_owned()),
        };
        assert_eq!(
            decide_on_change(false, last, no_justfile),
            Verdict::Run(
                "because git cannot compare with the last green run's tree 0123456789ab (bad object)"
                    .to_owned()
            )
        );
    }

    #[test]
    fn a_counted_change_runs_and_anything_else_skips() {
        let last = LastRun::Stamped {
            tree: "0123456789abcdef0123",
            changed: Ok(vec![
                "README.md".to_owned(),
                "apps/mac/Flash/Package.swift".to_owned(),
            ]),
        };
        assert_eq!(
            decide_on_change(false, last, no_justfile).render(),
            "run because apps/mac/Flash/Package.swift changed since the last green run (tree 0123456789ab)"
        );
        let last = LastRun::Stamped {
            tree: "0123456789abcdef0123",
            changed: Ok(vec!["core/flash-core/src/lib.rs".to_owned()]),
        };
        assert_eq!(
            decide_on_change(false, last, no_justfile).render(),
            "skip no path it depends on changed since its last green run (tree 0123456789ab)"
        );
    }
}
