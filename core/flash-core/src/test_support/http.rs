//! Loopback HTTP mock helpers.

use std::io::Read;
use std::net::TcpStream;
use std::time::Duration;

/// Upper bound for one read while a mock server waits for the rest of a request.
const REQUEST_READ_TIMEOUT: Duration = Duration::from_secs(2);

/// Reads one whole HTTP request (headers plus a `Content-Length` body) and returns its raw bytes.
///
/// A mock that replies after a single `read()` and then closes the socket may leave unread request
/// bytes behind. On Windows closing a socket with unread data sends an RST instead of a FIN, and
/// the client then sees a connection reset instead of the response. Draining the full request
/// first keeps the close graceful on every platform.
pub(crate) fn read_http_request(sock: &mut TcpStream) -> Vec<u8> {
    let _ = sock.set_read_timeout(Some(REQUEST_READ_TIMEOUT));
    let mut raw = Vec::with_capacity(16384);
    let mut chunk = [0_u8; 4096];
    let mut expected_total: Option<usize> = None;
    while let Ok(n) = sock.read(&mut chunk) {
        if n == 0 {
            break;
        }
        raw.extend_from_slice(&chunk[..n]);
        if expected_total.is_none()
            && let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n")
        {
            let headers = String::from_utf8_lossy(&raw[..pos]);
            let content_length = headers
                .lines()
                .find_map(|line| {
                    let (k, v) = line.split_once(':')?;
                    k.eq_ignore_ascii_case("content-length")
                        .then(|| v.trim().parse::<usize>().ok())
                        .flatten()
                })
                .unwrap_or(0);
            expected_total = Some(pos + 4 + content_length);
        }
        if let Some(total) = expected_total
            && raw.len() >= total
        {
            break;
        }
    }
    raw
}
