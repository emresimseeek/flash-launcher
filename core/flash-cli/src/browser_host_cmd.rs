//! `flash browser-host`: Native Messaging stdio bridge to Flash Core's signed loopback server.
//!
//! Browsers invoke this process via `app.flashlauncher.browser` manifests using 4-byte
//! little-endian length-prefixed UTF-8 JSON frames on stdin/stdout (strict 1 MiB cap).
//! This host discovers `<data_dir>/browser/bridge.json`, connects to `127.0.0.1:<port>`,
//! authenticates with `{"type":"auth","token":"..."}` -> `{"type":"auth_ok"}`, and
//! relays frames bidirectionally as newline-delimited JSON.

use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use serde::Deserialize;

use crate::paths::resolve_data_dir;

/// Maximum Native Messaging / NDJSON frame payload size in bytes (1 MiB).
pub const MAX_FRAME_BYTES: usize = 1024 * 1024;
/// Native Messaging host identifier registered in Chromium & Mozilla manifests.
pub const NATIVE_HOST_ID: &str = "app.flashlauncher.browser";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);
const USAGE: &str = "usage: flash browser-host [--data-dir <dir>]";

/// Returns `true` when `arg` looks like a direct browser Native Messaging invocation
/// (Chromium origin `chrome-extension://...` or Firefox manifest path `...app.flashlauncher.browser.json`).
#[must_use]
pub fn is_direct_browser_host_arg(arg: &str) -> bool {
    let trimmed = arg.trim_matches('"');
    trimmed.starts_with("chrome-extension://")
        || trimmed.ends_with(&format!("{NATIVE_HOST_ID}.json"))
}

#[derive(Debug, Deserialize)]
struct BridgeDiscovery {
    version: u32,
    port: u16,
    token: String,
}

#[derive(Debug, Deserialize)]
struct HandshakeReply {
    #[serde(rename = "type")]
    kind: String,
}

/// Parses CLI arguments and runs the Native Messaging stdio bridge.
pub fn run_browser_host_args(rest: &[String]) -> i32 {
    let mut explicit_data_dir: Option<PathBuf> = None;
    let mut idx = 0;
    while idx < rest.len() {
        let arg = rest[idx].as_str();
        if arg == "--data-dir" {
            let Some(val) = rest.get(idx + 1) else {
                eprintln!("{USAGE}");
                return 2;
            };
            explicit_data_dir = Some(PathBuf::from(val));
            idx += 2;
        } else if arg == "--help" || arg == "-h" {
            println!("{USAGE}");
            return 0;
        } else {
            // Browsers pass origin URLs, manifest paths, --parent-window=..., or gecko IDs.
            idx += 1;
        }
    }

    let Some(data_dir) = resolve_data_dir(explicit_data_dir.as_deref()) else {
        eprintln!("flash browser-host: cannot resolve Flash data directory");
        return 1;
    };

    let stdin = io::stdin();
    let stdout = io::stdout();
    match run_bridge_io(stdin.lock(), stdout, &data_dir) {
        Ok(()) => 0,
        Err(err) => {
            eprintln!("flash browser-host: {err}");
            1
        }
    }
}

/// Reads one 4-byte LE length-prefixed Native Messaging frame. Returns `Ok(None)` on clean EOF.
pub fn read_native_frame<R: Read>(reader: &mut R) -> Result<Option<Vec<u8>>, String> {
    let mut header = [0u8; 4];
    let mut read_total = 0usize;
    while read_total < header.len() {
        match reader.read(&mut header[read_total..]) {
            Ok(0) if read_total == 0 => return Ok(None),
            Ok(0) => return Err("unexpected EOF while reading frame header".to_owned()),
            Ok(n) => read_total += n,
            Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
            Err(err) => return Err(format!("stdin read failed: {err}")),
        }
    }
    let len = u32::from_le_bytes(header) as usize;
    if len == 0 || len > MAX_FRAME_BYTES {
        return Err(format!("invalid native frame length: {len}"));
    }
    let mut payload = vec![0u8; len];
    reader
        .read_exact(&mut payload)
        .map_err(|err| format!("stdin payload read failed: {err}"))?;
    Ok(Some(payload))
}

/// Writes one 4-byte LE length-prefixed Native Messaging frame and flushes.
pub fn write_native_frame<W: Write>(writer: &mut W, payload: &[u8]) -> Result<(), String> {
    if payload.is_empty() || payload.len() > MAX_FRAME_BYTES {
        return Err(format!("invalid outgoing frame length: {}", payload.len()));
    }
    let len = u32::try_from(payload.len()).map_err(|_| "frame length exceeds u32".to_owned())?;
    writer
        .write_all(&len.to_le_bytes())
        .and_then(|()| writer.write_all(payload))
        .and_then(|()| writer.flush())
        .map_err(|err| format!("stdout write failed: {err}"))
}

/// Reads one bounded NDJSON line (up to `MAX_FRAME_BYTES` plus newline). Returns `Ok(None)` on EOF.
fn read_bounded_line<R: BufRead>(reader: &mut R, buf: &mut Vec<u8>) -> Result<Option<()>, String> {
    buf.clear();
    let max_with_nl = MAX_FRAME_BYTES + 2;
    let mut limited = reader.take(max_with_nl as u64);
    let n = limited
        .read_until(b'\n', buf)
        .map_err(|err| format!("bridge read failed: {err}"))?;
    if n == 0 {
        return Ok(None);
    }
    if buf.len() > MAX_FRAME_BYTES + 1 && !buf.ends_with(b"\n") {
        return Err("bridge frame exceeded 1 MiB cap".to_owned());
    }
    while buf.last().is_some_and(|&b| b == b'\n' || b == b'\r') {
        buf.pop();
    }
    if buf.len() > MAX_FRAME_BYTES {
        return Err("bridge frame exceeded 1 MiB cap".to_owned());
    }
    Ok(Some(()))
}

fn load_discovery(data_dir: &Path) -> Result<BridgeDiscovery, String> {
    let path = data_dir.join("browser").join("bridge.json");
    let raw = fs::read_to_string(&path)
        .map_err(|_| "Flash browser bridge is not running (bridge.json unavailable)".to_owned())?;
    let info: BridgeDiscovery =
        serde_json::from_str(&raw).map_err(|_| "invalid bridge.json".to_owned())?;
    if info.version != 1 || info.port == 0 || info.token.is_empty() {
        return Err("invalid bridge discovery metadata".to_owned());
    }
    Ok(info)
}

/// Connects to Flash Core's loopback TCP bridge, authenticates, and pumps frames until EOF.
pub fn run_bridge_io<R, W>(mut stdin: R, mut stdout: W, data_dir: &Path) -> Result<(), String>
where
    R: Read,
    W: Write + Send + 'static,
{
    let discovery = load_discovery(data_dir)?;
    let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), discovery.port);
    let mut stream = TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT)
        .map_err(|_| "unable to connect to Flash browser bridge".to_owned())?;
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(HANDSHAKE_TIMEOUT));
    let _ = stream.set_write_timeout(Some(HANDSHAKE_TIMEOUT));

    let auth_frame = serde_json::json!({
        "type": "auth",
        "token": discovery.token,
    });
    let mut auth_line =
        serde_json::to_string(&auth_frame).map_err(|_| "failed to encode auth frame".to_owned())?;
    auth_line.push('\n');
    stream
        .write_all(auth_line.as_bytes())
        .and_then(|()| stream.flush())
        .map_err(|_| "failed to write auth handshake".to_owned())?;

    let read_stream = stream
        .try_clone()
        .map_err(|_| "failed to clone bridge socket".to_owned())?;
    let mut reader = BufReader::new(read_stream);
    let mut line_buf = Vec::new();
    let Some(()) = read_bounded_line(&mut reader, &mut line_buf)? else {
        return Err("bridge closed connection during auth".to_owned());
    };
    let reply: HandshakeReply =
        serde_json::from_slice(&line_buf).map_err(|_| "invalid auth reply".to_owned())?;
    if reply.kind != "auth_ok" {
        return Err("bridge rejected authentication".to_owned());
    }

    let _ = reader.get_ref().set_read_timeout(None);
    let _ = stream.set_write_timeout(None);

    let reader_handle = thread::spawn(move || -> Result<(), String> {
        let mut buf = Vec::new();
        loop {
            let Some(()) = read_bounded_line(&mut reader, &mut buf)? else {
                return Ok(());
            };
            if buf.is_empty() {
                continue;
            }
            // Validate UTF-8 JSON before forwarding to browser stdout.
            if std::str::from_utf8(&buf).is_err() {
                return Err("bridge sent non-UTF-8 frame".to_owned());
            }
            write_native_frame(&mut stdout, &buf)?;
        }
    });

    let mut write_err: Option<String> = None;
    loop {
        match read_native_frame(&mut stdin) {
            Ok(None) => break,
            Ok(Some(payload)) => {
                let compact = normalize_json_frame(&payload);
                match compact {
                    Ok(mut line) => {
                        line.push(b'\n');
                        if stream.write_all(&line).is_err() || stream.flush().is_err() {
                            break;
                        }
                    }
                    Err(err) => {
                        write_err = Some(err);
                        break;
                    }
                }
            }
            Err(err) => {
                write_err = Some(err);
                break;
            }
        }
    }

    // Half-close write direction so the peer sees EOF while the reader drains any final frames.
    let _ = stream.shutdown(Shutdown::Write);
    let reader_res = reader_handle
        .join()
        .unwrap_or_else(|_| Err("bridge reader thread panicked".to_owned()));
    let _ = stream.shutdown(Shutdown::Both);
    if let Some(err) = write_err {
        return Err(err);
    }
    reader_res
}

fn normalize_json_frame(payload: &[u8]) -> Result<Vec<u8>, String> {
    let text = std::str::from_utf8(payload).map_err(|_| "non-UTF-8 native frame".to_owned())?;
    let val: serde_json::Value =
        serde_json::from_str(text).map_err(|_| "invalid JSON native frame".to_owned())?;
    let compact =
        serde_json::to_vec(&val).map_err(|_| "failed to serialize JSON frame".to_owned())?;
    if compact.len() > MAX_FRAME_BYTES {
        return Err("normalized frame exceeded 1 MiB cap".to_owned());
    }
    Ok(compact)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    struct SharedWriter(Arc<Mutex<Vec<u8>>>);

    impl Write for SharedWriter {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            match self.0.lock() {
                Ok(mut guard) => {
                    guard.extend_from_slice(buf);
                    Ok(buf.len())
                }
                Err(_) => Err(io::Error::other("poisoned")),
            }
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn direct_browser_arg_detection() {
        assert!(is_direct_browser_host_arg(
            "chrome-extension://abcdefghijklmnop/"
        ));
        assert!(is_direct_browser_host_arg(
            "/Users/me/Library/Application Support/Mozilla/NativeMessagingHosts/app.flashlauncher.browser.json"
        ));
        assert!(!is_direct_browser_host_arg("dev"));
        assert!(!is_direct_browser_host_arg("browser-host"));
    }

    #[test]
    fn native_framing_roundtrip_and_caps() {
        let mut wire = Vec::new();
        let msg = br#"{"type":"ping","id":"1"}"#;
        assert!(write_native_frame(&mut wire, msg).is_ok());

        let mut cursor = Cursor::new(wire);
        let decoded = read_native_frame(&mut cursor);
        assert_eq!(decoded, Ok(Some(msg.to_vec())));
        assert_eq!(read_native_frame(&mut cursor), Ok(None));

        // Zero-length rejected.
        let mut zero = Cursor::new(0u32.to_le_bytes().to_vec());
        assert!(read_native_frame(&mut zero).is_err());

        // Over 1 MiB rejected.
        let over_len = u32::try_from(MAX_FRAME_BYTES + 1).unwrap_or(u32::MAX);
        let mut over = Cursor::new(over_len.to_le_bytes().to_vec());
        assert!(read_native_frame(&mut over).is_err());
    }

    #[test]
    fn loopback_auth_and_bidirectional_relay() {
        let tmp = flash_testkit::Scratch::new("flash-cli", "browser_host_test");
        let browser_dir = tmp.path().join("browser");
        assert!(fs::create_dir_all(&browser_dir).is_ok());

        let Ok(listener) = TcpListener::bind(("127.0.0.1", 0)) else {
            panic!("bind");
        };
        let Ok(addr) = listener.local_addr() else {
            panic!("local_addr");
        };
        let token = "a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90";
        let discovery = serde_json::json!({
            "version": 1,
            "pid": std::process::id(),
            "port": addr.port(),
            "token": token,
        });
        assert!(fs::write(browser_dir.join("bridge.json"), discovery.to_string()).is_ok());

        let server = thread::spawn(move || {
            let Ok((mut conn, _)) = listener.accept() else {
                panic!("accept");
            };
            let Ok(clone) = conn.try_clone() else {
                panic!("clone");
            };
            let mut reader = BufReader::new(clone);
            let mut auth_line = String::new();
            assert!(reader.read_line(&mut auth_line).is_ok());
            let Ok(auth_val) = serde_json::from_str::<serde_json::Value>(&auth_line) else {
                panic!("parse auth");
            };
            assert_eq!(auth_val["type"], "auth");
            assert_eq!(auth_val["token"], token);

            assert!(conn.write_all(b"{\"type\":\"auth_ok\"}\n").is_ok());
            assert!(conn.flush().is_ok());

            let mut msg_line = String::new();
            assert!(reader.read_line(&mut msg_line).is_ok());
            let Ok(msg_val) = serde_json::from_str::<serde_json::Value>(&msg_line) else {
                panic!("parse msg");
            };
            assert_eq!(msg_val["type"], "hello");

            assert!(
                conn.write_all(b"{\"type\":\"ping\",\"id\":\"p1\"}\n")
                    .is_ok()
            );
            assert!(conn.flush().is_ok());
            let _ = conn.shutdown(Shutdown::Both);
        });

        let mut stdin_bytes = Vec::new();
        assert!(
            write_native_frame(
                &mut stdin_bytes,
                br#"{"type":"hello","browser":"chrome","version":"0.1.9"}"#,
            )
            .is_ok()
        );
        let out_buf = Arc::new(Mutex::new(Vec::new()));
        let res = run_bridge_io(
            Cursor::new(stdin_bytes),
            SharedWriter(Arc::clone(&out_buf)),
            tmp.path(),
        );
        assert!(res.is_ok(), "bridge io failed: {res:?}");
        assert!(server.join().is_ok());

        let Ok(written) = out_buf.lock() else {
            panic!("lock");
        };
        let mut out_cursor = Cursor::new(written.as_slice());
        let Ok(Some(reply_bytes)) = read_native_frame(&mut out_cursor) else {
            panic!("missing ping reply");
        };
        let Ok(reply_val) = serde_json::from_slice::<serde_json::Value>(&reply_bytes) else {
            panic!("parse reply");
        };
        assert_eq!(reply_val["type"], "ping");
        assert_eq!(reply_val["id"], "p1");
    }

    #[test]
    fn rejects_failed_auth() {
        let tmp = flash_testkit::Scratch::new("flash-cli", "browser_host_bad_auth");
        let browser_dir = tmp.path().join("browser");
        assert!(fs::create_dir_all(&browser_dir).is_ok());

        let Ok(listener) = TcpListener::bind(("127.0.0.1", 0)) else {
            panic!("bind");
        };
        let Ok(addr) = listener.local_addr() else {
            panic!("local_addr");
        };
        let discovery = serde_json::json!({
            "version": 1,
            "pid": std::process::id(),
            "port": addr.port(),
            "token": "wrong-token",
        });
        assert!(fs::write(browser_dir.join("bridge.json"), discovery.to_string()).is_ok());

        let server = thread::spawn(move || {
            if let Ok((mut conn, _)) = listener.accept() {
                let mut reader = BufReader::new(&conn);
                let mut line = String::new();
                let _ = reader.read_line(&mut line);
                let _ = conn.write_all(b"{\"type\":\"auth_error\"}\n");
                let _ = conn.flush();
            }
        });

        let out_buf = Arc::new(Mutex::new(Vec::new()));
        let res = run_bridge_io(
            Cursor::new(Vec::<u8>::new()),
            SharedWriter(Arc::clone(&out_buf)),
            tmp.path(),
        );
        assert!(res.is_err());
        assert!(server.join().is_ok());
    }
}
