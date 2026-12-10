//! Asynchronous per-plugin capability dispatcher: lazy lane thread for storage/cache/files and
//! bounded short-lived fetch threads for `net.fetch`.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use flash_plugin_protocol::base64;
use flash_plugin_protocol::capability::{
    AuthTokenParams, AuthTokenResult, CapId, CapMethod, CapResponse, ChannelKind, NetFetchParams,
    NetFetchResult,
};
use flash_plugin_protocol::limits::{
    CAP_MAX_FETCHES, CAP_MAX_LANE_QUEUE, CAP_REPLY_BODY_BYTES, CAP_REQUEST_BODY_BYTES,
    NET_UPLOAD_TOTAL_MS,
};
use flash_plugin_protocol::manifest::{DataPermission, SystemPermission};
use flash_plugin_protocol::message::error_code;
use flash_plugin_protocol::web_url::{LocalTargetMatch, classify_local_target};
use serde_json::{Value, json};

use crate::CapError;
use crate::budget::{CapClock, SystemCapClock, WriteBudget};
use crate::cache::CacheStore;
pub use crate::fetch_types::{
    BodyOpener, Fetch, FetchRequest, FetchResponse, FetchStreamRequest, LocalNetworkPolicy,
    LocalTargetScope, NoopFetch,
};
use crate::files::FilesStore;
use crate::storage::StorageStore;
use crate::store_ops::{LaneStores, ensure_reply_line_cap, execute_lane_op};
use crate::system::{
    HandleRecord, HandleTable, NoopSystemCapsProvider, SystemCapContext, SystemCapsProvider,
};
use crate::transfer::{TransferBudget, run_transfer_response};
use crate::upload_stream::PreparedBodyParts;

/// Per-plugin capability configuration derived from the manifest and data layout.
#[derive(Debug, Clone)]
pub struct PluginCapPolicy {
    /// Plugin id (`author/name`).
    pub id: String,
    /// Channel kind (`Local` or `Box`).
    pub channel: ChannelKind,
    /// Declared hosts from `permissions.network`.
    pub declared_hosts: Vec<String>,
    /// Declared local-network endpoints from `permissions.localNetwork`.
    pub local_network: LocalNetworkPolicy,
    /// Declared system & desktop permissions from `permissions.system`.
    pub system_permissions: HashSet<SystemPermission>,
    /// Declared Flash personal data & utility permissions from `permissions.data`.
    pub data_permissions: HashSet<DataPermission>,
    /// Whether `permissions.measure` is granted for `net.transfer`.
    pub allow_measure: bool,
    /// `<data>/plugins/data/<id_>/`.
    pub data_dir: PathBuf,
    /// `<data>/plugins/state/<id_>/`.
    pub state_dir: PathBuf,
}

/// Callback invoked once a capability request finishes; called off the reader thread.
pub type ReplySink = Arc<dyn Fn(CapResponse) + Send + Sync>;

enum LaneWork {
    Op {
        id: CapId,
        method: CapMethod,
        params: Option<String>,
        reply: ReplySink,
    },
    SaveFetch {
        id: CapId,
        save_to: String,
        status: u16,
        url: String,
        headers: Vec<[String; 2]>,
        body: Vec<u8>,
        reply: ReplySink,
    },
}

struct LaneState {
    queue: VecDeque<LaneWork>,
    cancelled: HashSet<CapId>,
    running: bool,
    stopped: bool,
}

struct PluginSlot {
    policy: PluginCapPolicy,
    lane: Arc<Mutex<LaneState>>,
    stores: Arc<Mutex<LaneStores>>,
    transfer_budget: Arc<Mutex<TransferBudget>>,
    handles: Arc<HandleTable>,
    fetches_in_flight: Arc<AtomicUsize>,
    stopped: Arc<AtomicBool>,
}

/// Injected OAuth access-token provider (implemented by `flash-core`'s OAuth service).
pub trait AuthTokenProvider: Send + Sync + 'static {
    /// Returns the plugin's current access token, optionally forcing a refresh.
    fn auth_token(&self, plugin_id: &str, force_refresh: bool)
    -> Result<AuthTokenResult, CapError>;
}

/// Default [`AuthTokenProvider`] refusing every request with `SIGN_IN_REQUIRED`.
#[derive(Debug, Default)]
pub struct NoopAuthTokenProvider;

impl AuthTokenProvider for NoopAuthTokenProvider {
    fn auth_token(
        &self,
        _plugin_id: &str,
        _force_refresh: bool,
    ) -> Result<AuthTokenResult, CapError> {
        Err(CapError::sign_in_required("sign-in required"))
    }
}

/// Capability server managing per-plugin lazy lanes and bounded fetch threads.
pub struct CapDispatcher {
    fetch: Arc<dyn Fetch>,
    auth_provider: Mutex<Arc<dyn AuthTokenProvider>>,
    system_provider: Mutex<Arc<dyn SystemCapsProvider>>,
    clock: Arc<dyn CapClock>,
    plugins: Mutex<HashMap<String, Arc<PluginSlot>>>,
    #[cfg(feature = "test-hooks")]
    lane_spawns: Arc<AtomicUsize>,
    #[cfg(feature = "test-hooks")]
    fetch_spawns: Arc<AtomicUsize>,
}

impl CapDispatcher {
    /// Creates a dispatcher backed by `fetch` and the system monotonic clock.
    #[must_use]
    pub fn new(fetch: Arc<dyn Fetch>) -> Self {
        Self::with_clock(fetch, Arc::new(SystemCapClock::default()))
    }

    /// Creates a dispatcher with an injected clock (for write-rate tests).
    #[must_use]
    pub fn with_clock(fetch: Arc<dyn Fetch>, clock: Arc<dyn CapClock>) -> Self {
        CapDispatcher {
            fetch,
            auth_provider: Mutex::new(Arc::new(NoopAuthTokenProvider)),
            system_provider: Mutex::new(Arc::new(NoopSystemCapsProvider)),
            clock,
            plugins: Mutex::new(HashMap::new()),
            #[cfg(feature = "test-hooks")]
            lane_spawns: Arc::new(AtomicUsize::new(0)),
            #[cfg(feature = "test-hooks")]
            fetch_spawns: Arc::new(AtomicUsize::new(0)),
        }
    }

    /// Installs the OAuth access-token provider used to serve `auth.token`.
    pub fn set_auth_provider(&self, provider: Arc<dyn AuthTokenProvider>) {
        if let Ok(mut guard) = self.auth_provider.lock() {
            *guard = provider;
        }
    }

    /// Installs the system & desktop capability provider (`permissions.system`, `api >= 1.9`).
    pub fn set_system_provider(&self, provider: Arc<dyn SystemCapsProvider>) {
        if let Ok(mut guard) = self.system_provider.lock() {
            *guard = provider;
        }
    }

    fn build_slot(&self, policy: PluginCapPolicy) -> Arc<PluginSlot> {
        let stores = LaneStores {
            storage: StorageStore::new(policy.state_dir.clone()),
            cache: CacheStore::new(&policy.state_dir),
            files: FilesStore::new(policy.data_dir.clone()),
            budget: WriteBudget::new(Arc::clone(&self.clock)),
        };
        Arc::new(PluginSlot {
            policy,
            lane: Arc::new(Mutex::new(LaneState {
                queue: VecDeque::new(),
                cancelled: HashSet::new(),
                running: false,
                stopped: false,
            })),
            stores: Arc::new(Mutex::new(stores)),
            transfer_budget: Arc::new(Mutex::new(TransferBudget::new(Arc::clone(&self.clock)))),
            handles: Arc::new(HandleTable::new()),
            fetches_in_flight: Arc::new(AtomicUsize::new(0)),
            stopped: Arc::new(AtomicBool::new(false)),
        })
    }

    /// Registers or replaces a plugin's policy (creates no threads until a request arrives).
    pub fn register_plugin(&self, policy: PluginCapPolicy) {
        let id = policy.id.clone();
        let slot = self.build_slot(policy);
        if let Ok(mut map) = self.plugins.lock() {
            map.insert(id, slot);
        }
    }

    /// Returns the declared network hosts for `plugin_id` (empty if none or unknown).
    #[must_use]
    pub fn declared_hosts(&self, plugin_id: &str) -> Vec<String> {
        self.plugins
            .lock()
            .ok()
            .and_then(|map| map.get(plugin_id).map(|s| s.policy.declared_hosts.clone()))
            .unwrap_or_default()
    }

    /// Registers open read-only attachment handles (`att:N`) for `plugin_id`.
    pub fn register_attachments(
        &self,
        plugin_id: &str,
        files: HashMap<String, Arc<std::fs::File>>,
    ) {
        let slot = self
            .plugins
            .lock()
            .ok()
            .and_then(|map| map.get(plugin_id).cloned());
        if let Some(slot) = slot {
            let fresh = files
                .into_iter()
                .map(|(k, file)| (k, HandleRecord { file, path: None }))
                .collect();
            slot.handles.replace_prefix("att:", fresh);
        }
    }

    /// Drops all open attachment handles (`att:N`) for `plugin_id`.
    pub fn clear_attachments(&self, plugin_id: &str) {
        let slot = self
            .plugins
            .lock()
            .ok()
            .and_then(|map| map.get(plugin_id).cloned());
        if let Some(slot) = slot {
            slot.handles.clear_prefix("att:");
        }
    }

    /// Empties `plugin_id`'s cached entries in RAM and on disk if registered.
    pub fn clear_cache(&self, plugin_id: &str) -> bool {
        let slot = self
            .plugins
            .lock()
            .ok()
            .and_then(|map| map.get(plugin_id).cloned());
        let Some(slot) = slot else {
            return false;
        };
        if let Ok(mut stores) = slot.stores.lock() {
            stores.cache.clear();
            return true;
        }
        false
    }

    /// Cancels in-flight replies and drops pools/handles when `plugin_id`'s process stops, while
    /// preserving its registered policy in a fresh lazy slot so an idle-stopped or crashed plugin
    /// continues serving capabilities when respawned.
    pub fn stop_plugin(&self, plugin_id: &str) {
        let old_slot = self.plugins.lock().ok().and_then(|mut map| {
            let existing = map.get(plugin_id)?.clone();
            let fresh = self.build_slot(existing.policy.clone());
            map.insert(existing.policy.id.clone(), fresh)
        });
        self.teardown_slot(plugin_id, old_slot);
    }

    /// Permanently unregisters `plugin_id` (used when a plugin is removed or uninstalled).
    pub fn unregister_plugin(&self, plugin_id: &str) {
        let old_slot = self
            .plugins
            .lock()
            .ok()
            .and_then(|mut map| map.remove(plugin_id));
        self.teardown_slot(plugin_id, old_slot);
    }

    /// Removes every registered plugin whose id is not in `keep`.
    pub fn retain_plugins(&self, keep: &HashSet<String>) {
        let removed: Vec<(String, Arc<PluginSlot>)> =
            self.plugins.lock().ok().map_or_default(|mut map| {
                let drop_ids: Vec<String> = map
                    .keys()
                    .filter(|id| !keep.contains(*id))
                    .cloned()
                    .collect();
                drop_ids
                    .into_iter()
                    .filter_map(|id| map.remove(&id).map(|slot| (id, slot)))
                    .collect()
            });
        for (id, slot) in removed {
            self.teardown_slot(&id, Some(slot));
        }
    }

    fn teardown_slot(&self, plugin_id: &str, slot: Option<Arc<PluginSlot>>) {
        if let Some(slot) = slot {
            slot.stopped.store(true, Ordering::Relaxed);
            slot.handles.clear();
            if let Ok(mut lane) = slot.lane.lock() {
                lane.stopped = true;
                lane.queue.clear();
            }
        }
        if let Ok(provider) = self.system_provider.lock() {
            provider.cancel_plugin(plugin_id);
        }
        self.fetch.drop_plugin(plugin_id);
    }

    /// Marks an in-flight capability request as cancelled.
    pub fn cancel(&self, plugin_id: &str, id: CapId) {
        let slot = self
            .plugins
            .lock()
            .ok()
            .and_then(|map| map.get(plugin_id).cloned());
        if let Some(slot) = slot
            && let Ok(mut lane) = slot.lane.lock()
        {
            lane.cancelled.insert(id);
        }
    }

    /// Enqueues a capability request without blocking the caller's reader thread.
    pub fn handle(
        &self,
        plugin_id: &str,
        id: CapId,
        method: CapMethod,
        params_json: Option<String>,
        reply: ReplySink,
    ) {
        let slot = self
            .plugins
            .lock()
            .ok()
            .and_then(|map| map.get(plugin_id).cloned());
        let Some(slot) = slot else {
            reply(CapResponse::err(
                id,
                error_code::DENIED,
                "plugin not registered",
            ));
            return;
        };
        if !method.allowed_on(slot.policy.channel) {
            reply(CapResponse::err(
                id,
                error_code::DENIED,
                "capability not allowed on this channel",
            ));
            return;
        }
        if method == CapMethod::NetFetch {
            self.dispatch_fetch(&slot, id, params_json, &reply);
        } else if method == CapMethod::NetTransfer {
            self.dispatch_transfer(&slot, id, params_json, &reply);
        } else if method == CapMethod::AuthToken {
            self.dispatch_auth_token(&slot, id, params_json, &reply);
        } else if let Some(required_perm) = method.required_system_permission() {
            if !slot.policy.system_permissions.contains(&required_perm) {
                reply(CapResponse::err(
                    id,
                    error_code::DENIED,
                    "system permission not declared",
                ));
                return;
            }
            self.dispatch_system_cap(&slot, id, method, params_json, &reply);
        } else if let Some(required_perm) = method.required_data_permission() {
            if !slot.policy.data_permissions.contains(&required_perm) {
                reply(CapResponse::err(
                    id,
                    error_code::DENIED,
                    "data permission not declared",
                ));
                return;
            }
            self.dispatch_system_cap(&slot, id, method, params_json, &reply);
        } else if method.is_command_cap() {
            self.dispatch_system_cap(&slot, id, method, params_json, &reply);
        } else {
            self.enqueue_lane(
                &slot,
                LaneWork::Op {
                    id,
                    method,
                    params: params_json,
                    reply,
                },
            );
        }
    }

    #[cfg(feature = "test-hooks")]
    /// Number of lane threads spawned since creation.
    #[must_use]
    pub fn lane_spawns(&self) -> usize {
        self.lane_spawns.load(Ordering::Relaxed)
    }

    #[cfg(feature = "test-hooks")]
    /// Number of fetch threads spawned since creation.
    #[must_use]
    pub fn fetch_spawns(&self) -> usize {
        self.fetch_spawns.load(Ordering::Relaxed)
    }

    #[cfg_attr(
        not(feature = "test-hooks"),
        expect(clippy::unused_self, reason = "uses self.lane_spawns under test-hooks")
    )]
    fn enqueue_lane(&self, slot: &Arc<PluginSlot>, work: LaneWork) {
        let mut spawn_needed = false;
        {
            let Ok(mut lane) = slot.lane.lock() else {
                send_work_err(work, CapError::internal("lane lock poisoned"));
                return;
            };
            if lane.stopped {
                return;
            }
            if lane.queue.len() >= CAP_MAX_LANE_QUEUE {
                send_work_err(work, CapError::busy("lane queue full"));
                return;
            }
            lane.queue.push_back(work);
            if !lane.running {
                lane.running = true;
                spawn_needed = true;
            }
        }
        if spawn_needed {
            let slot_bg = Arc::clone(slot);
            #[cfg(feature = "test-hooks")]
            let spawns = Arc::clone(&self.lane_spawns);
            let res = thread::Builder::new()
                .name("flash-cap-lane".to_owned())
                .spawn(move || {
                    #[cfg(feature = "test-hooks")]
                    spawns.fetch_add(1, Ordering::Relaxed);
                    run_lane(&slot_bg);
                });
            if res.is_err()
                && let Ok(mut lane) = slot.lane.lock()
            {
                lane.running = false;
                while let Some(w) = lane.queue.pop_front() {
                    send_work_err(w, CapError::busy("cannot spawn lane thread"));
                }
            }
        }
    }

    fn dispatch_fetch(
        &self,
        slot: &Arc<PluginSlot>,
        id: CapId,
        params_json: Option<String>,
        reply: &ReplySink,
    ) {
        let fetch = Arc::clone(&self.fetch);
        self.spawn_concurrent_slot(slot, id, "flash-cap-fetch", true, reply, move |s, r| {
            run_fetch(&s, &*fetch, id, params_json.as_deref(), r);
        });
    }

    fn dispatch_transfer(
        &self,
        slot: &Arc<PluginSlot>,
        id: CapId,
        params_json: Option<String>,
        reply: &ReplySink,
    ) {
        if !slot.policy.allow_measure {
            reply(CapResponse::err(
                id,
                error_code::DENIED,
                "permissions.measure required",
            ));
            return;
        }
        let fetch = Arc::clone(&self.fetch);
        self.spawn_concurrent_slot(slot, id, "flash-cap-fetch", true, reply, move |s, r| {
            let resp = run_transfer_response(
                id,
                &s.policy.id,
                s.policy.allow_measure,
                &s.policy.declared_hosts,
                &*fetch,
                &s.transfer_budget,
                params_json.as_deref(),
            );
            s.fetches_in_flight.fetch_sub(1, Ordering::AcqRel);
            if !s.stopped.load(Ordering::Relaxed) && !is_cancelled(&s, id) {
                r(ensure_reply_line_cap(resp));
            }
        });
    }

    fn dispatch_auth_token(
        &self,
        slot: &Arc<PluginSlot>,
        id: CapId,
        params_json: Option<String>,
        reply: &ReplySink,
    ) {
        let provider: Arc<dyn AuthTokenProvider> = self.auth_provider.lock().map_or_else(
            |_| Arc::new(NoopAuthTokenProvider) as Arc<dyn AuthTokenProvider>,
            |g| Arc::clone(&*g),
        );
        self.spawn_concurrent_slot(slot, id, "flash-cap-auth", false, reply, move |s, r| {
            let outcome = run_auth_token(&s, &*provider, params_json.as_deref());
            s.fetches_in_flight.fetch_sub(1, Ordering::AcqRel);
            if s.stopped.load(Ordering::Relaxed) {
                return;
            }
            let resp = match outcome {
                Ok(val) => ensure_reply_line_cap(CapResponse::ok(id, val)),
                Err(err) => CapResponse::err(id, err.code, err.message),
            };
            r(resp);
        });
    }

    fn dispatch_system_cap(
        &self,
        slot: &Arc<PluginSlot>,
        id: CapId,
        method: CapMethod,
        params_json: Option<String>,
        reply: &ReplySink,
    ) {
        let provider: Arc<dyn SystemCapsProvider> = self.system_provider.lock().map_or_else(
            |_| Arc::new(NoopSystemCapsProvider) as Arc<dyn SystemCapsProvider>,
            |g| Arc::clone(&*g),
        );
        self.spawn_concurrent_slot(slot, id, "flash-cap-sys", false, reply, move |s, r| {
            let ctx = SystemCapContext {
                plugin_id: &s.policy.id,
                channel: s.policy.channel,
                data_dir: &s.policy.data_dir,
                handles: &s.handles,
                can_launch_external: s
                    .policy
                    .data_permissions
                    .contains(&DataPermission::CommandsLaunch),
            };
            let outcome = provider.call(&ctx, method, params_json.as_deref());
            s.fetches_in_flight.fetch_sub(1, Ordering::AcqRel);
            if s.stopped.load(Ordering::Relaxed) || is_cancelled(&s, id) {
                return;
            }
            let resp = match outcome {
                Ok(val) => ensure_reply_line_cap(CapResponse::ok(id, val)),
                Err(err) => CapResponse::err(id, err.code, err.message),
            };
            r(resp);
        });
    }

    #[cfg_attr(
        not(feature = "test-hooks"),
        expect(
            clippy::unused_self,
            reason = "uses self.fetch_spawns under test-hooks"
        )
    )]
    fn spawn_concurrent_slot<F>(
        &self,
        slot: &Arc<PluginSlot>,
        id: CapId,
        thread_name: &'static str,
        count_fetch: bool,
        reply: &ReplySink,
        job: F,
    ) where
        F: FnOnce(Arc<PluginSlot>, ReplySink) + Send + 'static,
    {
        let prev = slot.fetches_in_flight.fetch_add(1, Ordering::AcqRel);
        if prev >= CAP_MAX_FETCHES {
            slot.fetches_in_flight.fetch_sub(1, Ordering::AcqRel);
            reply(CapResponse::err(
                id,
                error_code::BUSY,
                "too many concurrent requests",
            ));
            return;
        }
        let slot_bg = Arc::clone(slot);
        let reply_bg = Arc::clone(reply);
        #[cfg(feature = "test-hooks")]
        let spawns = Arc::clone(&self.fetch_spawns);
        #[cfg(not(feature = "test-hooks"))]
        let _ = count_fetch;
        let res = thread::Builder::new()
            .name(thread_name.to_owned())
            .spawn(move || {
                #[cfg(feature = "test-hooks")]
                if count_fetch {
                    spawns.fetch_add(1, Ordering::Relaxed);
                }
                job(slot_bg, reply_bg);
            });
        if res.is_err() {
            slot.fetches_in_flight.fetch_sub(1, Ordering::AcqRel);
            reply(CapResponse::err(
                id,
                error_code::BUSY,
                "cannot spawn worker thread",
            ));
        }
    }
}

fn run_auth_token(
    slot: &PluginSlot,
    provider: &dyn AuthTokenProvider,
    params_json: Option<&str>,
) -> Result<Value, CapError> {
    let params: AuthTokenParams = match params_json {
        Some(raw) if !raw.trim().is_empty() && raw.trim() != "null" => {
            serde_json::from_str(raw).map_err(|_| CapError::invalid_params("invalid params"))?
        }
        _ => AuthTokenParams::default(),
    };
    let result: AuthTokenResult =
        provider.auth_token(&slot.policy.id, params.refresh.unwrap_or(false))?;
    serde_json::to_value(result).map_err(|_| CapError::internal("failed to encode auth token"))
}

fn send_work_err(work: LaneWork, err: CapError) {
    match work {
        LaneWork::Op { id, reply, .. } | LaneWork::SaveFetch { id, reply, .. } => {
            reply(CapResponse::err(id, err.code, err.message));
        }
    }
}

fn run_lane(slot: &Arc<PluginSlot>) {
    loop {
        let next = {
            let Ok(mut lane) = slot.lane.lock() else {
                return;
            };
            if lane.stopped {
                lane.running = false;
                return;
            }
            if let Some(work) = lane.queue.pop_front() {
                let id = match &work {
                    LaneWork::Op { id, .. } | LaneWork::SaveFetch { id, .. } => *id,
                };
                if lane.cancelled.remove(&id) {
                    continue;
                }
                work
            } else {
                lane.running = false;
                if let Ok(mut stores) = slot.stores.lock() {
                    let LaneStores { cache, budget, .. } = &mut *stores;
                    cache.flush(budget);
                }
                return;
            }
        };
        if slot.stopped.load(Ordering::Relaxed) {
            return;
        }
        match next {
            LaneWork::Op {
                id,
                method,
                params,
                reply,
            } => {
                let response =
                    execute_lane_op(&slot.stores, &slot.handles, id, method, params.as_deref());
                if !slot.stopped.load(Ordering::Relaxed) && !is_cancelled(slot, id) {
                    reply(ensure_reply_line_cap(response));
                }
            }
            LaneWork::SaveFetch {
                id,
                save_to,
                status,
                url,
                headers,
                body,
                reply,
            } => {
                let res = slot.stores.lock().map_or_else(
                    |_| Err(CapError::internal("store lock poisoned")),
                    |mut stores| {
                        let LaneStores { files, budget, .. } = &mut *stores;
                        files.save_bytes(&save_to, &body, budget)
                    },
                );
                let response = match res {
                    Ok(size) => {
                        let val = serde_json::to_value(NetFetchResult {
                            status,
                            url,
                            headers,
                            body: None,
                            size: usize::try_from(size).unwrap_or(body.len()),
                        })
                        .unwrap_or_else(|_| json!({}));
                        CapResponse::ok(id, val)
                    }
                    Err(e) => CapResponse::err(id, e.code, e.message),
                };
                if !slot.stopped.load(Ordering::Relaxed) && !is_cancelled(slot, id) {
                    reply(ensure_reply_line_cap(response));
                }
            }
        }
    }
}

fn is_cancelled(slot: &PluginSlot, id: CapId) -> bool {
    slot.lane
        .lock()
        .is_ok_and(|mut lane| lane.cancelled.remove(&id))
}

fn run_fetch(
    slot: &Arc<PluginSlot>,
    fetch: &dyn Fetch,
    id: CapId,
    params_json: Option<&str>,
    reply: ReplySink,
) {
    let result = parse_and_fetch(slot, fetch, params_json);
    slot.fetches_in_flight.fetch_sub(1, Ordering::AcqRel);
    if slot.stopped.load(Ordering::Relaxed) || is_cancelled(slot, id) {
        return;
    }
    match result {
        Ok((resp, Some(save_to))) => {
            // Route saveTo through the plugin's lane so file quota checks never race.
            let work = LaneWork::SaveFetch {
                id,
                save_to,
                status: resp.status,
                url: resp.url,
                headers: resp.headers,
                body: resp.body,
                reply,
            };
            let mut spawn_needed = false;
            if let Ok(mut lane) = slot.lane.lock() {
                if lane.stopped {
                    return;
                }
                if lane.queue.len() >= CAP_MAX_LANE_QUEUE {
                    send_work_err(work, CapError::busy("lane queue full"));
                    return;
                }
                lane.queue.push_back(work);
                if !lane.running {
                    lane.running = true;
                    spawn_needed = true;
                }
            }
            if spawn_needed {
                let slot_bg = Arc::clone(slot);
                let res = thread::Builder::new()
                    .name("flash-cap-lane".to_owned())
                    .spawn(move || run_lane(&slot_bg));
                if res.is_err()
                    && let Ok(mut lane) = slot.lane.lock()
                {
                    lane.running = false;
                    while let Some(item) = lane.queue.pop_front() {
                        send_work_err(item, CapError::busy("capability lane unavailable"));
                    }
                }
            }
        }
        Ok((resp, None)) => {
            let size = resp.body.len();
            let encoded = base64::encode(&resp.body);
            let val = serde_json::to_value(NetFetchResult {
                status: resp.status,
                url: resp.url,
                headers: resp.headers,
                body: Some(encoded),
                size,
            })
            .unwrap_or_else(|_| json!({}));
            reply(ensure_reply_line_cap(CapResponse::ok(id, val)));
        }
        Err(e) => reply(CapResponse::err(id, e.code, e.message)),
    }
}

fn parse_and_fetch(
    slot: &PluginSlot,
    fetch: &dyn Fetch,
    params_json: Option<&str>,
) -> Result<(FetchResponse, Option<String>), CapError> {
    let raw = params_json.ok_or_else(|| CapError::invalid_params("missing params"))?;
    let params: NetFetchParams = serde_json::from_str(raw)
        .map_err(|_| CapError::invalid_params("invalid net.fetch params"))?;
    if params.body.is_some() && params.body_parts.is_some() {
        return Err(CapError::invalid_params(
            "body and bodyParts are mutually exclusive",
        ));
    }
    if let Some(save_to) = &params.save_to {
        crate::path::validate_rel_path(save_to)?;
    }

    let local_match = classify_local_target(
        &params.url,
        &slot.policy.local_network.loopback,
        &slot.policy.local_network.lan,
    );

    let resp = if let Some(parts) = params.body_parts {
        let prepared = PreparedBodyParts::prepare(&slot.stores, &slot.handles, &parts)?;
        let stream_req = FetchStreamRequest {
            method: params.method,
            url: params.url,
            headers: params.headers,
            content_length: prepared.total_bytes(),
            timeout_total: Duration::from_millis(NET_UPLOAD_TOTAL_MS),
        };
        let open_body = || Ok(prepared.open_reader());
        match local_match {
            Some(LocalTargetMatch::Loopback) => fetch.fetch_local_stream(
                &slot.policy.id,
                LocalTargetScope::Loopback,
                stream_req,
                &slot.policy.local_network.loopback,
                &open_body,
            )?,
            Some(LocalTargetMatch::Lan) => fetch.fetch_local_stream(
                &slot.policy.id,
                LocalTargetScope::Lan,
                stream_req,
                &slot.policy.local_network.lan,
                &open_body,
            )?,
            None => fetch.fetch_stream(
                &slot.policy.id,
                stream_req,
                &slot.policy.declared_hosts,
                &open_body,
            )?,
        }
    } else {
        let body = match params.body {
            Some(b64) => {
                let decoded = base64::decode(&b64)
                    .map_err(|_| CapError::invalid_params("invalid base64 body"))?;
                if decoded.len() > CAP_REQUEST_BODY_BYTES {
                    return Err(CapError::quota("request body exceeds limit"));
                }
                Some(decoded)
            }
            None => None,
        };
        let req = FetchRequest {
            method: params.method,
            url: params.url,
            headers: params.headers,
            body,
        };
        match local_match {
            Some(LocalTargetMatch::Loopback) => fetch.fetch_local(
                &slot.policy.id,
                LocalTargetScope::Loopback,
                req,
                &slot.policy.local_network.loopback,
            )?,
            Some(LocalTargetMatch::Lan) => fetch.fetch_local(
                &slot.policy.id,
                LocalTargetScope::Lan,
                req,
                &slot.policy.local_network.lan,
            )?,
            None => fetch.fetch(&slot.policy.id, req, &slot.policy.declared_hosts)?,
        }
    };
    if resp.body.len() > CAP_REPLY_BODY_BYTES {
        return Err(CapError::quota("response body exceeds limit"));
    }
    Ok((resp, params.save_to))
}
