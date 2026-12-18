//! JSON command handlers for Flash Sparks Phase 2 remote environments:
//! - Host daemon lifecycle & Tailscale Serve (`env_host_*`, `env_tailscale_*`)
//! - Vaudenay SAS & one-paste `flash-link://` pairing (`env_pair_*`)
//! - Paired environment management, capabilities & project mapping (`env_list`, `env_ping`,
//!   `env_update`, `env_unlink`, `env_capabilities`, `env_projects_list`, `project_link_remote`)
//! - Cross-machine thread handoff (`thread_handoff`)

use std::collections::BTreeMap;
use std::sync::Arc;

use flash_agents::remote::{
    FlashLinkBundle, PairDecisionState, PeerHttpClient, RemoteHostConfig, RemoteSparksServer,
    RemoteTransportKind, client_finish_sas_pair, disable_tailscale_serve, enable_tailscale_serve,
    probe_tailscale, validate_endpoint_url,
};
use flash_agents::{
    AgentEnvironment, AgentProjectLink, AgentRun, AgentThread, ApprovalPolicy,
    DEFAULT_ENVIRONMENT_ID, RunStatus, ThreadStatus, WorktreeMode, allocate_id,
};
use flash_plugin_host::program::RunStop;
use flash_store::{AgentRemoteWriteOp, WriteOp};
use serde_json::{Value as JsonValue, json};

use crate::error::Error;
use crate::sync::lock;

use super::convert::{
    environment_to_row, map_agent_err, opt_str, project_link_to_row, require_str, run_to_row,
    thread_to_row, to_json,
};
use super::remote_host::{AgentsRemoteHostHandler, local_machine_name, local_os_tag};
use super::{AgentsService, commit_op, commit_ops, emit_agents_changed_force};

impl AgentsService {
    /// Returns live status of the local remote Sparks host daemon, identity fingerprint, and
    /// pending interactive visual SAS pairing requests.
    pub(super) fn op_env_host_status(&self) -> Result<String, Error> {
        let (running, loopback_url, local_port, pending_pairs) = {
            let guard = lock(&self.remote_server);
            if let Some(srv) = guard.as_ref() {
                (
                    true,
                    Some(srv.loopback_url()),
                    Some(srv.local_addr().port()),
                    srv.pending_pair_approvals(),
                )
            } else {
                (false, None, None, Vec::new())
            }
        };
        let (tailscale_https_url, daemon_enabled, daemon_port, ts_port, ceiling) = {
            let g = lock(&self.inner);
            (
                g.tailscale_serve_url.clone(),
                g.settings.remote_daemon_enabled,
                g.settings.remote_daemon_port,
                g.settings.remote_tailscale_port,
                g.settings.remote_policy_ceiling,
            )
        };
        // Avoid touching OS Keychain if daemon isn't running and no environments exist yet.
        let has_any_env = !lock(&self.inner).environments.is_empty();
        let identity = if running || has_any_env || daemon_enabled {
            self.remote_keys.get_or_create_identity().ok()
        } else {
            None
        };
        to_json(&json!({
            "running": running,
            "daemon_enabled": daemon_enabled,
            "configured_port": daemon_port,
            "tailscale_port": ts_port,
            "local_port": local_port,
            "loopback_url": loopback_url,
            "tailscale_https_url": tailscale_https_url,
            "environment_id": identity.as_ref().map(|i| i.env_id()),
            "fingerprint_hex": identity.as_ref().map(|i| i.fingerprint_hex()),
            "os": local_os_tag(),
            "host_name": local_machine_name(),
            "remote_policy_ceiling": ceiling,
            "pending_pair_approvals": pending_pairs,
        }))
    }

    /// Starts the loopback `127.0.0.1` remote Sparks host daemon (idempotent).
    pub(super) fn op_env_host_start(self: &Arc<Self>, v: &JsonValue) -> Result<String, Error> {
        if let Some(share) = v.get("share_local_sessions").and_then(JsonValue::as_bool) {
            lock(&self.inner).default_share_local_sessions = share;
        }
        let port = v
            .get("port")
            .and_then(JsonValue::as_u64)
            .and_then(|p| u16::try_from(p).ok())
            .unwrap_or_else(|| lock(&self.inner).settings.remote_daemon_port);
        self.start_remote_host_daemon(port)?;
        self.op_env_host_status()
    }

    /// Internal idempotent helper to start the loopback `RemoteSparksServer`.
    pub(super) fn start_remote_host_daemon(self: &Arc<Self>, port: u16) -> Result<(), Error> {
        if lock(&self.inner).shutting_down {
            return Err(Error::ShuttingDown);
        }
        if lock(&self.remote_server).is_some() {
            return Ok(());
        }
        let identity = self.remote_keys.get_or_create_identity()?;
        let peer_ids: Vec<String> = lock(&self.inner)
            .environments
            .iter()
            .filter(|e| e.status != "revoked")
            .map(|e| e.id.clone())
            .collect();
        let initial_peers = self.remote_keys.load_peers(&peer_ids);
        let handler = Arc::new(AgentsRemoteHostHandler::new(Arc::downgrade(self)));
        let server = Arc::new(
            RemoteSparksServer::start(RemoteHostConfig {
                port,
                host_name: local_machine_name(),
                host_os: local_os_tag().to_owned(),
                identity,
                initial_peers,
                handler,
            })
            .map_err(|e| map_agent_err(&e))?,
        );

        let (installed, shared) = {
            let g = lock(&self.inner);
            let mut slot = lock(&self.remote_server);
            if g.shutting_down || slot.is_some() {
                (false, None)
            } else {
                *slot = Some(Arc::clone(&server));
                (true, g.shared.clone())
            }
        };
        if !installed {
            server.stop();
            if lock(&self.inner).shutting_down {
                return Err(Error::ShuttingDown);
            }
            return Ok(());
        }
        emit_agents_changed_force(shared.as_ref());
        Ok(())
    }

    /// Stops the loopback remote Sparks host daemon and tears down any dedicated Tailscale Serve port.
    pub(super) fn op_env_host_stop(&self) -> Result<String, Error> {
        self.stop_remote_host_daemon();
        self.op_env_host_status()
    }

    pub(super) fn stop_remote_host_daemon(&self) {
        let ts_port = {
            let mut g = lock(&self.inner);
            let active = g.tailscale_serve_url.take().is_some();
            active.then_some(g.settings.remote_tailscale_port)
        };
        if let Some(p) = ts_port {
            let stop = RunStop::new();
            let _ = disable_tailscale_serve(p, &stop);
        }
        let server = lock(&self.remote_server).take();
        let had_active = ts_port.is_some() || server.is_some();
        if let Some(srv) = server {
            srv.stop();
        }
        if had_active {
            let shared = lock(&self.inner).shared.clone();
            emit_agents_changed_force(shared.as_ref());
        }
    }

    /// Probes the local Tailscale CLI (`tailscale status --json`) and returns peer discovery info.
    pub(super) fn op_env_tailscale_probe() -> Result<String, Error> {
        let stop = RunStop::new();
        let status = probe_tailscale(&stop);
        to_json(&json!({ "tailscale": status }))
    }

    /// Exposes the running local daemon privately inside the user's tailnet via
    /// `tailscale serve --bg --https=<port> http://127.0.0.1:<local_port>` with Funnel verification.
    pub(super) fn op_env_tailscale_serve_enable(
        self: &Arc<Self>,
        v: &JsonValue,
    ) -> Result<String, Error> {
        let (default_daemon_port, default_ts_port) = {
            let g = lock(&self.inner);
            (
                g.settings.remote_daemon_port,
                g.settings.remote_tailscale_port,
            )
        };
        if lock(&self.remote_server).is_none() {
            self.start_remote_host_daemon(default_daemon_port)?;
        }
        let local_port = lock(&self.remote_server)
            .as_ref()
            .map(|s| s.local_addr().port())
            .ok_or(Error::Internal {
                message: "remote host daemon not running".to_owned(),
            })?;
        let https_port = v
            .get("https_port")
            .and_then(JsonValue::as_u64)
            .and_then(|p| u16::try_from(p).ok())
            .unwrap_or(default_ts_port);
        let stop = RunStop::new();
        let info =
            enable_tailscale_serve(https_port, local_port, &stop).map_err(|e| map_agent_err(&e))?;
        let shared = {
            let mut g = lock(&self.inner);
            g.tailscale_serve_url = Some(info.https_url.clone());
            g.shared.clone()
        };
        emit_agents_changed_force(shared.as_ref());
        to_json(&json!({ "serve": info }))
    }

    /// Tears down ONLY Flash's dedicated Tailscale Serve port (`--https=<port> off`).
    pub(super) fn op_env_tailscale_serve_disable(&self, v: &JsonValue) -> Result<String, Error> {
        let https_port = v
            .get("https_port")
            .and_then(JsonValue::as_u64)
            .and_then(|p| u16::try_from(p).ok())
            .unwrap_or_else(|| lock(&self.inner).settings.remote_tailscale_port);
        let stop = RunStop::new();
        let _ = disable_tailscale_serve(https_port, &stop);
        let shared = {
            let mut g = lock(&self.inner);
            g.tailscale_serve_url = None;
            g.shared.clone()
        };
        emit_agents_changed_force(shared.as_ref());
        to_json(&json!({ "disabled": true, "https_port": https_port }))
    }

    /// Opens a 120-second interactive visual SAS pairing window on this Host.
    pub(super) fn op_env_pair_window_open(self: &Arc<Self>) -> Result<String, Error> {
        let port = lock(&self.inner).settings.remote_daemon_port;
        if lock(&self.remote_server).is_none() {
            self.start_remote_host_daemon(port)?;
        }
        let srv = lock(&self.remote_server).clone().ok_or(Error::Internal {
            message: "remote host daemon not running".to_owned(),
        })?;
        let expires_at_ms = srv.open_pairing_window();
        to_json(&json!({ "open": true, "expires_at_ms": expires_at_ms }))
    }

    /// Generates a single-use 5-minute 256-bit `flash-link://pair/v1?ep=...&fp=...#<psk>` URI.
    pub(super) fn op_env_pair_flash_link(self: &Arc<Self>, v: &JsonValue) -> Result<String, Error> {
        let port = lock(&self.inner).settings.remote_daemon_port;
        if lock(&self.remote_server).is_none() {
            self.start_remote_host_daemon(port)?;
        }
        let srv = lock(&self.remote_server).clone().ok_or(Error::Internal {
            message: "remote host daemon not running".to_owned(),
        })?;
        let advertised = opt_str(v, "endpoint_url")
            .map(ToOwned::to_owned)
            .or_else(|| lock(&self.inner).tailscale_serve_url.clone())
            .unwrap_or_else(|| srv.loopback_url());
        let valid_ep = validate_endpoint_url(&advertised).map_err(|e| map_agent_err(&e))?;
        let (bundle, expires_at_ms) = srv
            .generate_flash_link(&valid_ep)
            .map_err(|e| map_agent_err(&e))?;
        to_json(&json!({
            "flash_link": bundle.to_uri(),
            "endpoint_url": bundle.endpoint_url,
            "host_fingerprint_hex": bundle.host_fingerprint_hex,
            "expires_at_ms": expires_at_ms,
        }))
    }

    /// Host user clicks "Approve Link" on a pending Vaudenay visual SAS request.
    pub(super) fn op_env_pair_approve(&self, v: &JsonValue) -> Result<String, Error> {
        let pair_id = require_str(v, "pair_id")?;
        let srv = lock(&self.remote_server)
            .clone()
            .ok_or(Error::InvalidArgument {
                what: "remote host daemon not running",
            })?;
        let peer = srv.approve_pair(pair_id).map_err(|e| map_agent_err(&e))?;
        if let Some(share) = v.get("share_local_sessions").and_then(JsonValue::as_bool) {
            self.set_peer_share_local_sessions(&peer.peer_env_id, share);
        }
        to_json(&json!({
            "approved": true,
            "peer_env_id": peer.peer_env_id,
            "fingerprint_hex": peer.fingerprint_hex(),
        }))
    }

    /// Host user clicks "Reject" on a pending visual SAS request.
    pub(super) fn op_env_pair_reject(&self, v: &JsonValue) -> Result<String, Error> {
        let pair_id = require_str(v, "pair_id")?;
        let srv = lock(&self.remote_server).clone();
        let rejected = srv.is_some_and(|s| s.reject_pair(pair_id));
        to_json(&json!({ "rejected": rejected }))
    }

    /// Client initiates interactive Vaudenay visual SAS pairing against `endpoint_url`.
    pub(super) fn op_env_pair_begin(&self, v: &JsonValue) -> Result<String, Error> {
        let endpoint_url = validate_endpoint_url(require_str(v, "endpoint_url")?)
            .map_err(|e| map_agent_err(&e))?;
        let identity = self.remote_keys.get_or_create_identity()?;
        let (pending, status) = PeerHttpClient::begin_interactive_pair(
            &endpoint_url,
            &identity,
            &local_machine_name(),
            local_os_tag(),
        )
        .map_err(|e| map_agent_err(&e))?;
        let pair_id = pending.pair_id().to_owned();
        let sas_code = pending.sas_code().unwrap_or("").to_owned();
        let sas_code_8 = pending.sas_code_8().unwrap_or("").to_owned();
        let host_name = pending.host_name().unwrap_or("Remote Host").to_owned();
        let host_os = pending.host_os().unwrap_or("").to_owned();
        let host_fp = pending.host_fingerprint_hex().unwrap_or_default();
        let transport = opt_str(v, "transport").map_or_else(
            || infer_transport(&endpoint_url),
            RemoteTransportKind::parse,
        );

        lock(&self.pending_client_pairs).insert(
            pair_id.clone(),
            super::PendingClientPairEntry {
                endpoint_url,
                transport,
                label_override: opt_str(v, "label").map(ToOwned::to_owned),
                pending,
            },
        );

        to_json(&json!({
            "pair_id": pair_id,
            "state": status.state,
            "sas_code": sas_code,
            "sas_code_8": sas_code_8,
            "host_name": host_name,
            "host_os": host_os,
            "host_fingerprint_hex": host_fp,
        }))
    }

    /// Client polls Host approval status for an in-flight interactive visual SAS pairing.
    ///
    /// When Host approves, finishes the Vaudenay transcript check, persists the peer secret in
    /// `GatedHost` Keychain/DPAPI, saves `AgentEnvironment` in SQLite, and starts SSE sync!
    pub(super) fn op_env_pair_poll(self: &Arc<Self>, v: &JsonValue) -> Result<String, Error> {
        let pair_id = require_str(v, "pair_id")?;
        let endpoint_url = {
            let guard = lock(&self.pending_client_pairs);
            guard
                .get(pair_id)
                .map(|e| e.endpoint_url.clone())
                .ok_or(Error::NotFound {
                    what: "pending pairing session",
                })?
        };
        let status = PeerHttpClient::poll_interactive_pair(&endpoint_url, pair_id)
            .map_err(|e| map_agent_err(&e))?;
        match status.state {
            PairDecisionState::Pending => to_json(&json!({
                "pair_id": pair_id,
                "state": "pending",
            })),
            PairDecisionState::Rejected | PairDecisionState::Expired => {
                lock(&self.pending_client_pairs).remove(pair_id);
                to_json(&json!({
                    "pair_id": pair_id,
                    "state": status.state,
                }))
            }
            PairDecisionState::Approved => {
                let entry =
                    lock(&self.pending_client_pairs)
                        .remove(pair_id)
                        .ok_or(Error::NotFound {
                            what: "pending pairing session",
                        })?;
                let host_name = entry.label_override.unwrap_or_else(|| {
                    entry
                        .pending
                        .host_name()
                        .unwrap_or("Remote Machine")
                        .to_owned()
                });
                let host_os = entry.pending.host_os().unwrap_or("").to_owned();
                let peer = client_finish_sas_pair(entry.pending, &status)
                    .map_err(|e| map_agent_err(&e))?;
                let env = self.persist_paired_remote_env(
                    &peer,
                    &entry.endpoint_url,
                    entry.transport,
                    &host_name,
                    &host_os,
                )?;
                self.ensure_peer_subscriber(&env.id);
                to_json(&json!({
                    "pair_id": pair_id,
                    "state": "approved",
                    "environment": env,
                }))
            }
        }
    }

    /// Client completes one-step pairing using a pasted `flash-link://pair/v1?ep=...&fp=...#<psk>` URI.
    pub(super) fn op_env_pair_link(self: &Arc<Self>, v: &JsonValue) -> Result<String, Error> {
        let uri = require_str(v, "flash_link")?;
        let bundle = FlashLinkBundle::parse(uri).map_err(|e| map_agent_err(&e))?;
        let identity = self.remote_keys.get_or_create_identity()?;
        let (peer, endpoint_url, host_name, host_os) = PeerHttpClient::pair_with_flash_link(
            &bundle,
            &identity,
            &local_machine_name(),
            local_os_tag(),
        )
        .map_err(|e| map_agent_err(&e))?;
        let label = opt_str(v, "label").unwrap_or(&host_name).to_owned();
        let transport = opt_str(v, "transport").map_or_else(
            || infer_transport(&endpoint_url),
            RemoteTransportKind::parse,
        );
        let env =
            self.persist_paired_remote_env(&peer, &endpoint_url, transport, &label, &host_os)?;
        self.ensure_peer_subscriber(&env.id);
        to_json(&json!({ "environment": env }))
    }

    fn persist_paired_remote_env(
        &self,
        peer: &flash_agents::remote::PeerKeyMaterial,
        endpoint_url: &str,
        transport: RemoteTransportKind,
        label: &str,
        os: &str,
    ) -> Result<AgentEnvironment, Error> {
        self.remote_keys.save_peer(peer)?;
        let now = self.clock.now_ms();
        let (writer, shared, env) = {
            let mut g = lock(&self.inner);
            let ceiling = g.settings.remote_policy_ceiling;
            let env = if let Some(existing) =
                g.environments.iter_mut().find(|e| e.id == peer.peer_env_id)
            {
                label.clone_into(&mut existing.label);
                os.clone_into(&mut existing.os);
                existing.transport = transport;
                endpoint_url.clone_into(&mut existing.endpoint_url);
                existing.fingerprint_hex = peer.fingerprint_hex();
                "online".clone_into(&mut existing.status);
                existing.last_seen_at_ms = Some(now);
                existing.auto_connect = true;
                existing.updated_at_ms = now;
                existing.clone()
            } else {
                let fresh = AgentEnvironment {
                    id: peer.peer_env_id.clone(),
                    label: label.to_owned(),
                    os: os.to_owned(),
                    transport,
                    endpoint_url: endpoint_url.to_owned(),
                    fingerprint_hex: peer.fingerprint_hex(),
                    status: "online".to_owned(),
                    last_seen_at_ms: Some(now),
                    last_event_seq: 0,
                    remote_max_policy: ceiling,
                    auto_connect: true,
                    share_local_sessions: false,
                    created_at_ms: now,
                    updated_at_ms: now,
                };
                g.environments.push(fresh.clone());
                fresh
            };
            (g.writer.clone(), g.shared.clone(), env)
        };
        commit_op(
            writer,
            WriteOp::AgentRemote(AgentRemoteWriteOp::EnvironmentPut(environment_to_row(&env))),
        )?;
        // Also upsert in running local host server if this machine is bidirectional.
        if let Some(srv) = lock(&self.remote_server).as_ref() {
            srv.upsert_peer(peer.clone());
        }
        emit_agents_changed_force(shared.as_ref());
        Ok(env)
    }

    /// Lists all paired remote environments and explicit project links.
    pub(super) fn op_env_list(&self) -> Result<String, Error> {
        let g = lock(&self.inner);
        to_json(&json!({
            "environments": g.environments,
            "project_links": g.project_links,
        }))
    }

    /// Probes reachability and authenticated E2EE capabilities for one paired environment.
    pub(super) fn op_env_ping(&self, v: &JsonValue) -> Result<String, Error> {
        let env_id = require_str(v, "environment_id")?;
        let started = std::time::Instant::now();
        let caps = self.remote_call_json(env_id, &json!({ "op": "env_capabilities" }));
        let latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(0);
        match caps {
            Ok(val) => to_json(&json!({
                "ok": true,
                "latency_ms": latency_ms,
                "capabilities": val,
            })),
            Err(err) => to_json(&json!({
                "ok": false,
                "latency_ms": latency_ms,
                "error": err.to_string(),
            })),
        }
    }

    /// Updates mutable local metadata for a paired environment (`label`, `endpoint_url`, `auto_connect`, `remote_max_policy`).
    pub(super) fn op_env_update(self: &Arc<Self>, v: &JsonValue) -> Result<String, Error> {
        let env_id = require_str(v, "environment_id")?;
        let validated_ep = match opt_str(v, "endpoint_url") {
            Some(ep) => Some(validate_endpoint_url(ep).map_err(|e| map_agent_err(&e))?),
            None => None,
        };
        let now = self.clock.now_ms();
        let (writer, shared, updated, endpoint_changed) = {
            let mut g = lock(&self.inner);
            let env =
                g.environments
                    .iter_mut()
                    .find(|e| e.id == env_id)
                    .ok_or(Error::NotFound {
                        what: "remote environment",
                    })?;
            let mut ep_changed = false;
            if let Some(label) = opt_str(v, "label") {
                label.clone_into(&mut env.label);
            }
            if let Some(ep) = validated_ep {
                ep_changed = env.endpoint_url != ep;
                env.endpoint_url = ep;
            }
            if let Some(transport) = opt_str(v, "transport") {
                env.transport = RemoteTransportKind::parse(transport);
            }
            if let Some(policy) = opt_str(v, "remote_max_policy") {
                env.remote_max_policy =
                    policy
                        .parse::<ApprovalPolicy>()
                        .map_err(|_| Error::InvalidArgument {
                            what: "remote_max_policy",
                        })?;
            }
            if let Some(auto) = v.get("auto_connect").and_then(JsonValue::as_bool) {
                env.auto_connect = auto;
            }
            if let Some(share) = v.get("share_local_sessions").and_then(JsonValue::as_bool) {
                env.share_local_sessions = share;
            }
            env.updated_at_ms = now;
            let updated = env.clone();
            (g.writer.clone(), g.shared.clone(), updated, ep_changed)
        };
        commit_op(
            writer,
            WriteOp::AgentRemote(AgentRemoteWriteOp::EnvironmentPut(environment_to_row(
                &updated,
            ))),
        )?;
        if endpoint_changed || !updated.auto_connect {
            self.disconnect_peer_client(env_id);
        }
        if updated.auto_connect && !updated.endpoint_url.is_empty() {
            self.ensure_peer_subscriber(env_id);
        }
        emit_agents_changed_force(shared.as_ref());
        to_json(&json!({ "environment": updated }))
    }

    /// Immediately revokes and unlinks `environment_id` on both Client and Host paths.
    pub(super) fn op_env_unlink(&self, v: &JsonValue) -> Result<String, Error> {
        let env_id = require_str(v, "environment_id")?;
        if env_id == DEFAULT_ENVIRONMENT_ID {
            return Err(Error::InvalidArgument {
                what: "environment_id must be a remote environment",
            });
        }
        // 1. Remove environment + virtual mirrored projects/threads/runs/approvals from RAM FIRST
        //    so racing SSE/sync tasks cannot re-populate `remote_clients` during teardown.
        let (writer, shared, virtual_proj_ids) = {
            let mut g = lock(&self.inner);
            let vprojs = super::remote_connect::cleanup_unlinked_environment_locked(&mut g, env_id);
            (g.writer.clone(), g.shared.clone(), vprojs)
        };
        // 2. Disconnect outbound client + SSE stream, revoke inbound peer on local host daemon,
        //    cancel any active runs from this peer, and clear Keychain/DPAPI secret.
        self.disconnect_peer_client(env_id);
        lock(&self.remote_clients).remove(env_id);
        if let Some(srv) = lock(&self.remote_server).clone() {
            srv.revoke_peer(env_id);
        }
        self.cancel_runs_for_remote_peer(env_id);
        self.remote_keys.delete_peer(env_id);
        // 3. Commit SQLite cleanup.
        let mut del_ops = vec![
            WriteOp::AgentRemote(AgentRemoteWriteOp::EnvironmentDelete {
                id: env_id.to_owned(),
            }),
            WriteOp::AgentRemote(AgentRemoteWriteOp::OutboxPrune {
                target_peer_id: Some(env_id.to_owned()),
                cutoff_ms: 0,
            }),
        ];
        for pid in virtual_proj_ids {
            del_ops.push(WriteOp::AgentProjectDelete { id: pid });
        }
        commit_ops(writer, del_ops)?;
        emit_agents_changed_force(shared.as_ref());
        to_json(&json!({ "unlinked": true, "environment_id": env_id }))
    }

    /// Queries capabilities (`drivers`, `ai_providers`, `os`, `remote_policy_ceiling`) for either
    /// `"local"` or a paired remote `environment_id`.
    pub(super) fn op_env_capabilities(&self, v: &JsonValue) -> Result<String, Error> {
        let env_id = opt_str(v, "environment_id").unwrap_or(DEFAULT_ENVIRONMENT_ID);
        if env_id == DEFAULT_ENVIRONMENT_ID {
            return to_json(&self.local_capabilities_json());
        }
        let val = self.remote_call_json(env_id, &json!({ "op": "env_capabilities" }))?;
        to_json(&val)
    }

    /// Lists exposed projects on a paired remote environment.
    pub(super) fn op_env_projects_list(&self, v: &JsonValue) -> Result<String, Error> {
        let env_id = require_str(v, "environment_id")?;
        let val = self.remote_call_json(env_id, &json!({ "op": "env_projects_list" }))?;
        to_json(&val)
    }

    /// Saves or removes an explicit `(local_project_id, environment_id) -> remote_project_id` link.
    pub(super) fn op_project_link_remote(&self, v: &JsonValue) -> Result<String, Error> {
        let local_project_id = require_str(v, "local_project_id")?;
        let environment_id = require_str(v, "environment_id")?;
        let remove = v
            .get("remove")
            .and_then(JsonValue::as_bool)
            .unwrap_or(false);
        let now = self.clock.now_ms();
        let (writer, shared, op, link_opt) = {
            let mut g = lock(&self.inner);
            if !g.projects.iter().any(|p| p.id == local_project_id) {
                return Err(Error::NotFound {
                    what: "agent project",
                });
            }
            if !g.environments.iter().any(|e| e.id == environment_id) {
                return Err(Error::NotFound {
                    what: "remote environment",
                });
            }
            g.project_links.retain(|l| {
                !(l.local_project_id == local_project_id && l.environment_id == environment_id)
            });
            if remove {
                (
                    g.writer.clone(),
                    g.shared.clone(),
                    WriteOp::AgentRemote(AgentRemoteWriteOp::ProjectLinkDelete {
                        local_project_id: local_project_id.to_owned(),
                        environment_id: environment_id.to_owned(),
                    }),
                    None,
                )
            } else {
                let remote_project_id = require_str(v, "remote_project_id")?.to_owned();
                let link = AgentProjectLink {
                    local_project_id: local_project_id.to_owned(),
                    environment_id: environment_id.to_owned(),
                    remote_project_id,
                    updated_at_ms: now,
                };
                g.project_links.push(link.clone());
                (
                    g.writer.clone(),
                    g.shared.clone(),
                    WriteOp::AgentRemote(AgentRemoteWriteOp::ProjectLinkPut(project_link_to_row(
                        &link,
                    ))),
                    Some(link),
                )
            }
        };
        commit_op(writer, op)?;
        emit_agents_changed_force(shared.as_ref());
        to_json(&json!({ "link": link_opt, "removed": remove }))
    }

    /// Hands off an existing local thread to a paired remote machine:
    /// - Creates a live remote thread on `target_environment_id` (optionally applying `patch_bundle`).
    /// - Keeps the original source thread archived & read-only with a handoff link.
    /// - Creates a live local proxy thread pointing to the remote thread and starts the continuation
    ///   turn if `prompt` is provided (or builds a deterministic handoff summary prompt).
    #[expect(
        clippy::too_many_lines,
        reason = "orchestrates cross-machine thread handoff, optional diff transfer, archiving, and remote start"
    )]
    pub(super) fn op_thread_handoff(self: &Arc<Self>, v: &JsonValue) -> Result<String, Error> {
        let source_thread_id = require_str(v, "thread_id")?;
        let target_env_id = require_str(v, "target_environment_id")?;
        if target_env_id == DEFAULT_ENVIRONMENT_ID {
            return Err(Error::InvalidArgument {
                what: "target_environment_id must be a paired remote environment",
            });
        }
        let (source, env_ceiling, env_label, prior_excerpt) = {
            let g = lock(&self.inner);
            let source = g
                .threads
                .iter()
                .find(|t| t.id == source_thread_id)
                .cloned()
                .ok_or(Error::NotFound {
                    what: "agent thread",
                })?;
            let env = g
                .environments
                .iter()
                .find(|e| e.id == target_env_id)
                .ok_or(Error::NotFound {
                    what: "remote environment",
                })?;
            let excerpt = g
                .runs
                .iter()
                .filter(|r| r.thread_id == source_thread_id)
                .max_by_key(|r| r.started_at_ms)
                .and_then(|r| g.live_text.get(&r.id))
                .map_or_default(|s| s.chars().take(4_000).collect::<String>());
            (source, env.remote_max_policy, env.label.clone(), excerpt)
        };

        if source.environment_id != DEFAULT_ENVIRONMENT_ID
            || source
                .remote_thread_id
                .as_deref()
                .is_some_and(|s| s.starts_with("owner:"))
        {
            return Err(Error::InvalidArgument {
                what: "only local user-owned threads can be handed off",
            });
        }
        let remote_project_id = self.resolve_remote_project_id(
            &source.project_id,
            target_env_id,
            opt_str(v, "remote_project_id"),
        )?;
        let from_mcp = v
            .get("_from_mcp")
            .and_then(JsonValue::as_bool)
            .unwrap_or(false);
        let mut effective_policy = source.approval_policy.clamp_ceiling(env_ceiling);
        if from_mcp && effective_policy == ApprovalPolicy::FullAccess {
            effective_policy = ApprovalPolicy::WorkspaceAuto;
        }
        let target_driver = opt_str(v, "driver")
            .and_then(|s| s.parse().ok())
            .unwrap_or(source.driver);
        let target_model =
            opt_str(v, "model").map_or_else(|| source.model.clone(), ToOwned::to_owned);

        let created = self.remote_call_json(
            target_env_id,
            &json!({
                "op": "thread_create",
                "project_id": remote_project_id,
                "title": source.title,
                "driver": target_driver.as_str(),
                "model": target_model,
                "interaction_mode": source.interaction_mode.as_str(),
                "reasoning_effort": source.reasoning_effort.as_str(),
                "worktree_mode": WorktreeMode::Isolated.as_str(),
                "approval_policy": effective_policy.as_str(),
            }),
        )?;
        let remote_tid = created
            .get("thread")
            .and_then(|t| t.get("id"))
            .and_then(JsonValue::as_str)
            .ok_or(Error::Internal {
                message: "remote host did not return handed-off thread.id".to_owned(),
            })?
            .to_owned();
        let remote_branch = created
            .get("thread")
            .and_then(|t| t.get("branch_name"))
            .and_then(JsonValue::as_str)
            .map(ToOwned::to_owned);

        let patch_owned = opt_str(v, "patch_bundle")
            .filter(|s| !s.trim().is_empty())
            .map(ToOwned::to_owned)
            .or_else(|| {
                v.get("include_patch")
                    .and_then(JsonValue::as_bool)
                    .unwrap_or(false)
                    .then(|| self.capture_local_worktree_patch(&source))
                    .flatten()
            });
        if let Some(patch) = patch_owned.as_deref() {
            self.remote_call_json(
                target_env_id,
                &json!({
                    "op": "worktree_apply_patch",
                    "thread_id": remote_tid,
                    "patch": patch,
                }),
            )?;
        }

        let now = self.clock.now_ms();
        let new_local_tid = allocate_id("th");
        let handoff_prompt = opt_str(v, "prompt").map(ToOwned::to_owned);

        let mut proxy = AgentThread {
            id: new_local_tid.clone(),
            project_id: source.project_id.clone(),
            parent_thread_id: source.parent_thread_id.clone(),
            environment_id: target_env_id.to_owned(),
            remote_thread_id: Some(remote_tid.clone()),
            remote_run_id: None,
            wake_parent: source.wake_parent,
            role: source.role.clone(),
            title: source.title.clone(),
            status: if handoff_prompt.is_some() {
                ThreadStatus::Running
            } else {
                ThreadStatus::Idle
            },
            driver: target_driver,
            model: target_model,
            interaction_mode: source.interaction_mode,
            reasoning_effort: source.reasoning_effort,
            worktree_mode: WorktreeMode::Isolated,
            approval_policy: effective_policy,
            worktree_path: None,
            branch_name: remote_branch,
            base_commit: None,
            driver_sessions: BTreeMap::new(),
            linked_pr_url: source.linked_pr_url.clone(),
            pr_watch_enabled: false,
            pr_last_state_json: source.pr_last_state_json.clone(),
            unread: false,
            pinned: source.pinned,
            archived: false,
            created_at_ms: now,
            updated_at_ms: now,
        };

        // Archive source thread & record clickable handoff pointer (`handoff:<new_local_tid>`).
        let (writer, shared, archived_source, saved_proxy) = {
            let mut g = lock(&self.inner);
            let saved = super::remote_connect::upsert_client_proxy_thread_locked(&mut g, proxy);
            let target_tid = saved.id.clone();
            let archived_source =
                if let Some(s) = g.threads.iter_mut().find(|t| t.id == source_thread_id) {
                    s.archived = true;
                    s.pinned = false;
                    s.remote_thread_id = Some(format!("handoff:{target_tid}"));
                    s.updated_at_ms = now;
                    Some(s.clone())
                } else {
                    None
                };
            (g.writer.clone(), g.shared.clone(), archived_source, saved)
        };
        proxy = saved_proxy;
        let new_local_tid = proxy.id.clone();

        let mut write_ops = vec![WriteOp::AgentThreadPut(thread_to_row(&proxy))];
        if let Some(src) = archived_source.as_ref() {
            write_ops.push(WriteOp::AgentThreadPut(thread_to_row(src)));
        }
        commit_ops(writer.clone(), write_ops)?;
        self.ensure_peer_subscriber(target_env_id);

        let mut started_run: Option<AgentRun> = None;
        if let Some(prompt_text) = handoff_prompt {
            let full_prompt = if prior_excerpt.is_empty() {
                prompt_text
            } else {
                format!(
                    "[Thread handed off from {}]\nPrior summary:\n{prior_excerpt}\n\nNext instruction:\n{prompt_text}",
                    local_machine_name()
                )
            };
            let local_run_id = allocate_id("run");
            let run = AgentRun {
                id: local_run_id.clone(),
                thread_id: new_local_tid.clone(),
                driver: proxy.driver,
                model: proxy.model.clone(),
                interaction_mode: proxy.interaction_mode,
                reasoning_effort: proxy.reasoning_effort,
                status: RunStatus::Running,
                prompt: full_prompt.clone(),
                error_message: None,
                input_tokens: 0,
                output_tokens: 0,
                started_at_ms: now,
                finished_at_ms: None,
            };
            {
                lock(&self.inner).runs.insert(0, run.clone());
            }
            commit_op(writer.clone(), WriteOp::AgentRunPut(run_to_row(&run)))?;
            let remote_started = match self.remote_call_json(
                target_env_id,
                &json!({
                    "op": "run_start",
                    "thread_id": remote_tid,
                    "prompt": full_prompt,
                    "interaction_mode": proxy.interaction_mode.as_str(),
                    "reasoning_effort": proxy.reasoning_effort.as_str(),
                }),
            ) {
                Ok(val) => val,
                Err(err) => {
                    self.rollback_failed_proxy_run(&new_local_tid, &local_run_id, &err);
                    return Err(err);
                }
            };
            let started_run_id = remote_started
                .get("run")
                .and_then(|r| r.get("id"))
                .and_then(JsonValue::as_str)
                .map(ToOwned::to_owned);
            let live_updated = {
                let mut g = lock(&self.inner);
                g.threads
                    .iter_mut()
                    .find(|t| t.id == new_local_tid)
                    .map(|t| {
                        t.remote_run_id.clone_from(&started_run_id);
                        t.clone()
                    })
            };
            if let Some(live) = live_updated {
                proxy = live;
                let _ = commit_op(writer, WriteOp::AgentThreadPut(thread_to_row(&proxy)));
            }
            started_run = Some(run);
        }

        emit_agents_changed_force(shared.as_ref());
        to_json(&json!({
            "source_thread": archived_source,
            "target_thread": proxy,
            "target_environment_label": env_label,
            "run": started_run,
        }))
    }
}

fn infer_transport(endpoint_url: &str) -> RemoteTransportKind {
    let lower = endpoint_url.to_ascii_lowercase();
    if lower.contains(".ts.net") {
        RemoteTransportKind::TailscaleServe
    } else if lower.contains(".trycloudflare.com") {
        RemoteTransportKind::CloudflareTunnel
    } else if lower.starts_with("http://127.0.0.1")
        || lower.starts_with("http://localhost")
        || lower.starts_with("http://10.")
        || lower.starts_with("http://192.168.")
    {
        RemoteTransportKind::Lan
    } else {
        RemoteTransportKind::CustomHttps
    }
}
