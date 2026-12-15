//! Store runtime package install/remove, source/listing fetch, and submission actions.

use std::collections::BTreeMap;
use std::fs;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Weak};
use std::time::Instant;

use flash_types::signed_index::verify;
use flash_types::store::{BlobRef, IndexPermissions, IndexVersion, LISTING_BYTES, Listing};
use tracing::{info, warn};

use crate::cloud::origin::active_origins;
use crate::notice::Notice;
use crate::store::catalog::{
    InstalledStoreInfo, StoreCatalog, format_store_config_value, installed_store_versions,
};
use crate::store::fetch::{BlobRequest, fetch_blob, is_valid_sha256_hex, resolve_root_keys};
use crate::store::install::{
    STORE_ICON_BYTES, cache_icon_png, commit_staged_package, existing_cached_icon_path,
    installed_plugin_icon_path, store_package_dir, verify_and_stage_package,
};
use crate::store::native::{current_os, find_listed_native};
use crate::store::publish::{fetch_submission_status, upload_submission};
use crate::store::schedule::is_check_stale;
use crate::store::source::{decode_source_bundle, read_cached_blob, write_cached_blob};
use crate::store::state::{PersistedSubmission, index_path, save_state};
use crate::sync::lock;

use super::{
    InstallTrigger, STORE_ICON_EMIT_BATCH, STORE_ICON_EMIT_DEBOUNCE, STORE_ICON_FETCHES,
    STORE_LISTING_FETCHES, StoreRuntime,
};

/// Result of hydrating on-disk icon paths for installed and catalog plugins.
pub(super) struct HydratedIcons {
    pub changed: bool,
    pub missing: Vec<(String, BlobRef)>,
}

/// What became of a downloaded and verified package.
pub(super) enum PackageOutcome {
    /// It replaced the installed version.
    Installed,
    /// It reaches further than the installed version, so it was left for the user to install.
    NeedsUser,
}

impl StoreRuntime {
    pub(super) fn run_install(&self, id: &str, trigger: InstallTrigger) {
        self.ensure_state_loaded();
        let _ = self.rebuild_catalog_from_disk();
        let now_s = self.clock.now_ms() / 1000;
        let Some(catalog) = lock(&self.catalog).clone() else {
            self.set_status("The store's list is out of date. Check again.");
            self.emit_changed();
            return;
        };
        if catalog.is_expired(now_s) {
            self.set_status("The store's list is out of date. Check again.");
            self.emit_changed();
            return;
        }
        let Some(plugin) = catalog.find(id) else {
            return;
        };
        let crate::store::catalog::EntryEligibility::Eligible(version) = &plugin.eligibility else {
            return;
        };
        if lock(&self.downloading).contains(id) {
            return;
        }
        lock(&self.downloading).insert(id.to_owned());
        self.emit_changed();

        let res = self.download_and_commit_package(id, &plugin.name, version, trigger);
        lock(&self.downloading).remove(id);
        match res {
            Ok(PackageOutcome::Installed) => {
                lock(&self.held_updates).remove(id);
                self.set_status("Flash will tell you if the store removes this plugin.");
            }
            Ok(PackageOutcome::NeedsUser) => {
                lock(&self.held_updates)
                    .insert(id.to_owned(), (version.version.clone(), version.build));
            }
            Err(msg) => {
                self.set_status(&msg);
            }
        }
        self.emit_changed();
    }

    pub(super) fn download_and_commit_package(
        &self,
        id: &str,
        name: &str,
        version: &IndexVersion,
        trigger: InstallTrigger,
    ) -> Result<PackageOutcome, String> {
        let (origins, _, _, _) = self.read_store_settings();
        let fixture = lock(&self.fixture).clone();
        let expected_size = usize::try_from(version.package.size)
            .map_err(|_| "The package doesn't match its listing.".to_owned())?;
        let proxy = self.proxy_for(origins.as_ref(), false);
        let bundle_bytes = fetch_blob(
            fixture.as_ref(),
            origins.as_ref(),
            proxy,
            &self.user_agent,
            &BlobRequest {
                expected_sha256: &version.package.sha256,
                expected_size,
                max_cap: flash_types::bundle::BUNDLE_BYTES,
            },
            &self.closing,
        )
        .map_err(|err| {
            if matches!(err, crate::store::fetch::StoreFetchError::Integrity(_)) {
                warn!(target: "flash::store", "store blob_mismatch=1");
                "The package doesn't match its listing.".to_owned()
            } else {
                format!("Couldn't download {name}. Check your connection.")
            }
        })?;

        let staged = verify_and_stage_package(&self.data_dir, id, version, &bundle_bytes)
            .map_err(str::to_owned)?;
        // An automatic update installs nothing the user has not agreed to: a package that reaches
        // further than the installed version waits for the user to install it.
        if trigger == InstallTrigger::Automatic
            && staged
                .rights
                .widens(&self.external.installed_store_rights(&self.data_dir, id))
        {
            let _ = fs::remove_dir_all(&staged.staging_dir);
            info!(target: "flash::store", held = 1usize, "store auto update needs the user");
            return Ok(PackageOutcome::NeedsUser);
        }
        let target_dir = store_package_dir(&self.data_dir, id);
        let swap =
            commit_staged_package(&staged.staging_dir, &target_dir).map_err(str::to_owned)?;
        if let Some(png) = &staged.icon_png
            && let Some(path) = cache_icon_png(&self.data_dir, png)
        {
            lock(&self.icon_paths).insert(id.to_owned(), path);
        }
        let cfg_value = format_store_config_value(&version.version, version.build, &staged.pin);
        if self
            .external
            .commit_store_install(id, &cfg_value, &target_dir, &staged.setting_renames)
            .is_ok()
        {
            swap.finalize();
            self.sync_store_check_command();
            Ok(PackageOutcome::Installed)
        } else {
            swap.rollback();
            Err("Couldn't save plugin installation.".to_owned())
        }
    }

    pub(super) fn run_remove(&self, id: &str) {
        self.ensure_state_loaded();
        let _ = self.external.remove_store_plugin(id);
        let pkg_dir = store_package_dir(&self.data_dir, id);
        {
            let mut paths = lock(&self.icon_paths);
            if paths.get(id).is_some_and(|p| p.starts_with(&pkg_dir)) {
                paths.remove(id);
            }
        }
        if let Some(cat) = lock(&self.catalog).clone() {
            let _ = self.hydrate_icons(Some(&cat));
        }
        {
            let mut st = lock(&self.state);
            st.revoked_ids.remove(id);
            st.notices.retain(|n| n.plugin_id.as_deref() != Some(id));
            let _ = save_state(&self.data_dir, &st);
            self.has_home_notices
                .store(!st.home_notices().is_empty(), Ordering::Release);
        }
        self.sync_store_check_command();
        self.emit_changed();
    }

    pub(super) fn run_native_switch(&self, id: &str, enabled: bool) {
        let Some(entry) = find_listed_native(id, current_os(), self.native_features) else {
            return;
        };
        let Some(settings) = self.settings.get().and_then(Weak::upgrade) else {
            return;
        };
        let val = if enabled { "true" } else { "false" };
        let _ = settings.set(entry.setting_path, val);
        self.emit_changed();
    }

    pub(super) fn run_dismiss_notice(&self, notice_id: u64) {
        self.ensure_state_loaded();
        {
            let mut st = lock(&self.state);
            for notice in &mut st.notices {
                if notice.id == notice_id {
                    notice.dismissed = true;
                }
            }
            let _ = save_state(&self.data_dir, &st);
            self.has_home_notices
                .store(!st.home_notices().is_empty(), Ordering::Release);
        }
        self.emit_changed();
    }

    pub(super) fn run_fetch_source(&self, id: &str) {
        self.ensure_state_loaded();
        let _ = self.rebuild_catalog_from_disk();
        self.set_status("Loading source\u{2026}");
        self.emit_changed();

        let source_ref = lock(&self.catalog)
            .as_ref()
            .and_then(|c| c.find(id))
            .map(|p| p.version_meta().source.clone());
        let Some(source_ref) = source_ref else {
            self.set_status("This source can't be shown");
            self.emit_changed();
            return;
        };
        let expected_size = usize::try_from(source_ref.size).unwrap_or(0);
        let raw = if let Some(cached) = read_cached_blob(&self.data_dir, &source_ref.sha256)
            && cached.len() == expected_size
        {
            Ok(cached)
        } else {
            let (origins, _, _, _) = self.read_store_settings();
            let fixture = lock(&self.fixture).clone();
            let proxy = self.proxy_for(origins.as_ref(), false);
            let res = fetch_blob(
                fixture.as_ref(),
                origins.as_ref(),
                proxy,
                &self.user_agent,
                &BlobRequest {
                    expected_sha256: &source_ref.sha256,
                    expected_size,
                    max_cap: flash_types::bundle::BUNDLE_BYTES,
                },
                &self.closing,
            );
            if let Ok(ref bytes) = res {
                write_cached_blob(&self.data_dir, &source_ref.sha256, bytes);
            }
            res
        };

        if let Ok(files) = raw.and_then(|bytes| {
            decode_source_bundle(&bytes)
                .map_err(|_| crate::store::fetch::StoreFetchError::Integrity("source decode"))
        }) {
            *lock(&self.source_files) = Some((id.to_owned(), files));
            self.set_status("");
        } else {
            *lock(&self.source_files) = Some((id.to_owned(), Vec::new()));
            self.set_status("This source can't be shown");
        }
        self.emit_changed();
    }

    pub(super) fn run_fetch_listing(&self, id: &str) {
        let mut count = lock(&self.listing_fetches_this_visit);
        if *count >= STORE_LISTING_FETCHES {
            return;
        }
        *count += 1;
        drop(count);

        let listing_ref = lock(&self.catalog)
            .as_ref()
            .and_then(|c| c.find(id))
            .map(|p| p.version_meta().listing.clone());
        let Some(listing_ref) = listing_ref else {
            return;
        };
        let expected_size = usize::try_from(listing_ref.size).unwrap_or(0);
        let raw = if let Some(cached) = read_cached_blob(&self.data_dir, &listing_ref.sha256)
            && cached.len() == expected_size
        {
            Ok(cached)
        } else {
            let (origins, _, _, _) = self.read_store_settings();
            let fixture = lock(&self.fixture).clone();
            let proxy = self.proxy_for(origins.as_ref(), false);
            let res = fetch_blob(
                fixture.as_ref(),
                origins.as_ref(),
                proxy,
                &self.user_agent,
                &BlobRequest {
                    expected_sha256: &listing_ref.sha256,
                    expected_size,
                    max_cap: LISTING_BYTES,
                },
                &self.closing,
            );
            if let Ok(ref bytes) = res {
                write_cached_blob(&self.data_dir, &listing_ref.sha256, bytes);
            }
            res
        };
        if let Ok(bytes) = raw
            && let Ok(listing) = serde_json::from_slice::<Listing>(&bytes)
        {
            lock(&self.listings).insert(id.to_owned(), listing);
            self.emit_changed();
        }
    }

    pub(super) fn record_check_failure(&self, now_s: i64, status_label: &str, started: Instant) {
        let has_store = self.external.has_store_plugins();
        {
            let mut st = lock(&self.state);
            st.last_attempt_at_s = now_s;
            st.fetch_failures = st.fetch_failures.saturating_add(1);
            let stale = is_check_stale(&st, now_s, has_store);
            st.set_check_stale(stale);
            let _ = save_state(&self.data_dir, &st);
            self.has_home_notices
                .store(!st.home_notices().is_empty(), Ordering::Release);
        }
        self.set_status("Can't reach the store. Showing what's built in.");
        let ms = started.elapsed().as_millis();
        info!(
            target: "flash::store",
            status = status_label,
            bytes = 0usize,
            verify = "skipped",
            entries = 0usize,
            revoked_installed = 0usize,
            ms,
            "store check failed"
        );
        self.emit_changed();
    }

    pub(super) fn rebuild_catalog_from_disk(&self) -> HydratedIcons {
        if let Some(existing) = lock(&self.catalog).clone() {
            return self.hydrate_icons(Some(&existing));
        }
        let Ok(raw) = fs::read(index_path(&self.data_dir)) else {
            return HydratedIcons {
                changed: false,
                missing: Vec::new(),
            };
        };
        let (origins, dev_mode, dev_root, _) = self.read_store_settings();
        let fixture = lock(&self.fixture).clone();
        let roots = resolve_root_keys(fixture.as_ref(), origins.as_ref(), dev_mode, &dev_root);
        let now_s = self.clock.now_ms() / 1000;
        let trust = lock(&self.state).trust.clone();
        let Ok((verified, _)) = verify(&raw, &roots, &trust, now_s) else {
            return HydratedIcons {
                changed: false,
                missing: Vec::new(),
            };
        };
        let bucket = if fixture.is_some() {
            0
        } else {
            lock(&self.state).ensure_rollout_bucket()
        };
        let local_ids = self.external.non_store_plugin_ids();
        let revoked = lock(&self.state).revoked_ids.clone();
        if let Ok(cat) = StoreCatalog::build_from_bytes(
            verified.index_bytes,
            current_os(),
            bucket,
            self.has_box_helper,
            &local_ids,
            &revoked,
        ) {
            let cat = Arc::new(cat);
            *lock(&self.catalog) = Some(Arc::clone(&cat));
            let mut hydrated = self.hydrate_icons(Some(&cat));
            hydrated.changed = true;
            return hydrated;
        }
        HydratedIcons {
            changed: false,
            missing: Vec::new(),
        }
    }

    /// Hydrates verified on-disk PNG icon paths for installed store plugins and cached catalog icons,
    /// returning any uncached index icon blobs that should be fetched in the background.
    pub(super) fn hydrate_icons(&self, catalog: Option<&StoreCatalog>) -> HydratedIcons {
        let mut updates: Vec<(String, std::path::PathBuf)> = Vec::new();
        let mut missing: Vec<(String, BlobRef)> = Vec::new();

        let installed_ids: Vec<String> =
            installed_store_versions(&self.external.store_config_entries())
                .into_keys()
                .collect();
        for plugin_id in installed_ids {
            if let Some(path) = installed_plugin_icon_path(&self.data_dir, &plugin_id) {
                updates.push((plugin_id, path));
            }
        }

        if let Some(cat) = catalog {
            let attempted = lock(&self.icon_fetch_attempted).clone();
            for plugin in &cat.plugins {
                let mut found_cached = false;
                if let Some(icon_ref) = &plugin.version_meta().icon {
                    if let Some(path) = existing_cached_icon_path(&self.data_dir, &icon_ref.sha256)
                    {
                        updates.push((plugin.id.clone(), path));
                        found_cached = true;
                    } else if missing.len() < STORE_ICON_FETCHES
                        && icon_ref.size > 0
                        && icon_ref.size <= STORE_ICON_BYTES as u64
                        && is_valid_sha256_hex(&icon_ref.sha256)
                        && !attempted.contains(&icon_ref.sha256)
                    {
                        missing.push((plugin.id.clone(), icon_ref.clone()));
                    }
                }
                if !found_cached
                    && let Some(path) = installed_plugin_icon_path(&self.data_dir, &plugin.id)
                {
                    updates.push((plugin.id.clone(), path));
                }
            }
        }

        let mut changed = false;
        if !updates.is_empty() {
            let mut paths = lock(&self.icon_paths);
            for (plugin_id, path) in updates {
                if paths.get(&plugin_id) != Some(&path) {
                    paths.insert(plugin_id, path);
                    changed = true;
                }
            }
        }
        HydratedIcons { changed, missing }
    }

    /// Downloads uncached index icon blobs via `FirstPartyClient` (or test fixture), verifies byte
    /// length, SHA-256 digest, and PNG magic header, caches them on disk, and emits debounced
    /// `Notice::StoreChanged`.
    pub(super) fn run_fetch_icons(&self, requests: Vec<(String, BlobRef)>) {
        if requests.is_empty() {
            return;
        }
        let (origins, _, _, _) = self.read_store_settings();
        let fixture = lock(&self.fixture).clone();
        if fixture.is_none() && origins.is_none() {
            return;
        }
        let proxy = self.proxy_for(origins.as_ref(), false);
        let mut cached_since_emit = 0usize;
        let mut last_emit = Instant::now();

        for (plugin_id, blob_ref) in requests.into_iter().take(STORE_ICON_FETCHES) {
            if self.closing.load(Ordering::Acquire) {
                break;
            }
            if let Some(existing) = existing_cached_icon_path(&self.data_dir, &blob_ref.sha256) {
                let mut paths = lock(&self.icon_paths);
                if paths.get(&plugin_id) != Some(&existing) {
                    paths.insert(plugin_id, existing);
                    cached_since_emit += 1;
                }
                continue;
            }
            let Ok(expected_size) = usize::try_from(blob_ref.size) else {
                continue;
            };
            if expected_size == 0 || expected_size > STORE_ICON_BYTES {
                continue;
            }
            if !lock(&self.icon_fetch_attempted).insert(blob_ref.sha256.clone()) {
                continue;
            }
            let Ok(bytes) = fetch_blob(
                fixture.as_ref(),
                origins.as_ref(),
                proxy.clone(),
                &self.user_agent,
                &BlobRequest {
                    expected_sha256: &blob_ref.sha256,
                    expected_size,
                    max_cap: STORE_ICON_BYTES,
                },
                &self.closing,
            ) else {
                continue;
            };
            if let Some(path) = cache_icon_png(&self.data_dir, &bytes) {
                lock(&self.icon_paths).insert(plugin_id, path);
                cached_since_emit += 1;
                if cached_since_emit >= STORE_ICON_EMIT_BATCH
                    || last_emit.elapsed() >= STORE_ICON_EMIT_DEBOUNCE
                {
                    self.emit_changed();
                    cached_since_emit = 0;
                    last_emit = Instant::now();
                }
            }
        }
        if cached_since_emit > 0 {
            self.emit_changed();
        }
    }

    pub(super) fn read_store_settings(
        &self,
    ) -> (
        Option<crate::cloud::origin::CloudOrigins>,
        bool,
        String,
        bool,
    ) {
        let Some(settings) = self.settings.get().and_then(Weak::upgrade) else {
            return (None, false, String::new(), true);
        };
        let snap = settings.snapshot();
        let dev_mode = snap.core().developer_mode;
        let dev_origin = snap
            .section("cloud")
            .and_then(|t| t.get("origin"))
            .and_then(crate::settings::Value::as_str)
            .unwrap_or_default();
        let origins = active_origins(dev_mode, dev_origin);
        let dev_root = snap
            .section("store")
            .and_then(|t| t.get("development_root"))
            .and_then(crate::settings::Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let auto_update = !matches!(
            snap.section("store").and_then(|t| t.get("auto_update")),
            Some(crate::settings::Value::Boolean(false))
        );
        (origins, dev_mode, dev_root, auto_update)
    }

    /// Builds a live map of installed store plugins with their runtime state.
    #[must_use]
    pub fn installed_store_map(&self) -> BTreeMap<String, InstalledStoreInfo> {
        let cfg_entries = installed_store_versions(&self.external.store_config_entries());
        let view = self.external.view();
        let downloading = lock(&self.downloading);
        let mut out = BTreeMap::new();
        for (id, (version, build, _pin)) in cfg_entries {
            let live = view.entries.iter().find(|e| e.is_store && e.id == id);
            let is_running = live.is_some_and(|e| e.is_running);
            let is_disabled = live.is_some_and(|e| e.state == crate::abi::PluginState::Off);
            let is_preparing = live.is_some_and(|e| e.state == crate::abi::PluginState::Preparing);
            let rights = self.external.installed_store_rights(&self.data_dir, &id);
            out.insert(
                id.clone(),
                InstalledStoreInfo {
                    version,
                    build,
                    network: rights.network,
                    permissions: rights.other,
                    is_running,
                    is_disabled,
                    is_preparing,
                    is_downloading: downloading.contains(&id),
                },
            );
        }
        for id in downloading.iter() {
            out.entry(id.clone()).or_insert_with(|| InstalledStoreInfo {
                version: String::new(),
                build: 0,
                network: Vec::new(),
                permissions: IndexPermissions::default(),
                is_running: false,
                is_disabled: false,
                is_preparing: false,
                is_downloading: true,
            });
        }
        out
    }

    /// Uploads the prepared publish draft synchronously on the caller's thread.
    pub fn upload_draft_now(&self, bearer_token: &str) {
        let Some(draft) = lock(&self.draft).clone() else {
            return;
        };
        if bearer_token.is_empty() {
            self.set_status("Sign in to publish plugins.");
            self.emit_changed();
            return;
        }
        let (origins, _, _, _) = self.read_store_settings();
        let Some(origins) = origins else {
            self.set_status("The store isn't available yet.");
            self.emit_changed();
            return;
        };
        let proxy = self.proxy_for(Some(&origins), true);
        match upload_submission(&origins, proxy, &self.user_agent, bearer_token, &draft) {
            Ok(accepted) => {
                *lock(&self.draft) = None;
                let mut st = lock(&self.state);
                st.record_submission(PersistedSubmission {
                    id: accepted.id,
                    plugin_id: draft.id,
                    version: draft.version,
                    state: accepted.state.as_str().to_owned(),
                    stage: None,
                    listed_from: None,
                    findings: Vec::new(),
                });
                let _ = save_state(&self.data_dir, &st);
                self.set_status("Submission queued.");
            }
            Err(msg) => self.set_status(&msg),
        }
        self.emit_changed();
    }

    /// Refreshes persisted submissions synchronously on the caller's thread.
    pub fn refresh_submissions_now(&self, bearer_token: &str) {
        self.ensure_state_loaded();
        let (origins, _, _, _) = self.read_store_settings();
        let Some(origins) = origins else {
            return;
        };
        let ids: Vec<i64> = lock(&self.state).submissions.iter().map(|s| s.id).collect();
        let proxy = self.proxy_for(Some(&origins), true);
        for sub_id in ids {
            if let Ok(status) = fetch_submission_status(
                &origins,
                proxy.clone(),
                &self.user_agent,
                bearer_token,
                sub_id,
            ) {
                let mut st = lock(&self.state);
                if let Some(sub) = st.submissions.iter_mut().find(|s| s.id == sub_id) {
                    status.state.as_str().clone_into(&mut sub.state);
                    sub.stage = status.stage.map(|s| s.as_str().to_owned());
                    sub.listed_from = status.listed_from;
                    sub.findings = status
                        .findings
                        .iter()
                        .map(|f| format!("{}: {}: {}", f.path, f.rule, f.message))
                        .collect();
                }
                let _ = save_state(&self.data_dir, &st);
            }
        }
        self.emit_changed();
    }

    pub(super) fn set_status(&self, msg: &str) {
        msg.clone_into(&mut lock(&self.status_line));
    }

    pub(super) fn emit_changed(&self) {
        self.search.mark_stale();
        self.search.post(Notice::StoreChanged);
    }
}
