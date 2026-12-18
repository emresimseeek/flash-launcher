//! Binary entry point for `flash-sparks-host`.
#![forbid(unsafe_code)]
#![deny(missing_docs)]

use std::io::{self, BufRead, IsTerminal, Write};
use std::process::ExitCode;

use flash_sparks_host::{
    ConsoleOutcome, HeadlessHost, HostCommand, StartArgs, offline_status_summary, parse_args,
    usage_text,
};

fn main() -> ExitCode {
    let cmd = match parse_args(std::env::args().skip(1)) {
        Ok(c) => c,
        Err(msg) => {
            let _ = writeln!(io::stderr(), "{msg}");
            return ExitCode::FAILURE;
        }
    };

    match cmd {
        HostCommand::Help => {
            let _ = write!(io::stdout(), "{}", usage_text());
            ExitCode::SUCCESS
        }
        HostCommand::Version => {
            let _ = writeln!(
                io::stdout(),
                "flash-sparks-host {}",
                env!("CARGO_PKG_VERSION")
            );
            ExitCode::SUCCESS
        }
        HostCommand::Status { data_dir } => match offline_status_summary(&data_dir) {
            Ok(summary) => {
                let _ = writeln!(io::stdout(), "{summary}");
                ExitCode::SUCCESS
            }
            Err(err) => {
                let _ = writeln!(io::stderr(), "error: {err}");
                ExitCode::FAILURE
            }
        },
        HostCommand::Start(args) => run_start(&args),
    }
}

fn run_start(args: &StartArgs) -> ExitCode {
    let mut host = match HeadlessHost::start(args) {
        Ok(h) => h,
        Err(err) => {
            let _ = writeln!(io::stderr(), "failed to start headless host: {err}");
            return ExitCode::FAILURE;
        }
    };

    if let Ok(banner) = host.format_status_banner() {
        let _ = writeln!(io::stdout(), "{banner}");
    }

    if args.print_flash_link {
        match host.generate_flash_link(None) {
            Ok(res) => {
                if let Some(uri) = res["flash_link"].as_str() {
                    let _ = writeln!(io::stdout(), "\nflash-link (valid 5m):\n{uri}");
                }
            }
            Err(err) => {
                let _ = writeln!(io::stderr(), "failed to generate flash-link: {err}");
            }
        }
    }

    if args.non_interactive {
        let _ = writeln!(io::stdout(), "Serving in non-interactive daemon mode.");
        let _ = io::stdout().flush();
        loop {
            std::thread::park();
        }
    }

    let interactive = io::stdin().is_terminal();
    if interactive {
        let _ = writeln!(io::stdout(), "Type 'help' for commands or 'quit' to stop.");
    }

    let stdin = io::stdin();
    let mut reader = stdin.lock();
    let mut line = String::new();
    loop {
        if interactive {
            let _ = write!(io::stdout(), "sparks-host> ");
            let _ = io::stdout().flush();
        }
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => match host.execute_console_line(&line) {
                Ok(ConsoleOutcome::Empty) => {}
                Ok(ConsoleOutcome::Output(text)) => {
                    let _ = writeln!(io::stdout(), "{text}");
                }
                Ok(ConsoleOutcome::Quit) => break,
                Err(err) => {
                    let _ = writeln!(io::stderr(), "error: {err}");
                }
            },
            Err(err) => {
                let _ = writeln!(io::stderr(), "stdin error: {err}");
                break;
            }
        }
    }

    host.shutdown();
    ExitCode::SUCCESS
}
