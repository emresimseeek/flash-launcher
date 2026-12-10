//! Bridges `flash-plugin-host`'s [`CapabilityServer`] seam to `flash-plugin-capabilities` and
//! `flash-http`.
//!
//! No threads or HTTP clients are created until a plugin sends its first capability request.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};

use flash_http::{
    HttpClient, HttpError, HttpRequest, HttpStreamRequest, HttpTimeouts, LocalHttpClient,
    LocalScope, ProxyChoice,
};
use flash_plugin_capabilities::CapError;
use flash_plugin_capabilities::service::{
    BodyOpener, CapDispatcher, Fetch, FetchRequest, FetchResponse, FetchStreamRequest,
    LocalNetworkPolicy, LocalTargetScope, PluginCapPolicy,
};
use flash_plugin_host::capability::CapabilityServer;
use flash_plugin_host::{Installed, InstalledKind};
use flash_plugin_protocol::capability::{
    CapId, CapMethod, CapResponse, ChannelKind, NetTransferDirection, NetTransferParams,
    NetTransferResult,
};

use super::service::{data_folder_name, data_root, lock, state_root};

/// Resolves the effective [`ProxyChoice`] for a target host on each box-plugin request.
pub(crate) type ProxyResolver = Arc<dyn Fn(&str) -> ProxyChoice + Send + Sync>;

/// Per-plugin lazy HTTP client pools implementing [`Fetch`], keeping public, loopback, and LAN
/// connection pools strictly separate.
struct CoreFetch {
    flash_version: String,
    proxy_resolver: Option<ProxyResolver>,
    clients: Mutex<HashMap<String, Arc<HttpClient>>>,
    loopback_clients: Mutex<HashMap<String, Arc<LocalHttpClient>>>,
    lan_clients: Mutex<HashMap<String, Arc<LocalHttpClient>>>,
}

impl CoreFetch {
    fn new(flash_version: String, proxy_resolver: Option<ProxyResolver>) -> Self {
        Self {
            flash_version,
            proxy_resolver,
            clients: Mutex::new(HashMap::new()),
            loopback_clients: Mutex::new(HashMap::new()),
            lan_clients: Mutex::new(HashMap::new()),
        }
    }

    fn local_client_for(&self, plugin_id: &str, scope: LocalTargetScope) -> Arc<LocalHttpClient> {
        let (map_mutex, http_scope) = match scope {
            LocalTargetScope::Loopback => (&self.loopback_clients, LocalScope::Loopback),
            LocalTargetScope::Lan => (&self.lan_clients, LocalScope::Lan),
        };
        let mut clients = lock(map_mutex);
        if let Some(existing) = clients.get(plugin_id) {
            return Arc::clone(existing);
        }
        let fresh = Arc::new(LocalHttpClient::new(
            &self.flash_version,
            HttpTimeouts::default(),
            http_scope,
        ));
        clients.insert(plugin_id.to_owned(), Arc::clone(&fresh));
        fresh
    }

    fn client_for(&self, plugin_id: &str, url: &str) -> Arc<HttpClient> {
        let choice = self
            .proxy_resolver
            .as_ref()
            .and_then(|resolver| extract_url_host(url).map(|host| resolver(&host)))
            .unwrap_or_default();
        let mut clients = lock(&self.clients);
        if let Some(existing) = clients.get(plugin_id)
            && existing.proxy_choice() == &choice
        {
            return Arc::clone(existing);
        }
        let fresh = Arc::new(HttpClient::new_with_proxy(
            &self.flash_version,
            HttpTimeouts::default(),
            choice,
        ));
        clients.insert(plugin_id.to_owned(), Arc::clone(&fresh));
        fresh
    }
}

fn extract_url_host(url: &str) -> Option<String> {
    let (_, rest) = url.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    if let Some(after_open) = authority.strip_prefix('[') {
        let (ipv6, _) = after_open.split_once(']')?;
        return Some(ipv6.to_ascii_lowercase());
    }
    let host = authority.rsplit_once(':').map_or(authority, |(h, _)| h);
    (!host.is_empty()).then(|| host.to_ascii_lowercase())
}

fn map_http_error(err: &HttpError) -> CapError {
    match err {
        HttpError::Denied(msg) => CapError::denied(msg),
        HttpError::Quota(msg) => CapError::quota(msg),
        HttpError::Network(msg) => CapError::network(msg),
    }
}

fn map_cap_error(err: CapError) -> HttpError {
    match err.code {
        flash_plugin_protocol::message::error_code::DENIED => HttpError::Denied(err.message),
        flash_plugin_protocol::message::error_code::QUOTA => HttpError::Quota(err.message),
        _ => HttpError::Network(err.message),
    }
}

impl Fetch for CoreFetch {
    fn fetch(
        &self,
        plugin_id: &str,
        req: FetchRequest,
        declared_hosts: &[String],
    ) -> Result<FetchResponse, CapError> {
        let client = self.client_for(plugin_id, &req.url);
        let resp = client
            .send(
                &HttpRequest {
                    method: req.method,
                    url: req.url,
                    headers: req.headers,
                    body: req.body,
                },
                declared_hosts,
            )
            .map_err(|err| map_http_error(&err))?;
        Ok(FetchResponse {
            status: resp.status,
            url: resp.url,
            headers: resp.headers,
            body: resp.body,
        })
    }

    fn fetch_stream(
        &self,
        plugin_id: &str,
        req: FetchStreamRequest,
        declared_hosts: &[String],
        open_body: BodyOpener<'_>,
    ) -> Result<FetchResponse, CapError> {
        let client = self.client_for(plugin_id, &req.url);
        let resp = client
            .send_stream(
                &HttpStreamRequest {
                    method: req.method,
                    url: req.url,
                    headers: req.headers,
                    content_length: req.content_length,
                    timeout_total: req.timeout_total,
                },
                declared_hosts,
                || open_body().map_err(map_cap_error),
            )
            .map_err(|err| map_http_error(&err))?;
        Ok(FetchResponse {
            status: resp.status,
            url: resp.url,
            headers: resp.headers,
            body: resp.body,
        })
    }

    fn fetch_local(
        &self,
        plugin_id: &str,
        scope: LocalTargetScope,
        req: FetchRequest,
        declared_endpoints: &[String],
    ) -> Result<FetchResponse, CapError> {
        let client = self.local_client_for(plugin_id, scope);
        let resp = client
            .send(
                &HttpRequest {
                    method: req.method,
                    url: req.url,
                    headers: req.headers,
                    body: req.body,
                },
                declared_endpoints,
            )
            .map_err(|err| map_http_error(&err))?;
        Ok(FetchResponse {
            status: resp.status,
            url: resp.url,
            headers: resp.headers,
            body: resp.body,
        })
    }

    fn fetch_local_stream(
        &self,
        plugin_id: &str,
        scope: LocalTargetScope,
        req: FetchStreamRequest,
        declared_endpoints: &[String],
        open_body: BodyOpener<'_>,
    ) -> Result<FetchResponse, CapError> {
        let client = self.local_client_for(plugin_id, scope);
        let resp = client
            .send_stream(
                &HttpStreamRequest {
                    method: req.method,
                    url: req.url,
                    headers: req.headers,
                    content_length: req.content_length,
                    timeout_total: req.timeout_total,
                },
                declared_endpoints,
                || open_body().map_err(map_cap_error),
            )
            .map_err(|err| map_http_error(&err))?;
        Ok(FetchResponse {
            status: resp.status,
            url: resp.url,
            headers: resp.headers,
            body: resp.body,
        })
    }

    fn transfer(
        &self,
        plugin_id: &str,
        req: NetTransferParams,
        declared_hosts: &[String],
    ) -> Result<NetTransferResult, CapError> {
        let billed = AtomicU64::new(0);
        self.transfer_counted(plugin_id, req, declared_hosts, &billed)
    }

    fn transfer_counted(
        &self,
        plugin_id: &str,
        req: NetTransferParams,
        declared_hosts: &[String],
        billed_bytes: &AtomicU64,
    ) -> Result<NetTransferResult, CapError> {
        let client = self.client_for(plugin_id, &req.url);
        let direction = match req.direction {
            NetTransferDirection::Download => flash_http::TransferDirection::Download,
            NetTransferDirection::Upload => flash_http::TransferDirection::Upload,
        };
        let resp = client
            .transfer_counted(
                &flash_http::TransferRequest {
                    url: req.url,
                    direction,
                    bytes: req.bytes,
                    max_ms: req.max_ms,
                },
                declared_hosts,
                billed_bytes,
            )
            .map_err(|err| match err {
                HttpError::Denied(msg) => CapError::denied(msg),
                HttpError::Quota(msg) => CapError::quota(msg),
                HttpError::Network(msg) => CapError::network(msg),
            })?;
        Ok(NetTransferResult {
            status: resp.status,
            bytes: resp.bytes,
            first_byte_ms: resp.first_byte_ms,
            total_ms: resp.total_ms,
            stopped_at_max_ms: resp.stopped_at_max_ms,
            server_timing: resp.server_timing,
        })
    }

    fn drop_plugin(&self, plugin_id: &str) {
        lock(&self.clients).remove(plugin_id);
        lock(&self.loopback_clients).remove(plugin_id);
        lock(&self.lan_clients).remove(plugin_id);
    }
}

/// Core's capability server: wraps [`CapDispatcher`] and registers each installed plugin's policy.
pub(super) struct CoreCapabilityServer {
    dispatcher: CapDispatcher,
    fetch: Arc<dyn Fetch>,
}

impl CoreCapabilityServer {
    pub(super) fn new(flash_version: String, proxy_resolver: Option<ProxyResolver>) -> Self {
        let fetch: Arc<dyn Fetch> = Arc::new(CoreFetch::new(flash_version, proxy_resolver));
        Self {
            dispatcher: CapDispatcher::new(Arc::clone(&fetch)),
            fetch,
        }
    }

    pub(super) fn set_auth_provider(
        &self,
        provider: Arc<dyn flash_plugin_capabilities::service::AuthTokenProvider>,
    ) {
        self.dispatcher.set_auth_provider(provider);
    }

    pub(super) fn set_system_provider(
        &self,
        provider: Arc<dyn flash_plugin_capabilities::system::SystemCapsProvider>,
    ) {
        self.dispatcher.set_system_provider(provider);
    }

    pub(super) fn fetch(&self) -> Arc<dyn Fetch> {
        Arc::clone(&self.fetch)
    }

    pub(super) fn declared_hosts(&self, plugin_id: &str) -> Vec<String> {
        self.dispatcher.declared_hosts(plugin_id)
    }

    /// Registers policies for all installed plugins (zero threads spawned until a request arrives).
    pub(super) fn sync_installed(&self, installed: &[Installed], data_dir: &Path) {
        let d_root = data_root(data_dir);
        let s_root = state_root(data_dir);
        let mut keep = std::collections::HashSet::with_capacity(installed.len());
        for item in installed {
            keep.insert(item.id.clone());
            let folder_name = data_folder_name(&item.id);
            let channel = match item.kind {
                InstalledKind::Local => ChannelKind::Local,
                InstalledKind::Box => ChannelKind::Box,
            };
            let declared_hosts = item
                .manifest
                .permissions
                .as_ref()
                .map_or_default(|p| p.network.clone());
            let local_network = item
                .manifest
                .permissions
                .as_ref()
                .and_then(|p| p.local_network.as_ref())
                .map_or_default(|ln| LocalNetworkPolicy {
                    loopback: ln.loopback.clone(),
                    lan: ln.lan.clone(),
                });
            let system_permissions = item
                .manifest
                .permissions
                .as_ref()
                .map_or_default(|p| p.system.iter().copied().collect());
            let data_permissions = item
                .manifest
                .permissions
                .as_ref()
                .map_or_default(|p| p.data.iter().copied().collect());
            let allow_measure = item
                .manifest
                .permissions
                .as_ref()
                .is_some_and(|p| p.measure);
            self.dispatcher.register_plugin(PluginCapPolicy {
                id: item.id.clone(),
                channel,
                declared_hosts,
                local_network,
                system_permissions,
                data_permissions,
                allow_measure,
                data_dir: d_root.join(&folder_name),
                state_dir: s_root.join(&folder_name),
            });
        }
        self.dispatcher.retain_plugins(&keep);
    }

    pub(super) fn register_attachments(
        &self,
        plugin_id: &str,
        files: std::collections::HashMap<String, Arc<std::fs::File>>,
    ) {
        self.dispatcher.register_attachments(plugin_id, files);
    }

    pub(super) fn clear_attachments(&self, plugin_id: &str) {
        self.dispatcher.clear_attachments(plugin_id);
    }

    /// Empties `plugin_id`'s response cache when registered; returns `false` otherwise.
    pub(super) fn clear_cache(&self, plugin_id: &str) -> bool {
        self.dispatcher.clear_cache(plugin_id)
    }
}

impl CapabilityServer for CoreCapabilityServer {
    fn handle(
        &self,
        plugin_id: &str,
        _channel: ChannelKind,
        id: CapId,
        method: CapMethod,
        params_json: Option<String>,
        reply: Box<dyn FnOnce(CapResponse) + Send>,
    ) {
        let once = Mutex::new(Some(reply));
        let sink = Arc::new(move |resp: CapResponse| {
            if let Some(cb) = lock(&once).take() {
                cb(resp);
            }
        });
        self.dispatcher
            .handle(plugin_id, id, method, params_json, sink);
    }

    fn cancel(&self, plugin_id: &str, id: CapId) {
        self.dispatcher.cancel(plugin_id, id);
    }

    fn stop_plugin(&self, plugin_id: &str) {
        self.dispatcher.stop_plugin(plugin_id);
    }
}
