//! Single-instance Unix socket IPC (`flash-linux`, `flash-linux toggle`, `flash-linux quit`).

use std::env;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IpcCommand {
    Toggle(Option<String>),
    Show(Option<String>),
    Hotkey(String),
    HotkeyRelease(String),
    Settings,
    Notes(Option<String>),
    Calendar(Option<String>),
    Quit,
}

/// Computes a short runtime socket path scoped to `data_dir` so `--data-dir <tmp>`
/// never collides with the user's running instance.
pub fn socket_path(data_dir: &Path) -> PathBuf {
    let runtime = env::var_os("XDG_RUNTIME_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(env::temp_dir);
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in data_dir.to_string_lossy().as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    runtime.join(format!("flash-linux-{hash:016x}.sock"))
}

/// Sends a command to an already-running instance and reads an optional error reply.
/// Returns `Ok(true)` if delivered and accepted, `Ok(false)` if no instance is listening,
/// or `Err(msg)` if the running instance rejected the command (e.g. unknown monitor).
pub fn send_command(sock: &Path, cmd: IpcCommand) -> Result<bool, String> {
    let Ok(mut stream) = UnixStream::connect(sock) else {
        return Ok(false);
    };
    let _ = stream.set_write_timeout(Some(Duration::from_secs(1)));
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let line = match cmd {
        IpcCommand::Toggle(Some(mon)) => format!("toggle {mon}\n"),
        IpcCommand::Toggle(None) => "toggle\n".to_owned(),
        IpcCommand::Show(Some(mon)) => format!("show {mon}\n"),
        IpcCommand::Show(None) => "show\n".to_owned(),
        IpcCommand::Hotkey(combo) => format!("hotkey {combo}\n"),
        IpcCommand::HotkeyRelease(combo) => format!("hotkey-release {combo}\n"),
        IpcCommand::Settings => "settings\n".to_owned(),
        IpcCommand::Notes(Some(target)) => format!("notes {target}\n"),
        IpcCommand::Notes(None) => "notes\n".to_owned(),
        IpcCommand::Calendar(Some(key)) => format!("calendar {key}\n"),
        IpcCommand::Calendar(None) => "calendar\n".to_owned(),
        IpcCommand::Quit => "quit\n".to_owned(),
    };
    if stream.write_all(line.as_bytes()).is_err() {
        return Ok(false);
    }
    let _ = stream.flush();
    let mut reply = String::new();
    let _ = BufReader::new(stream).read_line(&mut reply);
    let trimmed = reply.trim();
    if let Some(err) = trimmed.strip_prefix("ERR ") {
        return Err(err.to_owned());
    }
    Ok(true)
}

/// Tells whether an instance answers on `sock`.
pub fn is_running(sock: &Path) -> bool {
    UnixStream::connect(sock).is_ok()
}

/// Binds the control socket (removing a stale socket if nobody listens on it) and spawns
/// a listener thread that forwards commands (with reply channel) over `tx`.
pub fn bind_listener(
    sock: &Path,
    tx: mpsc::Sender<(IpcCommand, mpsc::Sender<Result<(), String>>)>,
) -> Result<SocketGuard, String> {
    if sock.exists() {
        if is_running(sock) {
            return Err("Flash is already running for this data directory".to_owned());
        }
        let _ = fs::remove_file(sock);
    }
    if let Some(parent) = sock.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let listener = UnixListener::bind(sock)
        .map_err(|e| format!("Failed to bind IPC socket {}: {e}", sock.display()))?;
    let path_owned = sock.to_path_buf();
    thread::Builder::new()
        .name("flash-ipc".to_owned())
        .spawn(move || {
            for incoming in listener.incoming() {
                let Ok(mut stream) = incoming else {
                    break;
                };
                let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
                let _ = stream.set_write_timeout(Some(Duration::from_secs(1)));
                let mut line = String::new();
                if BufReader::new(&stream).read_line(&mut line).is_ok() {
                    let cmd = parse_command(line.trim());
                    if let Some(cmd) = cmd {
                        let (rtx, rrx) = mpsc::channel();
                        if tx.send((cmd, rtx)).is_err() {
                            break;
                        }
                        let resp = match rrx.recv_timeout(Duration::from_secs(2)) {
                            Ok(Ok(())) => "OK\n".to_owned(),
                            Ok(Err(msg)) => format!("ERR {msg}\n"),
                            Err(_) => "OK\n".to_owned(),
                        };
                        let _ = stream.write_all(resp.as_bytes());
                        let _ = stream.flush();
                    }
                }
            }
        })
        .map_err(|e| format!("Failed to start IPC thread: {e}"))?;
    Ok(SocketGuard { path: path_owned })
}

fn parse_command(raw: &str) -> Option<IpcCommand> {
    let mut parts = raw.splitn(2, ' ');
    let verb = parts.next()?;
    let arg = parts
        .next()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    match verb {
        "toggle" => Some(IpcCommand::Toggle(arg)),
        "show" => Some(IpcCommand::Show(arg)),
        "hotkey" => arg
            .and_then(|c| flash_core::hotkey::canonical(&c).ok())
            .map(IpcCommand::Hotkey),
        "hotkey-release" => arg
            .and_then(|c| flash_core::hotkey::canonical(&c).ok())
            .map(IpcCommand::HotkeyRelease),
        "settings" => Some(IpcCommand::Settings),
        "notes" => Some(IpcCommand::Notes(arg)),
        "calendar" => Some(IpcCommand::Calendar(arg)),
        "quit" => Some(IpcCommand::Quit),
        _ => None,
    }
}

pub struct SocketGuard {
    path: PathBuf,
}

impl Drop for SocketGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}
