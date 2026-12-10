//! The core's calls for installed local plugins.

use std::sync::Arc;

use super::{Core, DeveloperModeHook};
use crate::error::Error;
use crate::plugins::external::config::PLUGINS_SCHEMA;
use crate::plugins::external::{Attach, ExternalPlugins};
use crate::results::AlignedBytes;

/// The developer-mode hook the settings call: it switches the plugin log, updates developer-only
/// command visibility (`store.publish`), then calls the app's own hook when there is one.
pub(super) fn developer_mode_hook(
    app: Option<DeveloperModeHook>,
    external: Option<&Arc<ExternalPlugins>>,
    commands: Option<&Arc<crate::plugins::commands::CommandsPlugin>>,
    calendar: Option<&Arc<crate::calendar::CalendarService>>,
) -> Option<DeveloperModeHook> {
    if external.is_none() && commands.is_none() && calendar.is_none() {
        return app;
    }
    let external = external.cloned();
    let commands = commands.cloned();
    let calendar = calendar.cloned();
    Some(Arc::new(move |on: bool| {
        if let Some(ext) = &external {
            ext.set_plugin_output(on);
        }
        if let Some(cmds) = &commands {
            cmds.set_developer_mode(on);
        }
        if let Some(cal) = &calendar {
            cal.set_developer_mode(on);
        }
        if let Some(app) = &app {
            app(on);
        }
    }))
}

impl Core {
    /// Hands the local plugins what they need from the built core and reads their start
    /// settings; with nothing installed no thread starts.
    pub(super) fn attach_external(&self) {
        let Some(external) = &self.external else {
            return;
        };
        let proxy_resolver = self.cloud.as_ref().map(|cloud| {
            let cloud = Arc::clone(cloud);
            Arc::new(move |host: &str| cloud.proxy_choice_for(host))
                as crate::plugins::external::ProxyResolver
        });
        external.attach(Attach {
            search: Arc::clone(&self.search),
            settings: Arc::downgrade(&self.settings),
            dangling: Arc::downgrade(&self.dangling),
            data_dir: self.data_dir.clone(),
            box_helper: self.box_helper.clone(),
            core_id: self.id,
            clock: Arc::clone(&self.clock),
            proxy_resolver,
            start: self
                .settings
                .snapshot()
                .section(PLUGINS_SCHEMA.section)
                .cloned(),
            secrets_enabled: self.plugin_secrets_enabled,
            views_enabled: self.plugin_views_enabled,
            menu_bar_enabled: self.plugin_menu_bar_enabled,
            create_plugin_enabled: self.create_plugin_enabled,
            web_panel_enabled: self.web_panel_enabled,
            plugin_oauth_enabled: self.plugin_oauth_enabled,
            plugin_core_caps_enabled: self.plugin_core_caps_enabled,
            plugin_commands_enabled: self.plugin_commands_enabled,
            plugin_rich_ui_enabled: self.plugin_rich_ui_enabled,
            plugin_visuals_enabled: self.plugin_visuals_enabled,
            oauth: Some(Arc::clone(&self.oauth)),
        });
    }

    /// Second-stage plugin capability attachment called after `start_threads` finishes so
    /// `apps`, `files`, `clipboard`, personal data services, and `writer` are live before any
    /// capability worker reads them.
    pub(super) fn attach_core_caps(&self) {
        let Some(external) = &self.external else {
            return;
        };
        let writer_opt = crate::sync::lock(&self.writer)
            .as_ref()
            .map(|(w, _)| w.clone());
        if let Some(writer) = writer_opt.as_ref() {
            external.command_meta().attach_writer(writer.clone());
        }
        let commit_quicklink_ops = writer_opt.as_ref().map(|w| {
            make_plugin_sync_commit(
                w.clone(),
                self.sync.clone(),
                self.cloud.clone(),
                Arc::clone(&self.clock),
                crate::sync_engine::SYNC_FLAG_QUICKLINKS,
                true,
            )
        });
        let commit_snippet_ops = writer_opt.map(|w| {
            make_plugin_sync_commit(
                w,
                self.sync.clone(),
                self.cloud.clone(),
                Arc::clone(&self.clock),
                crate::sync_engine::SYNC_FLAG_SNIPPETS,
                false,
            )
        });
        let data = crate::plugins::external::DataCapsRefs {
            clock: Arc::clone(&self.clock),
            search: Arc::clone(&self.search),
            settings: Arc::clone(&self.settings),
            shortcuts: Arc::clone(&self.shortcuts),
            dangling: Arc::clone(&self.dangling),
            notes: self.personal.notes.clone(),
            quicklinks: self.quicklinks.clone(),
            snippets: self.snippets.clone(),
            timers: self.timer_state.clone(),
            calendar: self.calendar_enabled.then(|| Arc::clone(&self.calendar)),
            projects: self.projects.clone(),
            git_repos: self.pack16_a.git_repos(),
            rates: self.rates.clone(),
            calculator: self.calculator.clone(),
            commit_quicklink_ops,
            commit_snippet_ops,
            write_budget: crate::plugins::external::DataWriteBudget::new(Arc::clone(&self.clock)),
        };
        let commands_caps = crate::plugins::external::CommandCapsRefs {
            commands_enabled: self.plugin_commands_enabled,
            external: Arc::downgrade(external),
            commands: self.commands.clone(),
            search: Arc::clone(&self.search),
            clock: Arc::clone(&self.clock),
        };
        external.attach_core_caps(crate::plugins::external::CoreCapsRefs {
            apps: self.apps.clone(),
            files: self.files.clone(),
            clipboard: self.clipboard.clone(),
            home_dir: self.home_dir.clone(),
            data,
            commands: commands_caps,
        });
    }

    /// Runs a declared multi-command plugin command (`view` or `noView`) with up to 3 inline
    /// argument values (`FLASH_CONFIG_FLAG2_PLUGIN_COMMANDS`).
    pub fn plugin_command_run(
        &self,
        plugin_id: &str,
        command_id: &str,
        args: &[&str],
    ) -> Result<crate::action::Action, Error> {
        self.refuse_when_closing_lock_free()?;
        let external = self
            .external
            .as_deref()
            .ok_or(Error::NotFound { what: "plugins" })?;
        external.run_plugin_command(plugin_id, command_id, args)
    }

    /// Delivers the app's asynchronous reply to a pending `Event::PluginHostCall` request.
    pub fn plugin_host_reply(
        &self,
        req_id: u64,
        status: crate::abi::PluginHostReplyStatus,
        payload: &str,
    ) -> Result<(), Error> {
        self.refuse_when_closing_lock_free()?;
        if req_id == 0 {
            return Err(Error::InvalidArgument { what: "req_id" });
        }
        if payload.len() > crate::abi::MAX_HOST_REPLY_BYTES {
            return Err(Error::InvalidArgument { what: "payload" });
        }
        let external = self
            .external
            .as_deref()
            .ok_or(Error::NotFound { what: "plugins" })?;
        external.reply_host_call(req_id, status, payload.to_owned());
        Ok(())
    }

    /// Updates the host environment (`theme`, `locale`, `timezone`, `hourCycle`) delivered to
    /// plugins in `start.env` and live `envChanged` notifications.
    pub fn plugin_env_set(
        &self,
        env: flash_plugin_protocol::system_caps::EnvInfo,
    ) -> Result<(), Error> {
        self.refuse_when_closing_lock_free()?;
        if !matches!(env.theme.as_str(), "dark" | "light") {
            return Err(Error::InvalidArgument { what: "theme" });
        }
        if env.locale.is_empty() || env.locale.len() > 64 {
            return Err(Error::InvalidArgument { what: "locale" });
        }
        if env.timezone.is_empty() || env.timezone.len() > 128 {
            return Err(Error::InvalidArgument { what: "timezone" });
        }
        if !matches!(env.hour_cycle.as_str(), "12h" | "24h") {
            return Err(Error::InvalidArgument { what: "hour_cycle" });
        }
        let external = self
            .external
            .as_deref()
            .ok_or(Error::NotFound { what: "plugins" })?;
        external.set_env(env);
        Ok(())
    }

    fn external(&self) -> Result<&ExternalPlugins, Error> {
        self.refuse_when_closing()?;
        self.external
            .as_deref()
            .ok_or(Error::NotFound { what: "plugins" })
    }

    /// Installs the plugin folder `folder` (absolute): reads and checks its plugin.json, hashes
    /// the folder and pins the hash in config.toml. Blocks for the hash, so it never runs on the
    /// UI thread. Installing a folder again approves its current contents.
    pub fn plugin_install(&self, folder: &str) -> Result<(), Error> {
        self.external()?.install(folder)
    }

    /// Installs the sandboxed plugin folder `folder` (absolute): reads and checks its plugin.json
    /// and `plugin.wasm`, hashes the folder, and pins it under `[plugins] box`. Blocks for the
    /// hash, so it never runs on the UI thread.
    pub fn plugin_install_box(&self, folder: &str) -> Result<(), Error> {
        self.external()?.install_box(folder)
    }

    /// Installs the script command folder `folder` (absolute): checks its script headers, hashes
    /// the folder and pins the hash in config.toml under `[plugins] scripts`. Blocks for the hash.
    pub fn scripts_install(&self, folder: &str) -> Result<(), Error> {
        self.external()?.install_scripts(folder)
    }

    /// Removes the installed plugin `id`; its folder is never touched.
    pub fn plugin_remove(&self, id: &str) -> Result<(), Error> {
        self.external()?.remove(id)
    }

    /// Turns the installed plugin `id` on (clearing a stop after repeated crashes) or off.
    pub fn plugin_set_enabled(&self, id: &str, enabled: bool) -> Result<(), Error> {
        self.external()?.set_enabled(id, enabled)
    }

    /// Every installed plugin as a list block, in `[plugins] local` order. RAM only.
    pub fn plugin_list(&self) -> Result<AlignedBytes, Error> {
        self.refuse_when_closing_lock_free()?;
        let external = self
            .external
            .as_deref()
            .ok_or(Error::NotFound { what: "plugins" })?;
        crate::lists::plugins_block(&external.view().entries)
    }

    /// Reviews a local plugin, box package, or script folder and returns a
    /// `FLASH_LIST_KIND_PLUGIN_REVIEW` list block. Blocks for walk and hash.
    pub fn plugin_review(&self, folder: &str) -> Result<AlignedBytes, Error> {
        let items = self.external()?.review(folder)?;
        crate::lists_plugin::encode_plugin_review(&items)
    }

    /// Approves and installs or updates `folder` only if its current hash matches `hash`.
    /// Blocks for hash and writes.
    pub fn plugin_approve(&self, folder: &str, hash: &str) -> Result<(), Error> {
        self.external()?.approve(folder, hash)
    }

    /// Clones an `https://` git repository into staging, returning the staging folder path or an
    /// empty string when already up to date. Blocks for git network operations.
    pub fn plugin_git_fetch(&self, url: &str) -> Result<String, Error> {
        self.external()?.git_fetch(url)
    }

    /// Lists declared settings and their evaluated flags for installed plugin `id` as a
    /// `FLASH_LIST_KIND_PLUGIN_SETTINGS` list block. RAM only.
    pub fn plugin_settings(&self, id: &str) -> Result<AlignedBytes, Error> {
        self.refuse_when_closing_lock_free()?;
        let external = self
            .external
            .as_deref()
            .ok_or(Error::NotFound { what: "plugins" })?;
        let items = external.plugin_settings(id)?;
        crate::lists_plugin::encode_plugin_settings(&items)
    }

    /// Sets (or clears when `value` is empty) one non-secret setting for installed plugin `id`.
    pub fn plugin_setting_set(&self, id: &str, key: &str, value: &str) -> Result<(), Error> {
        self.external()?.plugin_setting_set(id, key, value)
    }

    /// Provides (or clears when `value` is empty) one secret setting in RAM for installed plugin `id`.
    pub fn plugin_secret_provide(&self, id: &str, key: &str, value: &str) -> Result<(), Error> {
        self.refuse_when_closing_lock_free()?;
        let external = self
            .external
            .as_deref()
            .ok_or(Error::NotFound { what: "plugins" })?;
        external.plugin_secret_provide(id, key, value)
    }

    /// Lists root entries for installed plugin or script folder `id` as a
    /// `FLASH_LIST_KIND_PLUGIN_ENTRIES` list block. RAM only.
    pub fn plugin_entries(&self, id: &str) -> Result<AlignedBytes, Error> {
        self.refuse_when_closing_lock_free()?;
        let external = self
            .external
            .as_deref()
            .ok_or(Error::NotFound { what: "plugins" })?;
        let items = external.plugin_entries(id)?;
        crate::lists_plugin::encode_plugin_entries(&items)
    }

    /// Returns the `FLASH_LIST_KIND_PLUGIN_MENU` block for `plugin_id` (empty when off or hidden).
    pub fn plugin_menu(&self, plugin_id: &str) -> Result<AlignedBytes, Error> {
        self.refuse_when_closing_lock_free()?;
        let external = self
            .external
            .as_deref()
            .ok_or(Error::NotFound { what: "plugins" })?;
        let items = external.plugin_menu(plugin_id)?;
        crate::lists_plugin::encode_plugin_menu(&items)
    }

    /// Activates record `index` of `plugin_id`'s menu `snapshot`.
    pub fn plugin_menu_activate(
        &self,
        plugin_id: &str,
        snapshot: u32,
        index: u32,
    ) -> Result<crate::action::Action, Error> {
        self.external()?
            .plugin_menu_activate(plugin_id, snapshot, index)
    }

    /// Notes that the user opened `plugin_id`'s menu; triggers a background refresh at most once
    /// every 10 seconds. Never blocks.
    pub fn plugin_menu_opened(&self, plugin_id: &str) -> Result<(), Error> {
        self.refuse_when_closing_lock_free()?;
        let external = self
            .external
            .as_deref()
            .ok_or(Error::NotFound { what: "plugins" })?;
        external.plugin_menu_opened(plugin_id)
    }

    /// Turns `plugin_id`'s menu-bar / tray item on or off in `[plugins] menu_bar`.
    pub fn plugin_menu_set_enabled(&self, plugin_id: &str, enabled: bool) -> Result<(), Error> {
        self.external()?.plugin_menu_set_enabled(plugin_id, enabled)
    }

    /// Sets RAM-only invoke-time input for `plugin_id` after verifying its manifest and grant.
    pub fn plugin_input_set(
        &self,
        plugin_id: &str,
        text: &str,
        source: crate::TextSource,
        flags: u32,
    ) -> Result<(), Error> {
        self.refuse_when_closing_lock_free()?;
        if flags & !crate::abi::TEXT_INPUT_FLAG_NOT_EDITABLE != 0 {
            return Err(Error::InvalidArgument { what: "flags" });
        }
        let external = self
            .external
            .as_deref()
            .ok_or(Error::NotFound { what: "plugins" })?;
        let proto_source = match source {
            crate::TextSource::Selection => flash_plugin_protocol::menu::InputSource::Selection,
            crate::TextSource::ClipboardHistory => {
                flash_plugin_protocol::menu::InputSource::Clipboard
            }
        };
        external.validate_plugin_input(plugin_id, proto_source)?;
        let (generation, prev_plugin, arc_text) = match source {
            crate::TextSource::Selection => {
                if text.is_empty() || text.len() > crate::abi::PLUGIN_INPUT_MAX_BYTES {
                    return Err(Error::InvalidArgument { what: "text" });
                }
                let (generation, prev) = self
                    .text_input
                    .set_for_plugin(plugin_id, text, source, flags);
                let snap = self.text_input.snapshot_for_plugin(plugin_id);
                (
                    generation,
                    prev,
                    snap.map_or_else(|| Arc::<str>::from(text), |s| s.text),
                )
            }
            crate::TextSource::ClipboardHistory => {
                if !text.is_empty() {
                    return Err(Error::InvalidArgument { what: "text" });
                }
                let clip_text = self.clipboard_plugin()?.latest_text()?;
                if clip_text.len() > crate::abi::PLUGIN_INPUT_MAX_BYTES {
                    return Err(Error::InvalidArgument { what: "text" });
                }
                let (generation, prev) = self
                    .text_input
                    .set_owned_for_plugin(plugin_id, clip_text, source, flags);
                let snap = self.text_input.snapshot_for_plugin(plugin_id);
                (
                    generation,
                    prev,
                    snap.map_or_else(|| Arc::<str>::from(""), |s| s.text),
                )
            }
        };
        if let Some(prev) = prev_plugin
            && prev.as_str() != plugin_id
        {
            external.set_host_input(&prev, None);
        }
        external.set_host_input(
            plugin_id,
            Some(Arc::new(flash_plugin_host::PluginInput {
                generation,
                source: proto_source,
                text: arc_text,
                not_editable: flags & crate::abi::TEXT_INPUT_FLAG_NOT_EDITABLE != 0,
            })),
        );
        Ok(())
    }

    /// Grants or revokes `[plugins] input` for `plugin_id`.
    pub fn plugin_input_allow(&self, plugin_id: &str, allowed: bool) -> Result<(), Error> {
        self.external()?.plugin_input_allow(plugin_id, allowed)
    }

    /// Scaffolds, pins, approves, and marks a new dev plugin from `template_id` and `name`.
    pub fn plugin_create(
        &self,
        template_id: &str,
        name: &str,
    ) -> Result<crate::action::Action, Error> {
        let external = self.external()?;
        let launches = self
            .apps
            .as_ref()
            .map_or_default(|a| a.launch_by_stable_id());
        external.plugin_create(
            template_id,
            name,
            &launches,
            self.integrations_enabled,
            self.home_dir.as_deref(),
        )
    }

    /// Returns the OAuth grant state for `plugin_id` (`NOT_FOUND` when disabled or undeclared).
    pub fn plugin_oauth_get(
        &self,
        plugin_id: &str,
    ) -> Result<crate::oauth::AuthorizationProgress, Error> {
        if !self.plugin_oauth_enabled {
            return Err(Error::NotFound {
                what: "plugin oauth",
            });
        }
        let spec = self.plugin_grant_spec(plugin_id)?;
        Ok(self.oauth.evaluate(&spec))
    }

    /// Queues an OAuth sign-in for `plugin_id` without blocking on network, bind, or keychain.
    pub fn plugin_oauth_sign_in(&self, plugin_id: &str) -> Result<(), Error> {
        if !self.plugin_oauth_enabled || self.host_services.is_none() {
            return Err(Error::NotFound {
                what: "plugin oauth",
            });
        }
        let spec = self.plugin_grant_spec(plugin_id)?;
        let _ = self.oauth.begin(spec);
        Ok(())
    }

    /// Cancels an in-flight OAuth sign-in or removes the stored grant for `plugin_id`.
    pub fn plugin_oauth_sign_out(&self, plugin_id: &str) -> Result<(), Error> {
        if !self.plugin_oauth_enabled {
            return Err(Error::NotFound {
                what: "plugin oauth",
            });
        }
        let spec = self.plugin_grant_spec(plugin_id)?;
        self.oauth.remove(spec);
        Ok(())
    }

    /// Test hook: redirects all OAuth provider endpoints to `base` (or clears when empty).
    pub fn test_set_oauth_source(&self, base: &str) {
        self.oauth
            .set_source_override((!base.is_empty()).then(|| base.to_owned()));
    }

    /// Returns a reference to the core's shared OAuth service (used by native features too).
    #[must_use]
    pub fn oauth_service(&self) -> &std::sync::Arc<crate::oauth::OAuthService> {
        &self.oauth
    }

    fn plugin_grant_spec(&self, plugin_id: &str) -> Result<crate::oauth::GrantSpec, Error> {
        let external = self.external()?;
        let snap = self.settings.snapshot();
        let developer_mode = self.settings.developer_mode();
        let dev_origin = snap
            .section("cloud")
            .and_then(|t| t.get("origin"))
            .and_then(crate::settings::Value::as_str)
            .unwrap_or("");
        let api_origin =
            crate::cloud::origin::active_origins(developer_mode, dev_origin).map(|o| o.api);
        external
            .oauth_grant_spec(plugin_id, developer_mode, api_origin)
            .ok_or(Error::NotFound {
                what: "plugin oauth",
            })
    }
}

pub(super) fn init_oauth(
    config: &super::CoreConfig,
    clock: &std::sync::Arc<crate::clock::CoreClock>,
    search: &std::sync::Arc<crate::search::Shared>,
    external: Option<&std::sync::Arc<ExternalPlugins>>,
    calendar: Option<&std::sync::Arc<crate::calendar::CalendarService>>,
) -> std::sync::Arc<crate::oauth::OAuthService> {
    let svc = crate::oauth::OAuthService::new(
        config.data_dir.clone(),
        std::sync::Arc::clone(clock),
        config.host_services.clone(),
    );
    if config.plugin_oauth || config.calendar {
        let search_weak = std::sync::Arc::downgrade(search);
        let external_weak = external.map(std::sync::Arc::downgrade);
        let calendar_weak = calendar.map(std::sync::Arc::downgrade);
        let plugin_oauth = config.plugin_oauth;
        let calendar_enabled = config.calendar;
        svc.set_on_change(std::sync::Arc::new(move |owner: &str| {
            if calendar_enabled
                && let Some(id_str) = owner.strip_prefix("native:calendar:")
                && let Ok(account_id) = id_str.parse::<i64>()
            {
                if let Some(cal) = calendar_weak.as_ref().and_then(std::sync::Weak::upgrade) {
                    cal.on_oauth_progress(account_id);
                }
                return;
            }
            if plugin_oauth
                && let Some(plugin_id) =
                    crate::plugins::external::oauth::plugin_id_from_owner(owner)
            {
                if let Some(ext) = external_weak.as_ref().and_then(std::sync::Weak::upgrade) {
                    ext.on_oauth_changed();
                }
                if let Some(search) = search_weak.upgrade() {
                    search.post(crate::notice::Notice::OAuthChanged(plugin_id.to_owned()));
                }
            }
        }));
    }
    if let Some(ext) = external {
        let ext_weak = std::sync::Arc::downgrade(ext);
        svc.set_on_grant_removed(std::sync::Arc::new(move |owner: &str| {
            if let Some(plugin_id) = crate::plugins::external::oauth::plugin_id_from_owner(owner)
                && let Some(ext) = ext_weak.upgrade()
            {
                ext.clear_oauth_caches(plugin_id);
            }
        }));
    }
    svc
}

fn make_plugin_sync_commit(
    writer: crate::writer::WriterHandle,
    sync: Option<Arc<crate::sync_engine::SyncShared>>,
    cloud: Option<Arc<crate::cloud::CloudService>>,
    clock: Arc<crate::clock::CoreClock>,
    kind_flag: u32,
    is_quicklink: bool,
) -> crate::plugins::external::SyncCommitFn {
    Arc::new(move |mut ops, fallback_sid| {
        let sid = ops
            .iter()
            .find_map(|op| match op {
                flash_store::WriteOp::QuicklinkPut { sync_id, .. } if is_quicklink => {
                    sync_id.clone()
                }
                flash_store::WriteOp::SnippetPut { sync_id, .. } if !is_quicklink => {
                    sync_id.clone()
                }
                _ => None,
            })
            .or(fallback_sid);
        let key = sid.as_deref().map(|s| {
            if is_quicklink {
                crate::sync_engine::ids::quicklink_item_key(s)
            } else {
                crate::sync_engine::ids::snippet_item_key(s)
            }
        });
        let should_mark = sync.as_ref().is_some_and(|s| s.is_kind_enabled(kind_flag));
        let mut marked = false;
        if should_mark && let Some(item_key) = key {
            ops.push(flash_store::WriteOp::SyncPendingMark {
                item_key,
                changed_at: clock.now_ms() / 1000,
            });
            marked = true;
        }
        writer.commit(ops)?;
        if marked && let Some(c) = &cloud {
            c.sync_marked();
        }
        Ok(())
    })
}

#[cfg(test)]
impl Core {
    /// The installed-plugins service, for unit tests.
    pub(crate) fn test_external(&self) -> Option<&Arc<ExternalPlugins>> {
        self.external.as_ref()
    }

    /// The rows slot of an installed plugin, for the tests that pause a search inside its pin.
    pub(crate) fn test_external_slot(
        &self,
        id: &str,
    ) -> Option<Arc<crate::plugins::external::rows::RowsSlot>> {
        self.external.as_ref()?.view().by_id(id)?.rows.clone()
    }

    /// Waits until no plugin load runs, so a test can change a plugin folder without racing it.
    pub(crate) fn test_wait_plugins_loaded(&self) {
        if let Some(external) = &self.external {
            external.test_wait_loaded();
        }
    }

    /// The newest query number the search slot handed out to a search.
    pub(crate) fn test_latest_query(&self) -> u64 {
        self.search.latest()
    }
}
