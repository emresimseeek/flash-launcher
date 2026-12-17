//! Local AI agent CLI execution (`claude`, `codex`, `agy`).
//!
//! - Invokes binaries strictly via `std::process::Command` argv (never through a shell).
//! - Passes system instructions and user prompts over stdin (never in argv) so prompts, profiles,
//!   and local memories never appear in process listings.
//! - Prompts, stdout, and stderr are never logged.
//! - Zero background threads at startup; `--version` probes run only on demand with a 1.5s cap.

use std::collections::HashMap;
use std::env;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{AiError, AiProviderKind, AiRequest, AiRole, StreamTurnResult};

const CLI_PROBE_TIMEOUT: Duration = Duration::from_millis(1_500);
const CLI_STREAM_TIMEOUT: Duration = Duration::from_secs(180);
const CANCEL_POLL_INTERVAL: Duration = Duration::from_millis(50);
const MAX_VERSION_CHARS: usize = 80;
const MAX_STDERR_BYTES: usize = 4_096;
const MAX_ERROR_CHARS: usize = 240;
#[cfg(unix)]
const MAX_NVM_VERSIONS_PROBED: usize = 16;

/// On-demand probe status for one local AI agent CLI provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CliProviderInfo {
    /// CLI provider kind.
    pub provider: AiProviderKind,
    /// True when the allowlisted binary was found on `PATH` or standard install locations.
    pub installed: bool,
    /// First non-empty line returned by `<binary> --version` (sanitized), if available.
    pub version: Option<String>,
}

/// Resolves the allowlisted CLI binary for `provider` across `PATH` and standard install dirs.
///
/// Performs filesystem metadata checks only (never spawns a subprocess).
#[must_use]
pub fn resolve_cli_binary(provider: AiProviderKind) -> Option<PathBuf> {
    let name = provider.cli_binary_name()?;
    resolve_binary_in_dirs(name, &candidate_search_dirs())
}

fn resolve_binary_in_dirs(name: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    for dir in dirs {
        if let Some(found) = find_executable_in_dir(dir, name) {
            return Some(found);
        }
    }
    None
}

fn candidate_search_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(path_os) = env::var_os("PATH") {
        dirs.extend(env::split_paths(&path_os));
    }

    #[cfg(unix)]
    {
        dirs.push(PathBuf::from("/opt/homebrew/bin"));
        dirs.push(PathBuf::from("/usr/local/bin"));
        if let Some(home) = env::var_os("HOME").map(PathBuf::from) {
            dirs.push(home.join(".local/bin"));
            dirs.push(home.join(".npm-global/bin"));
            dirs.push(home.join(".bun/bin"));
            append_nvm_node_bins(&home, &mut dirs);
        }
    }

    #[cfg(windows)]
    {
        if let Some(appdata) = env::var_os("APPDATA").map(PathBuf::from) {
            dirs.push(appdata.join("npm"));
        }
        if let Some(local_appdata) = env::var_os("LOCALAPPDATA").map(PathBuf::from) {
            dirs.push(local_appdata.join("Programs"));
        }
        if let Some(profile) = env::var_os("USERPROFILE").map(PathBuf::from) {
            dirs.push(profile.join(".local").join("bin"));
            dirs.push(profile.join(".npm-global").join("bin"));
            dirs.push(profile.join(".bun").join("bin"));
        }
    }

    dirs
}

#[cfg(unix)]
fn append_nvm_node_bins(home: &Path, dirs: &mut Vec<PathBuf>) {
    let nvm_root = home.join(".nvm/versions/node");
    let Ok(entries) = fs::read_dir(&nvm_root) else {
        return;
    };
    let mut versions: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path().join("bin"))
        .take(MAX_NVM_VERSIONS_PROBED)
        .collect();
    versions.sort();
    versions.reverse();
    dirs.extend(versions);
}

fn find_executable_in_dir(dir: &Path, name: &str) -> Option<PathBuf> {
    #[cfg(windows)]
    let candidates = [
        dir.join(format!("{name}.exe")),
        dir.join(format!("{name}.cmd")),
        dir.join(format!("{name}.bat")),
        dir.join(name),
    ];
    #[cfg(not(windows))]
    let candidates = [dir.join(name)];

    candidates.into_iter().find(|p| is_executable_file(p))
}

fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.is_file() && meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        meta.is_file()
    }
}

/// Probes one CLI provider with `--version` (bounded to 1.5 seconds).
#[must_use]
pub fn detect_cli_provider(provider: AiProviderKind) -> CliProviderInfo {
    let Some(bin) = resolve_cli_binary(provider) else {
        return CliProviderInfo {
            provider,
            installed: false,
            version: None,
        };
    };
    let version = probe_binary_version(&bin, CLI_PROBE_TIMEOUT);
    CliProviderInfo {
        provider,
        installed: true,
        version,
    }
}

/// Probes all supported local AI CLI providers (`claude`, `codex`, `agy`) on demand.
#[must_use]
pub fn detect_cli_providers() -> Vec<CliProviderInfo> {
    [
        AiProviderKind::ClaudeCli,
        AiProviderKind::CodexCli,
        AiProviderKind::AgyCli,
    ]
    .into_iter()
    .map(detect_cli_provider)
    .collect()
}

fn probe_binary_version(bin: &Path, timeout: Duration) -> Option<String> {
    let mut cmd = new_silent_command(bin);
    cmd.arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().ok()?;
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                if started.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                thread::sleep(Duration::from_millis(20));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let mut out = String::new();
    if let Some(stdout) = child.stdout.take() {
        let _ = stdout.take(1024).read_to_string(&mut out);
    }
    let first = out.lines().map(str::trim).find(|l| !l.is_empty())?;
    let clean = sanitize_line(first, MAX_VERSION_CHARS);
    if clean.is_empty() { None } else { Some(clean) }
}

/// Streams a chat completion from a local AI CLI binary (`claude`, `codex`, `agy`).
pub fn stream_cli_chat<F>(
    req: &AiRequest,
    cancel: &AtomicBool,
    on_text: F,
) -> Result<StreamTurnResult, AiError>
where
    F: FnMut(&str) -> bool,
{
    if !req.provider.is_cli() {
        return Err(AiError::InvalidRequest("expected CLI AI provider"));
    }
    if req.messages.is_empty() {
        return Err(AiError::InvalidRequest("messages must not be empty"));
    }
    let bin = resolve_cli_binary(req.provider).ok_or_else(|| {
        AiError::Protocol(format!(
            "{} binary not found on PATH",
            req.provider.display_name()
        ))
    })?;
    let args = build_cli_args(req);
    let stdin_payload = format_cli_prompt(req);
    stream_cli_process(
        req.provider,
        &bin,
        &args,
        &stdin_payload,
        cancel,
        CLI_STREAM_TIMEOUT,
        on_text,
    )
}

fn build_cli_args(req: &AiRequest) -> Vec<String> {
    let model = req.model.trim();
    let explicit_model = !model.is_empty() && !model.eq_ignore_ascii_case("default");

    match req.provider {
        AiProviderKind::ClaudeCli => {
            let mut args = vec![
                "-p".into(),
                "--output-format".into(),
                "stream-json".into(),
                "--verbose".into(),
                "--include-partial-messages".into(),
                "--no-session-persistence".into(),
                "--tools".into(),
                String::new(),
            ];
            if explicit_model {
                args.push("--model".into());
                args.push(model.to_owned());
            }
            args
        }
        AiProviderKind::AgyCli => {
            let mut args = vec![
                "--print".into(),
                "--output-format".into(),
                "stream-json".into(),
                "--disable-slash-commands".into(),
            ];
            if explicit_model {
                args.push("--model".into());
                args.push(model.to_owned());
            }
            args
        }
        AiProviderKind::CodexCli => {
            let mut args = vec![
                "exec".into(),
                "--json".into(),
                "--skip-git-repo-check".into(),
            ];
            if explicit_model {
                args.push("--model".into());
                args.push(model.to_owned());
            }
            args.push("-".into());
            args
        }
        _ => Vec::new(),
    }
}

fn format_cli_prompt(req: &AiRequest) -> String {
    let mut out = String::new();
    let sys = req.system_prompt.trim();
    if !sys.is_empty() {
        out.push_str("System instructions:\n");
        out.push_str(sys);
        out.push_str("\n\n");
    }

    if req.messages.len() == 1 && req.messages[0].role == AiRole::User {
        out.push_str(&req.messages[0].content);
        return out;
    }

    for (idx, msg) in req.messages.iter().enumerate() {
        if idx > 0 {
            out.push_str("\n\n");
        }
        let label = match msg.role {
            AiRole::System => "System",
            AiRole::User => "User",
            AiRole::Assistant => "Assistant",
            AiRole::Tool => "Tool",
        };
        out.push_str(label);
        out.push_str(":\n");
        out.push_str(&msg.content);
    }
    out
}

fn stream_cli_process<F>(
    provider: AiProviderKind,
    bin: &Path,
    args: &[String],
    stdin_payload: &str,
    cancel: &AtomicBool,
    timeout: Duration,
    on_text: F,
) -> Result<StreamTurnResult, AiError>
where
    F: FnMut(&str) -> bool,
{
    if cancel.load(Ordering::Acquire) {
        return Ok(StreamTurnResult {
            finished: false,
            tool_calls: Vec::new(),
            usage: None,
        });
    }

    let mut cmd = new_silent_command(bin);
    cmd.args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd.spawn().map_err(|err| {
        AiError::Protocol(format!(
            "failed to launch {}: {err}",
            provider.display_name()
        ))
    })?;

    let child_stdin = child.stdin.take();
    let child_stderr = child.stderr.take();
    let child_stdout = child
        .stdout
        .take()
        .ok_or_else(|| AiError::Protocol("CLI stdout unavailable".into()))?;

    let child_slot = Mutex::new(Some(child));
    let done = AtomicBool::new(false);
    let timed_out = AtomicBool::new(false);
    let started = Instant::now();

    let (read_outcome, stderr_text) = thread::scope(|scope| {
        let _stdin_h = scope.spawn(|| {
            if let Some(mut stdin) = child_stdin {
                let _ = stdin.write_all(stdin_payload.as_bytes());
                let _ = stdin.flush();
            }
        });
        let stderr_h = scope.spawn(|| {
            let mut buf = Vec::new();
            if let Some(stderr) = child_stderr {
                let _ = stderr.take(MAX_STDERR_BYTES as u64).read_to_end(&mut buf);
            }
            String::from_utf8_lossy(&buf).into_owned()
        });
        let _watch_h = scope.spawn(|| {
            while !done.load(Ordering::Acquire) {
                if cancel.load(Ordering::Acquire) {
                    kill_child_now(&child_slot);
                    return;
                }
                if started.elapsed() >= timeout {
                    timed_out.store(true, Ordering::Release);
                    kill_child_now(&child_slot);
                    return;
                }
                thread::sleep(CANCEL_POLL_INTERVAL);
            }
        });

        let outcome = read_cli_stdout(provider, child_stdout, &child_slot, cancel, on_text);
        done.store(true, Ordering::Release);
        let err_out = stderr_h.join().unwrap_or_default();
        (outcome, err_out)
    });

    let exit_status = take_and_wait_child(&child_slot);
    finalize_cli_stream(
        provider,
        read_outcome,
        &stderr_text,
        exit_status,
        cancel.load(Ordering::Acquire),
        timed_out.load(Ordering::Acquire),
        timeout,
    )
}

enum ReadStop {
    Eof,
    Cancelled,
    CallbackStopped,
    StreamError(String),
}

struct ReadOutcome {
    got_done: bool,
    emitted_any: bool,
    stop: ReadStop,
}

fn read_cli_stdout<F>(
    provider: AiProviderKind,
    stdout: std::process::ChildStdout,
    child_slot: &Mutex<Option<Child>>,
    cancel: &AtomicBool,
    mut on_text: F,
) -> ReadOutcome
where
    F: FnMut(&str) -> bool,
{
    let mut parser = CliStreamParser::new(provider);
    let mut reader = BufReader::new(stdout);
    let mut line = String::new();
    let mut got_done = false;
    let mut stop = ReadStop::Eof;

    loop {
        if cancel.load(Ordering::Acquire) {
            stop = ReadStop::Cancelled;
            kill_child_now(child_slot);
            break;
        }
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {
                if cancel.load(Ordering::Acquire) {
                    stop = ReadStop::Cancelled;
                    kill_child_now(child_slot);
                    break;
                }
                match parser.parse_line(&line) {
                    Ok(events) => {
                        let mut stopped_by_cb = false;
                        for event in events {
                            match event {
                                CliLineEvent::Text(chunk) => {
                                    if !on_text(&chunk) {
                                        stopped_by_cb = true;
                                        kill_child_now(child_slot);
                                        break;
                                    }
                                }
                                CliLineEvent::Done => {
                                    got_done = true;
                                }
                            }
                        }
                        if stopped_by_cb {
                            stop = ReadStop::CallbackStopped;
                            break;
                        }
                    }
                    Err(msg) => {
                        stop = ReadStop::StreamError(msg);
                        kill_child_now(child_slot);
                        break;
                    }
                }
            }
        }
    }
    ReadOutcome {
        got_done,
        emitted_any: parser.emitted_any(),
        stop,
    }
}

fn finalize_cli_stream(
    provider: AiProviderKind,
    outcome: ReadOutcome,
    stderr_text: &str,
    exit_status: Option<std::process::ExitStatus>,
    cancel_flag: bool,
    timed_out: bool,
    timeout: Duration,
) -> Result<StreamTurnResult, AiError> {
    if cancel_flag
        || matches!(
            outcome.stop,
            ReadStop::Cancelled | ReadStop::CallbackStopped
        )
    {
        return Ok(StreamTurnResult {
            finished: false,
            tool_calls: Vec::new(),
            usage: None,
        });
    }
    if timed_out {
        return Err(AiError::Protocol(format!(
            "{} timed out after {}s",
            provider.display_name(),
            timeout.as_secs()
        )));
    }
    if let ReadStop::StreamError(msg) = outcome.stop {
        return Err(AiError::Protocol(msg));
    }
    if let Some(status) = exit_status
        && !status.success()
        && !outcome.got_done
        && !outcome.emitted_any
    {
        let detail = sanitize_line(stderr_text, MAX_ERROR_CHARS);
        let msg = if detail.is_empty() {
            format!(
                "{} exited with status {}",
                provider.display_name(),
                status.code().unwrap_or(-1)
            )
        } else {
            detail
        };
        return Err(AiError::Protocol(msg));
    }

    Ok(StreamTurnResult {
        finished: true,
        tool_calls: Vec::new(),
        usage: None,
    })
}

fn kill_child_now(slot: &Mutex<Option<Child>>) {
    let child = slot
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take();
    if let Some(mut c) = child {
        let _ = c.kill();
        let _ = c.wait();
    }
}

fn take_and_wait_child(slot: &Mutex<Option<Child>>) -> Option<std::process::ExitStatus> {
    let child = slot
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take()?;
    let mut child = child;
    child.wait().ok()
}

fn new_silent_command(bin: &Path) -> Command {
    let cmd = Command::new(bin);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let mut cmd = cmd;
        cmd.creation_flags(CREATE_NO_WINDOW);
        cmd
    }
    #[cfg(not(windows))]
    {
        cmd
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum CliLineEvent {
    Text(String),
    Done,
}

/// Stateful per-stream NDJSON line parser for `claude`, `codex`, and `agy`.
struct CliStreamParser {
    provider: AiProviderKind,
    saw_partial: bool,
    saw_any_text: bool,
    last_assistant_text: String,
    codex_items: HashMap<String, String>,
}

impl CliStreamParser {
    fn new(provider: AiProviderKind) -> Self {
        Self {
            provider,
            saw_partial: false,
            saw_any_text: false,
            last_assistant_text: String::new(),
            codex_items: HashMap::new(),
        }
    }

    const fn emitted_any(&self) -> bool {
        self.saw_any_text
    }

    fn parse_line(&mut self, raw: &str) -> Result<Vec<CliLineEvent>, String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Ok(Vec::new());
        }
        match self.provider {
            AiProviderKind::ClaudeCli => self.parse_claude_line(trimmed),
            AiProviderKind::AgyCli => self.parse_agy_line(trimmed),
            AiProviderKind::CodexCli => self.parse_codex_line(trimmed),
            _ => Ok(Vec::new()),
        }
    }

    fn parse_claude_line(&mut self, line: &str) -> Result<Vec<CliLineEvent>, String> {
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            return Ok(Vec::new());
        };
        match v.get("type").and_then(Value::as_str) {
            Some("stream_event") => {
                if let Some(ev) = v.get("event")
                    && ev.get("type").and_then(Value::as_str) == Some("content_block_delta")
                    && let Some(delta) = ev.get("delta")
                    && delta.get("type").and_then(Value::as_str) == Some("text_delta")
                    && let Some(text) = delta.get("text").and_then(Value::as_str)
                    && !text.is_empty()
                {
                    self.saw_partial = true;
                    self.saw_any_text = true;
                    return Ok(vec![CliLineEvent::Text(text.to_owned())]);
                }
                Ok(Vec::new())
            }
            Some("assistant") => {
                if self.saw_partial {
                    return Ok(Vec::new());
                }
                let combined =
                    extract_content_array_text(v.get("message").and_then(|m| m.get("content")));
                if combined.is_empty() {
                    return Ok(Vec::new());
                }
                let delta = incremental_suffix(&self.last_assistant_text, &combined);
                self.last_assistant_text = combined;
                if delta.is_empty() {
                    Ok(Vec::new())
                } else {
                    self.saw_any_text = true;
                    Ok(vec![CliLineEvent::Text(delta)])
                }
            }
            Some("result") => {
                if v.get("is_error").and_then(Value::as_bool) == Some(true) {
                    return Err(extract_cli_error(&v, "Claude CLI returned an error"));
                }
                let mut out = Vec::new();
                if !self.saw_any_text
                    && let Some(text) = v.get("result").and_then(Value::as_str)
                    && !text.is_empty()
                {
                    self.saw_any_text = true;
                    out.push(CliLineEvent::Text(text.to_owned()));
                }
                out.push(CliLineEvent::Done);
                Ok(out)
            }
            Some("error") => Err(extract_cli_error(&v, "Claude CLI stream error")),
            _ => Ok(Vec::new()),
        }
    }

    fn parse_agy_line(&mut self, line: &str) -> Result<Vec<CliLineEvent>, String> {
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            let chunk = if self.saw_any_text {
                format!("\n{line}")
            } else {
                line.to_owned()
            };
            self.saw_any_text = true;
            return Ok(vec![CliLineEvent::Text(chunk)]);
        };

        if v.get("is_error").and_then(Value::as_bool) == Some(true)
            || v.get("type").and_then(Value::as_str) == Some("error")
        {
            return Err(extract_cli_error(&v, "Agy CLI returned an error"));
        }

        if v.get("type").and_then(Value::as_str) == Some("result") {
            let mut out = Vec::new();
            if !self.saw_any_text {
                let fallback = v
                    .get("result")
                    .or_else(|| v.get("text"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if !fallback.is_empty() {
                    self.saw_any_text = true;
                    out.push(CliLineEvent::Text(fallback.to_owned()));
                }
            }
            out.push(CliLineEvent::Done);
            return Ok(out);
        }

        if let Some(delta_text) = v
            .get("event")
            .and_then(|e| e.get("delta"))
            .and_then(|d| d.get("text"))
            .or_else(|| v.get("delta").and_then(|d| d.get("text")))
            .and_then(Value::as_str)
            && !delta_text.is_empty()
        {
            self.saw_partial = true;
            self.saw_any_text = true;
            return Ok(vec![CliLineEvent::Text(delta_text.to_owned())]);
        }

        if !self.saw_partial {
            let msg_text =
                extract_content_array_text(v.get("message").and_then(|m| m.get("content")));
            if !msg_text.is_empty() {
                let delta = incremental_suffix(&self.last_assistant_text, &msg_text);
                self.last_assistant_text = msg_text;
                if !delta.is_empty() {
                    self.saw_any_text = true;
                    return Ok(vec![CliLineEvent::Text(delta)]);
                }
                return Ok(Vec::new());
            }
        }

        if let Some(text) = v
            .get("text")
            .or_else(|| v.get("content"))
            .and_then(Value::as_str)
            && !text.is_empty()
        {
            self.saw_any_text = true;
            return Ok(vec![CliLineEvent::Text(text.to_owned())]);
        }

        Ok(Vec::new())
    }

    fn parse_codex_line(&mut self, line: &str) -> Result<Vec<CliLineEvent>, String> {
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            return Ok(Vec::new());
        };
        match v.get("type").and_then(Value::as_str) {
            Some("agent_message_delta" | "item.agentMessage.delta") => {
                if let Some(text) = v
                    .get("delta")
                    .or_else(|| v.get("text"))
                    .and_then(Value::as_str)
                    && !text.is_empty()
                {
                    self.saw_partial = true;
                    self.saw_any_text = true;
                    return Ok(vec![CliLineEvent::Text(text.to_owned())]);
                }
                Ok(Vec::new())
            }
            Some("item.updated" | "item.completed") => {
                let Some(item) = v.get("item") else {
                    return Ok(Vec::new());
                };
                if item.get("type").and_then(Value::as_str) != Some("agent_message") {
                    return Ok(Vec::new());
                }
                if self.saw_partial {
                    return Ok(Vec::new());
                }
                let text = item.get("text").and_then(Value::as_str).map_or_else(
                    || extract_content_array_text(item.get("content")),
                    str::to_owned,
                );
                if text.is_empty() {
                    return Ok(Vec::new());
                }
                let item_id = item
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or("default")
                    .to_owned();
                let prev = self.codex_items.get(&item_id).map_or("", String::as_str);
                let delta = incremental_suffix(prev, &text);
                self.codex_items.insert(item_id, text);
                if delta.is_empty() {
                    Ok(Vec::new())
                } else {
                    self.saw_any_text = true;
                    Ok(vec![CliLineEvent::Text(delta)])
                }
            }
            Some("turn.completed") => Ok(vec![CliLineEvent::Done]),
            Some("turn.failed" | "error") => {
                Err(extract_cli_error(&v, "Codex CLI returned an error"))
            }
            _ => Ok(Vec::new()),
        }
    }
}

fn extract_content_array_text(content: Option<&Value>) -> String {
    let Some(val) = content else {
        return String::new();
    };
    if let Some(s) = val.as_str() {
        return s.to_owned();
    }
    let Some(arr) = val.as_array() else {
        return String::new();
    };
    let mut combined = String::new();
    for part in arr {
        let kind = part.get("type").and_then(Value::as_str);
        if matches!(kind, None | Some("text" | "output_text"))
            && let Some(t) = part.get("text").and_then(Value::as_str)
        {
            combined.push_str(t);
        }
    }
    combined
}

fn incremental_suffix(prev: &str, full: &str) -> String {
    if full == prev {
        return String::new();
    }
    if let Some(rest) = full.strip_prefix(prev) {
        return rest.to_owned();
    }
    full.to_owned()
}

fn extract_cli_error(v: &Value, fallback: &str) -> String {
    let raw = v
        .get("error")
        .and_then(|e| {
            e.get("message")
                .and_then(Value::as_str)
                .or_else(|| e.as_str())
        })
        .or_else(|| v.get("message").and_then(Value::as_str))
        .or_else(|| v.get("result").and_then(Value::as_str))
        .unwrap_or(fallback);
    let clean = sanitize_line(raw, MAX_ERROR_CHARS);
    if clean.is_empty() {
        fallback.to_owned()
    } else {
        clean
    }
}

fn sanitize_line(raw: &str, max_chars: usize) -> String {
    let single_line: String = raw
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(max_chars)
        .collect();
    single_line.trim().to_owned()
}

#[cfg(test)]
#[path = "cli_tests.rs"]
mod tests;
