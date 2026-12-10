//! HTTP CONNECT proxy connector for both first-party (proxy-side DNS) and plugin
//! (locally-resolved IP) connections.

use std::fmt;
use std::io::Write;
use std::net::IpAddr;

use http::Uri;
use ureq::Error;
use ureq::unversioned::transport::{
    Buffers, ConnectionDetails, Connector, Either, NextTimeout, Transport, TransportAdapter,
};

use crate::proxy::ProxyEndpoint;

/// Maximum bytes read from a CONNECT proxy response header before rejecting it.
const MAX_CONNECT_RESPONSE_BYTES: usize = 8 * 1024;

/// Wraps an inner transport connector (`TcpConnector` or `TestConnector`) and establishes an HTTP
/// CONNECT tunnel when a proxy endpoint is configured.
///
/// Formats `CONNECT <ip>:<port>` using the resolved IP (not `SocketAddr::Display`, which already
/// includes a port) when `resolve_target` is enabled, and `CONNECT <host>:<port>` otherwise.
pub(crate) struct HttpConnectConnector<Inner> {
    inner: Inner,
    proxy: Option<ProxyEndpoint>,
    resolve_target: bool,
}

impl<Inner> HttpConnectConnector<Inner> {
    pub(crate) fn new(inner: Inner, proxy: Option<ProxyEndpoint>, resolve_target: bool) -> Self {
        Self {
            inner,
            proxy,
            resolve_target,
        }
    }
}

impl<Inner: fmt::Debug> fmt::Debug for HttpConnectConnector<Inner> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HttpConnectConnector")
            .field("has_proxy", &self.proxy.is_some())
            .field("resolve_target", &self.resolve_target)
            .finish_non_exhaustive()
    }
}

impl<Inner> Connector<()> for HttpConnectConnector<Inner>
where
    Inner: Connector<()> + 'static,
{
    type Out = Either<Inner::Out, Box<dyn Transport>>;

    fn connect(
        &self,
        details: &ConnectionDetails,
        chained: Option<()>,
    ) -> Result<Option<Self::Out>, Error> {
        let Some(proxy_ep) = &self.proxy else {
            return Ok(self.inner.connect(details, chained)?.map(Either::A));
        };

        let proxy_uri: Uri = proxy_ep.url().parse().map_err(|_| Error::InvalidProxyUrl)?;
        let proxy_addrs = details
            .resolver
            .resolve(&proxy_uri, details.config, details.timeout)?;
        let proxy_details = ConnectionDetails {
            uri: &proxy_uri,
            addrs: proxy_addrs,
            config: details.config,
            request_level: details.request_level,
            resolver: details.resolver,
            now: details.now,
            timeout: details.timeout,
            current_time: details.current_time.clone(),
            run_connector: details.run_connector.clone(),
            register_shutdown: details.register_shutdown.clone(),
        };
        let Some(raw_transport) = self.inner.connect(&proxy_details, None)? else {
            return Err(Error::ConnectionFailed);
        };

        let authority = format_connect_authority(details, self.resolve_target)?;
        let mut writer = TransportAdapter::new(raw_transport.boxed(), details.current_time.clone());
        writer.set_timeout(details.timeout);
        write!(
            writer,
            "CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\nProxy-Connection: Keep-Alive\r\n\r\n"
        )?;
        writer.flush()?;

        let mut transport = writer.into_inner();
        read_connect_status(&mut *transport, details.timeout)?;
        Ok(Some(Either::B(TunnelTransport(transport).boxed())))
    }
}

fn format_connect_authority(
    details: &ConnectionDetails,
    resolve_target: bool,
) -> Result<String, Error> {
    let default_port = match details.uri.scheme_str() {
        Some("https") => 443,
        Some("http") => 80,
        _ => return Err(Error::BadUri("missing or unsupported scheme".to_owned())),
    };
    let port = details.uri.port_u16().unwrap_or(default_port);
    if resolve_target {
        let Some(first) = details.addrs.first() else {
            return Err(Error::HostNotFound);
        };
        return Ok(match first.ip() {
            IpAddr::V4(v4) => format!("{v4}:{port}"),
            IpAddr::V6(v6) => format!("[{v6}]:{port}"),
        });
    }
    let Some(host) = details.uri.host() else {
        return Err(Error::BadUri("missing host".to_owned()));
    };
    Ok(format!("{host}:{port}"))
}

fn read_connect_status(transport: &mut dyn Transport, timeout: NextTimeout) -> Result<(), Error> {
    loop {
        let made_progress = transport.await_input(timeout)?;
        let buffers = transport.buffers();
        let input = buffers.input();
        if let Some(header_end) = find_header_end(input) {
            let status = parse_status_code(&input[..header_end])?;
            buffers.input_consume(header_end);
            if status == 200 {
                return Ok(());
            }
            return Err(Error::ConnectProxyFailed(format!(
                "proxy responded with status {status}"
            )));
        }
        if input.len() > MAX_CONNECT_RESPONSE_BYTES {
            return Err(Error::ConnectProxyFailed(
                "proxy response header too large".to_owned(),
            ));
        }
        if !made_progress {
            return Err(Error::ConnectProxyFailed(
                "proxy closed connection before responding".to_owned(),
            ));
        }
    }
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map(|pos| pos + 4)
}

fn parse_status_code(header: &[u8]) -> Result<u16, Error> {
    let first_line_end = header
        .windows(2)
        .position(|w| w == b"\r\n")
        .unwrap_or(header.len());
    let line = std::str::from_utf8(&header[..first_line_end])
        .map_err(|_| Error::ConnectProxyFailed("non-utf8 proxy status line".to_owned()))?;
    let mut parts = line.split_whitespace();
    let version = parts
        .next()
        .ok_or_else(|| Error::ConnectProxyFailed("missing HTTP version".to_owned()))?;
    if !version.starts_with("HTTP/1.") {
        return Err(Error::ConnectProxyFailed(
            "unexpected proxy protocol version".to_owned(),
        ));
    }
    let code_str = parts
        .next()
        .ok_or_else(|| Error::ConnectProxyFailed("missing proxy status code".to_owned()))?;
    code_str
        .parse::<u16>()
        .map_err(|_| Error::ConnectProxyFailed("invalid proxy status code".to_owned()))
}

#[derive(Debug)]
struct TunnelTransport(Box<dyn Transport>);

impl Transport for TunnelTransport {
    fn buffers(&mut self) -> &mut dyn Buffers {
        self.0.buffers()
    }

    fn transmit_output(&mut self, amount: usize, timeout: NextTimeout) -> Result<(), Error> {
        self.0.transmit_output(amount, timeout)
    }

    fn await_input(&mut self, timeout: NextTimeout) -> Result<bool, Error> {
        self.0.await_input(timeout)
    }

    fn is_open(&mut self) -> bool {
        self.0.is_open()
    }

    // The tunnel carries raw bytes to the target, so RustlsConnector must still wrap it in TLS.
    fn is_tls(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use ureq::unversioned::transport::LazyBuffers;

    use super::*;

    #[derive(Debug)]
    struct ChunkedTransport {
        chunks: VecDeque<Vec<u8>>,
        buffers: LazyBuffers,
        await_calls: usize,
    }

    impl ChunkedTransport {
        fn new(chunks: &[&[u8]]) -> Self {
            Self {
                chunks: chunks.iter().map(|c| c.to_vec()).collect(),
                buffers: LazyBuffers::new(1024, 1024),
                await_calls: 0,
            }
        }
    }

    impl Transport for ChunkedTransport {
        fn buffers(&mut self) -> &mut dyn Buffers {
            &mut self.buffers
        }

        fn transmit_output(&mut self, _amount: usize, _timeout: NextTimeout) -> Result<(), Error> {
            Ok(())
        }

        fn await_input(&mut self, _timeout: NextTimeout) -> Result<bool, Error> {
            self.await_calls += 1;
            let Some(chunk) = self.chunks.pop_front() else {
                return Ok(false);
            };
            let dst = self.buffers.input_append_buf();
            dst[..chunk.len()].copy_from_slice(&chunk);
            self.buffers.input_appended(chunk.len());
            Ok(true)
        }

        fn is_open(&mut self) -> bool {
            true
        }
    }

    #[test]
    fn connect_status_reads_across_multiple_chunks_without_spinning() {
        let mut tr = ChunkedTransport::new(&[
            b"HTTP/1.1 200 ",
            b"Connection Established\r\n",
            b"Proxy-Agent: test\r\n\r\n",
        ]);
        read_connect_status(&mut tr, NextTimeout::default()).unwrap();
        assert_eq!(tr.await_calls, 3);
    }

    #[test]
    fn connect_status_eof_mid_header_fails_cleanly() {
        let mut tr = ChunkedTransport::new(&[b"HTTP/1.1 200 Connection Established\r\n"]);
        let err = read_connect_status(&mut tr, NextTimeout::default()).unwrap_err();
        assert!(matches!(err, Error::ConnectProxyFailed(_)));
        assert_eq!(tr.await_calls, 2);
    }
}
