//! External plugin OAuth bridge: `GrantSpec` construction, `auth.token` capability provider,
//! `NeedsSetup` sign-in evaluation, review sheet `SIGN_IN` part, and log token masking.

use std::sync::{Arc, Mutex};

use flash_plugin_capabilities::CapError;
use flash_plugin_capabilities::service::AuthTokenProvider;
use flash_plugin_protocol::capability::AuthTokenResult;
use flash_plugin_protocol::manifest::{Manifest, ManifestOAuth};
use serde_json::{Map, Value};

use crate::abi_plugin::{REVIEW_FLAG_CHANGED, ReviewPart};
use crate::cloud::Origin;
use crate::lists_plugin::PluginReviewItem;
use crate::oauth::{
    AuthorizationProgress, CustomRegistration, GrantError, GrantSpec, OAuthService, OAuthState,
    registration_by_id,
};
use crate::sync::lock;

use super::config::folder_key;
use super::service::ExternalPlugins;

impl ExternalPlugins {
    /// Builds a [`GrantSpec`] for an installed plugin using the current settings snapshot.
    #[must_use]
    pub fn oauth_grant_spec_current(&self, plugin_id: &str) -> Option<GrantSpec> {
        let (developer_mode, api_origin) = self.current_oauth_runtime_context();
        self.oauth_grant_spec(plugin_id, developer_mode, api_origin)
    }

    /// Clears the plugin's response cache and downloaded images on user-initiated grant removal.
    pub fn clear_oauth_caches(&self, plugin_id: &str) {
        let Some(wired) = self.wired.get() else {
            return;
        };
        let state_dir = super::service::state_root(&wired.data_dir)
            .join(super::service::data_folder_name(plugin_id));
        if !wired.capabilities.clear_cache(plugin_id) {
            flash_plugin_capabilities::cache::CacheStore::new(&state_dir).clear();
        }
        self.images.clear_disk_cache(plugin_id, &state_dir);
    }

    /// Reads `(developer_mode, api_origin)` from the attached settings service if available.
    #[must_use]
    pub(super) fn current_oauth_runtime_context(&self) -> (bool, Option<Origin>) {
        let Ok((settings_svc, _)) = self.settings() else {
            return (false, None);
        };
        let snap = settings_svc.snapshot();
        let developer_mode = settings_svc.developer_mode();
        let dev_origin = snap
            .section("cloud")
            .and_then(|t| t.get("origin"))
            .and_then(crate::settings::Value::as_str)
            .unwrap_or("");
        let api_origin =
            crate::cloud::origin::active_origins(developer_mode, dev_origin).map(|o| o.api);
        (developer_mode, api_origin)
    }

    /// Builds a [`GrantSpec`] for an installed plugin that declares an `oauth` block.
    #[must_use]
    pub fn oauth_grant_spec(
        &self,
        plugin_id: &str,
        developer_mode: bool,
        api_origin: Option<Origin>,
    ) -> Option<GrantSpec> {
        let view = self.view();
        let entry = view.by_id(plugin_id)?;
        let manifests = self.read.load();
        let Ok(manifest) = manifests.get(&folder_key(&entry.folder))? else {
            return None;
        };
        let stored_settings = self.settings().ok().map_or_default(|(svc, _)| {
            let snap = svc.snapshot();
            stored_settings_json(snap.plugin_settings().get(plugin_id))
        });
        build_plugin_grant_spec(
            plugin_id,
            manifest,
            &stored_settings,
            developer_mode,
            api_origin,
        )
    }
}

/// Converts a plugin's stored settings table into a JSON object for `GrantSpec` construction.
#[must_use]
pub(super) fn stored_settings_json(table: Option<&crate::settings::Table>) -> Map<String, Value> {
    let mut map = Map::new();
    if let Some(table) = table {
        for (k, v) in table {
            if let Some(s) = v.as_str() {
                map.insert(k.clone(), Value::String(s.to_owned()));
            }
        }
    }
    map
}

/// Evaluates whether `manifest` requires OAuth sign-in that is not currently satisfied.
#[must_use]
pub(super) fn manifest_needs_sign_in(
    manifest: &Manifest,
    stored_table: Option<&crate::settings::Table>,
    oauth: Option<&Arc<OAuthService>>,
    plugin_oauth_enabled: bool,
    developer_mode: bool,
    api_origin: Option<Origin>,
) -> Option<String> {
    if !manifest.oauth.as_ref().is_some_and(|o| o.required) {
        return None;
    }
    let progress = if plugin_oauth_enabled {
        let stored_json = stored_settings_json(stored_table);
        let spec = build_plugin_grant_spec(
            &manifest.id,
            manifest,
            &stored_json,
            developer_mode,
            api_origin,
        );
        spec.and_then(|s| oauth.map(|svc| svc.evaluate(&s)))
    } else {
        None
    };
    needs_sign_in_subtitle(manifest, progress.as_ref(), plugin_oauth_enabled)
}

/// Builds the owner key `"plugin:<id>"` for an external plugin.
#[must_use]
pub fn plugin_owner_key(plugin_id: &str) -> String {
    format!("plugin:{plugin_id}")
}

/// Extracts the plugin id from an `"plugin:<id>"` owner key.
#[must_use]
pub fn plugin_id_from_owner(owner: &str) -> Option<&str> {
    owner.strip_prefix("plugin:")
}

/// Builds a [`GrantSpec`] from an external plugin's manifest and current stored settings.
#[must_use]
pub fn build_plugin_grant_spec(
    plugin_id: &str,
    manifest: &Manifest,
    stored_settings: &Map<String, Value>,
    developer_mode: bool,
    api_origin: Option<Origin>,
) -> Option<GrantSpec> {
    let oauth = manifest.oauth.as_ref()?;
    let user_client_id = oauth
        .client_id_setting
        .as_deref()
        .and_then(|key| stored_settings.get(key))
        .and_then(Value::as_str)
        .map(str::to_owned);
    let custom = oauth.custom.as_ref().map(|c| CustomRegistration {
        authorize_url: c.authorize.clone(),
        token_url: c.token.clone(),
        revoke_url: c.revoke.clone(),
        client_id: c.client_id.clone(),
        scope_separator: c.scope_separator.clone(),
    });
    Some(GrantSpec {
        owner: plugin_owner_key(plugin_id),
        registration_id: oauth.registration.clone(),
        scopes: oauth.scopes.clone(),
        user_client_id,
        custom,
        developer_mode,
        api_origin,
    })
}

/// Returns `"Needs sign-in: <provider>"` when the plugin requires sign-in and has no live grant.
#[must_use]
pub fn needs_sign_in_subtitle(
    manifest: &Manifest,
    progress: Option<&AuthorizationProgress>,
    plugin_oauth_enabled: bool,
) -> Option<String> {
    let oauth = manifest.oauth.as_ref()?;
    if !oauth.required {
        return None;
    }
    let provider = registration_by_id(&oauth.registration).map_or("OAuth", |r| r.display_name);
    if !plugin_oauth_enabled {
        return Some(format!("Needs sign-in: {provider}"));
    }
    match progress {
        Some(p) if p.state == OAuthState::SignedIn => None,
        _ => Some(format!("Needs sign-in: {provider}")),
    }
}

/// Formats the human-readable sign-in summary used in both the review sheet (`ReviewPart::SignIn`)
/// and the store detail column ("Asks for").
#[must_use]
pub fn format_sign_in_summary(oauth: &ManifestOAuth) -> String {
    let reg = registration_by_id(&oauth.registration);
    let provider = reg.map_or(oauth.registration.as_str(), |r| r.display_name);
    let host = if let Some(custom) = &oauth.custom {
        crate::oauth::registry::url_host(&custom.authorize).unwrap_or("")
    } else {
        reg.map_or("", |r| r.authorize_host())
    };
    let mut scope_titles: Vec<&str> = Vec::new();
    for scope in &oauth.scopes {
        let title = reg.map_or(scope.as_str(), |r| r.scope_title(scope));
        if !scope_titles.contains(&title) {
            scope_titles.push(title);
        }
    }

    let mut text = if host.is_empty() {
        provider.to_owned()
    } else {
        format!("{provider} ({host})")
    };
    if !scope_titles.is_empty() {
        text.push_str(": ");
        text.push_str(&scope_titles.join(", "));
    }
    if reg.is_some_and(crate::oauth::registry::Registration::is_relay) {
        text.push_str(" (through Flash's server)");
    }
    if oauth.registration == "spotify" || oauth.client_id_setting.is_some() {
        text.push_str(" (your own app)");
    }
    text
}

/// Builds the `ReviewPart::SignIn` item for the plugin review sheet when `manifest.oauth` is set.
#[must_use]
pub fn review_sign_in_part(
    manifest: &Manifest,
    prior: Option<&Manifest>,
) -> Option<PluginReviewItem> {
    let oauth = manifest.oauth.as_ref()?;
    let flags = if let Some(prev_oauth) = prior.and_then(|m| m.oauth.as_ref()) {
        if prev_oauth.scopes != oauth.scopes || prev_oauth.registration != oauth.registration {
            REVIEW_FLAG_CHANGED
        } else {
            0
        }
    } else {
        0
    };
    Some(PluginReviewItem {
        part: ReviewPart::SignIn,
        flags,
        label: "Signs in to".to_owned(),
        text: format_sign_in_summary(oauth),
    })
}

/// Callback invoked whenever an access token is handed to `plugin_id`, so developer-mode plugin
/// logs mask it.
pub type LogTokenMaskFn = Arc<dyn Fn(&str, &str) + Send + Sync>;

/// Lookup callback returning the current [`GrantSpec`] for `plugin_id`.
pub type SpecLookupFn = Arc<dyn Fn(&str) -> Option<GrantSpec> + Send + Sync>;

/// Bridges `flash-plugin-capabilities`'s `auth.token` requests to `OAuthService`.
pub struct PluginOAuthProvider {
    oauth: Arc<OAuthService>,
    enabled: bool,
    lookup_spec: SpecLookupFn,
    on_token_issued: Mutex<Option<LogTokenMaskFn>>,
}

impl PluginOAuthProvider {
    /// Creates a new provider bound to `oauth` and `lookup_spec`.
    #[must_use]
    pub fn new(oauth: Arc<OAuthService>, enabled: bool, lookup_spec: SpecLookupFn) -> Self {
        Self {
            oauth,
            enabled,
            lookup_spec,
            on_token_issued: Mutex::new(None),
        }
    }

    /// Registers a hook called with `(plugin_id, access_token)` to mask handed-out tokens in
    /// developer-mode plugin logs.
    pub fn set_on_token_issued(&self, cb: LogTokenMaskFn) {
        *lock(&self.on_token_issued) = Some(cb);
    }
}

impl AuthTokenProvider for PluginOAuthProvider {
    fn auth_token(
        &self,
        plugin_id: &str,
        force_refresh: bool,
    ) -> Result<AuthTokenResult, CapError> {
        if !self.enabled {
            return Err(CapError::sign_in_required("sign-in is unavailable"));
        }
        let Some(spec) = (self.lookup_spec)(plugin_id) else {
            return Err(CapError::sign_in_required("plugin does not declare oauth"));
        };
        match self.oauth.access_token(&spec, force_refresh) {
            Ok(tok) => {
                if let Some(cb) = lock(&self.on_token_issued).clone() {
                    cb(plugin_id, &tok.access_token);
                }
                Ok(AuthTokenResult {
                    access_token: tok.access_token,
                    expires_at: tok.expires_at,
                    scopes: tok.scopes,
                })
            }
            Err(
                GrantError::Offline
                | GrantError::Proxy
                | GrantError::ProxyAutoUnsupported
                | GrantError::Tls
                | GrantError::Relay,
            ) => Err(CapError::network("token refresh failed")),
            Err(GrantError::RateLimited) => Err(CapError::busy("rate limited")),
            Err(_) => Err(CapError::sign_in_required("sign-in required")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flash_plugin_protocol::manifest::{ManifestOAuth, ManifestOAuthCustom};

    fn dummy_manifest(oauth: Option<ManifestOAuth>) -> Manifest {
        Manifest {
            id: "flash/spotify".to_owned(),
            name: "Spotify".to_owned(),
            version: "1.0.0".to_owned(),
            description: String::new(),
            author: "Flash".to_owned(),
            api: "1.0".to_owned(),
            platforms: None,
            keyword: Some("sp".to_owned()),
            icon: None,
            runtime: None,
            main: None,
            exec: None,
            permissions: None,
            settings: Vec::new(),
            menu_bar: None,
            oauth,
            instant: false,
            window: None,
            commands: Vec::new(),
        }
    }

    #[test]
    fn formats_spotify_and_notion_review_parts() {
        let sp = dummy_manifest(Some(ManifestOAuth {
            registration: "spotify".to_owned(),
            scopes: vec![
                "user-read-playback-state".to_owned(),
                "user-modify-playback-state".to_owned(),
            ],
            required: true,
            client_id_setting: Some("client_id".to_owned()),
            custom: None,
        }));
        let part = review_sign_in_part(&sp, None).expect("sign-in part");
        assert_eq!(part.part, ReviewPart::SignIn);
        assert_eq!(part.label, "Signs in to");
        assert_eq!(
            part.text,
            "Spotify (accounts.spotify.com): read your playback, control playback (your own app)"
        );

        let notion = dummy_manifest(Some(ManifestOAuth {
            registration: "notion".to_owned(),
            scopes: Vec::new(),
            required: true,
            client_id_setting: None,
            custom: None,
        }));
        let n_part = review_sign_in_part(&notion, None).expect("notion part");
        assert_eq!(
            n_part.text,
            "Notion (api.notion.com) (through Flash's server)"
        );

        let custom = dummy_manifest(Some(ManifestOAuth {
            registration: "custom".to_owned(),
            scopes: vec!["read".to_owned()],
            required: true,
            client_id_setting: None,
            custom: Some(ManifestOAuthCustom {
                authorize: "https://auth.example.com/authorize".to_owned(),
                token: "https://auth.example.com/token".to_owned(),
                revoke: None,
                client_id: Some("cid".to_owned()),
                scope_separator: " ".to_owned(),
            }),
        }));
        let c_part = review_sign_in_part(&custom, None).expect("custom part");
        assert_eq!(c_part.text, "Custom (auth.example.com): read");
    }

    #[derive(Default)]
    struct MemoryHostServices {
        items: Mutex<std::collections::HashMap<String, Vec<u8>>>,
    }

    impl crate::cloud::HostServices for MemoryHostServices {
        fn secret_read(&self, key: &str) -> crate::cloud::SecretReadResult {
            match lock(&self.items).get(key) {
                Some(v) => crate::cloud::SecretReadResult::Found(v.clone()),
                None => crate::cloud::SecretReadResult::NotFound,
            }
        }
        fn secret_write(
            &self,
            key: &str,
            value: &[u8],
        ) -> Result<(), (crate::cloud::HostStatus, i32)> {
            lock(&self.items).insert(key.to_owned(), value.to_vec());
            Ok(())
        }
        fn secret_delete(&self, key: &str) -> Result<(), (crate::cloud::HostStatus, i32)> {
            lock(&self.items).remove(key);
            Ok(())
        }
        fn proxy_read(&self) -> Result<String, (crate::cloud::HostStatus, i32)> {
            Ok(String::new())
        }
    }

    fn write_oauth_plugin(root: &std::path::Path, id: &str, required: bool) -> std::path::PathBuf {
        let dir = root.join(id.replace('/', "_"));
        std::fs::create_dir_all(&dir).expect("mkdir");
        std::fs::write(dir.join("index.mjs"), "export default {};\n").expect("write entry");
        let manifest = serde_json::json!({
            "id": id,
            "name": "Spotify",
            "version": "1.0.0",
            "description": "Control Spotify",
            "author": "Acme",
            "api": "1.0",
            "runtime": "node",
            "main": "index.mjs",
            "oauth": {
                "registration": "spotify",
                "scopes": ["user-read-playback-state"],
                "required": required,
                "clientIdSetting": "client_id"
            },
            "settings": [
                {
                    "key": "client_id",
                    "title": "Client ID",
                    "type": "text",
                    "required": true
                }
            ]
        });
        std::fs::write(dir.join("plugin.json"), manifest.to_string()).expect("write manifest");
        dir
    }

    fn wait_oauth_state(
        core: &crate::core::Core,
        plugin_id: &str,
        want: OAuthState,
    ) -> AuthorizationProgress {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        loop {
            let p = core.plugin_oauth_get(plugin_id).expect("oauth_get");
            if p.state == want {
                return p;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "timed out waiting for {want:?}, got {p:?}"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    fn grant_count(data_dir: &std::path::Path) -> usize {
        crate::oauth::grants::load_index(data_dir)
            .index
            .grants
            .len()
    }

    #[test]
    fn oauth_wiring_needs_setup_cap_token_mask_and_remove_cleanup() {
        use super::super::test_support::{Call, FakeHost, deps};
        use super::super::wiring::DiskManifests;
        use crate::abi::PluginState;
        use crate::clock::CoreClock;
        use crate::core::Core;
        use crate::oauth::testing::{FakeAuthBehavior, FakeAuthServer, FakeBrowser};
        use crate::test_support::events::channel_sink;
        use crate::test_support::start::{T0, config};
        use flash_plugin_protocol::capability::{CapId, CapMethod, ChannelKind};
        use flash_testkit::Scratch;

        let data = Scratch::new("ext-oauth", "data");
        let plugins = Scratch::new("ext-oauth", "plugins");
        let plugin_dir = write_oauth_plugin(plugins.path(), "acme/spotify", true);
        let server = FakeAuthServer::start(FakeAuthBehavior {
            access_token: "canary_ext_access_tok".to_owned(),
            ..FakeAuthBehavior::default()
        });

        let fake_host = Arc::new(FakeHost::default());
        let (sink, _rx) = channel_sink();
        let clock = Arc::new(CoreClock::fixed(T0));
        let mut cfg = config(data.path(), Some(sink), &clock);
        cfg.plugin_oauth = true;
        cfg.host_services = Some(Arc::new(MemoryHostServices::default()));

        let core =
            Core::with_external(cfg, deps(&fake_host, Arc::new(DiskManifests))).expect("core");
        core.test_set_oauth_source(&server.base_url());
        core.plugin_install(plugin_dir.to_str().unwrap())
            .expect("install");

        let ext = core.test_external().expect("ext");
        assert_eq!(
            ext.view().by_id("acme/spotify").expect("entry").detail,
            "Needs setup: Client ID"
        );

        core.plugin_setting_set("acme/spotify", "client_id", "\"cid_ext_1\"")
            .expect("set cid");
        let view = ext.view();
        let entry = view.by_id("acme/spotify").expect("entry");
        assert_eq!(entry.state, PluginState::NeedsSetup);
        assert_eq!(entry.detail, "Needs sign-in: Spotify");

        core.plugin_oauth_sign_in("acme/spotify").expect("sign_in");
        let in_browser = wait_oauth_state(&core, "acme/spotify", OAuthState::InBrowser);
        assert_eq!(FakeBrowser::follow(&in_browser.open_url), 200);
        wait_oauth_state(&core, "acme/spotify", OAuthState::SignedIn);
        let ready_deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while ext.view().by_id("acme/spotify").expect("entry").state != PluginState::Ready
            && std::time::Instant::now() < ready_deadline
        {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(
            ext.view().by_id("acme/spotify").expect("entry").state,
            PluginState::Ready
        );

        let (tx, rx) = std::sync::mpsc::channel();
        fake_host.capabilities().handle(
            "acme/spotify",
            ChannelKind::Local,
            CapId::parse("c1").expect("cap id"),
            CapMethod::AuthToken,
            Some("{}".to_owned()),
            Box::new(move |resp| {
                let _ = tx.send(resp);
            }),
        );
        let resp = rx
            .recv_timeout(std::time::Duration::from_secs(3))
            .expect("cap response");
        assert_eq!(
            resp.result.expect("auth.token ok")["accessToken"],
            "canary_ext_access_tok"
        );
        assert!(fake_host.calls().iter().any(|c| {
            matches!(c, Call::MaskLogToken(id, tok) if id == "acme/spotify" && tok == "canary_ext_access_tok")
        }));

        ext.set_store_revoked(["acme/spotify".to_owned()].into_iter().collect());
        assert_eq!(grant_count(data.path()), 0);

        ext.set_store_revoked(std::collections::BTreeSet::new());
        core.plugin_oauth_sign_in("acme/spotify")
            .expect("sign_in 2");
        let in_browser2 = wait_oauth_state(&core, "acme/spotify", OAuthState::InBrowser);
        assert_eq!(FakeBrowser::follow(&in_browser2.open_url), 200);
        wait_oauth_state(&core, "acme/spotify", OAuthState::SignedIn);
        assert_eq!(grant_count(data.path()), 1);

        core.plugin_remove("acme/spotify").expect("remove");
        assert_eq!(grant_count(data.path()), 0);
        drop(core);
    }

    struct OAuthCacheHarness {
        core: crate::core::Core,
        fake_host: Arc<super::super::test_support::FakeHost>,
        cache_dir: std::path::PathBuf,
        images_dir: std::path::PathBuf,
        _server: crate::oauth::testing::FakeAuthServer,
        _data: flash_testkit::Scratch,
        _plugins: flash_testkit::Scratch,
    }

    impl OAuthCacheHarness {
        fn start(behavior: crate::oauth::testing::FakeAuthBehavior) -> Self {
            use super::super::test_support::{FakeHost, deps};
            use super::super::wiring::DiskManifests;
            use crate::clock::CoreClock;
            use crate::core::Core;
            use crate::oauth::testing::{FakeAuthServer, FakeBrowser};
            use crate::test_support::events::channel_sink;
            use crate::test_support::start::{T0, config};
            use flash_testkit::Scratch;

            let data = Scratch::new("ext-oauth-cache", "data");
            let plugins = Scratch::new("ext-oauth-cache", "plugins");
            let plugin_dir = write_oauth_plugin(plugins.path(), "acme/spotify", true);
            let server = FakeAuthServer::start(behavior);
            let fake_host = Arc::new(FakeHost::default());
            let (sink, _rx) = channel_sink();
            let clock = Arc::new(CoreClock::fixed(T0));
            let mut cfg = config(data.path(), Some(sink), &clock);
            cfg.plugin_oauth = true;
            cfg.host_services = Some(Arc::new(MemoryHostServices::default()));

            let core =
                Core::with_external(cfg, deps(&fake_host, Arc::new(DiskManifests))).expect("core");
            core.test_set_oauth_source(&server.base_url());
            core.plugin_install(plugin_dir.to_str().unwrap())
                .expect("install");
            core.plugin_setting_set("acme/spotify", "client_id", "\"cid_ext_1\"")
                .expect("set cid");
            core.plugin_oauth_sign_in("acme/spotify").expect("sign_in");
            let in_browser = wait_oauth_state(&core, "acme/spotify", OAuthState::InBrowser);
            assert_eq!(FakeBrowser::follow(&in_browser.open_url), 200);
            wait_oauth_state(&core, "acme/spotify", OAuthState::SignedIn);

            let state_dir = super::super::service::state_root(data.path())
                .join(super::super::service::data_folder_name("acme/spotify"));
            let cache_dir = state_dir.join("cache");
            let images_dir = state_dir.join("images");
            std::fs::create_dir_all(&images_dir).expect("mkdir images");
            std::fs::write(images_dir.join("cover.bin"), b"not-a-real-cover").expect("write cover");

            let h = Self {
                core,
                fake_host,
                cache_dir,
                images_dir,
                _server: server,
                _data: data,
                _plugins: plugins,
            };
            h.seed_cache("k1", "v1");
            assert!(h.cache_dir.exists(), "cache dir created");
            assert!(h.images_dir.exists(), "images dir created");
            assert_eq!(h.read_cache("k1").as_deref(), Some("v1"));
            h
        }

        fn call_cap(
            &self,
            method: flash_plugin_protocol::capability::CapMethod,
            params: &str,
        ) -> flash_plugin_protocol::capability::CapResponse {
            use flash_plugin_protocol::capability::{CapId, ChannelKind};
            let (tx, rx) = std::sync::mpsc::channel();
            self.fake_host.capabilities().handle(
                "acme/spotify",
                ChannelKind::Local,
                CapId::parse("c1").expect("cap id"),
                method,
                Some(params.to_owned()),
                Box::new(move |resp| {
                    let _ = tx.send(resp);
                }),
            );
            rx.recv_timeout(std::time::Duration::from_secs(3))
                .expect("cap response")
        }

        fn seed_cache(&self, key: &str, value: &str) {
            let params = serde_json::json!({ "key": key, "value": value }).to_string();
            let resp = self.call_cap(
                flash_plugin_protocol::capability::CapMethod::CacheSet,
                &params,
            );
            assert!(resp.error.is_none(), "cache.set failed: {:?}", resp.error);
        }

        fn read_cache(&self, key: &str) -> Option<String> {
            let params = serde_json::json!({ "key": key }).to_string();
            let resp = self.call_cap(
                flash_plugin_protocol::capability::CapMethod::CacheGet,
                &params,
            );
            resp.result
                .and_then(|v| v.get("value").and_then(|s| s.as_str().map(str::to_owned)))
        }
    }

    #[test]
    fn sign_out_empties_cache_and_images() {
        let h = OAuthCacheHarness::start(crate::oauth::testing::FakeAuthBehavior::default());
        h.core
            .plugin_oauth_sign_out("acme/spotify")
            .expect("sign_out");
        wait_oauth_state(&h.core, "acme/spotify", OAuthState::SignedOut);
        assert!(!h.cache_dir.exists(), "sign out clears cache dir");
        assert!(!h.images_dir.exists(), "sign out clears images dir");
        assert_eq!(h.read_cache("k1"), None);
    }

    #[test]
    fn expired_grant_keeps_the_caches() {
        use crate::oauth::OAuthReason;
        let h = OAuthCacheHarness::start(crate::oauth::testing::FakeAuthBehavior {
            refresh_error: Some("invalid_grant".to_owned()),
            ..crate::oauth::testing::FakeAuthBehavior::default()
        });
        let resp = h.call_cap(
            flash_plugin_protocol::capability::CapMethod::AuthToken,
            r#"{"refresh":true}"#,
        );
        assert!(resp.error.is_some(), "expired refresh returns error");
        let prog = wait_oauth_state(&h.core, "acme/spotify", OAuthState::SignedOut);
        assert_eq!(prog.reason, OAuthReason::Expired);
        assert!(h.cache_dir.exists(), "expired grant keeps cache dir");
        assert!(h.images_dir.exists(), "expired grant keeps images dir");
        assert_eq!(h.read_cache("k1").as_deref(), Some("v1"));
    }

    #[test]
    fn turning_off_keeps_the_caches() {
        let h = OAuthCacheHarness::start(crate::oauth::testing::FakeAuthBehavior::default());
        h.core
            .plugin_set_enabled("acme/spotify", false)
            .expect("disable");
        assert!(h.cache_dir.exists(), "turning off keeps cache dir");
        assert!(h.images_dir.exists(), "turning off keeps images dir");
        h.core
            .plugin_set_enabled("acme/spotify", true)
            .expect("re-enable");
        assert_eq!(h.read_cache("k1").as_deref(), Some("v1"));
    }

    #[test]
    fn store_withdrawal_empties_the_caches() {
        let h = OAuthCacheHarness::start(crate::oauth::testing::FakeAuthBehavior::default());
        let ext = h.core.test_external().expect("ext");
        ext.set_store_revoked(["acme/spotify".to_owned()].into_iter().collect());
        assert!(!h.cache_dir.exists(), "store withdrawal clears cache dir");
        assert!(!h.images_dir.exists(), "store withdrawal clears images dir");
    }
}
