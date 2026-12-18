//! Shared subprocess spawning, scrubbed environment, bounded NDJSON/JSON-RPC stdio I/O, and
//! ephemeral `0600` loopback MCP config helpers for external CLI & ACP drivers.

use std::ffi::OsString;
use std::fmt::Write as _;
use std::fs::OpenOptions;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStderr, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use flash_plugin_host::program::{ProcessTree, RunStop, spawn_contained};
use flash_types::redacted_debug;

use crate::AgentError;
use crate::model::{AgentEvent, ApprovalPolicy, RunStatus};
use crate::policy::scrubbed_env_keys_from_current;
use crate::runtime::AgentEventSink;
use crate::sparks_types::{
    AgentAttachment, InteractionMode, McpGatewayEndpoint, ReasoningEffort,
    format_text_attachments_block, validate_attachments,
};
use crate::workspace::diff::diff_summary;

/// Default wall-time deadline for one external CLI or ACP turn (10 minutes).
pub const DEFAULT_CLI_TIMEOUT: Duration = Duration::from_secs(600);
/// Hard cap on one stdout line read from an external CLI/ACP process (2 MiB).
pub const MAX_STDIO_LINE_BYTES: usize = 2 * 1024 * 1024;
/// Hard cap on captured stderr bytes from an external CLI/ACP process (32 KiB).
const MAX_STDERR_BYTES: usize = 32 * 1024;

/// Common request parameters for external BYOS CLI drivers (`ClaudeCli`, `CodexCli`, `AgyCli`)
/// and [`crate::driver::acp::AcpStdioDriver`].
#[derive(Clone)]
pub struct ExternalCliRequest {
    /// Stable run identifier.
    pub run_id: String,
    /// Owning thread identifier.
    pub thread_id: String,
    /// Active working directory (isolated worktree or project root; redacted in `Debug`).
    pub worktree_root: PathBuf,
    /// Prompt text delivered via stdin / JSON-RPC (never argv; redacted in `Debug`).
    pub prompt: String,
    /// Optional multimodal image/text attachments for this turn (redacted in `Debug`).
    pub attachments: Vec<AgentAttachment>,
    /// Optional model override (empty for CLI default).
    pub model: String,
    /// Optional external session/thread identifier for `--resume` / `session/load` (redacted).
    pub resume_session_id: Option<String>,
    /// Active approval policy.
    pub policy: ApprovalPolicy,
    /// Interaction mode (`Default` vs hard-enforced read-only `Plan`).
    pub interaction_mode: InteractionMode,
    /// Per-turn reasoning effort level.
    pub reasoning_effort: ReasoningEffort,
    /// True when triggered by a scheduled automation (clamps `FullAccess`).
    pub is_automation: bool,
    /// Optional base commit SHA for post-turn `DiffUpdated` emission.
    pub base_commit: Option<String>,
    /// Optional explicit binary path override (primarily for tests or custom installs; redacted).
    pub binary_override: Option<PathBuf>,
    /// Optional extra non-secret CLI arguments prepended before prompt handling.
    pub extra_args: Vec<String>,
    /// Optional MCP config JSON written to an ephemeral `0600` temp file (redacted).
    pub mcp_config_json: Option<String>,
    /// Loopback MCP Gateway proxy endpoints attached to this run (redacted in `Debug`).
    pub mcp_servers: Vec<McpGatewayEndpoint>,
    /// Wall-time deadline (`None` uses [`DEFAULT_CLI_TIMEOUT`]).
    pub timeout: Option<Duration>,
}

redacted_debug!(ExternalCliRequest {
    run_id, thread_id, model, policy, interaction_mode, reasoning_effort, is_automation,
    base_commit, timeout ;
    worktree_root, prompt, attachments, resume_session_id, binary_override, extra_args,
    mcp_config_json, mcp_servers
});

/// Terminal outcome returned by an external CLI or ACP driver turn.
#[derive(Clone, PartialEq, Eq)]
pub struct ExternalCliOutcome {
    /// Final run lifecycle status.
    pub status: RunStatus,
    /// Accumulated assistant output text (redacted in `Debug`).
    pub final_text: String,
    /// Captured external session/thread identifier for subsequent `--resume` calls (redacted).
    pub session_id: Option<String>,
    /// Reported prompt/input tokens.
    pub input_tokens: u64,
    /// Reported completion/output tokens.
    pub output_tokens: u64,
    /// Optional sanitized error detail when `status == RunStatus::Failed` (redacted).
    pub error_message: Option<String>,
}

redacted_debug!(ExternalCliOutcome {
    status, input_tokens, output_tokens ; final_text, session_id, error_message
});

/// Shared handle to a spawned child and its process-tree containment group/job.
pub(crate) type ChildSlot = Arc<Mutex<Option<(Child, ProcessTree)>>>;

/// Maximum byte length for CLI option tokens (`model`, `resume_session_id`).
const MAX_CLI_TOKEN_BYTES: usize = 256;

/// Returns `true` when `token` is safe to pass as a CLI model or session-id value (non-empty,
/// no leading `-`, no whitespace or control characters, bounded length).
pub(crate) fn is_valid_cli_token(token: &str) -> bool {
    !token.is_empty()
        && token.len() <= MAX_CLI_TOKEN_BYTES
        && !token.starts_with('-')
        && !token
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '\0')
}

/// Validates a non-empty CLI model or session-id token before constructing subprocess argv.
pub(crate) fn validate_cli_token<'a>(label: &str, raw: &'a str) -> Result<&'a str, AgentError> {
    let trimmed = raw.trim();
    if !is_valid_cli_token(trimmed) {
        return Err(AgentError::InvalidInput(format!(
            "invalid {label}: must not start with '-' or contain whitespace/control characters"
        )));
    }
    Ok(trimmed)
}

/// Ephemeral `0600` temporary JSON file used to pass loopback `/s/flash` MCP configs to CLIs.
pub(crate) struct TempMcpConfigFile {
    path: PathBuf,
}

impl TempMcpConfigFile {
    pub(crate) fn create(json_body: &str) -> Result<Self, AgentError> {
        let dir = std::env::temp_dir();
        for _ in 0..8 {
            let mut raw = [0u8; 16];
            getrandom::fill(&mut raw).map_err(|_| AgentError::Io {
                context: "generating temporary MCP config filename",
                source: std::io::Error::other("OS random generator failed"),
            })?;
            let mut hex = String::with_capacity(32);
            for b in raw {
                let _ = write!(hex, "{b:02x}");
            }
            let path = dir.join(format!("flash-agent-mcp-{hex}.json"));
            let mut opts = OpenOptions::new();
            opts.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                opts.mode(0o600);
            }
            match opts.open(&path) {
                Ok(mut file) => {
                    if let Err(source) = file.write_all(json_body.as_bytes()) {
                        drop(file);
                        let _ = std::fs::remove_file(&path);
                        return Err(AgentError::Io {
                            context: "writing temporary MCP config file",
                            source,
                        });
                    }
                    return Ok(Self { path });
                }
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(source) => {
                    return Err(AgentError::Io {
                        context: "creating temporary MCP config file",
                        source,
                    });
                }
            }
        }
        Err(AgentError::Io {
            context: "creating temporary MCP config file",
            source: std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                "failed to allocate unique temporary MCP config file",
            ),
        })
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempMcpConfigFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Ephemeral `0700` directory holding decoded image attachments for the duration of one CLI/ACP
/// turn; automatically removed on [`Drop`].
pub struct TempAttachmentDir {
    path: PathBuf,
}

impl TempAttachmentDir {
    /// Creates a unique private temp directory and writes all image attachments into it using
    /// sanitized single-segment filenames.
    pub fn create_with_images(
        attachments: &[AgentAttachment],
    ) -> Result<(Self, Vec<PathBuf>), AgentError> {
        let base = std::env::temp_dir();
        let mut dir_path = None;
        for _ in 0..8 {
            let mut raw = [0u8; 16];
            getrandom::fill(&mut raw).map_err(|_| AgentError::Io {
                context: "generating temporary attachment directory name",
                source: std::io::Error::other("OS random generator failed"),
            })?;
            let mut hex = String::with_capacity(32);
            for b in raw {
                let _ = write!(hex, "{b:02x}");
            }
            let candidate = base.join(format!("flash-agent-att-{hex}"));
            let mut builder = std::fs::DirBuilder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                builder.mode(0o700);
            }
            match builder.create(&candidate) {
                Ok(()) => {
                    dir_path = Some(candidate);
                    break;
                }
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(source) => {
                    return Err(AgentError::Io {
                        context: "creating temporary attachment directory",
                        source,
                    });
                }
            }
        }
        let dir = dir_path.ok_or_else(|| AgentError::Io {
            context: "creating temporary attachment directory",
            source: std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                "failed to allocate unique temporary attachment directory",
            ),
        })?;
        let guard = Self { path: dir };
        let mut written = Vec::new();
        for (idx, att) in attachments.iter().enumerate() {
            if !att.is_image() {
                continue;
            }
            let bytes = att.decoded_bytes()?;
            let file_name = format!("{idx:02}_{}", att.sanitized_filename());
            let file_path = guard.path.join(file_name);
            let mut opts = OpenOptions::new();
            opts.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                opts.mode(0o600);
            }
            let mut f = opts.open(&file_path).map_err(|source| AgentError::Io {
                context: "creating temporary attachment file",
                source,
            })?;
            f.write_all(&bytes).map_err(|source| AgentError::Io {
                context: "writing temporary attachment file",
                source,
            })?;
            drop(f);
            written.push(file_path);
        }
        Ok((guard, written))
    }

    /// Path to the ephemeral private directory.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempAttachmentDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// Validates turn attachments, materializes any image attachments into an ephemeral `0700`
/// directory (kept alive by the returned guard), and appends text/image references to `prompt`.
pub(crate) fn prepare_cli_prompt_and_attachments(
    prompt: &str,
    attachments: &[AgentAttachment],
) -> Result<(Option<TempAttachmentDir>, String), AgentError> {
    if attachments.is_empty() {
        return Ok((None, prompt.to_owned()));
    }
    validate_attachments(attachments)?;
    let mut combined = prompt.to_owned();
    let text_block = format_text_attachments_block(attachments);
    if !text_block.is_empty() {
        combined.push_str(&text_block);
    }
    let has_images = attachments.iter().any(AgentAttachment::is_image);
    let guard = if has_images {
        let (dir, paths) = TempAttachmentDir::create_with_images(attachments)?;
        combined.push_str("\n\n## Attached Images\n");
        for p in paths {
            let _ = writeln!(combined, "- `{}`", p.display());
        }
        Some(dir)
    } else {
        None
    };
    Ok((guard, combined))
}

/// Serializes loopback [`McpGatewayEndpoint`] entries into a Claude-compatible `--mcp-config` JSON
/// document (`{"mcpServers": { "<name>": { "type": "http", "url": "...", "headers": {...} } }}`).
pub(crate) fn build_claude_mcp_json(servers: &[McpGatewayEndpoint]) -> Option<String> {
    if servers.is_empty() {
        return None;
    }
    let mut map = serde_json::Map::new();
    for srv in servers {
        let mut headers = serde_json::Map::new();
        if let Some(tok) = srv.bearer_token.as_deref().filter(|s| !s.is_empty()) {
            headers.insert(
                "Authorization".to_owned(),
                serde_json::Value::String(format!("Bearer {tok}")),
            );
        }
        map.insert(
            srv.name.clone(),
            serde_json::json!({
                "type": "http",
                "url": srv.url,
                "headers": headers,
            }),
        );
    }
    serde_json::to_string(&serde_json::json!({ "mcpServers": map })).ok()
}

/// Serializes loopback [`McpGatewayEndpoint`] entries into the ACP `mcpServers` array format.
pub(crate) fn build_acp_mcp_servers_json(servers: &[McpGatewayEndpoint]) -> serde_json::Value {
    let items: Vec<serde_json::Value> = servers
        .iter()
        .map(|srv| {
            let mut headers = Vec::new();
            if let Some(tok) = srv.bearer_token.as_deref().filter(|s| !s.is_empty()) {
                headers.push(serde_json::json!({
                    "name": "Authorization",
                    "value": format!("Bearer {tok}"),
                }));
            }
            serde_json::json!({
                "type": "http",
                "name": srv.name,
                "url": srv.url,
                "headers": headers,
            })
        })
        .collect();
    serde_json::Value::Array(items)
}

/// Builds a silent, environment-scrubbed `std::process::Command` anchored in `cwd`.
pub(crate) fn build_cli_command(bin: &Path, args: &[OsString], cwd: &Path) -> Command {
    build_cli_command_with_env(bin, args, cwd, &[])
}

/// Builds a silent, environment-scrubbed `std::process::Command` anchored in `cwd` with explicit
/// per-run extra env variables (e.g. session-scoped loopback MCP bearer token for Codex CLI).
pub(crate) fn build_cli_command_with_env(
    bin: &Path,
    args: &[OsString],
    cwd: &Path,
    extra_env: &[(String, String)],
) -> Command {
    let mut cmd = Command::new(bin);
    cmd.args(args)
        .current_dir(cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("CI", "1")
        .env("NO_COLOR", "1");
    for key in scrubbed_env_keys_from_current() {
        cmd.env_remove(key);
    }
    for (k, v) in extra_env {
        cmd.env(k, v);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Outcome of streaming a one-shot stdin->stdout CLI process.
pub(crate) struct ProcessRunReport {
    pub(crate) exit_status: Option<ExitStatus>,
    pub(crate) stderr_tail: String,
    pub(crate) cancelled: bool,
    pub(crate) timed_out: bool,
}

pub(crate) struct CollectedCliState {
    pub(crate) text: String,
    pub(crate) session_id: Option<String>,
    pub(crate) input_tokens: u64,
    pub(crate) output_tokens: u64,
    pub(crate) stream_error: Option<String>,
}

/// Maps a completed [`ProcessRunReport`] + parsed stream state into an [`ExternalCliOutcome`],
/// emitting post-run diff and terminal events consistently across CLI drivers.
pub(crate) fn finalize_cli_run(
    cli_label: &str,
    req: &ExternalCliRequest,
    stop: &RunStop,
    sink: &dyn AgentEventSink,
    started_at: Instant,
    report: ProcessRunReport,
    collected: CollectedCliState,
) -> ExternalCliOutcome {
    if report.cancelled {
        emit_terminal_events(req, sink, started_at, RunStatus::Cancelled, None, None);
        return ExternalCliOutcome {
            status: RunStatus::Cancelled,
            final_text: collected.text,
            session_id: collected.session_id,
            input_tokens: collected.input_tokens,
            output_tokens: collected.output_tokens,
            error_message: None,
        };
    }
    let fail = |code: &str, msg: String| {
        emit_terminal_events(
            req,
            sink,
            started_at,
            RunStatus::Failed,
            Some(code),
            Some(&msg),
        );
        ExternalCliOutcome {
            status: RunStatus::Failed,
            final_text: collected.text.clone(),
            session_id: collected.session_id.clone(),
            input_tokens: collected.input_tokens,
            output_tokens: collected.output_tokens,
            error_message: Some(msg),
        }
    };
    if report.timed_out {
        return fail("timeout", format!("{cli_label} timed out"));
    }
    if let Some(err) = collected.stream_error {
        return fail("cli_stream_error", err);
    }
    if let Some(status) = report.exit_status
        && !status.success()
    {
        let msg = if report.stderr_tail.is_empty() {
            format!(
                "{cli_label} exited with status {}",
                status.code().unwrap_or(-1)
            )
        } else {
            report.stderr_tail
        };
        return fail("cli_exit_nonzero", msg);
    }

    emit_post_run_diff(req, stop, sink);
    emit_terminal_events(req, sink, started_at, RunStatus::Completed, None, None);
    ExternalCliOutcome {
        status: RunStatus::Completed,
        final_text: collected.text,
        session_id: collected.session_id,
        input_tokens: collected.input_tokens,
        output_tokens: collected.output_tokens,
        error_message: None,
    }
}

/// RAII guard inside `thread::scope` ensuring panics signal the watchdog, terminate the child
/// process tree, and reap the child so `thread::scope` never hangs waiting for `deadline`.
pub(crate) struct ScopeChildGuard {
    done: Arc<AtomicBool>,
    child_slot: ChildSlot,
}

impl ScopeChildGuard {
    pub(crate) const fn new(done: Arc<AtomicBool>, child_slot: ChildSlot) -> Self {
        Self { done, child_slot }
    }
}

impl Drop for ScopeChildGuard {
    fn drop(&mut self) {
        self.done.store(true, Ordering::Release);
        kill_child(&self.child_slot);
        if let Some((mut c, _tree)) = self
            .child_slot
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
        {
            let _ = c.wait();
        }
    }
}

/// Drains `stderr` completely to EOF (avoiding `SIGPIPE`/`EPIPE` on verbose CLIs/ACP servers)
/// while retaining at most `MAX_STDERR_BYTES` for sanitized error diagnostics.
pub(crate) fn spawn_stderr_drain(stderr_pipe: Option<ChildStderr>) -> thread::JoinHandle<String> {
    thread::spawn(move || -> String {
        let Some(mut stderr) = stderr_pipe else {
            return String::new();
        };
        let mut captured = Vec::new();
        let mut chunk = [0u8; 4096];
        loop {
            match stderr.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => {
                    let room = MAX_STDERR_BYTES.saturating_sub(captured.len());
                    if room > 0 {
                        captured.extend_from_slice(&chunk[..n.min(room)]);
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => break,
            }
        }
        sanitize_single_line(&String::from_utf8_lossy(&captured), 240)
    })
}

fn stream_stdout_lines<F>(
    stdout: std::process::ChildStdout,
    child_slot: &ChildSlot,
    deadline: Instant,
    stop: &RunStop,
    timed_out_flag: &AtomicBool,
    on_line: &mut F,
) where
    F: FnMut(&str) -> bool,
{
    let mut reader = BufReader::new(stdout);
    let mut line_buf = Vec::new();
    loop {
        if stop.is_stopped() {
            kill_child(child_slot);
            break;
        }
        if Instant::now() >= deadline {
            timed_out_flag.store(true, Ordering::Release);
            kill_child(child_slot);
            break;
        }
        line_buf.clear();
        match read_bounded_line(&mut reader, &mut line_buf, MAX_STDIO_LINE_BYTES) {
            Ok(0) | Err(_) => break,
            Ok(_) => {
                let line = String::from_utf8_lossy(&line_buf);
                let trimmed = line.trim();
                if !trimmed.is_empty() && !on_line(trimmed) {
                    kill_child(child_slot);
                    break;
                }
            }
        }
    }
}

/// Spawns `bin`, writes `stdin_payload` and closes stdin, streams stdout line-by-line into
/// `on_line`, enforces `timeout` and `stop`, and guarantees the child is reaped before returning.
pub(crate) fn run_streaming_cli<F>(
    bin: &Path,
    args: &[OsString],
    cwd: &Path,
    stdin_payload: &str,
    timeout: Duration,
    stop: &RunStop,
    on_line: F,
) -> Result<ProcessRunReport, AgentError>
where
    F: FnMut(&str) -> bool,
{
    run_streaming_cli_with_env(bin, args, cwd, &[], stdin_payload, timeout, stop, on_line)
}

/// Variant of [`run_streaming_cli`] accepting explicit per-run child environment variables.
#[expect(
    clippy::too_many_arguments,
    reason = "internal helper forwarding process launch parameters and streaming callback"
)]
pub(crate) fn run_streaming_cli_with_env<F>(
    bin: &Path,
    args: &[OsString],
    cwd: &Path,
    extra_env: &[(String, String)],
    stdin_payload: &str,
    timeout: Duration,
    stop: &RunStop,
    mut on_line: F,
) -> Result<ProcessRunReport, AgentError>
where
    F: FnMut(&str) -> bool,
{
    if stop.is_stopped() {
        return Ok(ProcessRunReport {
            exit_status: None,
            stderr_tail: String::new(),
            cancelled: true,
            timed_out: false,
        });
    }

    let mut cmd = build_cli_command_with_env(bin, args, cwd, extra_env);
    let (mut child, tree) = spawn_contained(&mut cmd).map_err(|source| AgentError::Io {
        context: "spawning external agent CLI",
        source,
    })?;

    let stdin_pipe = child.stdin.take();
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();

    let payload = stdin_payload.as_bytes().to_vec();
    let stdin_handle = thread::spawn(move || {
        if let Some(mut stdin) = stdin_pipe {
            let _ = stdin.write_all(&payload);
            let _ = stdin.flush();
        }
    });
    let stderr_handle = spawn_stderr_drain(stderr_pipe);

    let child_slot: ChildSlot = Arc::new(Mutex::new(Some((child, tree))));
    let watcher_done = Arc::new(AtomicBool::new(false));
    let timed_out_flag = Arc::new(AtomicBool::new(false));
    let cancelled_flag = Arc::new(AtomicBool::new(false));
    let stop_flag = stop.cancel_flag();
    let deadline = Instant::now() + timeout;

    let mut exit_status = None;
    thread::scope(|s| {
        let wd_child = Arc::clone(&child_slot);
        let wd_done = Arc::clone(&watcher_done);
        let wd_timeout = Arc::clone(&timed_out_flag);
        let wd_cancelled = Arc::clone(&cancelled_flag);
        let wd = s.spawn(move || {
            while !wd_done.load(Ordering::Acquire) {
                if stop_flag.load(Ordering::Acquire) {
                    wd_cancelled.store(true, Ordering::Release);
                    kill_child(&wd_child);
                    return;
                }
                if Instant::now() >= deadline {
                    wd_timeout.store(true, Ordering::Release);
                    kill_child(&wd_child);
                    return;
                }
                thread::sleep(Duration::from_millis(25));
            }
        });
        let _guard = ScopeChildGuard::new(Arc::clone(&watcher_done), Arc::clone(&child_slot));

        if let Some(stdout) = stdout_pipe {
            stream_stdout_lines(
                stdout,
                &child_slot,
                deadline,
                stop,
                &timed_out_flag,
                &mut on_line,
            );
        }

        watcher_done.store(true, Ordering::Release);
        let _ = wd.join();
        if let Some((mut c, _tree)) = child_slot
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
        {
            exit_status = c.wait().ok();
        }
    });

    let _ = stdin_handle.join();
    let stderr_tail = stderr_handle.join().unwrap_or_default();
    Ok(ProcessRunReport {
        exit_status,
        stderr_tail,
        cancelled: cancelled_flag.load(Ordering::Acquire) || stop.is_stopped(),
        timed_out: timed_out_flag.load(Ordering::Acquire),
    })
}

/// Reads one newline-delimited line up to `cap_bytes` (draining any excess bytes up to `\n` so
/// subsequent lines stay aligned without unbounded memory growth).
pub(crate) fn read_bounded_line<R: BufRead>(
    reader: &mut R,
    out: &mut Vec<u8>,
    cap_bytes: usize,
) -> std::io::Result<usize> {
    let mut total = 0usize;
    loop {
        let available = match reader.fill_buf() {
            Ok(buf) => buf,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        if available.is_empty() {
            return Ok(total);
        }
        let newline_pos = available.iter().position(|&b| b == b'\n');
        let consume = newline_pos.map_or(available.len(), |pos| pos + 1);
        let remaining_cap = cap_bytes.saturating_sub(out.len());
        let copy_len = consume.min(remaining_cap);
        if copy_len > 0 {
            out.extend_from_slice(&available[..copy_len]);
        }
        reader.consume(consume);
        total = total.saturating_add(consume);
        if newline_pos.is_some() {
            return Ok(total);
        }
    }
}

pub(crate) fn kill_child(slot: &ChildSlot) {
    let mut guard = slot
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((child, tree)) = guard.as_mut() {
        let _ = tree.kill_tree();
        let _ = child.kill();
    }
}

pub(crate) fn sanitize_single_line(raw: &str, max_chars: usize) -> String {
    raw.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(max_chars)
        .collect::<String>()
        .trim()
        .to_owned()
}

pub(crate) fn emit_post_run_diff(
    req: &ExternalCliRequest,
    stop: &RunStop,
    sink: &dyn AgentEventSink,
) {
    if stop.is_stopped() {
        return;
    }
    if let Ok(summary) = diff_summary(&req.worktree_root, req.base_commit.as_deref(), stop)
        && !summary.files.is_empty()
    {
        let files_changed = u32::try_from(summary.files.len()).unwrap_or(u32::MAX);
        sink.emit(AgentEvent::DiffUpdated {
            run_id: req.run_id.clone(),
            thread_id: req.thread_id.clone(),
            files_changed,
            insertions: summary.total_insertions,
            deletions: summary.total_deletions,
        });
    }
}

pub(crate) fn emit_terminal_events(
    req: &ExternalCliRequest,
    sink: &dyn AgentEventSink,
    started_at: Instant,
    status: RunStatus,
    error_code: Option<&str>,
    error_message: Option<&str>,
) {
    let duration_ms = u64::try_from(started_at.elapsed().as_millis()).unwrap_or(u64::MAX);
    if let Some(msg) = error_message {
        sink.emit(AgentEvent::Error {
            run_id: req.run_id.clone(),
            code: error_code.unwrap_or("cli_error").to_owned(),
            message: msg.to_owned(),
            recoverable: false,
        });
    }
    sink.emit(AgentEvent::TurnCompleted {
        run_id: req.run_id.clone(),
        thread_id: req.thread_id.clone(),
        status,
        duration_ms,
    });
    sink.emit(AgentEvent::StatusChanged {
        run_id: req.run_id.clone(),
        thread_id: req.thread_id.clone(),
        status,
        detail: error_code.map(str::to_owned),
    });
}
