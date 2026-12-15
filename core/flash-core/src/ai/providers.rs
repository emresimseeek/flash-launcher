//! Provider probing, live model fetching, per-provider cache merging, and API key management.

use flash_ai::{
    AiModel, AiProviderConfig, AiProviderKind, ProviderTestResult, detect_cli_provider,
    detect_cli_providers, discover_cloud_models, discover_local_models, test_provider_connection,
};
use flash_store::{AiModelCacheRow, WriteOp};
use serde_json::{Value as JsonValue, json};

use crate::error::Error;

use super::AiService;
use super::types::{
    AiInner, commit_ops, emit_ai_changed, lock, merged_models, parse_keyed_provider,
    provider_statuses, read_provider_key, require_str, to_json,
};

impl AiService {
    pub(super) fn op_list_models(&self) -> Result<String, Error> {
        let mut g = lock(&self.inner);
        let providers = provider_statuses(&mut g);
        let models = merged_models(&g);
        to_json(&json!({ "providers": providers, "models": models }))
    }

    /// Probes one provider's reachability/authentication and records its latest status.
    pub(super) fn op_test_provider(&self, v: &JsonValue) -> Result<String, Error> {
        let raw_provider = require_str(v, "provider")?;
        let provider = AiProviderKind::parse(raw_provider)
            .ok_or(Error::InvalidArgument { what: "provider" })?;
        let base_override = v
            .get("base_url")
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);

        let cfg = {
            let g = lock(&self.inner);
            AiProviderConfig {
                base_url: base_override.unwrap_or_else(|| g.settings.base_url_for(provider)),
                api_key: read_provider_key(g.host.as_ref(), provider),
                flash_version: g.flash_version.clone(),
                proxy_choice: flash_http::ProxyChoice::default(),
            }
        };

        let result = test_provider_connection(provider, &cfg);
        let (providers, shared) = {
            let mut g = lock(&self.inner);
            g.provider_probes.insert(provider, result.clone());
            if provider.is_cli() {
                let info = detect_cli_provider(provider);
                g.cli_cache.insert(provider, info);
            }
            (provider_statuses(&mut g), g.shared.clone())
        };
        emit_ai_changed(shared.as_ref());
        to_json(&json!({
            "provider": provider.id(),
            "result": result,
            "providers": providers,
        }))
    }

    /// Live-fetches models for one specified provider (cloud or local) or all local/configured
    /// providers, merging per-provider (never wiping other providers) and persisting to
    /// `ai_model_cache`.
    #[expect(
        clippy::too_many_lines,
        reason = "resolves targets, probes providers, classifies errors, and persists cache atomically"
    )]
    pub(super) fn op_fetch_models(&self, v: &JsonValue) -> Result<String, Error> {
        let requested = match v.get("provider").and_then(JsonValue::as_str) {
            Some(raw) if !raw.trim().is_empty() => Some(
                AiProviderKind::parse(raw).ok_or(Error::InvalidArgument { what: "provider" })?,
            ),
            _ => None,
        };
        let base_override = v
            .get("base_url")
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);

        let targets: Vec<(AiProviderKind, AiProviderConfig)> = {
            let mut g = lock(&self.inner);
            if let Some(p) = requested {
                vec![(
                    p,
                    AiProviderConfig {
                        base_url: base_override
                            .clone()
                            .unwrap_or_else(|| g.settings.base_url_for(p)),
                        api_key: read_provider_key(g.host.as_ref(), p),
                        flash_version: g.flash_version.clone(),
                        proxy_choice: flash_http::ProxyChoice::default(),
                    },
                )]
            } else {
                let mut list = Vec::new();
                for p in AiProviderKind::ALL {
                    if p.is_cli() {
                        continue;
                    }
                    let api_key = read_provider_key(g.host.as_ref(), p);
                    let base_url = g.settings.base_url_for(p);
                    let should_probe = p.is_local()
                        || (p == AiProviderKind::CustomOpenAi && !base_url.trim().is_empty())
                        || api_key.is_some();
                    if should_probe {
                        list.push((
                            p,
                            AiProviderConfig {
                                base_url,
                                api_key,
                                flash_version: g.flash_version.clone(),
                                proxy_choice: flash_http::ProxyChoice::default(),
                            },
                        ));
                    }
                }
                // Ensure key_cache is warm.
                let _ = provider_statuses(&mut g);
                list
            }
        };

        let now = self.clock.now_ms();
        let mut per_provider: Vec<(AiProviderKind, Result<Vec<AiModel>, String>)> = Vec::new();
        for (provider, cfg) in targets {
            let started = std::time::Instant::now();
            let res = discover_cloud_models(provider, &cfg);
            let latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
            match res {
                Ok(found) => {
                    let probe = ProviderTestResult {
                        ok: true,
                        latency_ms,
                        model_count: found.len(),
                        error_kind: "ok".into(),
                        message: format!("Connected ({} models)", found.len()),
                    };
                    lock(&self.inner).provider_probes.insert(provider, probe);
                    per_provider.push((provider, Ok(found)));
                }
                Err(err) => {
                    let msg = err.to_string();
                    let error_kind = match err {
                        flash_ai::AiError::MissingApiKey(_)
                        | flash_ai::AiError::InvalidEndpoint(_)
                        | flash_ai::AiError::InvalidRequest(_) => "config",
                        flash_ai::AiError::ProviderStatus {
                            status: 401 | 403, ..
                        } => "auth",
                        flash_ai::AiError::ProviderStatus { status: 429, .. } => "quota",
                        _ => "network",
                    };
                    lock(&self.inner).provider_probes.insert(
                        provider,
                        ProviderTestResult {
                            ok: false,
                            latency_ms,
                            model_count: 0,
                            error_kind: error_kind.into(),
                            message: msg.clone(),
                        },
                    );
                    per_provider.push((provider, Err(msg)));
                }
            }
        }

        let mut ops = Vec::new();
        let mut errors: Vec<JsonValue> = Vec::new();
        let mut fetched_counts: Vec<JsonValue> = Vec::new();

        let (providers, models, writer, shared) = {
            let mut g = lock(&self.inner);
            for (provider, res) in per_provider {
                match res {
                    Ok(found) => {
                        let count = found.len();
                        merge_discovered_for_provider(&mut g, provider, found.clone());
                        let cache_rows: Vec<AiModelCacheRow> = found
                            .into_iter()
                            .map(|m| AiModelCacheRow {
                                provider: provider.id().to_owned(),
                                model_id: m.id,
                                display_name: m.name,
                                supports_vision: m.supports_vision,
                                supports_tools: m.supports_tools,
                                fetched_at: now,
                            })
                            .collect();
                        ops.push(WriteOp::AiModelCacheReplace {
                            provider: provider.id().to_owned(),
                            rows: cache_rows,
                        });
                        fetched_counts.push(json!({ "provider": provider.id(), "count": count }));
                    }
                    Err(msg) => {
                        errors.push(json!({ "provider": provider.id(), "error": msg }));
                    }
                }
            }
            let providers = provider_statuses(&mut g);
            (
                providers,
                merged_models(&g),
                g.writer.clone(),
                g.shared.clone(),
            )
        };

        commit_ops(writer, ops)?;
        emit_ai_changed(shared.as_ref());
        to_json(&json!({
            "fetched": fetched_counts,
            "errors": errors,
            "providers": providers,
            "models": models,
        }))
    }

    /// Probes local HTTP engines and local CLI agents, merging discovered models per-provider so
    /// probing one provider never wipes another provider's models.
    #[expect(
        clippy::too_many_lines,
        reason = "probes local loopback engines + CLI binaries, merges per-provider, and persists cache"
    )]
    pub(super) fn op_discover_local_models(&self, v: &JsonValue) -> Result<String, Error> {
        let requested = v
            .get("provider")
            .and_then(JsonValue::as_str)
            .and_then(AiProviderKind::parse);
        let (http_targets, probe_clis, version) = {
            let g = lock(&self.inner);
            match requested {
                Some(p) if p.is_local() => (
                    vec![(p, g.settings.base_url_for(p))],
                    Vec::new(),
                    g.flash_version.clone(),
                ),
                Some(p) if p.is_cli() => (Vec::new(), vec![p], g.flash_version.clone()),
                _ => (
                    vec![
                        (AiProviderKind::Ollama, g.settings.ollama_url.clone()),
                        (AiProviderKind::LmStudio, g.settings.lmstudio_url.clone()),
                        (AiProviderKind::Mlx, g.settings.mlx_url.clone()),
                    ],
                    vec![
                        AiProviderKind::ClaudeCli,
                        AiProviderKind::CodexCli,
                        AiProviderKind::AgyCli,
                    ],
                    g.flash_version.clone(),
                ),
            }
        };

        let now = self.clock.now_ms();
        let mut per_provider: Vec<(AiProviderKind, Vec<AiModel>, ProviderTestResult)> = Vec::new();
        let mut reachable = Vec::new();
        for (provider, url) in http_targets {
            let started = std::time::Instant::now();
            match discover_local_models(provider, &url, &version) {
                Ok(found) => {
                    let latency_ms =
                        u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
                    if !found.is_empty() {
                        reachable.push(provider.id());
                    }
                    let probe = ProviderTestResult {
                        ok: true,
                        latency_ms,
                        model_count: found.len(),
                        error_kind: "ok".into(),
                        message: if found.is_empty() {
                            "Running (no models loaded)".into()
                        } else {
                            format!("Running ({} models)", found.len())
                        },
                    };
                    per_provider.push((provider, found, probe));
                }
                Err(err) => {
                    let latency_ms =
                        u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
                    let probe = ProviderTestResult {
                        ok: false,
                        latency_ms,
                        model_count: 0,
                        error_kind: "network".into(),
                        message: err.to_string(),
                    };
                    per_provider.push((provider, Vec::new(), probe));
                }
            }
        }

        let cli_infos = if probe_clis.len() == 3 {
            detect_cli_providers()
        } else {
            probe_clis.into_iter().map(detect_cli_provider).collect()
        };
        for info in &cli_infos {
            if info.installed {
                reachable.push(info.provider.id());
            }
        }

        let mut ops = Vec::new();
        let (providers, models, writer, shared) = {
            let mut g = lock(&self.inner);
            for (provider, found, probe) in per_provider {
                let is_ok = probe.ok;
                g.provider_probes.insert(provider, probe);
                merge_discovered_for_provider(&mut g, provider, found.clone());
                if is_ok {
                    let cache_rows: Vec<AiModelCacheRow> = found
                        .into_iter()
                        .map(|m| AiModelCacheRow {
                            provider: provider.id().to_owned(),
                            model_id: m.id,
                            display_name: m.name,
                            supports_vision: m.supports_vision,
                            supports_tools: m.supports_tools,
                            fetched_at: now,
                        })
                        .collect();
                    ops.push(WriteOp::AiModelCacheReplace {
                        provider: provider.id().to_owned(),
                        rows: cache_rows,
                    });
                }
            }
            for info in cli_infos {
                g.cli_cache.insert(info.provider, info);
            }
            let providers = provider_statuses(&mut g);
            (
                providers,
                merged_models(&g),
                g.writer.clone(),
                g.shared.clone(),
            )
        };
        commit_ops(writer, ops)?;
        emit_ai_changed(shared.as_ref());
        to_json(&json!({
            "reachable": reachable,
            "providers": providers,
            "models": models
        }))
    }

    pub(super) fn op_set_api_key(&self, v: &JsonValue) -> Result<String, Error> {
        let provider = parse_keyed_provider(v)?;
        let api_key = v
            .get("api_key")
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or(Error::InvalidArgument { what: "api_key" })?;
        if api_key.len() > 2048 || api_key.chars().any(char::is_control) {
            return Err(Error::InvalidArgument { what: "api_key" });
        }
        let secret_name = provider
            .secret_key()
            .ok_or(Error::InvalidArgument { what: "provider" })?;
        let (host, shared) = {
            let g = lock(&self.inner);
            (g.host.clone(), g.shared.clone())
        };
        let host = host.ok_or(Error::NotFound {
            what: "keychain secret store",
        })?;
        host.secret_write(secret_name, api_key.as_bytes())
            .map_err(|(status, code)| Error::Internal {
                message: format!("storing api key: {status:?} ({code})"),
            })?;
        {
            let mut g = lock(&self.inner);
            g.key_cache.insert(provider, true);
            g.provider_probes.remove(&provider);
        }
        emit_ai_changed(shared.as_ref());
        to_json(&json!({ "ok": true, "provider": provider.id(), "has_key": true }))
    }

    pub(super) fn op_delete_api_key(&self, v: &JsonValue) -> Result<String, Error> {
        let provider = parse_keyed_provider(v)?;
        let secret_name = provider
            .secret_key()
            .ok_or(Error::InvalidArgument { what: "provider" })?;
        let (host, shared) = {
            let g = lock(&self.inner);
            (g.host.clone(), g.shared.clone())
        };
        let host = host.ok_or(Error::NotFound {
            what: "keychain secret store",
        })?;
        let _ = host.secret_delete(secret_name);
        {
            let mut g = lock(&self.inner);
            g.key_cache.insert(provider, false);
            g.provider_probes.remove(&provider);
        }
        emit_ai_changed(shared.as_ref());
        to_json(&json!({ "ok": true, "provider": provider.id(), "has_key": false }))
    }
}

/// Replaces discovered models ONLY for `provider`, retaining all other providers' models intact.
pub(super) fn merge_discovered_for_provider(
    g: &mut AiInner,
    provider: AiProviderKind,
    replacement: Vec<AiModel>,
) {
    g.discovered_models.retain(|m| m.provider != provider);
    g.discovered_models.extend(replacement);
}
