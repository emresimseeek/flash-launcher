//! Injected capability server seam for `flash-plugin-host`.
//!
//! Keeps `flash-plugin-host` decoupled from `flash-plugin-capabilities` and `flash-http`.

use flash_plugin_protocol::capability::{CapId, CapMethod, CapResponse, ChannelKind};
use flash_plugin_protocol::message::error_code;

/// Non-blocking capability router injected by `flash-core` or `flash-cli`.
pub trait CapabilityServer: Send + Sync {
    /// Handles one plugin capability request off the reader thread, invoking `reply` once done.
    fn handle(
        &self,
        plugin_id: &str,
        channel: ChannelKind,
        id: CapId,
        method: CapMethod,
        params_json: Option<String>,
        reply: Box<dyn FnOnce(CapResponse) + Send>,
    );

    /// Cancels an in-flight capability request for `plugin_id`.
    fn cancel(&self, _plugin_id: &str, _id: CapId) {}

    /// Drops any per-plugin state/pools when `plugin_id` stops.
    fn stop_plugin(&self, _plugin_id: &str) {}
}

/// Default no-op capability server that refuses every request with `DENIED`.
#[derive(Debug, Default)]
pub struct NoopCapabilityServer;

impl CapabilityServer for NoopCapabilityServer {
    fn handle(
        &self,
        _plugin_id: &str,
        _channel: ChannelKind,
        id: CapId,
        _method: CapMethod,
        _params_json: Option<String>,
        reply: Box<dyn FnOnce(CapResponse) + Send>,
    ) {
        reply(CapResponse::err(
            id,
            error_code::DENIED,
            "capabilities not configured",
        ));
    }
}
