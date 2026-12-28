//! Developer tasks for flash: the checks and generators that `just fast` and `just check` run
//! around the cargo build (generated bindings and their frozen copy, the export names, the design
//! tokens, the Mac app's UI values, the plugin protocol schemas and TypeScript types, pointers
//! into the planning folder, the release dependencies, the budget gate, the scope of `just fast`,
//! whether `just check` runs the real-app suite, and the build-output sweep). `TaskError::Usage`
//! lists the tasks. Run from `core/`, where the alias lives.
#![forbid(unsafe_code)]

mod affected;
mod budgets;
mod docrefs;
mod docs;
mod freeze;
mod gate_scope;
mod generate;
mod guards;
mod names;
mod places;
mod protocol;
mod release_deps;
mod sweep;
mod tokens;
mod uisuite;
mod uivalues;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use thiserror::Error;

#[derive(Debug, Error)]
enum TaskError {
    #[error(
        "usage: cargo xtask gen [--check header|bindings] | cargo xtask names | cargo xtask freeze --check|--update | cargo xtask budgets [--clear|--rebaseline|--retry] | cargo xtask affected [--mac|--windows|--linux|--sdk] | cargo xtask gate-scope | cargo xtask docrefs [--changed] | cargo xtask tokens [--check] | cargo xtask ui-values | cargo xtask guards | cargo xtask protocol [--check] | cargo xtask places [--check] | cargo xtask release-deps | cargo xtask ui-suite [--pass] <tree> | cargo xtask sweep [--after-check <start>]"
    )]
    Usage,
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("{0}")]
    Generator(String),
    #[error("{0}")]
    Config(String),
    #[error("{0}")]
    CheckFailed(String),
    #[error("git {args}: {message}")]
    Git { args: String, message: String },
}

fn read(path: &Path) -> Result<String, TaskError> {
    std::fs::read_to_string(path).map_err(|source| TaskError::Io {
        path: path.to_owned(),
        source,
    })
}

fn write(path: &Path, bytes: &[u8]) -> Result<(), TaskError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|source| TaskError::Io {
            path: parent.to_owned(),
            source,
        })?;
    }
    std::fs::write(path, bytes).map_err(|source| TaskError::Io {
        path: path.to_owned(),
        source,
    })
}

/// Removes `path` with `remove`; a path that is already gone counts as removed.
fn remove_if_present(
    path: &Path,
    remove: impl Fn(&Path) -> std::io::Result<()>,
) -> Result<(), TaskError> {
    match remove(path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(source) => Err(TaskError::Io {
            path: path.to_owned(),
            source,
        }),
    }
}

/// Every file under `dir` whose extension is `extension`, recursively, sorted so output is stable.
fn files_with_extension(dir: &Path, extension: &str) -> Result<Vec<PathBuf>, TaskError> {
    let mut files = Vec::new();
    let mut stack = vec![dir.to_owned()];
    while let Some(next) = stack.pop() {
        let entries = std::fs::read_dir(&next).map_err(|source| TaskError::Io {
            path: next.clone(),
            source,
        })?;
        for entry in entries {
            let path = entry
                .map_err(|source| TaskError::Io {
                    path: next.clone(),
                    source,
                })?
                .path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == extension) {
                files.push(path);
            }
        }
    }
    files.sort();
    Ok(files)
}

/// The trimmed lines of `text` that hold anything: the one reading of the line lists xtask writes
/// (the budget misses, the frozen C# declarations).
fn non_blank_lines(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}

/// The frozen bridge copy, relative to the repository root: the files `just freeze` writes and
/// the folder git is asked about on `main`.
const ABI_DIR: &str = "core/flash-ffi/abi/v1";

/// Repository locations, resolved from this crate's manifest so the cwd does not matter.
struct Paths {
    root: PathBuf,
    core: PathBuf,
    target: PathBuf,
}

impl Paths {
    fn new() -> Paths {
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
        let core = manifest
            .parent()
            .map_or_else(|| manifest.join(".."), Path::to_path_buf);
        let root = core
            .parent()
            .map_or_else(|| core.join(".."), Path::to_path_buf);
        // Same rule as cargo: an explicit CARGO_TARGET_DIR wins over core/target.
        let target =
            std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| core.join("target"), PathBuf::from);
        Paths { root, core, target }
    }
    fn ffi_crate(&self) -> PathBuf {
        self.core.join("flash-ffi")
    }
    fn header(&self) -> PathBuf {
        self.ffi_crate().join("include").join("flash.h")
    }
    fn bindings(&self) -> PathBuf {
        self.root
            .join("apps/windows/Flash.Core/Native/NativeMethods.g.cs")
    }
    fn abi(&self) -> PathBuf {
        self.root.join(ABI_DIR)
    }
    fn budgets(&self) -> PathBuf {
        self.root.join("tests/budgets/budgets.toml")
    }
    fn baseline(&self) -> PathBuf {
        self.root.join("tests/budgets/baseline.local.toml")
    }
    fn tokens(&self) -> PathBuf {
        self.root.join("design/tokens")
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match run(&Paths::new(), &args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("xtask: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run(paths: &Paths, args: &[&str]) -> Result<(), TaskError> {
    match args {
        ["gen"] => write_generated(paths),
        ["places"] => places::run(&paths.root, false),
        ["places", "--check"] => places::run(&paths.root, true),
        ["gen", "--check", "header"] => check_generated(&paths.header(), &generate::header(paths)?),
        ["gen", "--check", "bindings"] => {
            check_generated(&paths.bindings(), &generate::bindings(paths)?)
        }
        ["names"] => check_names(paths),
        ["protocol"] => write_protocol(paths),
        ["protocol", "--check"] => check_protocol(paths),
        ["tokens"] => write_tokens(paths),
        ["tokens", "--check"] => check_tokens(paths),
        ["ui-values"] => check_ui_values(paths),
        ["guards"] => check_guards(paths),
        ["release-deps"] => check_release_deps(paths),
        ["ui-suite", "--pass", tree] => stamp_ui_suite(paths, tree),
        ["ui-suite", "--changed", tree] => print_ui_suite_changed(paths, tree),
        ["ui-suite", _tree] => {
            print_ui_suite();
            Ok(())
        }
        ["sweep"] => run_sweep(paths, None),
        ["sweep", "--after-check", start] => run_sweep(paths, Some(start)),
        ["freeze", "--check"] => freeze_check(paths),
        ["freeze", "--update"] => freeze_update(paths),
        ["affected"] => print_affected(paths, None),
        ["affected", "--mac"] => print_affected(paths, Some(App::Mac)),
        ["affected", "--windows"] => print_affected(paths, Some(App::Windows)),
        ["affected", "--linux"] => print_affected(paths, Some(App::Linux)),
        ["affected", "--sdk"] => print_affected(paths, Some(App::Sdk)),
        ["gate-scope"] => {
            gate_scope::print_gate_scope(paths);
            Ok(())
        }
        ["docrefs"] => check_docrefs(paths, false),
        ["docrefs", "--changed"] => check_docrefs(paths, true),
        ["budgets"] => run_budgets(paths, false),
        ["budgets", "--rebaseline"] => run_budgets(paths, true),
        ["budgets", "--retry"] => print_retry(paths),
        ["budgets", "--clear"] => clear_budget_estimates(paths),
        _ => Err(TaskError::Usage),
    }
}

/// `gen`: writes the header and the C# bindings.
fn write_generated(paths: &Paths) -> Result<(), TaskError> {
    write(&paths.header(), &generate::header(paths)?)?;
    write(&paths.bindings(), &generate::bindings(paths)?)?;
    println!(
        "wrote {} and {}",
        paths.header().display(),
        paths.bindings().display()
    );
    Ok(())
}

/// Which app's test scope `affected` prints instead of the Rust crates.
#[derive(Clone, Copy)]
enum App {
    Mac,
    Windows,
    Linux,
    Sdk,
}

/// Prints the scope line `just fast` reads; the reason for a whole-workspace run goes to stderr so
/// the person waiting on the loop sees why it is not narrower.
fn print_affected(paths: &Paths, app: Option<App>) -> Result<(), TaskError> {
    let members = workspace_members(paths)?;
    let changed = changed_paths(paths)?;
    let changed: Vec<&str> = changed.iter().map(String::as_str).collect();
    // Plain `affected` keeps mapping `apps/` to "no Rust run"; these are the app sides.
    match app {
        Some(App::Mac) => {
            println!("{}", affected::mac_scope(&changed).render());
            return Ok(());
        }
        Some(App::Windows) => {
            println!("{}", affected::windows_scope(&changed).render());
            return Ok(());
        }
        Some(App::Linux) => {
            println!("{}", affected::linux_scope(&changed).render());
            return Ok(());
        }
        Some(App::Sdk) => {
            println!(
                "{}",
                if affected::sdk_scope(&changed) {
                    "sdk"
                } else {
                    "none"
                }
            );
            return Ok(());
        }
        None => {}
    }
    let scope = affected::scope(&changed, &members);
    if let affected::Scope::Workspace(path) = &scope {
        eprintln!("xtask affected: {path} can reach every crate, so the whole workspace runs");
    }
    println!("{}", scope.render());
    Ok(())
}

/// The uncommitted and untracked paths, the same set `affected` reads.
fn changed_paths(paths: &Paths) -> Result<Vec<String>, TaskError> {
    // Renames are split into a delete and an add, so a file moved between crates marks both.
    let tracked = git(
        &paths.root,
        &["diff", "--name-only", "--no-renames", "-z", "HEAD"],
    )?;
    let untracked = git(
        &paths.root,
        &[
            "ls-files",
            "--others",
            "--exclude-standard",
            "--full-name",
            "-z",
        ],
    )?;
    Ok(affected::split_nul(&tracked)
        .chain(affected::split_nul(&untracked))
        .map(str::to_owned)
        .collect())
}

/// Scans every tracked and new file, or with `is_only_changed` only the edited and new ones
/// (`just fast`). A deleted path has nothing to scan, and a file that is not UTF-8 (an image) holds
/// no comment.
fn check_docrefs(paths: &Paths, is_only_changed: bool) -> Result<(), TaskError> {
    let files = if is_only_changed {
        changed_paths(paths)?
    } else {
        // New files count too: the gate runs before the commit that adds them.
        affected::split_nul(&git(
            &paths.root,
            &[
                "ls-files",
                "--cached",
                "--others",
                "--exclude-standard",
                "-z",
            ],
        )?)
        .map(str::to_owned)
        .collect()
    };
    let mut problems = Vec::new();
    let mut scanned = 0usize;
    for file in &files {
        let Ok(text) = std::fs::read_to_string(paths.root.join(file)) else {
            continue;
        };
        scanned += 1;
        for finding in docrefs::scan(file, &text) {
            problems.push(format!("{file}:{}: {}", finding.line, finding.what));
        }
    }
    if problems.is_empty() {
        println!("docrefs: {scanned} files, no pointer into the planning folder");
        return Ok(());
    }
    Err(TaskError::CheckFailed(format!(
        "{}\ndocrefs: {} into the planning folder, which is not in git; state the reason in the line itself",
        problems.join("\n"),
        if problems.len() == 1 {
            "1 line points".to_owned()
        } else {
            format!("{} lines point", problems.len())
        }
    )))
}

/// The Mac app's sources against its UI-value rules; the whole folder every time, since it takes
/// milliseconds.
/// `guards`: enforces `#![forbid(unsafe_code)]` outside the allowlist and the 1,000-line source cap.
fn check_guards(paths: &Paths) -> Result<(), TaskError> {
    let summary = guards::check(&paths.root)?;
    println!(
        "guards ok: {} crates, {} non-test source files (max {} lines)",
        summary.crates_checked,
        summary.files_checked,
        guards::MAX_SOURCE_LINES
    );
    Ok(())
}

fn check_ui_values(paths: &Paths) -> Result<(), TaskError> {
    let names = uivalues::swift_files(&paths.root, &paths.root.join(uivalues::SOURCES))?;
    let mut files = Vec::with_capacity(names.len());
    for name in names {
        let text = read(&paths.root.join(&name))?;
        files.push((name, text));
    }
    let problems = uivalues::check(&files, uivalues::ALLOWED);
    if problems.is_empty() {
        println!(
            "ui-values: {} Mac app files, every UI value from the design tokens",
            files.len()
        );
        return Ok(());
    }
    Err(TaskError::CheckFailed(format!(
        "{}\nui-values: {} hard-coded UI value(s) in the Mac app; read them from FlashTokens through the adapter in {}",
        problems.join("\n"),
        problems.len(),
        uivalues::ADAPTER_DIR
    )))
}

/// Prints `run <reason>` or `skip <reason>` for the Mac real-app suite in `just check`.
/// Default runs skip it in favor of headless `mac-test`; `FLASH_FORCE_UI` set to anything but
/// empty or `0` forces it.
fn print_ui_suite() {
    let forced = std::env::var("FLASH_FORCE_UI").is_ok_and(|v| !v.is_empty() && v != "0");
    println!("{}", uisuite::decide(forced).render());
}

/// Prints `run <reason>` or `skip <reason>` based on whether any path the Mac real-app suite
/// depends on changed since the last stamped run.
fn print_ui_suite_changed(paths: &Paths, tree: &str) -> Result<(), TaskError> {
    let forced = std::env::var("FLASH_FORCE_UI").is_ok_and(|v| !v.is_empty() && v != "0");
    let last_tree = std::fs::read_to_string(ui_stamp_path(paths)?)
        .ok()
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty());
    let last = match &last_tree {
        None => uisuite::LastRun::None,
        Some(last) => uisuite::LastRun::Stamped {
            tree: last,
            changed: git(
                &paths.root,
                &[
                    "diff-tree",
                    "-r",
                    "--name-only",
                    "--no-renames",
                    "-z",
                    last,
                    tree,
                ],
            )
            .map(|out| affected::split_nul(&out).map(str::to_owned).collect())
            .map_err(|err| match err {
                TaskError::Git { message, .. } => message,
                other => other.to_string(),
            }),
        },
    };
    let justfile_in = |tree: &str| {
        git(
            &paths.root,
            &["show", &format!("{tree}:{}", uisuite::JUSTFILE)],
        )
        .ok()
    };
    let verdict = uisuite::decide_on_change(forced, last, || {
        (
            last_tree.as_deref().and_then(justfile_in),
            justfile_in(tree),
        )
    });
    println!("{}", verdict.render());
    Ok(())
}

/// `ui-suite --pass <tree>`: records `tree` as the last one the real-app suite passed on.
fn stamp_ui_suite(paths: &Paths, tree: &str) -> Result<(), TaskError> {
    write(&ui_stamp_path(paths)?, format!("{tree}\n").as_bytes())?;
    println!("real-app suite: stamped tree {tree}");
    Ok(())
}

fn ui_stamp_path(paths: &Paths) -> Result<PathBuf, TaskError> {
    let path = git(
        &paths.root,
        &[
            "rev-parse",
            "--path-format=absolute",
            "--git-path",
            uisuite::STAMP,
        ],
    )?;
    Ok(PathBuf::from(path.trim()))
}

fn workspace_members(paths: &Paths) -> Result<Vec<affected::Member>, TaskError> {
    affected::members(&read(&paths.core.join("Cargo.toml"))?, |dir| {
        read(&paths.core.join(dir).join("Cargo.toml"))
    })
}

/// One megabyte, for the sweep's summary line.
const BYTES_PER_MB: u64 = 1_000_000;

/// `sweep --after-check <start>` reads the cargo messages of the gate's builds from stdin, records
/// what they name together with the gate's start (Unix seconds), and sweeps; plain `sweep` applies
/// the last record again.
fn run_sweep(paths: &Paths, after_check: Option<&str>) -> Result<(), TaskError> {
    // Read to the end before anything can return: the builds that write the messages fail on a
    // pipe closed under them, and that would read as a failed sweep.
    let messages = after_check.map(|_| read_stdin()).transpose()?;
    let Some(target) = own_target(paths) else {
        return Ok(());
    };
    let record = if let (Some(start), Some(messages)) = (after_check, messages) {
        record_gate(&target, start, &messages)?
    } else {
        let path = target.join(sweep::RECORD);
        if !path.exists() {
            println!("sweep: no green just check recorded in core/target yet, so nothing is swept");
            return Ok(());
        }
        sweep::parse_record(&read(&path)?).map_err(TaskError::Config)?
    };
    let packages: Vec<String> = workspace_members(paths)?
        .into_iter()
        .map(|member| member.name)
        .collect();
    let removed = sweep::sweep(&target, &packages, &record).map_err(TaskError::CheckFailed)?;
    println!(
        "sweep: removed {} unit folders, {} incremental folders and {} static library copies ({} MB of files) that the last green check neither used nor wrote",
        removed.units,
        removed.incremental,
        removed.staticlibs,
        removed.bytes / BYTES_PER_MB
    );
    Ok(())
}

/// `core/target`, the only folder the sweep deletes in; `None` (said on stdout) when it does not
/// exist or cargo builds elsewhere: a `CARGO_TARGET_DIR` outside it may be shared with another
/// checkout. Canonical forms are only compared: on Windows they take the `\\?\` spelling, which
/// cargo's messages do not use, so the folder is walked as cargo names it.
fn own_target(paths: &Paths) -> Option<PathBuf> {
    let own = paths.core.join("target");
    let (Ok(own_canonical), Ok(chosen)) = (
        std::fs::canonicalize(&own),
        std::fs::canonicalize(&paths.target),
    ) else {
        println!("sweep: no core/target yet, so nothing is swept");
        return None;
    };
    if own_canonical != chosen {
        println!("sweep: CARGO_TARGET_DIR points outside core/target, so nothing is swept");
        return None;
    }
    Some(own)
}

fn read_stdin() -> Result<String, TaskError> {
    let mut text = String::new();
    std::io::Read::read_to_string(&mut std::io::stdin(), &mut text).map_err(|source| {
        TaskError::Io {
            path: PathBuf::from("<stdin>"),
            source,
        }
    })?;
    Ok(text)
}

/// Writes the record of the gate's cargo messages that the sweep and a later `just sweep` go by.
fn record_gate(target: &Path, start: &str, messages: &str) -> Result<sweep::Record, TaskError> {
    let secs: u64 = start.parse().map_err(|_| TaskError::Usage)?;
    let record = sweep::Record {
        since: std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(secs),
        live: sweep::parse_messages(target, messages).map_err(TaskError::CheckFailed)?,
    };
    write(
        &target.join(sweep::RECORD),
        sweep::render_record(&record).as_bytes(),
    )?;
    Ok(record)
}

/// `release-deps`: lists flash-ffi's release tree and the users of `toml` and checks both.
fn check_release_deps(paths: &Paths) -> Result<(), TaskError> {
    let ffi_tree = cargo_output(paths, &release_deps::FFI_TREE_ARGS)?;
    let toml_users = cargo_output(paths, &release_deps::TOML_USERS_ARGS)?;
    let problems = release_deps::check(&ffi_tree.as_run(), &toml_users.as_run());
    if problems.is_empty() {
        println!("{}", release_deps::OK_LINE);
        return Ok(());
    }
    let lines: Vec<String> = problems.iter().map(ToString::to_string).collect();
    Err(TaskError::CheckFailed(lines.join("\n")))
}

/// A finished cargo run, its two streams kept apart.
struct CargoOutput {
    is_success: bool,
    stdout: String,
    stderr: String,
}

impl CargoOutput {
    fn as_run(&self) -> release_deps::Run<'_> {
        release_deps::Run {
            is_success: self.is_success,
            stdout: &self.stdout,
            stderr: &self.stderr,
        }
    }
}

/// Runs cargo in `core/` with `args`. Under `cargo xtask` it is the cargo that started this
/// task, which names itself in `CARGO`; a binary started by hand finds cargo on the path.
fn cargo_output(paths: &Paths, args: &[&str]) -> Result<CargoOutput, TaskError> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let output = std::process::Command::new(&cargo)
        .args(args)
        .current_dir(&paths.core)
        .output()
        .map_err(|source| TaskError::Io {
            path: PathBuf::from(&cargo),
            source,
        })?;
    Ok(CargoOutput {
        is_success: output.status.success(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    })
}

fn git(root: &Path, args: &[&str]) -> Result<String, TaskError> {
    let failed = |message: String| TaskError::Git {
        args: args.join(" "),
        message,
    };
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .map_err(|e| failed(e.to_string()))?;
    if !output.status.success() {
        return Err(failed(
            String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        ));
    }
    String::from_utf8(output.stdout).map_err(|e| failed(e.to_string()))
}

/// What differs between the committed file at `path` (empty when missing) and `fresh`, or
/// `None` when they agree. Both lose their CR bytes first: a Windows checkout with core.autocrlf
/// has CRLF in the working tree for the same blob.
fn stale_report(path: &Path, fresh: &[u8]) -> Option<String> {
    let without_cr =
        |bytes: &[u8]| -> Vec<u8> { bytes.iter().copied().filter(|b| *b != b'\r').collect() };
    let current = without_cr(&std::fs::read(path).unwrap_or_default());
    let fresh = without_cr(fresh);
    (current != fresh).then(|| generate::diff_summary(&current, &fresh))
}

fn check_generated(committed: &Path, fresh: &[u8]) -> Result<(), TaskError> {
    let Some(summary) = stale_report(committed, fresh) else {
        println!("{} is up to date", committed.display());
        return Ok(());
    };
    Err(TaskError::CheckFailed(format!(
        "{} is out of date; run `just gen`.\n{summary}",
        committed.display()
    )))
}

fn write_tokens(paths: &Paths) -> Result<(), TaskError> {
    let tokens = tokens::load(&paths.tokens())?;
    for (path, text) in tokens::render(&tokens) {
        write(&paths.root.join(&path), text.as_bytes())?;
        println!("wrote {}", path.display());
    }
    Ok(())
}

/// Validates the token files, then fails when any generated file differs from what they produce.
fn check_tokens(paths: &Paths) -> Result<(), TaskError> {
    let tokens = tokens::load(&paths.tokens())?;
    let stale: Vec<String> = tokens::render(&tokens)
        .iter()
        .filter_map(|(path, text)| {
            stale_report(&paths.root.join(path), text.as_bytes())
                .map(|summary| format!("{}\n{summary}", path.display()))
        })
        .collect();
    if !stale.is_empty() {
        return Err(TaskError::CheckFailed(format!(
            "out of date; run `just tokens`:\n{}",
            stale.join("\n")
        )));
    }
    println!(
        "design tokens ok: {} generated files up to date",
        tokens::OUTPUTS.len()
    );
    Ok(())
}

fn check_names(paths: &Paths) -> Result<(), TaskError> {
    let mut rust = BTreeSet::new();
    for file in files_with_extension(&paths.ffi_crate().join("src"), "rs")? {
        rust.extend(names::exported_in_rust(&read(&file)?));
    }
    let header = names::declared_in_header(&read(&paths.header())?);
    let csharp = names::declared_in_csharp(&read(&paths.bindings())?);
    let mut problems = Vec::new();
    for (side, set) in [("flash.h", &header), ("NativeMethods.g.cs", &csharp)] {
        let missing: Vec<&String> = rust.difference(set).collect();
        let extra: Vec<&String> = set.difference(&rust).collect();
        if !missing.is_empty() {
            problems.push(format!("missing in {side}: {missing:?}"));
        }
        if !extra.is_empty() {
            problems.push(format!(
                "not exported by flash-ffi but present in {side}: {extra:?}"
            ));
        }
    }
    let frozen_lines = non_blank_lines(&read(&paths.abi().join("exports.txt"))?);
    let test_hooks = rust
        .iter()
        .filter(|name| name.starts_with("flash_test_"))
        .count();
    let expected_frozen = rust.len().saturating_sub(test_hooks);
    if frozen_lines.len() != expected_frozen {
        problems.push(format!(
            "abi/v1/exports.txt lists {} exports, expected {expected_frozen} ({} total minus {test_hooks} flash_test_* hooks)",
            frozen_lines.len(),
            rust.len()
        ));
    }
    let counts = names::ExportCounts {
        total: rust.len(),
        frozen: frozen_lines.len(),
        test_hooks,
    };
    for doc_name in ["DEVELOPMENT.md", "ARCHITECTURE.md"] {
        let doc_text = read(&paths.root.join(doc_name))?;
        problems.extend(names::check_doc_export_counts(doc_name, &doc_text, counts));
    }
    if problems.is_empty() {
        println!(
            "export names agree: {} functions ({} frozen + {} flash_test_* hooks) in Rust, flash.h, C# and docs",
            counts.total, counts.frozen, counts.test_hooks
        );
        Ok(())
    } else {
        Err(TaskError::CheckFailed(problems.join("\n")))
    }
}

/// The committed budgets for the OS this runs on.
fn load_budgets(paths: &Paths) -> Result<Vec<budgets::Budget>, TaskError> {
    budgets::parse_budgets(&read(&paths.budgets())?, std::env::consts::OS)
}

fn estimates_dir(target: &Path, id: &str) -> PathBuf {
    target.join("criterion").join(id).join("new")
}

/// Removes the latest criterion estimate of each id in `ids`.
fn remove_estimates<'a>(
    target: &Path,
    ids: impl IntoIterator<Item = &'a str>,
) -> Result<(), TaskError> {
    for id in ids {
        remove_if_present(&estimates_dir(target, id), |dir| {
            std::fs::remove_dir_all(dir)
        })?;
    }
    Ok(())
}

/// `budgets --clear`: removes the latest criterion estimate of every budgeted id. The bench
/// recipes run this before `cargo bench`: criterion never deletes old results, so without it a
/// bench that stopped producing a budgeted id (renamed, removed, filtered out) would pass on an
/// earlier run's number.
fn clear_budget_estimates(paths: &Paths) -> Result<(), TaskError> {
    clear_estimates(&paths.target, &load_budgets(paths)?)
}

fn clear_estimates(target: &Path, budgets: &[budgets::Budget]) -> Result<(), TaskError> {
    remove_estimates(target, budgets.iter().map(|budget| budget.id.as_str()))
}

/// `<target dir>/budget-misses.txt`: the ids the last `cargo xtask budgets` failed, so the bench
/// recipe re-measures only those.
fn misses_path(target: &Path) -> PathBuf {
    target.join("budget-misses.txt")
}

fn print_retry(paths: &Paths) -> Result<(), TaskError> {
    println!("{}", retry_misses(&paths.target)?);
    Ok(())
}

/// `budgets --retry`: deletes the estimates of the ids the last check missed, keeps every other
/// first-pass estimate, and prints the anchored criterion filter that re-runs exactly those ids.
/// The final `cargo xtask budgets` then checks all ids again, so an id the retry did not measure
/// still fails as missing.
fn retry_misses(target: &Path) -> Result<String, TaskError> {
    let ids = non_blank_lines(&read(&misses_path(target))?);
    if ids.is_empty() {
        return Err(TaskError::Config(
            "budget-misses.txt lists no id; run `cargo xtask budgets` first".to_owned(),
        ));
    }
    remove_estimates(target, ids.iter().map(String::as_str))?;
    Ok(budgets::retry_filter(&ids))
}

fn read_median_ns(target: &Path, id: &str) -> Result<Option<f64>, TaskError> {
    let path = estimates_dir(target, id).join("estimates.json");
    if !path.exists() {
        return Ok(None);
    }
    let json: serde_json::Value = serde_json::from_str(&read(&path)?)
        .map_err(|e| TaskError::Config(format!("{}: {e}", path.display())))?;
    Ok(json
        .pointer("/median/point_estimate")
        .and_then(serde_json::Value::as_f64))
}

fn run_budgets(paths: &Paths, is_rebaseline: bool) -> Result<(), TaskError> {
    let budgets = load_budgets(paths)?;
    let mut medians_ns = BTreeMap::new();
    for budget in &budgets {
        if let Some(median) = read_median_ns(&paths.target, &budget.id)? {
            medians_ns.insert(budget.id.clone(), median);
        }
    }
    let baseline = if paths.baseline().exists() {
        Some(budgets::parse_baseline(&read(&paths.baseline())?)?)
    } else {
        None
    };
    let verdict = budgets::evaluate(&budgets, &medians_ns, baseline.as_ref(), is_rebaseline);
    for budget in &budgets {
        let median = medians_ns
            .get(&budget.id)
            .map_or_else(|| "none".to_owned(), |m| format!("{m:.0} ns"));
        let base = baseline
            .as_ref()
            .and_then(|b| b.get(&budget.id))
            .map_or_else(|| "none".to_owned(), |b| budgets::baseline_column(*b));
        println!(
            "{}: median {median}, budget {:.0} ns, baseline {base}",
            budget.id, budget.max_median_ns
        );
    }
    if let Some(fresh) = &verdict.new_baseline {
        write(
            &paths.baseline(),
            budgets::render_baseline(fresh).as_bytes(),
        )?;
        println!("baseline written to {}", paths.baseline().display());
    }
    let misses_file = misses_path(&paths.target);
    if verdict.misses.is_empty() {
        remove_if_present(&misses_file, |file| std::fs::remove_file(file))?;
        println!("budgets ok");
        return Ok(());
    }
    write(
        &misses_file,
        budgets::render_misses(&budgets::miss_ids(&verdict.misses)).as_bytes(),
    )?;
    let lines: Vec<String> = verdict.misses.iter().map(ToString::to_string).collect();
    Err(TaskError::CheckFailed(format!(
        "budget gate failed:\n{}",
        lines.join("\n")
    )))
}

/// `freeze --check`: the committed header and C# bindings against the frozen copy,
/// and the frozen copy against the one on `main`.
fn freeze_check(paths: &Paths) -> Result<(), TaskError> {
    let frozen_header = read(&paths.abi().join("flash.h"))?;
    let frozen_exports = read(&paths.abi().join("exports.txt"))?;
    let header = read(&paths.header())?;
    let bindings = read(&paths.bindings())?;
    let anchor = freeze_anchor(paths)?;
    let verdict = freeze::check(&freeze::Snapshot {
        frozen_header: &frozen_header,
        frozen_exports: &frozen_exports,
        header: &header,
        bindings: &bindings,
        anchor,
    });
    match verdict {
        freeze::Verdict::Clean { anchor } => {
            if anchor == freeze::AnchorState::NoneOnMain {
                println!("abi anchor: none on main yet");
            }
            println!("bridge v1 freeze: header and C# bindings match abi/v1");
            Ok(())
        }
        freeze::Verdict::Differs(diff) => Err(TaskError::CheckFailed(format!(
            "{diff}\nbridge v1 is frozen: if this change is intended and additive, run `just freeze`"
        ))),
        freeze::Verdict::AnchorBroken(diff) => Err(TaskError::CheckFailed(format!(
            "{diff}\nabi/v1 was edited non-additively against main"
        ))),
    }
}

/// The frozen copy committed at `git merge-base HEAD main`; `None` while main has none. Without
/// git the step fails: it only runs in a checkout, so failing closed costs nothing.
fn freeze_anchor(paths: &Paths) -> Result<Option<(String, String)>, TaskError> {
    let unavailable =
        |e: TaskError| TaskError::CheckFailed(format!("abi anchor: git unavailable ({e})"));
    let base = git(&paths.root, &["merge-base", "HEAD", "main"]).map_err(unavailable)?;
    let base = base.trim();
    let show = |file: &str| git(&paths.root, &["show", &format!("{base}:{ABI_DIR}/{file}")]);
    let listed = git(
        &paths.root,
        &["ls-tree", "--name-only", base, &format!("{ABI_DIR}/")],
    )
    .map_err(unavailable)?;
    if listed.trim().is_empty() {
        return Ok(None);
    }
    Ok(Some((
        show("flash.h").map_err(unavailable)?,
        show("exports.txt").map_err(unavailable)?,
    )))
}

/// `freeze --update`: writes the frozen copy, only for an additive change.
fn freeze_update(paths: &Paths) -> Result<(), TaskError> {
    let header = read(&paths.header())?;
    let bindings = read(&paths.bindings())?;
    let frozen_header = paths.abi().join("flash.h");
    if frozen_header.exists() {
        let old_header = read(&frozen_header)?;
        let old_exports = read(&paths.abi().join("exports.txt"))?;
        if let Some(diff) = freeze::breaking_change(
            &freeze::header_items(&old_header),
            &freeze::header_items(&header),
            &non_blank_lines(&old_exports),
            &freeze::csharp_lines(&bindings),
        ) {
            return Err(TaskError::CheckFailed(format!(
                "{diff}\nnot additive, so nothing was written: a breaking change is bridge v2"
            )));
        }
    }
    write(&frozen_header, header.as_bytes())?;
    write(
        &paths.abi().join("exports.txt"),
        freeze::exports_text(&bindings).as_bytes(),
    )?;
    println!("wrote {}", paths.abi().display());
    Ok(())
}

/// Writes the plugin protocol schemas, their TypeScript types and the vendored SDK copies.
fn write_protocol(paths: &Paths) -> Result<(), TaskError> {
    for (path, text) in protocol::outputs(&paths.root).map_err(TaskError::Generator)? {
        write(&paths.root.join(&path), text.as_bytes())?;
        println!("wrote {}", path.display());
    }
    Ok(())
}

/// Regenerates the protocol files in memory and fails on any difference from the committed ones.
fn check_protocol(paths: &Paths) -> Result<(), TaskError> {
    let outputs = protocol::outputs(&paths.root).map_err(TaskError::Generator)?;
    let mut stale = Vec::new();
    for (path, text) in &outputs {
        // A Windows checkout with core.autocrlf has CRLF in the working tree for the same blob.
        let current: Vec<u8> = std::fs::read(paths.root.join(path))
            .unwrap_or_default()
            .into_iter()
            .filter(|b| *b != b'\r')
            .collect();
        if current != text.as_bytes() {
            stale.push(format!(
                "{}\n{}",
                path.display(),
                generate::diff_summary(&current, text.as_bytes())
            ));
        }
    }
    if stale.is_empty() {
        println!("protocol ok: {} generated files up to date", outputs.len());
        Ok(())
    } else {
        Err(TaskError::CheckFailed(format!(
            "out of date; run `cargo xtask protocol`:\n{}",
            stale.join("\n")
        )))
    }
}

#[cfg(test)]
mod hook_tests;

#[cfg(test)]
mod main_tests;
