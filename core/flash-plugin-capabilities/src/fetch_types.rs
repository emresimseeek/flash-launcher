//! Injected HTTP transport trait and request/response types for `flash-plugin-capabilities`.

use std::io::Read;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use flash_plugin_protocol::capability::{NetTransferParams, NetTransferResult};
use flash_plugin_protocol::limits::NET_UPLOAD_BYTES;

use crate::CapError;

/// One outbound HTTPS request handed to an injected [`Fetch`] implementation.
#[derive(Debug, Clone)]
pub struct FetchRequest {
    /// HTTP method.
    pub method: String,
    /// Target URL.
    pub url: String,
    /// Request headers.
    pub headers: Vec<[String; 2]>,
    /// Optional raw body bytes.
    pub body: Option<Vec<u8>>,
}

/// One streaming outbound upload request (`bodyParts`, up to `NET_UPLOAD_BYTES` /
/// `NET_UPLOAD_TOTAL_MS`) handed to an injected [`Fetch`] implementation.
#[derive(Debug, Clone)]
pub struct FetchStreamRequest {
    /// HTTP method.
    pub method: String,
    /// Target URL.
    pub url: String,
    /// Request headers.
    pub headers: Vec<[String; 2]>,
    /// Exact wire byte length (`Content-Length`), at most `NET_UPLOAD_BYTES`.
    pub content_length: u64,
    /// End-to-end upload timeout (clamped to `NET_UPLOAD_TOTAL_MS`).
    pub timeout_total: Duration,
}

/// Reopenable streaming body opener handed to [`Fetch::fetch_stream`] and
/// [`Fetch::fetch_local_stream`].
pub type BodyOpener<'a> = &'a (dyn Fn() -> Result<Box<dyn Read + Send>, CapError> + Sync);

/// Which local-network tier a local fetch targets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LocalTargetScope {
    /// Loopback (`127.0.0.0/8`, `::1`, `localhost`).
    Loopback,
    /// Private LAN (RFC1918, `fc00::/7`, `.local`).
    Lan,
}

/// Declared local-network endpoints from `permissions.localNetwork`, separated by tier.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LocalNetworkPolicy {
    /// Loopback endpoints (`host:port`).
    pub loopback: Vec<String>,
    /// Private LAN endpoints (`host:port`).
    pub lan: Vec<String>,
}

/// One bounded HTTPS response returned by an injected [`Fetch`] implementation.
#[derive(Debug, Clone)]
pub struct FetchResponse {
    /// HTTP status code.
    pub status: u16,
    /// Final URL after any redirects.
    pub url: String,
    /// Response headers.
    pub headers: Vec<[String; 2]>,
    /// Raw response body bytes.
    pub body: Vec<u8>,
}

/// Injected HTTPS transport (implemented by `flash-http` in `flash-core` and `flash-cli`).
pub trait Fetch: Send + Sync + 'static {
    /// Executes `req` against `declared_hosts` for `plugin_id`.
    fn fetch(
        &self,
        plugin_id: &str,
        req: FetchRequest,
        declared_hosts: &[String],
    ) -> Result<FetchResponse, CapError>;

    /// Executes a streaming `bodyParts` upload against `declared_hosts` for `plugin_id`.
    ///
    /// Default implementation buffers the stream and forwards to [`Fetch::fetch`] for lightweight
    /// test doubles; real transports (`flash-http`) stream directly over the wire.
    fn fetch_stream(
        &self,
        plugin_id: &str,
        req: FetchStreamRequest,
        declared_hosts: &[String],
        open_body: BodyOpener<'_>,
    ) -> Result<FetchResponse, CapError> {
        if req.content_length > NET_UPLOAD_BYTES {
            return Err(CapError::quota("upload body exceeds limit"));
        }
        let reader = open_body()?;
        let mut body = Vec::new();
        reader
            .take(NET_UPLOAD_BYTES.saturating_add(1))
            .read_to_end(&mut body)
            .map_err(|_| CapError::internal("failed to read upload stream"))?;
        if (body.len() as u64) > NET_UPLOAD_BYTES {
            return Err(CapError::quota("upload body exceeds limit"));
        }
        self.fetch(
            plugin_id,
            FetchRequest {
                method: req.method,
                url: req.url,
                headers: req.headers,
                body: Some(body),
            },
            declared_hosts,
        )
    }

    /// Executes a buffered local-network request strictly within `scope` (`Loopback` or `Lan`).
    fn fetch_local(
        &self,
        _plugin_id: &str,
        _scope: LocalTargetScope,
        _req: FetchRequest,
        _declared_endpoints: &[String],
    ) -> Result<FetchResponse, CapError> {
        Err(CapError::denied("local network capability unavailable"))
    }

    /// Executes a streaming `bodyParts` local-network upload strictly within `scope`.
    fn fetch_local_stream(
        &self,
        _plugin_id: &str,
        _scope: LocalTargetScope,
        _req: FetchStreamRequest,
        _declared_endpoints: &[String],
        _open_body: BodyOpener<'_>,
    ) -> Result<FetchResponse, CapError> {
        Err(CapError::denied("local network capability unavailable"))
    }

    /// Executes one streaming `net.transfer` request against `declared_hosts`.
    fn transfer(
        &self,
        plugin_id: &str,
        req: NetTransferParams,
        declared_hosts: &[String],
    ) -> Result<NetTransferResult, CapError>;

    /// Executes `transfer` while updating `billed_bytes` with total wire bytes transferred,
    /// including partial bytes before errors and drained upload response bytes.
    fn transfer_counted(
        &self,
        plugin_id: &str,
        req: NetTransferParams,
        declared_hosts: &[String],
        billed_bytes: &AtomicU64,
    ) -> Result<NetTransferResult, CapError> {
        let res = self.transfer(plugin_id, req, declared_hosts)?;
        billed_bytes.store(res.bytes, Ordering::Release);
        Ok(res)
    }

    /// Drops any per-plugin connection pool when the plugin process stops.
    fn drop_plugin(&self, _plugin_id: &str) {}
}

/// No-op [`Fetch`] refusing every network request (used when no network stack is wired).
#[derive(Debug, Default)]
pub struct NoopFetch;

impl Fetch for NoopFetch {
    fn fetch(
        &self,
        _plugin_id: &str,
        _req: FetchRequest,
        _declared_hosts: &[String],
    ) -> Result<FetchResponse, CapError> {
        Err(CapError::denied("network capability unavailable"))
    }

    fn transfer(
        &self,
        _plugin_id: &str,
        _req: NetTransferParams,
        _declared_hosts: &[String],
    ) -> Result<NetTransferResult, CapError> {
        Err(CapError::denied("network capability unavailable"))
    }
}
