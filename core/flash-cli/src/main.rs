//! The `flash` developer CLI: `new`, `dev`, `check`, `build`, `test`, `run`, `logs`, `doctor`,
//! `sdk`, `harness`, `install-cli`, `--version`, and `--help`.
#![forbid(unsafe_code)]

mod audit_cmd;
mod browser_host_cmd;
mod build_cmd;
mod bundle_cmd;
mod check_cmd;
mod dev_cmd;
mod doctor_cmd;
mod harness_auth;
mod harness_cmd;
mod link_cmd;
mod logs_cmd;
mod net_preload;
mod new_cmd;
mod node;
mod paths;
mod report;
mod run_cmd;
mod sdk_files;
mod test_cmd;

use std::path::PathBuf;
use std::process::ExitCode;

use flash_plugin_protocol::harness::HARNESS_VERSION;
use flash_plugin_protocol::message::Os;

const HELP: &str = "\
flash new <name> [--template <id>] [--author <a>] [--dir <d>]           scaffold a new plugin folder
flash dev [folder] [--data-dir <dir>] [--no-logs] [--once]              register for hot reload, watch, check, and stream logs
flash check [--box] [--store] [--source-only] [--format text|json] [--previous <f>] [--os macos|windows] [folder]
flash build [--local] [--format text|json] [folder] [--out <dir>]       build a WASM box package (default) or clean local ESM bundle (--local)
flash audit [--format text|json] [package-folder]                       audit a built WASM box package
flash bundle [folder] --out <file>                                      pack a deterministic source bundle for store submission
flash test [folder] [--box] [--watch] [-- <node args>]                  run plugin tests with FLASH_CLI wired automatically
flash run [folder] [query] [--action <row>:<idx>] [--menu] [--json]     run a plugin query/action/menu without opening the GUI
flash logs [plugin-id|folder] [--data-dir <dir>] [-n <n>] [-f]          show or follow a plugin's developer-mode log
flash doctor [--data-dir <dir>] [folder]                                verify Node, TypeScript, jco, flash-box, PATH, and developer mode
flash sdk [folder]                                                      write this Flash's SDK copy into <folder>/flash/
flash install-cli [--dir <dir>] [--force]                               link `flash` onto PATH
flash browser-host [--data-dir <dir>]                                   run the browser Native Messaging host bridge
flash harness [--box] [--token <t>] [--token-on-refresh <t>] [--net-fixture <f>] [--os <os>] <d> run the test harness for #flash/testing
flash --version                                                         print version and harness protocol number";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = run(&args);
    ExitCode::from(u8::try_from(code).unwrap_or(2))
}

fn run(args: &[String]) -> i32 {
    let Some(cmd) = args.first().map(String::as_str) else {
        println!("{HELP}");
        return 2;
    };
    match cmd {
        "--help" | "-h" => {
            println!("{HELP}");
            0
        }
        "--version" | "-V" => {
            println!(
                "flash {} (harness {HARNESS_VERSION})",
                env!("CARGO_PKG_VERSION")
            );
            0
        }
        "new" => new_cmd::run_new_args(&args[1..]),
        "dev" => dev_cmd::run_dev_args(&args[1..]),
        "check" => run_check_args(&args[1..]),
        "build" => run_build_args(&args[1..]),
        "audit" => run_audit_args(&args[1..]),
        "bundle" => report::run_bundle_args(&args[1..]),
        "test" => test_cmd::run_test_args(&args[1..]),
        "run" => run_cmd::run_run_args(&args[1..]),
        "logs" => logs_cmd::run_logs_args(&args[1..]),
        "doctor" => doctor_cmd::run_doctor_args(&args[1..]),
        "install-cli" => link_cmd::run_install_cli_args(&args[1..]),
        "browser-host" => browser_host_cmd::run_browser_host_args(&args[1..]),
        arg if browser_host_cmd::is_direct_browser_host_arg(arg) => {
            browser_host_cmd::run_browser_host_args(args)
        }
        "sdk" => {
            if args.len() > 2 {
                eprintln!("usage: flash sdk [folder]");
                return 2;
            }
            let folder = args
                .get(1)
                .map_or_else(|| PathBuf::from("."), PathBuf::from);
            match sdk_files::write_sdk(&folder) {
                Ok(()) => 0,
                Err(err) => {
                    eprintln!("flash sdk: {err}");
                    2
                }
            }
        }
        "harness" => run_harness_args(&args[1..]),
        other => {
            eprintln!("unknown command: {other}");
            eprintln!("{HELP}");
            2
        }
    }
}

fn run_check_args(rest: &[String]) -> i32 {
    const USAGE: &str = "usage: flash check [--box] [--store] [--source-only] [--format text|json] [--previous <file>] [--os macos|windows] [folder]";
    let mut is_box = false;
    let mut store = false;
    let mut source_only = false;
    let mut format = report::OutputFormat::Text;
    let mut target_os: Option<Os> = None;
    let mut previous: Option<PathBuf> = None;
    let mut folder: Option<PathBuf> = None;
    let mut idx = 0;
    while idx < rest.len() {
        let arg = &rest[idx];
        if arg == "--box" {
            is_box = true;
            idx += 1;
        } else if arg == "--store" {
            store = true;
            idx += 1;
        } else if arg == "--source-only" {
            source_only = true;
            idx += 1;
        } else if arg == "--format" {
            let Some(val) = rest
                .get(idx + 1)
                .and_then(|s| report::OutputFormat::parse(s))
            else {
                eprintln!("{USAGE}");
                return 2;
            };
            format = val;
            idx += 2;
        } else if arg == "--previous" {
            let Some(val) = rest.get(idx + 1) else {
                eprintln!("{USAGE}");
                return 2;
            };
            previous = Some(PathBuf::from(val));
            idx += 2;
        } else if arg == "--os" {
            let Some(val) = rest.get(idx + 1).and_then(|s| Os::parse(s)) else {
                eprintln!("{USAGE}");
                return 2;
            };
            target_os = Some(val);
            idx += 2;
        } else if arg == "--help" || arg == "-h" {
            println!("{USAGE}");
            return 0;
        } else if folder.is_none() && !arg.starts_with('-') {
            folder = Some(PathBuf::from(arg));
            idx += 1;
        } else {
            eprintln!("{USAGE}");
            return 2;
        }
    }
    let dir = folder.unwrap_or_else(|| PathBuf::from("."));
    check_cmd::run_check(
        &dir,
        &check_cmd::CheckOptions {
            is_box,
            store,
            source_only,
            format,
            target_os,
            previous,
        },
    )
}

fn run_build_args(rest: &[String]) -> i32 {
    const USAGE: &str = "usage: flash build [--local] [--format text|json] [folder] [--out <dir>]";
    let mut local = false;
    let mut format = report::OutputFormat::Text;
    let mut folder: Option<PathBuf> = None;
    let mut out: Option<PathBuf> = None;
    let mut idx = 0;
    while idx < rest.len() {
        let arg = &rest[idx];
        if arg == "--local" {
            local = true;
            idx += 1;
        } else if arg == "--format" {
            let Some(val) = rest
                .get(idx + 1)
                .and_then(|s| report::OutputFormat::parse(s))
            else {
                eprintln!("{USAGE}");
                return 2;
            };
            format = val;
            idx += 2;
        } else if arg == "--out" {
            let Some(next) = rest.get(idx + 1) else {
                eprintln!("{USAGE}");
                return 2;
            };
            out = Some(PathBuf::from(next));
            idx += 2;
        } else if arg == "--help" || arg == "-h" {
            println!("{USAGE}");
            return 0;
        } else if folder.is_none() && !arg.starts_with('-') {
            folder = Some(PathBuf::from(arg));
            idx += 1;
        } else {
            eprintln!("{USAGE}");
            return 2;
        }
    }
    let dir = folder.unwrap_or_else(|| PathBuf::from("."));
    if local {
        match bundle_cmd::run_local_bundle(&dir, out.as_deref()) {
            Ok(out_dir) => {
                println!("ok: built local plugin bundle at {}", out_dir.display());
                0
            }
            Err(err) => {
                eprintln!("flash build --local: {err}");
                1
            }
        }
    } else {
        build_cmd::run_build(&dir, out.as_deref(), format)
    }
}

fn run_audit_args(rest: &[String]) -> i32 {
    const USAGE: &str = "usage: flash audit [--format text|json] [package-folder]";
    let mut format = report::OutputFormat::Text;
    let mut folder: Option<PathBuf> = None;
    let mut idx = 0;
    while idx < rest.len() {
        let arg = &rest[idx];
        if arg == "--format" {
            let Some(val) = rest
                .get(idx + 1)
                .and_then(|s| report::OutputFormat::parse(s))
            else {
                eprintln!("{USAGE}");
                return 2;
            };
            format = val;
            idx += 2;
        } else if arg == "--help" || arg == "-h" {
            println!("{USAGE}");
            return 0;
        } else if folder.is_none() && !arg.starts_with('-') {
            folder = Some(PathBuf::from(arg));
            idx += 1;
        } else {
            eprintln!("{USAGE}");
            return 2;
        }
    }
    let dir = folder.unwrap_or_else(|| PathBuf::from("."));
    audit_cmd::run_audit(&dir, format)
}

fn run_harness_args(rest: &[String]) -> i32 {
    const USAGE: &str = "usage: flash harness [--box] [--token <text>] [--token-on-refresh <text>] [--net-fixture <file>] [--os macos|windows] <folder>";
    let mut is_box = false;
    let mut token: Option<String> = None;
    let mut token_on_refresh: Option<String> = None;
    let mut net_fixture: Option<PathBuf> = None;
    let mut target_os: Option<Os> = None;
    let mut folder: Option<PathBuf> = None;
    let mut idx = 0;
    while idx < rest.len() {
        let arg = &rest[idx];
        if arg == "--box" {
            is_box = true;
            idx += 1;
        } else if arg == "--token" {
            let Some(val) = rest.get(idx + 1) else {
                eprintln!("{USAGE}");
                return 2;
            };
            token = Some(val.clone());
            idx += 2;
        } else if arg == "--token-on-refresh" {
            let Some(val) = rest.get(idx + 1) else {
                eprintln!("{USAGE}");
                return 2;
            };
            token_on_refresh = Some(val.clone());
            idx += 2;
        } else if arg == "--net-fixture" {
            let Some(val) = rest.get(idx + 1) else {
                eprintln!("{USAGE}");
                return 2;
            };
            net_fixture = Some(PathBuf::from(val));
            idx += 2;
        } else if arg == "--os" {
            let Some(val) = rest.get(idx + 1).and_then(|s| Os::parse(s)) else {
                eprintln!("{USAGE}");
                return 2;
            };
            target_os = Some(val);
            idx += 2;
        } else if folder.is_none() && !arg.starts_with('-') {
            folder = Some(PathBuf::from(arg));
            idx += 1;
        } else {
            eprintln!("{USAGE}");
            return 2;
        }
    }
    let Some(dir) = folder else {
        eprintln!("{USAGE}");
        return 2;
    };
    harness_cmd::run_harness(
        &dir,
        harness_auth::HarnessOptions {
            is_box,
            token,
            token_on_refresh,
            net_fixture: net_fixture.as_deref(),
            target_os,
        },
    )
}
