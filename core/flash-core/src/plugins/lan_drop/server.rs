//! On-demand, PIN-protected, single-file local HTTP server (`std::net::TcpListener`).

use std::fs::{self, File};
use std::io::{ErrorKind, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use ring::rand::{SecureRandom, SystemRandom};

use crate::error::Error;
use crate::search::Shared;
use crate::sync::lock;

/// Default share lifetime (5 minutes).
pub const DEFAULT_SHARE_TTL_SECS: u64 = 300;
/// Maximum file size allowed for one LAN Drop share (256 MiB).
pub const MAX_SHARE_BYTES: u64 = 256 * 1024 * 1024;
/// Maximum completed downloads before the share automatically closes.
pub const MAX_SHARE_DOWNLOADS: usize = 10;
/// Wrong PINs a share accepts before it closes. A 6-digit PIN with five guesses leaves a
/// guesser a 1 in 200,000 chance; a mistyped link costs the sender one restart.
pub const MAX_PIN_FAILURES: usize = 5;

/// Whole request head a client may send. Browsers share localhost cookies across ports, so a
/// head can carry kilobytes of cookies set by other local apps.
const MAX_REQUEST_HEAD_BYTES: usize = 16 * 1024;
const REQUEST_READ_CHUNK_BYTES: usize = 512;
const STREAM_CHUNK_BYTES: usize = 64 * 1024;
/// Time a client gets to send its request head. A browser sends it at once; a client that
/// trickles bytes must not keep the single-connection server busy.
const REQUEST_BUDGET: Duration = Duration::from_secs(5);
/// Total time one connection may take, download included: the largest share (256 MiB) still
/// fits at 1.5 MB/s, while a reader that drains slowly cannot hold the server for the share's
/// whole lifetime.
const CONNECTION_BUDGET: Duration = Duration::from_secs(180);
/// Longest single write that may make no progress before the client counts as gone.
const WRITE_STALL_LIMIT: Duration = Duration::from_secs(10);
/// Time a finished reply waits for the client to close its side. A browser closes at once after
/// a `Connection: close` reply; one that does not cannot hold the single-connection server
/// longer than this.
const CLOSE_LINGER: Duration = Duration::from_secs(2);
/// Idle wait between non-blocking accept attempts.
const ACCEPT_IDLE_WAIT: Duration = Duration::from_millis(25);

/// Public snapshot of an active LAN Drop share.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveShareInfo {
    /// Shared file path.
    pub file_path: PathBuf,
    /// Sanitized file name advertised in `Content-Disposition`.
    pub file_name: String,
    /// File length in bytes.
    pub bytes: u64,
    /// Bound socket address (port is ephemeral).
    pub addr: SocketAddr,
    /// 6-digit one-time PIN embedded in the URL path.
    pub pin: String,
    /// Ready-to-share URL (`http://<ip>:<port>/d/<pin>`), also suitable as QR payload.
    pub url: String,
    /// Number of completed downloads so far.
    pub downloads: usize,
}

/// Bounds of one share.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ShareLimits {
    /// Lifetime of the share.
    pub(crate) ttl: Duration,
    /// Completed downloads before the share closes.
    pub(crate) max_downloads: usize,
    /// Time a client gets to send its request head.
    pub(crate) request_budget: Duration,
    /// Total time one connection may take.
    pub(crate) connection_budget: Duration,
}

impl ShareLimits {
    fn new(ttl_secs: u64, max_downloads: usize) -> Self {
        Self {
            ttl: Duration::from_secs(ttl_secs.max(1)),
            max_downloads: max_downloads.max(1),
            request_budget: REQUEST_BUDGET,
            connection_budget: CONNECTION_BUDGET,
        }
    }
}

/// State the serving thread shares with whoever stops it.
struct ShareControl {
    is_stopping: AtomicBool,
    downloads: AtomicUsize,
    // A second handle to the connection being served, so stopping can end a blocked read or
    // write at once instead of waiting out its deadline.
    client: Mutex<Option<TcpStream>>,
}

impl ShareControl {
    fn new() -> Self {
        Self {
            is_stopping: AtomicBool::new(false),
            downloads: AtomicUsize::new(0),
            client: Mutex::new(None),
        }
    }

    fn is_stopping(&self) -> bool {
        self.is_stopping.load(Ordering::Acquire)
    }

    // The flag and the client slot change under one lock, so a connection accepted while a stop
    // runs is either refused here or shut down by `stop`.
    fn begin_client(&self, stream: &TcpStream) -> bool {
        let mut client = lock(&self.client);
        if self.is_stopping() {
            return false;
        }
        *client = stream.try_clone().ok();
        true
    }

    fn end_client(&self) {
        lock(&self.client).take();
    }

    fn stop(&self) {
        let mut client = lock(&self.client);
        self.is_stopping.store(true, Ordering::Release);
        if let Some(stream) = client.take() {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }
}

struct RunningShare {
    info: ActiveShareInfo,
    control: Arc<ShareControl>,
    handle: Option<JoinHandle<()>>,
}

impl RunningShare {
    fn shutdown(&mut self) {
        self.control.stop();
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for RunningShare {
    fn drop(&mut self) {
        self.shutdown();
    }
}

type ShareSlot = Arc<Mutex<Option<RunningShare>>>;

/// Clears the share from the state when its serving thread ends for any reason, so a new share
/// can start and the launcher stops showing a dead link.
struct ClearOnExit {
    slot: ShareSlot,
    control: Arc<ShareControl>,
    search: Arc<Shared>,
}

impl Drop for ClearOnExit {
    fn drop(&mut self) {
        let finished = {
            let mut slot = lock(&self.slot);
            if slot
                .as_ref()
                .is_some_and(|r| Arc::ptr_eq(&r.control, &self.control))
            {
                slot.take()
            } else {
                None
            }
        };
        if let Some(mut share) = finished {
            // This is the serving thread itself: joining its own handle would never return.
            drop(share.handle.take());
            drop(share);
            self.search.mark_stale();
        }
    }
}

/// Shared state managing at most one active on-demand LAN Drop HTTP server.
pub struct LanDropState {
    home_dir: Option<PathBuf>,
    search: Arc<Shared>,
    running: ShareSlot,
}

impl std::fmt::Debug for LanDropState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let guard = lock(&self.running);
        f.debug_struct("LanDropState")
            .field("active", &guard.is_some())
            .finish_non_exhaustive()
    }
}

impl Drop for LanDropState {
    fn drop(&mut self) {
        self.stop_share();
    }
}

impl LanDropState {
    /// Creates an idle state with zero open sockets and zero background threads.
    #[must_use]
    pub(crate) fn new(home_dir: Option<PathBuf>, search: Arc<Shared>) -> Self {
        Self {
            home_dir,
            search,
            running: Arc::new(Mutex::new(None)),
        }
    }

    /// Expands a leading `~/` against `home_dir` if configured.
    #[must_use]
    pub(crate) fn expand_path(&self, raw: &str) -> PathBuf {
        let trimmed = raw.trim().trim_matches('"');
        if let Some(rest) = trimmed
            .strip_prefix("~/")
            .or_else(|| trimmed.strip_prefix("~\\"))
            && let Some(home) = &self.home_dir
        {
            return home.join(rest);
        }
        PathBuf::from(trimmed)
    }

    /// Returns a snapshot of the active share, or `None` when idle.
    #[must_use]
    pub fn active_share(&self) -> Option<ActiveShareInfo> {
        let guard = lock(&self.running);
        guard.as_ref().map(|r| {
            let mut info = r.info.clone();
            info.downloads = r.control.downloads.load(Ordering::Relaxed);
            info
        })
    }

    /// Starts a PIN-protected share for `path` on loopback (`127.0.0.1:0`) with default TTL.
    pub fn start_share(&self, path: &Path) -> Result<ActiveShareInfo, Error> {
        self.start_share_on(
            path,
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            DEFAULT_SHARE_TTL_SECS,
            MAX_SHARE_DOWNLOADS,
        )
    }

    /// Starts a PIN-protected share for `path` bound to `bind_ip:0` for `ttl_secs` and at most
    /// `max_downloads` transfers.
    pub fn start_share_on(
        &self,
        path: &Path,
        bind_ip: IpAddr,
        ttl_secs: u64,
        max_downloads: usize,
    ) -> Result<ActiveShareInfo, Error> {
        self.start_share_with(path, bind_ip, ShareLimits::new(ttl_secs, max_downloads))
    }

    /// Starts a PIN-protected share for `path` bound to `bind_ip:0` within `limits`.
    pub(crate) fn start_share_with(
        &self,
        path: &Path,
        bind_ip: IpAddr,
        limits: ShareLimits,
    ) -> Result<ActiveShareInfo, Error> {
        let meta = fs::symlink_metadata(path).map_err(|source| Error::Io {
            context: "reading file metadata for LAN Drop",
            source,
        })?;
        if meta.file_type().is_symlink() || !meta.is_file() {
            return Err(Error::InvalidArgument {
                what: "lan_drop_file",
            });
        }
        let bytes = meta.len();
        if bytes > MAX_SHARE_BYTES {
            return Err(Error::InvalidArgument {
                what: "lan_drop_size_limit",
            });
        }
        let file = SharedFile {
            path: path.to_path_buf(),
            name: sanitize_file_name(path),
            bytes,
            pin: generate_pin()?,
        };
        let listener =
            TcpListener::bind(SocketAddr::new(bind_ip, 0)).map_err(|source| Error::Io {
                context: "binding LAN Drop listener",
                source,
            })?;
        listener.set_nonblocking(true).map_err(|source| Error::Io {
            context: "configuring LAN Drop listener",
            source,
        })?;
        let addr = listener.local_addr().map_err(|source| Error::Io {
            context: "reading LAN Drop bound address",
            source,
        })?;
        let info = ActiveShareInfo {
            file_path: file.path.clone(),
            file_name: file.name.clone(),
            bytes,
            addr,
            pin: file.pin.clone(),
            url: format!("http://{}:{}/d/{}", addr.ip(), addr.port(), file.pin),
            downloads: 0,
        };

        // Stop any existing share cleanly before spawning the new one.
        self.stop_share();

        let control = Arc::new(ShareControl::new());
        let control_bg = Arc::clone(&control);
        let slot_bg = Arc::clone(&self.running);
        let search_bg = Arc::clone(&self.search);
        let deadline = Instant::now() + limits.ttl;

        // Held across the spawn, so a thread that ends at once finds its own share to clear.
        let mut slot = lock(&self.running);
        let handle = thread::Builder::new()
            .name("flash-lan-drop".to_owned())
            .spawn(move || {
                // Built on the thread: a closure dropped by a failed spawn must not take the
                // slot lock this caller holds.
                let clear_on_exit = ClearOnExit {
                    slot: slot_bg,
                    control: control_bg,
                    search: search_bg,
                };
                // Moved into a local declared after the guard, since locals drop in reverse
                // order: the port is closed before the share is reported gone.
                let listener = listener;
                serve_loop(&listener, &file, limits, deadline, &clear_on_exit.control);
            })
            .map_err(|source| Error::Io {
                context: "spawning LAN Drop thread",
                source,
            })?;
        let replaced = slot.replace(RunningShare {
            info: info.clone(),
            control,
            handle: Some(handle),
        });
        drop(slot);
        // A share another caller started meanwhile is stopped outside the lock its thread needs.
        drop(replaced);
        self.search.mark_stale();
        Ok(info)
    }

    /// Stops any active share, closing its socket and joining its thread.
    #[expect(
        clippy::must_use_candidate,
        reason = "stopping is the effect; whether a share was running only matters to some callers"
    )]
    pub fn stop_share(&self) -> bool {
        let existing = lock(&self.running).take();
        if let Some(mut running) = existing {
            running.shutdown();
            self.search.mark_stale();
            true
        } else {
            false
        }
    }
}

struct SharedFile {
    path: PathBuf,
    name: String,
    bytes: u64,
    pin: String,
}

/// What one connection amounted to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ClientOutcome {
    Served,
    WrongPin,
    Refused,
}

fn serve_loop(
    listener: &TcpListener,
    file: &SharedFile,
    limits: ShareLimits,
    deadline: Instant,
    control: &ShareControl,
) {
    let mut pin_failures = 0usize;
    while !control.is_stopping() && Instant::now() < deadline {
        if control.downloads.load(Ordering::Relaxed) >= limits.max_downloads {
            break;
        }
        match listener.accept() {
            Ok((stream, _peer)) => {
                if !control.begin_client(&stream) {
                    break;
                }
                let outcome = handle_client(stream, file, limits, control);
                control.end_client();
                match outcome {
                    ClientOutcome::Served => {
                        control.downloads.fetch_add(1, Ordering::Relaxed);
                    }
                    ClientOutcome::WrongPin => {
                        pin_failures += 1;
                        if pin_failures >= MAX_PIN_FAILURES {
                            break;
                        }
                    }
                    ClientOutcome::Refused => {}
                }
            }
            Err(err) if err.kind() == ErrorKind::WouldBlock => {
                thread::sleep(ACCEPT_IDLE_WAIT);
            }
            Err(_) => break,
        }
    }
}

fn handle_client(
    mut stream: TcpStream,
    file: &SharedFile,
    limits: ShareLimits,
    control: &ShareControl,
) -> ClientOutcome {
    let started = Instant::now();
    let request_deadline = started + limits.request_budget;
    let connection_deadline = started + limits.connection_budget;
    let mut conn = Connection {
        stream: &mut stream,
        deadline: connection_deadline,
        control,
    };
    if conn.stream.set_nonblocking(false).is_err() {
        return ClientOutcome::Refused;
    }
    let Some(line) = conn.read_request_line(request_deadline.min(connection_deadline)) else {
        return ClientOutcome::Refused;
    };

    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("");

    if method != "GET" {
        conn.write_final(
            b"HTTP/1.1 405 Method Not Allowed\r\nConnection: close\r\nContent-Length: 0\r\n\r\n",
        );
        return ClientOutcome::Refused;
    }

    let expected_path = format!("/d/{}", file.pin);
    if !constant_time_str_eq(target, &expected_path) {
        conn.write_final(
            b"HTTP/1.1 403 Forbidden\r\nConnection: close\r\nContent-Length: 9\r\n\r\nForbidden",
        );
        // Only guesses at the download path count, so a browser asking for its icon does not
        // burn an attempt.
        return if target.starts_with("/d/") {
            ClientOutcome::WrongPin
        } else {
            ClientOutcome::Refused
        };
    }

    let Ok(mut source) = File::open(&file.path) else {
        conn.write_final(
            b"HTTP/1.1 404 Not Found\r\nConnection: close\r\nContent-Length: 0\r\n\r\n",
        );
        return ClientOutcome::Refused;
    };

    let header = format!(
        "HTTP/1.1 200 OK\r\n\
         Content-Type: application/octet-stream\r\n\
         Content-Disposition: attachment; filename=\"{}\"\r\n\
         Content-Length: {}\r\n\
         Cache-Control: no-store\r\n\
         Connection: close\r\n\r\n",
        file.name, file.bytes
    );
    if !conn.write_all(header.as_bytes()) {
        return ClientOutcome::Refused;
    }

    let mut buf = vec![0u8; STREAM_CHUNK_BYTES];
    loop {
        match source.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if !conn.write_all(&buf[..n]) {
                    return ClientOutcome::Refused;
                }
            }
            Err(_) => return ClientOutcome::Refused,
        }
    }
    conn.close_after_reply();
    ClientOutcome::Served
}

/// One client connection whose every read and write ends by `deadline`.
struct Connection<'a> {
    stream: &'a mut TcpStream,
    deadline: Instant,
    control: &'a ShareControl,
}

impl Connection<'_> {
    /// Reads the request head up to its blank line and returns its first line, re-arming the
    /// read timeout with the time left before `by` on every read, so a client trickling bytes
    /// cannot stretch the wait. The whole head is read because closing a socket with received
    /// bytes still unread resets the connection on Windows and Linux, and the reset can throw
    /// away the end of the reply before the client reads it.
    fn read_request_line(&mut self, by: Instant) -> Option<String> {
        let mut line = Vec::with_capacity(REQUEST_READ_CHUNK_BYTES);
        let mut chunk = [0u8; REQUEST_READ_CHUNK_BYTES];
        while line.len() < MAX_REQUEST_HEAD_BYTES {
            let left = time_left(by)?;
            self.stream.set_read_timeout(Some(left)).ok()?;
            let n = match self.stream.read(&mut chunk) {
                Ok(0) => return None,
                Ok(n) => n,
                Err(err) if err.kind() == ErrorKind::Interrupted => continue,
                Err(_) => return None,
            };
            line.extend_from_slice(&chunk[..n]);
            if is_head_complete(&line) {
                let end = line.iter().position(|&b| b == b'\n')?;
                line.truncate(end);
                return String::from_utf8(line).ok();
            }
        }
        None
    }

    /// Writes a whole reply that ends the exchange, then closes after it.
    fn write_final(&mut self, reply: &[u8]) {
        if self.write_all(reply) {
            self.close_after_reply();
        }
    }

    /// Half-closes the write side after a complete reply, then reads off whatever the client
    /// still sends until it closes too, for at most [`CLOSE_LINGER`]. Closing with received
    /// bytes unread would reset the connection and could drop the reply's end in flight. Only
    /// called after a reply was fully written: a timed-out socket is never touched again.
    fn close_after_reply(&mut self) {
        if self.stream.shutdown(Shutdown::Write).is_err() {
            return;
        }
        let by = self.deadline.min(Instant::now() + CLOSE_LINGER);
        let mut scratch = [0u8; REQUEST_READ_CHUNK_BYTES];
        while let Some(left) = time_left(by) {
            if self.control.is_stopping() || self.stream.set_read_timeout(Some(left)).is_err() {
                return;
            }
            match self.stream.read(&mut scratch) {
                Ok(0) => return,
                Ok(_) => {}
                Err(err) if err.kind() == ErrorKind::Interrupted => {}
                Err(_) => return,
            }
        }
    }

    /// Writes `bytes`, giving up at the connection deadline, after a write that makes no
    /// progress for [`WRITE_STALL_LIMIT`], or once the share is stopping. A timed-out socket is
    /// never written again: on Windows its state is undefined after a send timeout.
    fn write_all(&mut self, mut bytes: &[u8]) -> bool {
        while !bytes.is_empty() {
            if self.control.is_stopping() {
                return false;
            }
            let Some(left) = time_left(self.deadline) else {
                return false;
            };
            if self
                .stream
                .set_write_timeout(Some(left.min(WRITE_STALL_LIMIT)))
                .is_err()
            {
                return false;
            }
            match self.stream.write(bytes) {
                Ok(0) => return false,
                Ok(n) => bytes = &bytes[n..],
                Err(err) if err.kind() == ErrorKind::Interrupted => {}
                Err(_) => return false,
            }
        }
        true
    }
}

/// Whether `bytes` hold a whole request head, ended by a blank line. A bare `\n\n` counts too,
/// since a recipient may accept a lone line feed as a line end (RFC 9112).
fn is_head_complete(bytes: &[u8]) -> bool {
    bytes.windows(4).any(|w| w == b"\r\n\r\n") || bytes.windows(2).any(|w| w == b"\n\n")
}

/// Time left before `deadline`, or `None` once it passed. Never zero: a zero socket timeout is
/// an error, not an immediate one.
fn time_left(deadline: Instant) -> Option<Duration> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|left| !left.is_zero())
}

fn constant_time_str_eq(a: &str, b: &str) -> bool {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    if ab.len() != bb.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in ab.iter().zip(bb.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn generate_pin() -> Result<String, Error> {
    let rng = SystemRandom::new();
    let mut raw = [0u8; 4];
    rng.fill(&mut raw).map_err(|_| Error::Internal {
        message: "generating random LAN Drop PIN".to_owned(),
    })?;
    let val = u32::from_le_bytes(raw) % 1_000_000;
    Ok(format!("{val:06}"))
}

fn sanitize_file_name(path: &Path) -> String {
    let raw = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("download.bin");
    let clean: String = raw
        .chars()
        .filter(|c| !matches!(c, '"' | '\\' | '/' | '\r' | '\n' | '\0'))
        .collect();
    if clean.is_empty() {
        "download.bin".to_owned()
    } else {
        clean
    }
}

#[cfg(test)]
#[path = "server_tests.rs"]
mod tests;
