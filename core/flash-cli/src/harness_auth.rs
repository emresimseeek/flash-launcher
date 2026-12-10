//! Authentication, HTTP transport, and capability wiring for `flash harness`.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex, PoisonError};

use flash_http::{
    HttpClient, HttpError, HttpRequest, HttpStreamRequest, HttpTimeouts, LocalHttpClient,
    LocalScope,
};
use flash_plugin_capabilities::CapError;
use flash_plugin_capabilities::net_fixture::FixtureFetch;
use flash_plugin_capabilities::service::{
    AuthTokenProvider, BodyOpener, CapDispatcher, Fetch, FetchRequest, FetchResponse,
    FetchStreamRequest, LocalNetworkPolicy, LocalTargetScope, PluginCapPolicy,
};
use flash_plugin_host::capability::CapabilityServer;
use flash_plugin_host::discovery::ChainDiscovery;
use flash_plugin_host::manifest_io::FsManifests;
use flash_plugin_host::{
    Deps, HostConfig, Installed, InstalledKind, ProcessHost, Spawn, SystemClock, ThreadHost,
};
use flash_plugin_protocol::Limits;
use flash_plugin_protocol::capability::{
    AuthTokenResult, CapId, CapMethod, CapResponse, ChannelKind, NetTransferDirection,
    NetTransferParams, NetTransferResult,
};
use flash_plugin_protocol::manifest::Manifest;
use flash_plugin_protocol::message::Os;

use crate::harness_cmd::{AcceptFolder, HarnessEvents};
use crate::net_preload::{HarnessSpawn, prepare_node_fixture_preload};
use crate::node::candidate_node;
use crate::paths::find_box_helper;

/// CLI flags forwarded to `flash harness`.
pub(crate) struct HarnessOptions<'a> {
    pub is_box: bool,
    pub token: Option<String>,
    pub token_on_refresh: Option<String>,
    pub net_fixture: Option<&'a Path>,
    pub target_os: Option<Os>,
}

struct TokenState {
    current: Option<String>,
    on_refresh: Option<String>,
}

/// Harness `ctx.auth.token` responder supporting `--token` and `--token-on-refresh`.
pub(crate) struct HarnessTokenProvider {
    state: Mutex<TokenState>,
}

impl HarnessTokenProvider {
    #[must_use]
    pub(crate) fn new(token: Option<String>, token_on_refresh: Option<String>) -> Self {
        Self {
            state: Mutex::new(TokenState {
                current: token,
                on_refresh: token_on_refresh,
            }),
        }
    }
}

impl AuthTokenProvider for HarnessTokenProvider {
    fn auth_token(
        &self,
        _plugin_id: &str,
        force_refresh: bool,
    ) -> Result<AuthTokenResult, CapError> {
        let mut guard = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let next = if force_refresh {
            match &guard.on_refresh {
                Some(tok) => {
                    let tok = tok.clone();
                    guard.current = Some(tok.clone());
                    tok
                }
                None => return Err(CapError::sign_in_required("sign-in required")),
            }
        } else {
            guard
                .current
                .clone()
                .ok_or_else(|| CapError::sign_in_required("sign-in required"))?
        };
        Ok(AuthTokenResult {
            access_token: next,
            expires_at: None,
            scopes: Vec::new(),
        })
    }
}

struct HarnessFetch {
    client: Mutex<Option<Arc<HttpClient>>>,
    loopback_client: Mutex<Option<Arc<LocalHttpClient>>>,
    lan_client: Mutex<Option<Arc<LocalHttpClient>>>,
}

impl HarnessFetch {
    fn new() -> Self {
        Self {
            client: Mutex::new(None),
            loopback_client: Mutex::new(None),
            lan_client: Mutex::new(None),
        }
    }

    fn public_client(&self) -> Arc<HttpClient> {
        let mut guard = self.client.lock().unwrap_or_else(PoisonError::into_inner);
        Arc::clone(guard.get_or_insert_with(|| {
            Arc::new(HttpClient::new(
                env!("CARGO_PKG_VERSION"),
                HttpTimeouts::default(),
            ))
        }))
    }

    fn local_client(&self, scope: LocalTargetScope) -> Arc<LocalHttpClient> {
        let (slot, http_scope) = match scope {
            LocalTargetScope::Loopback => (&self.loopback_client, LocalScope::Loopback),
            LocalTargetScope::Lan => (&self.lan_client, LocalScope::Lan),
        };
        let mut guard = slot.lock().unwrap_or_else(PoisonError::into_inner);
        Arc::clone(guard.get_or_insert_with(|| {
            Arc::new(LocalHttpClient::new(
                env!("CARGO_PKG_VERSION"),
                HttpTimeouts::default(),
                http_scope,
            ))
        }))
    }
}

fn map_harness_http_error(err: &HttpError) -> CapError {
    match err {
        HttpError::Denied(msg) => CapError::denied(msg),
        HttpError::Quota(msg) => CapError::quota(msg),
        HttpError::Network(msg) => CapError::network(msg),
    }
}

fn map_harness_cap_error(err: CapError) -> HttpError {
    match err.code {
        flash_plugin_protocol::message::error_code::DENIED => HttpError::Denied(err.message),
        flash_plugin_protocol::message::error_code::QUOTA => HttpError::Quota(err.message),
        _ => HttpError::Network(err.message),
    }
}

impl Fetch for HarnessFetch {
    fn fetch(
        &self,
        _plugin_id: &str,
        req: FetchRequest,
        declared_hosts: &[String],
    ) -> Result<FetchResponse, CapError> {
        let client = self.public_client();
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
            .map_err(|err| map_harness_http_error(&err))?;
        Ok(FetchResponse {
            status: resp.status,
            url: resp.url,
            headers: resp.headers,
            body: resp.body,
        })
    }

    fn fetch_stream(
        &self,
        _plugin_id: &str,
        req: FetchStreamRequest,
        declared_hosts: &[String],
        open_body: BodyOpener<'_>,
    ) -> Result<FetchResponse, CapError> {
        let client = self.public_client();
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
                || open_body().map_err(map_harness_cap_error),
            )
            .map_err(|err| map_harness_http_error(&err))?;
        Ok(FetchResponse {
            status: resp.status,
            url: resp.url,
            headers: resp.headers,
            body: resp.body,
        })
    }

    fn fetch_local(
        &self,
        _plugin_id: &str,
        scope: LocalTargetScope,
        req: FetchRequest,
        declared_endpoints: &[String],
    ) -> Result<FetchResponse, CapError> {
        let client = self.local_client(scope);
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
            .map_err(|err| map_harness_http_error(&err))?;
        Ok(FetchResponse {
            status: resp.status,
            url: resp.url,
            headers: resp.headers,
            body: resp.body,
        })
    }

    fn fetch_local_stream(
        &self,
        _plugin_id: &str,
        scope: LocalTargetScope,
        req: FetchStreamRequest,
        declared_endpoints: &[String],
        open_body: BodyOpener<'_>,
    ) -> Result<FetchResponse, CapError> {
        let client = self.local_client(scope);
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
                || open_body().map_err(map_harness_cap_error),
            )
            .map_err(|err| map_harness_http_error(&err))?;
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
        _plugin_id: &str,
        req: NetTransferParams,
        declared_hosts: &[String],
        billed_bytes: &AtomicU64,
    ) -> Result<NetTransferResult, CapError> {
        let client = {
            let mut guard = self.client.lock().unwrap_or_else(PoisonError::into_inner);
            Arc::clone(guard.get_or_insert_with(|| {
                Arc::new(HttpClient::new(
                    env!("CARGO_PKG_VERSION"),
                    HttpTimeouts::default(),
                ))
            }))
        };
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

    fn drop_plugin(&self, _plugin_id: &str) {
        *self.client.lock().unwrap_or_else(PoisonError::into_inner) = None;
        *self
            .loopback_client
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = None;
        *self
            .lan_client
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = None;
    }
}

struct HarnessCaps {
    dispatcher: CapDispatcher,
}

impl CapabilityServer for HarnessCaps {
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
            if let Some(cb) = once.lock().unwrap_or_else(PoisonError::into_inner).take() {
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

pub(crate) struct HarnessTransport {
    is_box: bool,
    token: Option<String>,
    token_on_refresh: Option<String>,
    fetch: Arc<dyn Fetch>,
    spawn: Arc<dyn Spawn>,
}

pub(crate) fn prepare_transport(
    temp_root: &Path,
    manifest: &Manifest,
    options: HarnessOptions<'_>,
) -> Result<HarnessTransport, String> {
    let record_path = std::env::var_os("FLASH_HARNESS_NET_RECORD").map(PathBuf::from);
    let fetch: Arc<dyn Fetch> = match options.net_fixture {
        Some(path) => {
            Arc::new(FixtureFetch::from_file(path)?.with_record_path(record_path.clone()))
        }
        None => Arc::new(HarnessFetch::new()),
    };
    let preload_import = if !options.is_box
        && let Some(path) = options.net_fixture
    {
        let declared = manifest
            .permissions
            .as_ref()
            .map_or(&[][..], |p| p.network.as_slice());
        Some(prepare_node_fixture_preload(
            temp_root,
            path,
            declared,
            record_path.as_deref(),
        )?)
    } else {
        None
    };
    Ok(HarnessTransport {
        is_box: options.is_box,
        token: options.token,
        token_on_refresh: options.token_on_refresh,
        fetch,
        spawn: Arc::new(HarnessSpawn::new(preload_import)),
    })
}

pub(crate) fn build_harness_host(
    temp_root: &Path,
    abs_folder: PathBuf,
    manifest: Manifest,
    transport: HarnessTransport,
    events: Arc<HarnessEvents>,
) -> ThreadHost {
    let HarnessTransport {
        is_box,
        token,
        token_on_refresh,
        fetch,
        spawn,
    } = transport;
    let node_setting = candidate_node(
        std::env::var_os("FLASH_NODE").as_deref(),
        std::env::var_os("PATH").as_deref(),
    );
    let box_helper = if is_box { find_box_helper() } else { None };
    let host = ThreadHost::new(
        HostConfig {
            data_root: temp_root.to_path_buf(),
            flash_version: env!("CARGO_PKG_VERSION").to_owned(),
            limits: Limits::default(),
            box_helper,
            secrets_enabled: false,
            views_enabled: true,
            menu_bar_enabled: true,
            commands_enabled: true,
            rich_ui_enabled: true,
        },
        Deps {
            spawn,
            clock: Arc::new(SystemClock::new()),
            folders: Arc::new(AcceptFolder),
            manifests: Arc::new(FsManifests),
            node: Arc::new(ChainDiscovery {
                setting: node_setting,
                shell: None,
                path: None,
            }),
        },
        events,
    );

    let plugin_id = manifest.id.clone();
    let folder_name = plugin_id.replace('/', "_");
    let dispatcher = CapDispatcher::new(fetch);
    dispatcher.set_auth_provider(Arc::new(HarnessTokenProvider::new(token, token_on_refresh)));
    dispatcher.register_plugin(PluginCapPolicy {
        id: plugin_id.clone(),
        channel: if is_box {
            ChannelKind::Box
        } else {
            ChannelKind::Local
        },
        declared_hosts: manifest
            .permissions
            .as_ref()
            .map_or_default(|p| p.network.clone()),
        local_network: manifest
            .permissions
            .as_ref()
            .and_then(|p| p.local_network.as_ref())
            .map_or_default(|ln| LocalNetworkPolicy {
                loopback: ln.loopback.clone(),
                lan: ln.lan.clone(),
            }),
        system_permissions: manifest
            .permissions
            .as_ref()
            .map_or_default(|p| p.system.iter().copied().collect()),
        data_permissions: manifest
            .permissions
            .as_ref()
            .map_or_default(|p| p.data.iter().copied().collect()),
        allow_measure: manifest.permissions.as_ref().is_some_and(|p| p.measure),
        data_dir: temp_root.join("plugins").join("data").join(&folder_name),
        state_dir: temp_root.join("plugins").join("state").join(&folder_name),
    });
    host.set_capabilities(Arc::new(HarnessCaps { dispatcher }));
    host.set_plugin_output(true);
    let defaults = Arc::new(manifest.default_settings());
    let has_menu_bar = manifest.menu_bar.is_some();
    host.set_installed(vec![Installed {
        id: plugin_id,
        folder: abs_folder,
        pin: "harness".to_owned(),
        manifest: Arc::new(manifest),
        enabled: true,
        kind: if is_box {
            InstalledKind::Box
        } else {
            InstalledKind::Local
        },
        settings: defaults,
        is_dev: false,
        menu_bar_on: has_menu_bar,
    }]);
    host
}

#[cfg(test)]
mod tests {
    use flash_plugin_capabilities::service::AuthTokenProvider;
    use flash_plugin_protocol::message::error_code;

    use super::HarnessTokenProvider;

    #[test]
    fn harness_token_on_refresh_answers_the_second_and_persists() {
        let provider = HarnessTokenProvider::new(
            Some("test-token-not-real-first".to_owned()),
            Some("test-token-not-real-second".to_owned()),
        );
        let initial = provider
            .auth_token("flash/spotify", false)
            .expect("initial token");
        assert_eq!(initial.access_token, "test-token-not-real-first");

        let refreshed = provider
            .auth_token("flash/spotify", true)
            .expect("refresh returns second token");
        assert_eq!(refreshed.access_token, "test-token-not-real-second");

        let subsequent = provider
            .auth_token("flash/spotify", false)
            .expect("subsequent reads return persisted refreshed token");
        assert_eq!(subsequent.access_token, "test-token-not-real-second");
    }

    #[test]
    fn harness_forced_refresh_without_it_is_sign_in_required() {
        let provider =
            HarnessTokenProvider::new(Some("test-token-not-real-first".to_owned()), None);
        let initial = provider
            .auth_token("flash/spotify", false)
            .expect("initial token");
        assert_eq!(initial.access_token, "test-token-not-real-first");

        let err = provider
            .auth_token("flash/spotify", true)
            .expect_err("forced refresh without --token-on-refresh must require sign-in");
        assert_eq!(err.code, error_code::SIGN_IN_REQUIRED);
    }
}
