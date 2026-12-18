//! Command-line argument parsing for `flash-sparks-host`.

use std::path::PathBuf;

/// Top-level CLI command parsed from process arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostCommand {
    /// Print usage text and exit cleanly.
    Help,
    /// Print crate version and exit cleanly.
    Version,
    /// Boot the headless Flash Sparks Host daemon.
    Start(StartArgs),
    /// Inspect persisted workspaces and paired machines in a data directory.
    Status {
        /// Data directory to inspect.
        data_dir: PathBuf,
    },
}

/// Configuration flags for `flash-sparks-host start`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each boolean corresponds directly to an independent CLI startup flag"
)]
pub struct StartArgs {
    /// Directory storing `db/flash.db` and `secrets/`.
    pub data_dir: PathBuf,
    /// Loopback TCP port (`127.0.0.1:<port>`). Defaults to `8139`; `0` chooses an ephemeral port.
    pub port: u16,
    /// Enable private Tailscale Serve HTTPS forwarding on `tailscale_port` (never Funnel).
    pub tailscale_serve: bool,
    /// Dedicated Tailscale Serve HTTPS port. Defaults to `18443`.
    pub tailscale_port: u16,
    /// Explicit advertised endpoint URL (e.g., Cloudflare Tunnel HTTPS URL) for `flash-link://`.
    pub endpoint_url: Option<String>,
    /// Local workspace paths to register and expose on startup.
    pub projects: Vec<PathBuf>,
    /// Enable T3 Connect `share_local_sessions` for existing and newly approved peers.
    pub share_sessions: bool,
    /// Print a single-use 5-minute `flash-link://` pairing URI to stdout once at startup.
    pub print_flash_link: bool,
    /// Run without an interactive stdin console (recommended for `systemd` services).
    pub non_interactive: bool,
}

impl Default for StartArgs {
    fn default() -> Self {
        Self {
            data_dir: default_data_dir(),
            port: 8139,
            tailscale_serve: false,
            tailscale_port: 18443,
            endpoint_url: None,
            projects: Vec::new(),
            share_sessions: false,
            print_flash_link: false,
            non_interactive: false,
        }
    }
}

/// Resolves the default headless data directory from environment variables.
#[must_use]
pub fn default_data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("FLASH_SPARKS_DATA_DIR")
        && !dir.is_empty()
    {
        return PathBuf::from(dir);
    }
    if let Some(xdg) = std::env::var_os("XDG_DATA_HOME")
        && !xdg.is_empty()
    {
        return PathBuf::from(xdg).join("flash-sparks");
    }
    if let Some(home) = std::env::var_os("HOME")
        && !home.is_empty()
    {
        return PathBuf::from(home).join(".flash-sparks");
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA")
        && !local.is_empty()
    {
        return PathBuf::from(local).join("FlashSparks");
    }
    PathBuf::from(".flash-sparks")
}

/// Parses CLI arguments (excluding `argv[0]`).
pub fn parse_args<I, S>(iter: I) -> Result<HostCommand, String>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let args: Vec<String> = iter.into_iter().map(Into::into).collect();
    let Some(first) = args.first().map(String::as_str) else {
        return Ok(HostCommand::Help);
    };
    match first {
        "-h" | "--help" | "help" => Ok(HostCommand::Help),
        "-V" | "--version" | "version" => Ok(HostCommand::Version),
        "start" => parse_start(&args[1..]),
        "status" => parse_status(&args[1..]),
        other => Err(format!(
            "unknown subcommand '{other}'; run 'flash-sparks-host --help'"
        )),
    }
}

fn parse_start(args: &[String]) -> Result<HostCommand, String> {
    let mut cfg = StartArgs::default();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => return Ok(HostCommand::Help),
            "--data-dir" => {
                let val = next_value(args, &mut i, "--data-dir")?;
                cfg.data_dir = PathBuf::from(val);
            }
            "--port" => {
                let val = next_value(args, &mut i, "--port")?;
                cfg.port = val
                    .parse::<u16>()
                    .map_err(|_| format!("invalid --port value '{val}'"))?;
            }
            "--tailscale-serve" => cfg.tailscale_serve = true,
            "--tailscale-port" => {
                let val = next_value(args, &mut i, "--tailscale-port")?;
                cfg.tailscale_port = val
                    .parse::<u16>()
                    .map_err(|_| format!("invalid --tailscale-port value '{val}'"))?;
            }
            "--endpoint-url" => {
                let val = next_value(args, &mut i, "--endpoint-url")?;
                let validated = flash_agents::remote::validate_endpoint_url(&val)
                    .map_err(|err| format!("invalid --endpoint-url: {err}"))?;
                cfg.endpoint_url = Some(validated);
            }
            "--project" => {
                let val = next_value(args, &mut i, "--project")?;
                cfg.projects.push(PathBuf::from(val));
            }
            "--share-sessions" => cfg.share_sessions = true,
            "--print-flash-link" => cfg.print_flash_link = true,
            "--non-interactive" => cfg.non_interactive = true,
            flag => return Err(format!("unknown option '{flag}'")),
        }
        i += 1;
    }
    Ok(HostCommand::Start(cfg))
}

fn parse_status(args: &[String]) -> Result<HostCommand, String> {
    let mut data_dir = default_data_dir();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => return Ok(HostCommand::Help),
            "--data-dir" => {
                data_dir = PathBuf::from(next_value(args, &mut i, "--data-dir")?);
            }
            flag => return Err(format!("unknown option '{flag}'")),
        }
        i += 1;
    }
    Ok(HostCommand::Status { data_dir })
}

fn next_value(args: &[String], index: &mut usize, flag: &str) -> Result<String, String> {
    *index += 1;
    args.get(*index)
        .cloned()
        .filter(|v| !v.is_empty())
        .ok_or_else(|| format!("missing value for {flag}"))
}

/// Human-readable CLI usage summary.
#[must_use]
pub const fn usage_text() -> &'static str {
    "flash-sparks-host — Headless Flash Sparks E2EE Remote Host Daemon\n\
\n\
USAGE:\n\
  flash-sparks-host start [OPTIONS]\n\
  flash-sparks-host status [--data-dir <PATH>]\n\
\n\
START OPTIONS:\n\
  --data-dir <PATH>       Data folder for SQLite DB and 0600 keystore (default: ~/.flash-sparks)\n\
  --port <U16>            Loopback TCP port on 127.0.0.1 (default: 8139)\n\
  --tailscale-serve       Expose loopback daemon privately via Tailscale Serve (never Funnel)\n\
  --tailscale-port <U16>  Tailscale Serve HTTPS port (default: 18443)\n\
  --endpoint-url <URL>    Override advertised URL in flash-link:// (e.g. Cloudflare Tunnel)\n\
  --project <PATH>        Register and expose a workspace directory (repeatable)\n\
  --share-sessions        Enable T3 Connect full local session sharing for peers\n\
  --print-flash-link      Print a single-use 5-min flash-link:// URI to stdout at startup\n\
  --non-interactive       Keep serving without an interactive stdin console (systemd mode)\n\
\n\
INTERACTIVE CONSOLE COMMANDS:\n\
  status | link [url] | window | pending | approve <pair_id> | reject <pair_id>\n\
  peers | share <env_id> on|off | unlink <env_id> | projects | add <path> | help | quit\n"
}
