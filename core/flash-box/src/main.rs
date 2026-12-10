//! `flash-box` CLI entrypoint: `compile` and `run`.
#![deny(unsafe_code)]

use std::env;
use std::io;
use std::process::ExitCode;

use flash_box::compile::run_compile;
use flash_box::run::{parse_run_args, run_helper};

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let Some(cmd) = args.first().map(String::as_str) else {
        eprintln!("usage: flash-box <compile|run> [args]");
        return ExitCode::FAILURE;
    };
    let result = match cmd {
        "compile" => run_compile(io::stdin().lock(), io::stdout().lock()),
        "run" => parse_run_args(&args[1..]).and_then(|parsed| run_helper(&parsed)),
        other => Err(format!("unknown subcommand: {other}")),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("{msg}");
            ExitCode::FAILURE
        }
    }
}
