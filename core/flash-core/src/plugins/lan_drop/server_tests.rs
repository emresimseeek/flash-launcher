use std::io::{ErrorKind, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use flash_testkit::Scratch;

use super::{ActiveShareInfo, LanDropState, MAX_PIN_FAILURES, ShareLimits};
use crate::core::{Core, CoreConfig};
use crate::search::Shared;
use crate::sync::lock;

const LOOPBACK: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);
/// Upper bound for anything a test waits on; the server's own budgets are far shorter.
const TEST_WAIT: Duration = Duration::from_secs(5);
/// Short connection budgets so a deadline test ends in well under a second.
const SHORT_BUDGET: Duration = Duration::from_millis(400);
/// Far below the server's write stall limit, so only a stop that interrupts the blocked write
/// returns in time.
const STOP_BOUND: Duration = Duration::from_secs(2);
const POLL: Duration = Duration::from_millis(5);
const PAYLOAD: &[u8] = b"lan-drop-test-payload";
/// A browser's navigation request with its client hints runs to about a kilobyte, well past
/// what one small read takes off the socket.
const BROWSER_USER_AGENT_BYTES: usize = 900;
/// Larger than the socket buffers, so the end of the file is still in flight when the server
/// closes the connection.
const BROWSER_FILE_BYTES: usize = 4 * 1024 * 1024;

fn limits() -> ShareLimits {
    ShareLimits {
        ttl: Duration::from_secs(60),
        max_downloads: 10,
        request_budget: Duration::from_secs(5),
        connection_budget: Duration::from_secs(60),
    }
}

fn payload_file(scratch: &Scratch, bytes: &[u8]) -> PathBuf {
    let path = scratch.path().join("payload.bin");
    std::fs::write(&path, bytes).expect("write payload");
    path
}

fn start(state: &LanDropState, path: &Path, limits: ShareLimits) -> ActiveShareInfo {
    state
        .start_share_with(path, LOOPBACK, limits)
        .expect("start share")
}

fn request(addr: SocketAddr, path: &str) -> String {
    let mut stream = TcpStream::connect_timeout(&addr, TEST_WAIT).expect("connect");
    stream
        .set_read_timeout(Some(TEST_WAIT))
        .expect("read timeout");
    let req = format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
    stream.write_all(req.as_bytes()).expect("write request");
    let mut reply = Vec::new();
    stream.read_to_end(&mut reply).expect("read reply");
    String::from_utf8_lossy(&reply).into_owned()
}

fn wait_until_idle(state: &LanDropState) -> bool {
    let deadline = Instant::now() + TEST_WAIT;
    while state.active_share().is_some() {
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(POLL);
    }
    true
}

fn is_closed_by_peer(stream: &mut TcpStream) -> bool {
    let mut byte = [0u8; 1];
    match stream.read(&mut byte) {
        Ok(0) => true,
        Ok(_) => false,
        Err(err) => !matches!(err.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut),
    }
}

#[test]
fn request_line_trickled_byte_by_byte_is_cut_at_the_request_deadline() {
    let scratch = Scratch::new("lan_drop", "trickle");
    let state = LanDropState::new(None, Shared::new());
    let info = start(
        &state,
        &payload_file(&scratch, PAYLOAD),
        ShareLimits {
            request_budget: SHORT_BUDGET,
            ..limits()
        },
    );

    let mut slow = TcpStream::connect_timeout(&info.addr, TEST_WAIT).expect("connect");
    slow.set_read_timeout(Some(Duration::from_millis(50)))
        .expect("read timeout");
    let started = Instant::now();
    let mut is_cut = false;
    // Each byte arrives well inside any per-read timeout; only an absolute deadline ends this.
    for byte in b"GET /d/".iter().cycle() {
        if started.elapsed() >= TEST_WAIT {
            break;
        }
        if slow.write_all(&[*byte]).is_err() || is_closed_by_peer(&mut slow) {
            is_cut = true;
            break;
        }
    }
    assert!(is_cut, "the server kept serving a trickling request line");

    let reply = request(info.addr, &format!("/d/{}", info.pin));
    assert!(reply.starts_with("HTTP/1.1 200 OK"));
    assert!(reply.ends_with("lan-drop-test-payload"));
}

#[test]
fn reader_that_never_drains_is_cut_at_the_connection_deadline() {
    let scratch = Scratch::new("lan_drop", "stalled_reader");
    let state = LanDropState::new(None, Shared::new());
    // Far larger than any socket buffer, so the download blocks while nobody reads.
    let big = vec![b'x'; 64 * 1024 * 1024];
    let info = start(
        &state,
        &payload_file(&scratch, &big),
        ShareLimits {
            connection_budget: SHORT_BUDGET,
            ..limits()
        },
    );

    let mut stalled = TcpStream::connect_timeout(&info.addr, TEST_WAIT).expect("connect");
    let req = format!("GET /d/{} HTTP/1.1\r\nHost: localhost\r\n\r\n", info.pin);
    stalled.write_all(req.as_bytes()).expect("write request");

    let started = Instant::now();
    let reply = request(info.addr, "/favicon.ico");
    assert!(reply.starts_with("HTTP/1.1 403 Forbidden"));
    assert!(started.elapsed() < TEST_WAIT);
    drop(stalled);
}

#[test]
fn wrong_pins_up_to_the_limit_stop_the_share() {
    let scratch = Scratch::new("lan_drop", "pin_limit");
    let state = LanDropState::new(None, Shared::new());
    let info = start(&state, &payload_file(&scratch, PAYLOAD), limits());

    for _ in 0..MAX_PIN_FAILURES {
        let reply = request(info.addr, "/d/wrong");
        assert!(reply.starts_with("HTTP/1.1 403 Forbidden"));
    }

    assert!(
        wait_until_idle(&state),
        "share still active after the PIN limit"
    );
    assert!(TcpStream::connect_timeout(&info.addr, TEST_WAIT).is_err());
}

#[test]
fn paths_outside_the_download_route_do_not_count_as_pin_guesses() {
    let scratch = Scratch::new("lan_drop", "pin_other_paths");
    let state = LanDropState::new(None, Shared::new());
    let info = start(&state, &payload_file(&scratch, PAYLOAD), limits());

    for _ in 0..=MAX_PIN_FAILURES {
        let reply = request(info.addr, "/favicon.ico");
        assert!(reply.starts_with("HTTP/1.1 403 Forbidden"));
    }

    let reply = request(info.addr, &format!("/d/{}", info.pin));
    assert!(reply.ends_with("lan-drop-test-payload"));
}

#[test]
fn share_that_ends_by_itself_clears_its_state_so_a_new_one_starts() {
    let scratch = Scratch::new("lan_drop", "self_exit");
    let state = LanDropState::new(None, Shared::new());
    let path = payload_file(&scratch, PAYLOAD);
    let info = start(
        &state,
        &path,
        ShareLimits {
            max_downloads: 1,
            ..limits()
        },
    );

    let reply = request(info.addr, &format!("/d/{}", info.pin));
    assert!(reply.ends_with("lan-drop-test-payload"));
    assert!(
        wait_until_idle(&state),
        "finished share still reported active"
    );

    let next = start(&state, &path, limits());
    assert_eq!(state.active_share().map(|s| s.addr), Some(next.addr));
    assert!(state.stop_share());
}

#[test]
fn core_shutdown_stops_the_active_share() {
    let scratch = Scratch::new("lan_drop", "core_shutdown");
    let data_dir = scratch.path().join("data");
    std::fs::create_dir_all(&data_dir).expect("data dir");
    let path = payload_file(&scratch, PAYLOAD);
    let core = Core::new(CoreConfig {
        data_dir,
        pack36_b: true,
        ..CoreConfig::default()
    })
    .expect("open core");
    let state = Arc::clone(core.lan_drop_state().expect("lan drop state"));
    let info = state.start_share(&path).expect("start share");
    assert_eq!(info.addr.ip(), LOOPBACK);

    core.shutdown();

    assert!(state.active_share().is_none());
    assert!(TcpStream::connect_timeout(&info.addr, TEST_WAIT).is_err());
}

#[test]
fn stopping_ends_a_download_stalled_by_its_reader_at_once() {
    let scratch = Scratch::new("lan_drop", "stop_stalled");
    let state = LanDropState::new(None, Shared::new());
    let big = vec![b'x'; 64 * 1024 * 1024];
    let info = start(&state, &payload_file(&scratch, &big), limits());

    let mut stalled = TcpStream::connect_timeout(&info.addr, TEST_WAIT).expect("connect");
    let req = format!("GET /d/{} HTTP/1.1\r\nHost: localhost\r\n\r\n", info.pin);
    stalled.write_all(req.as_bytes()).expect("write request");
    stalled
        .set_read_timeout(Some(TEST_WAIT))
        .expect("read timeout");
    // Wait until the download started, so the stop meets a blocked write.
    let mut first = [0u8; 1];
    stalled.read_exact(&mut first).expect("download started");

    let started = Instant::now();
    assert!(state.stop_share());
    assert!(started.elapsed() < STOP_BOUND);
    assert!(state.active_share().is_none());
}

#[test]
fn browser_sized_request_receives_the_whole_file() {
    let scratch = Scratch::new("lan_drop", "browser_request");
    let state = LanDropState::new(None, Shared::new());
    let body = vec![b'z'; BROWSER_FILE_BYTES];
    let info = start(&state, &payload_file(&scratch, &body), limits());

    let mut stream = TcpStream::connect_timeout(&info.addr, TEST_WAIT).expect("connect");
    stream
        .set_read_timeout(Some(TEST_WAIT))
        .expect("read timeout");
    let req = format!(
        "GET /d/{} HTTP/1.1\r\nHost: localhost\r\nUser-Agent: {}\r\nAccept: */*\r\n\
         Connection: close\r\n\r\n",
        info.pin,
        "u".repeat(BROWSER_USER_AGENT_BYTES)
    );
    stream.write_all(req.as_bytes()).expect("write request");
    let mut reply = Vec::new();
    let read = stream.read_to_end(&mut reply);

    assert!(read.is_ok(), "download ended with {read:?}");
    let head_end = reply
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("response head");
    assert!(reply.starts_with(b"HTTP/1.1 200 OK"));
    assert_eq!(reply.len() - head_end - 4, BROWSER_FILE_BYTES);
}

#[test]
fn share_reported_gone_has_already_closed_its_port() {
    let scratch = Scratch::new("lan_drop", "closed_before_cleared");
    let state = LanDropState::new(None, Shared::new());
    let info = start(
        &state,
        &payload_file(&scratch, PAYLOAD),
        ShareLimits {
            ttl: SHORT_BUDGET,
            ..limits()
        },
    );
    let control = Arc::clone(
        &lock(&state.running)
            .as_ref()
            .expect("running share")
            .control,
    );

    // Holding the client slot parks the ending serving thread right after it clears the share,
    // so the port is probed at the moment the share is first reported gone.
    let held_client = lock(&control.client);
    assert!(wait_until_idle(&state), "share outlived its lifetime");
    let is_port_open = TcpStream::connect_timeout(&info.addr, TEST_WAIT).is_ok();
    drop(held_client);

    assert!(!is_port_open, "port still accepted connections");
}
