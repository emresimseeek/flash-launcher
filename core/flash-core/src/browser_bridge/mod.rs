//! Signed loopback browser bridge service for the Flash Browser Extension.
//!
//! Coordinates:
//! - Loopback TCP NDJSON server (`127.0.0.1:0`, `<data_dir>/browser/bridge.json`)
//! - Browser detection & Native Messaging manifest installation (`app.flashlauncher.browser`)
//! - RAM-only active tab cache (privacy-filtered, <=16 KiB Markdown, never logged)
//! - Flash Focus website blocking rule compilation & push (`set_focus_rules`)
//! - Quicklink `prefer_existing_tab` (`focus_or_open_tab`) and `@browser` / `{browser-tab}` RPCs

pub mod focus_rules;
pub mod installer;
pub mod privacy;
mod server;
#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::clock::CoreClock;
use crate::error::Error;
use crate::focus::state::FocusSession;
use crate::search::Shared;
use crate::settings::{SettingsSnapshot, Table, Value};
use crate::sync::lock;

use self::focus_rules::FocusRulesPayload;
use self::installer::{
    DetectedBrowser, InstallOptions, NATIVE_HOST_ID, detect_browsers, has_installed_launcher,
    install_host, uninstall_host,
};
use self::privacy::{
    MAX_TAB_MARKDOWN_BYTES, MAX_TAB_TITLE_BYTES, MAX_TAB_URL_BYTES, blocked_reason_for_url,
    sanitize_markdown, truncate_utf8_bytes,
};
use self::server::{BridgeHub, BridgeServer};

const RPC_TIMEOUT: Duration = Duration::from_millis(2500);

/// Allowed values for `[browser].prefer_existing_tab_match`.
pub const ALLOWED_TAB_MATCH_MODES: &[&str] = &["exact", "origin_path", "host"];

/// Live `[browser]` settings snapshot.
#[expect(
    clippy::struct_excessive_bools,
    reason = "mirrors independent boolean toggles in [browser] config.toml"
)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserBridgeSettings {
    /// Master switch for the Flash Browser Extension bridge.
    pub enabled: bool,
    /// Allow on-demand sanitized Markdown extraction for `@browser` and `{browser-tab:markdown}`.
    pub allow_page_content: bool,
    /// Allow reading URL/title/content from incognito/private tabs (default: false).
    pub allow_incognito_context: bool,
    /// Automatically push active Flash Focus URL lists to connected browser extensions.
    pub focus_website_blocking: bool,
    /// Matching granularity for `focus_or_open_tab`: `"exact"`, `"origin_path"`, or `"host"`.
    pub prefer_existing_tab_match: String,
    /// Extra user-defined domains excluded from tab context & page extraction.
    pub sensitive_domains: Vec<String>,
}

impl Default for BrowserBridgeSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            allow_page_content: true,
            allow_incognito_context: false,
            focus_website_blocking: true,
            prefer_existing_tab_match: "origin_path".to_owned(),
            sensitive_domains: Vec::new(),
        }
    }
}

impl BrowserBridgeSettings {
    /// Extracts `[browser]` settings from a live [`SettingsSnapshot`].
    #[must_use]
    pub fn from_snapshot(snap: &SettingsSnapshot) -> Self {
        snap.section("browser").map_or_default(Self::from_table)
    }

    /// Extracts `[browser]` settings from a `[browser]` table.
    #[must_use]
    pub fn from_table(table: &Table) -> Self {
        let mut out = Self::default();
        if let Some(v) = table.get("enabled").and_then(Value::as_bool) {
            out.enabled = v;
        }
        if let Some(v) = table.get("allow_page_content").and_then(Value::as_bool) {
            out.allow_page_content = v;
        }
        if let Some(v) = table
            .get("allow_incognito_context")
            .and_then(Value::as_bool)
        {
            out.allow_incognito_context = v;
        }
        if let Some(v) = table.get("focus_website_blocking").and_then(Value::as_bool) {
            out.focus_website_blocking = v;
        }
        if let Some(v) = table
            .get("prefer_existing_tab_match")
            .and_then(Value::as_str)
            && ALLOWED_TAB_MATCH_MODES.contains(&v)
        {
            v.clone_into(&mut out.prefer_existing_tab_match);
        }
        if let Some(list) = table.get("sensitive_domains").and_then(Value::as_array) {
            out.sensitive_domains = list
                .iter()
                .filter_map(Value::as_str)
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .collect();
        }
        out
    }
}

/// RAM-only active browser tab snapshot (never persisted, never logged).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveTabSnapshot {
    /// Browser identifier (`chrome`, `arc`, `firefox`, ...).
    pub browser: String,
    /// Active tab URL (HTTP/HTTPS only; sensitive domains excluded).
    pub url: String,
    /// Active tab page title.
    pub title: String,
    /// Optional bounded sanitized Markdown (<= 16 KiB).
    pub markdown: Option<String>,
    /// Optional browser-specific tab ID.
    pub tab_id: Option<i64>,
    /// Optional browser-specific window ID.
    pub window_id: Option<i64>,
    /// Whether the tab is incognito/private.
    pub incognito: bool,
    /// Timestamp on core clock in Unix ms.
    pub updated_at_ms: i64,
}

/// Summary of one connected browser extension session (redacted: no URLs/tokens).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectedBrowserInfo {
    /// Monotonic connection id.
    pub id: u64,
    /// Browser identifier (`chrome`, `arc`, `firefox`, ...).
    pub browser: String,
    /// Extension version string.
    pub version: String,
    /// Connection timestamp in Unix ms.
    pub connected_at_ms: i64,
}

/// Redacted JSON state payload returned by `flash_browser_state_json`.
/// Never contains authentication tokens, tab URLs, titles, or page content.
#[expect(
    clippy::struct_excessive_bools,
    reason = "mirrors independent UI flags in BrowserBridgeStatePayload JSON contract"
)]
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserBridgeStatePayload {
    /// Value of `[browser].enabled`.
    pub enabled: bool,
    /// True while the loopback TCP bridge listener is active.
    pub running: bool,
    /// Bound ephemeral loopback port (`0` when stopped).
    pub port: u16,
    /// Native Messaging host ID (`"app.flashlauncher.browser"`).
    pub host_id: String,
    /// Currently connected browser extension sessions.
    pub connected_browsers: Vec<ConnectedBrowserInfo>,
    /// Count of connected browser extension sessions.
    pub connected_count: usize,
    /// Browser IDs with an installed Native Messaging host manifest.
    pub installed_browsers: Vec<String>,
    /// Full browser detection & install status list.
    pub detected_browsers: Vec<DetectedBrowser>,
    /// Value of `[browser].focus_website_blocking`.
    pub focus_blocking_enabled: bool,
    /// True when compiled Focus website blocking rules are currently active.
    pub focus_rules_active: bool,
    /// Active Focus mode (`"block"` or `"allow"`).
    pub focus_mode: String,
    /// Number of compiled Focus domains (never exposes the domain list here).
    pub focus_domain_count: usize,
    /// Value of `[browser].allow_page_content`.
    pub allow_page_content: bool,
    /// Value of `[browser].allow_incognito_context`.
    pub allow_incognito_context: bool,
    /// Value of `[browser].prefer_existing_tab_match`.
    pub prefer_existing_tab_match: String,
    /// User-configured sensitive domains excluded from context.
    pub sensitive_domains: Vec<String>,
}

/// Open browser tab item returned by `list_tabs`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BridgeTabInfo {
    /// Browser identifier.
    pub browser: String,
    /// Browser-specific tab id.
    pub id: i64,
    /// Browser-specific window id.
    pub window_id: i64,
    /// Tab URL.
    pub url: String,
    /// Tab title.
    pub title: String,
    /// True if active in its window.
    pub active: bool,
}

/// Outcome of `focus_or_open_tab`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FocusOrOpenResult {
    /// True if a connected browser extension handled the request (focused or opened).
    pub handled: bool,
    /// `"focused"`, `"opened"`, or `"unavailable"`.
    pub action: String,
    /// Browser that handled the request (if any).
    pub browser: Option<String>,
    /// Tab id (if reported by extension).
    pub tab_id: Option<i64>,
    /// Window id (if reported by extension).
    pub window_id: Option<i64>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum BrowserCommand {
    State,
    DetectBrowsers,
    InstallHost {
        #[serde(default)]
        browsers: Vec<String>,
        #[serde(default, alias = "extensionId")]
        extension_id: Option<String>,
        #[serde(default, alias = "extensionIds")]
        extension_ids: Vec<String>,
        #[serde(default, alias = "flashBinPath")]
        flash_bin_path: Option<String>,
    },
    UninstallHost {
        #[serde(default)]
        browsers: Vec<String>,
    },
    StartBridge,
    StopBridge,
    FocusOrOpenTab {
        url: String,
        #[serde(default, alias = "matchMode")]
        match_mode: Option<String>,
    },
    FocusTab {
        #[serde(default)]
        browser: Option<String>,
        #[serde(alias = "tabId")]
        tab_id: i64,
        #[serde(default, alias = "windowId")]
        window_id: Option<i64>,
    },
    ActiveTab {
        #[serde(default, alias = "includeMarkdown")]
        include_markdown: bool,
    },
    ListTabs,
    PushFocusRules,
}

/// Core service managing the signed loopback Browser Extension bridge.
pub struct BrowserBridgeService {
    data_dir: PathBuf,
    home_dir: Option<PathBuf>,
    box_helper: Option<PathBuf>,
    register_windows_registry: bool,
    hub: Arc<BridgeHub>,
    server: Mutex<Option<BridgeServer>>,
    last_focus_session: Mutex<Option<FocusSession>>,
}

impl BrowserBridgeService {
    /// Creates an idle service. No threads or sockets start until `attach` (if manifest installed
    /// and enabled) or `start_bridge`.
    #[must_use]
    pub fn new(
        data_dir: PathBuf,
        home_dir: Option<PathBuf>,
        box_helper: Option<PathBuf>,
        clock: Arc<CoreClock>,
    ) -> Self {
        Self {
            data_dir,
            home_dir,
            box_helper,
            register_windows_registry: cfg!(windows),
            hub: Arc::new(BridgeHub::new(clock)),
            server: Mutex::new(None),
            last_focus_session: Mutex::new(None),
        }
    }

    #[cfg(test)]
    pub(crate) fn set_register_windows_registry(&mut self, enable: bool) {
        self.register_windows_registry = enable;
    }

    /// Attaches event notification & initial `[browser]` settings. Starts the loopback listener
    /// only when `[browser].enabled == true` AND the host launcher was already installed in `data_dir`.
    pub(crate) fn attach(&self, shared: Arc<Shared>, settings: BrowserBridgeSettings) {
        *lock(&self.hub.shared) = Some(shared);
        let should_autostart = settings.enabled && has_installed_launcher(&self.data_dir);
        *lock(&self.hub.settings) = settings;
        if should_autostart {
            let _ = self.start_bridge_inner();
        }
    }

    /// Registers an observer invoked whenever the RAM-only open browser tabs cache changes.
    pub(crate) fn set_tabs_observer(
        &self,
        observer: Arc<dyn Fn(Vec<BridgeTabInfo>) + Send + Sync>,
    ) {
        *lock(&self.hub.tabs_observer) = Some(observer);
        if !self.hub.cached_tabs().is_empty() {
            self.hub.publish_cached_tabs();
        }
    }

    /// Returns the current RAM-only snapshot of cached non-incognito browser tabs.
    #[must_use]
    pub fn cached_tabs(&self) -> Vec<BridgeTabInfo> {
        self.hub.cached_tabs()
    }

    /// Applies updated `[browser]` settings from `config.toml`.
    pub fn on_settings_changed(&self, snap: &SettingsSnapshot) {
        let next = BrowserBridgeSettings::from_snapshot(snap);
        let prev = {
            let mut guard = lock(&self.hub.settings);
            let old = guard.clone();
            *guard = next.clone();
            old
        };
        if !next.enabled {
            self.stop_bridge_inner();
            *lock(&self.hub.active_tab) = None;
            self.hub.clear_cached_tabs();
        } else if !prev.enabled && has_installed_launcher(&self.data_dir) {
            let _ = self.start_bridge_inner();
        }
        if !next.allow_incognito_context {
            let mut tab = lock(&self.hub.active_tab);
            if tab.as_ref().is_some_and(|t| t.incognito) {
                *tab = None;
            }
        }
        if !next.allow_page_content
            && let Some(tab) = lock(&self.hub.active_tab).as_mut()
        {
            tab.markdown = None;
        }
        self.hub.notify_changed();
    }

    /// Keeps Focus browser blocking rules permanently inactive (legacy Focus feature removed).
    pub fn sync_focus_session(&self, _session: Option<&FocusSession>) {
        *lock(&self.last_focus_session) = None;
        let inactive = FocusRulesPayload::inactive();
        let changed = {
            let mut slot = lock(&self.hub.focus_rules);
            let diff = *slot != inactive;
            *slot = inactive.clone();
            diff
        };
        self.hub.broadcast_focus_rules(&inactive);
        if changed {
            self.hub.notify_changed();
        }
    }

    /// Stops the loopback TCP listener and deletes `<data_dir>/browser/bridge.json`.
    pub fn shutdown(&self) {
        self.stop_bridge_inner();
        *lock(&self.hub.active_tab) = None;
        self.hub.clear_cached_tabs();
        *lock(&self.hub.tabs_observer) = None;
        *lock(&self.hub.shared) = None;
    }

    fn effective_home_dir(&self) -> Option<PathBuf> {
        self.home_dir.clone().or_else(|| {
            std::env::var_os("HOME")
                .or_else(|| std::env::var_os("USERPROFILE"))
                .map(PathBuf::from)
        })
    }

    fn start_bridge_inner(&self) -> Result<u16, Error> {
        let mut guard = lock(&self.server);
        if let Some(existing) = guard.as_ref() {
            return Ok(existing.port);
        }
        let started = BridgeServer::start(&self.data_dir, Arc::clone(&self.hub)).map_err(|_| {
            Error::InvalidArgument {
                what: "browser bridge start",
            }
        })?;
        let port = started.port;
        *guard = Some(started);
        drop(guard);
        self.hub.notify_changed();
        Ok(port)
    }

    fn stop_bridge_inner(&self) {
        let existing = lock(&self.server).take();
        if let Some(mut srv) = existing {
            srv.stop();
            self.hub.notify_changed();
        }
    }

    /// Returns the active browser tab, optionally requesting on-demand Markdown extraction from
    /// the connected extension (bounded <=16 KiB, privacy-filtered, never logged).
    #[must_use]
    pub fn active_tab(&self, include_markdown: bool) -> Option<ActiveTabSnapshot> {
        let settings = lock(&self.hub.settings).clone();
        if !settings.enabled {
            return None;
        }
        let want_md = include_markdown && settings.allow_page_content;
        let rpc = serde_json::json!({
            "type": "get_active_tab",
            "includeMarkdown": want_md,
            "allowIncognito": settings.allow_incognito_context,
            "sensitiveDomains": settings.sensitive_domains,
        });
        if let Some((browser, reply)) = self.hub.send_rpc(rpc, RPC_TIMEOUT)
            && reply.get("ok").and_then(serde_json::Value::as_bool) == Some(true)
            && let Some(result) = reply.get("result")
        {
            let incognito = result
                .get("incognito")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false);
            if incognito && !settings.allow_incognito_context {
                return None;
            }
            let url = result
                .get("url")
                .and_then(serde_json::Value::as_str)
                .map_or_else(String::new, |s| {
                    truncate_utf8_bytes(s.trim(), MAX_TAB_URL_BYTES)
                });
            if url.is_empty() || blocked_reason_for_url(&url, &settings.sensitive_domains).is_some()
            {
                return None;
            }
            let title = result
                .get("title")
                .and_then(serde_json::Value::as_str)
                .map_or_else(String::new, |s| {
                    truncate_utf8_bytes(s.trim(), MAX_TAB_TITLE_BYTES)
                });
            let markdown = if want_md {
                result
                    .get("markdown")
                    .and_then(serde_json::Value::as_str)
                    .map(sanitize_markdown)
                    .filter(|s| !s.is_empty())
                    .map(|s| truncate_utf8_bytes(&s, MAX_TAB_MARKDOWN_BYTES))
            } else {
                None
            };
            let snap = ActiveTabSnapshot {
                browser,
                url,
                title,
                markdown,
                tab_id: result
                    .get("tabId")
                    .or_else(|| result.get("tab_id"))
                    .and_then(serde_json::Value::as_i64),
                window_id: result
                    .get("windowId")
                    .or_else(|| result.get("window_id"))
                    .and_then(serde_json::Value::as_i64),
                incognito,
                updated_at_ms: self.hub.clock.now_ms(),
            };
            *lock(&self.hub.active_tab) = Some(snap.clone());
            return Some(snap);
        }

        // Fall back to RAM-only active tab cache if extension RPC wasn't reachable.
        let cached = lock(&self.hub.active_tab).clone()?;
        if cached.incognito && !settings.allow_incognito_context {
            return None;
        }
        if blocked_reason_for_url(&cached.url, &settings.sensitive_domains).is_some() {
            return None;
        }
        Some(ActiveTabSnapshot {
            markdown: if want_md { cached.markdown } else { None },
            ..cached
        })
    }

    /// Asks the connected browser extension to focus an existing matching tab or open `url`.
    #[must_use]
    pub fn focus_or_open_tab(&self, url: &str, match_mode: Option<&str>) -> FocusOrOpenResult {
        let settings = lock(&self.hub.settings).clone();
        if !settings.enabled {
            return FocusOrOpenResult {
                handled: false,
                action: "unavailable".to_owned(),
                browser: None,
                tab_id: None,
                window_id: None,
            };
        }
        let mode = match_mode
            .filter(|m| ALLOWED_TAB_MATCH_MODES.contains(m))
            .unwrap_or(settings.prefer_existing_tab_match.as_str());
        let rpc = serde_json::json!({
            "type": "focus_or_open_tab",
            "url": url,
            "matchMode": mode,
        });
        if let Some((browser, reply)) = self.hub.send_rpc(rpc, RPC_TIMEOUT)
            && reply.get("ok").and_then(serde_json::Value::as_bool) == Some(true)
            && let Some(result) = reply.get("result")
        {
            let action = result
                .get("action")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("opened")
                .to_owned();
            return FocusOrOpenResult {
                handled: true,
                action,
                browser: Some(browser),
                tab_id: result
                    .get("tabId")
                    .or_else(|| result.get("tab_id"))
                    .and_then(serde_json::Value::as_i64),
                window_id: result
                    .get("windowId")
                    .or_else(|| result.get("window_id"))
                    .and_then(serde_json::Value::as_i64),
            };
        }
        FocusOrOpenResult {
            handled: false,
            action: "unavailable".to_owned(),
            browser: None,
            tab_id: None,
            window_id: None,
        }
    }

    /// Asks the connected browser extension to activate an exact `(tab_id, window_id)` tab.
    #[must_use]
    pub fn focus_tab(
        &self,
        browser: Option<&str>,
        tab_id: i64,
        window_id: Option<i64>,
    ) -> FocusOrOpenResult {
        let settings = lock(&self.hub.settings).clone();
        if !settings.enabled {
            return FocusOrOpenResult {
                handled: false,
                action: "unavailable".to_owned(),
                browser: None,
                tab_id: None,
                window_id: None,
            };
        }
        let rpc = serde_json::json!({
            "type": "focus_tab",
            "tabId": tab_id,
            "windowId": window_id,
        });
        if let Some((handled_browser, reply)) =
            self.hub.send_rpc_for_browser(browser, rpc, RPC_TIMEOUT)
            && reply.get("ok").and_then(serde_json::Value::as_bool) == Some(true)
            && let Some(result) = reply.get("result")
        {
            return FocusOrOpenResult {
                handled: true,
                action: result
                    .get("action")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("focused")
                    .to_owned(),
                browser: Some(handled_browser),
                tab_id: result
                    .get("tabId")
                    .or_else(|| result.get("tab_id"))
                    .and_then(serde_json::Value::as_i64)
                    .or(Some(tab_id)),
                window_id: result
                    .get("windowId")
                    .or_else(|| result.get("window_id"))
                    .and_then(serde_json::Value::as_i64)
                    .or(window_id),
            };
        }
        FocusOrOpenResult {
            handled: false,
            action: "unavailable".to_owned(),
            browser: None,
            tab_id: None,
            window_id: None,
        }
    }

    /// Lists open non-incognito (unless allowed) tabs from all connected browser extensions.
    #[must_use]
    pub fn list_tabs(&self) -> Vec<BridgeTabInfo> {
        let settings = lock(&self.hub.settings).clone();
        if !settings.enabled {
            return Vec::new();
        }
        let rpc = serde_json::json!({
            "type": "list_tabs",
            "allowIncognito": settings.allow_incognito_context,
        });
        let replies = self.hub.send_rpc_all(&rpc, RPC_TIMEOUT);
        let mut out = Vec::new();
        for (browser, reply) in replies {
            if reply.get("ok").and_then(serde_json::Value::as_bool) != Some(true) {
                continue;
            }
            let Some(tabs) = reply
                .get("result")
                .and_then(|r| r.get("tabs"))
                .and_then(serde_json::Value::as_array)
            else {
                continue;
            };
            for tab in tabs {
                let url = tab
                    .get("url")
                    .and_then(serde_json::Value::as_str)
                    .map_or_else(String::new, |s| {
                        truncate_utf8_bytes(s.trim(), MAX_TAB_URL_BYTES)
                    });
                if url.is_empty()
                    || blocked_reason_for_url(&url, &settings.sensitive_domains).is_some()
                {
                    continue;
                }
                let title = tab
                    .get("title")
                    .and_then(serde_json::Value::as_str)
                    .map_or_else(String::new, |s| {
                        truncate_utf8_bytes(s.trim(), MAX_TAB_TITLE_BYTES)
                    });
                out.push(BridgeTabInfo {
                    browser: browser.clone(),
                    id: tab
                        .get("id")
                        .and_then(serde_json::Value::as_i64)
                        .unwrap_or(0),
                    window_id: tab
                        .get("windowId")
                        .or_else(|| tab.get("window_id"))
                        .and_then(serde_json::Value::as_i64)
                        .unwrap_or(0),
                    url,
                    title,
                    active: tab
                        .get("active")
                        .and_then(serde_json::Value::as_bool)
                        .unwrap_or(false),
                });
            }
        }
        if !settings.allow_incognito_context {
            self.hub.replace_cached_tabs_from_list(out.clone());
        }
        out
    }

    /// Builds the redacted state payload.
    #[must_use]
    pub fn state_payload(&self) -> BrowserBridgeStatePayload {
        let settings = lock(&self.hub.settings).clone();
        let (running, port) = lock(&self.server)
            .as_ref()
            .map_or((false, 0), |s| (true, s.port));
        let connected_browsers = self.hub.connected_info();
        let connected_count = connected_browsers.len();
        let home = self.effective_home_dir();
        let detected_browsers = detect_browsers(&self.data_dir, home.as_deref());
        let installed_browsers: Vec<String> = detected_browsers
            .iter()
            .filter(|b| b.installed)
            .map(|b| b.id.clone())
            .collect();
        let focus_rules = lock(&self.hub.focus_rules).clone();

        BrowserBridgeStatePayload {
            enabled: settings.enabled,
            running,
            port,
            host_id: NATIVE_HOST_ID.to_owned(),
            connected_browsers,
            connected_count,
            installed_browsers,
            detected_browsers,
            focus_blocking_enabled: settings.focus_website_blocking,
            focus_rules_active: focus_rules.active,
            focus_mode: focus_rules.mode,
            focus_domain_count: focus_rules.domains.len(),
            allow_page_content: settings.allow_page_content,
            allow_incognito_context: settings.allow_incognito_context,
            prefer_existing_tab_match: settings.prefer_existing_tab_match,
            sensitive_domains: settings.sensitive_domains,
        }
    }

    /// Returns the redacted state serialized as UTF-8 JSON.
    pub fn state_json(&self) -> Result<String, Error> {
        to_json(&self.state_payload())
    }

    /// Executes one JSON-encoded browser bridge command (`{"op": ...}`).
    #[expect(
        clippy::too_many_lines,
        reason = "central BrowserCommand JSON dispatch matching all bridge operations"
    )]
    pub fn handle_command_json(&self, raw: &str) -> Result<String, Error> {
        let cmd: BrowserCommand =
            serde_json::from_str(raw).map_err(|_| Error::InvalidArgument {
                what: "browser command json",
            })?;
        match cmd {
            BrowserCommand::State => self.state_json(),
            BrowserCommand::DetectBrowsers => {
                let home = self.effective_home_dir();
                let browsers = detect_browsers(&self.data_dir, home.as_deref());
                to_json(&serde_json::json!({ "ok": true, "browsers": browsers }))
            }
            BrowserCommand::InstallHost {
                browsers,
                extension_id,
                mut extension_ids,
                flash_bin_path,
            } => {
                if let Some(id) = extension_id
                    && !id.trim().is_empty()
                {
                    extension_ids.push(id);
                }
                let home = self.effective_home_dir();
                let opts = InstallOptions {
                    browsers,
                    chromium_extension_ids: extension_ids,
                    flash_bin_path: flash_bin_path
                        .filter(|s| !s.trim().is_empty())
                        .map(PathBuf::from),
                    register_windows_registry: self.register_windows_registry,
                };
                let report = install_host(
                    &self.data_dir,
                    home.as_deref(),
                    self.box_helper.as_deref(),
                    &opts,
                )
                .map_err(|_| Error::InvalidArgument {
                    what: "browser host install",
                })?;
                if lock(&self.hub.settings).enabled {
                    let _ = self.start_bridge_inner();
                }
                self.hub.notify_changed();
                let state = self.state_payload();
                to_json(&serde_json::json!({
                    "ok": true,
                    "installed": report.installed,
                    "failed": report.failed,
                    "launcherName": report.launcher_name,
                    "state": state,
                }))
            }
            BrowserCommand::UninstallHost { browsers } => {
                let home = self.effective_home_dir();
                let removed = uninstall_host(
                    &self.data_dir,
                    home.as_deref(),
                    &browsers,
                    self.register_windows_registry,
                );
                if !has_installed_launcher(&self.data_dir) {
                    self.stop_bridge_inner();
                }
                self.hub.notify_changed();
                let state = self.state_payload();
                to_json(&serde_json::json!({
                    "ok": true,
                    "removed": removed,
                    "state": state,
                }))
            }
            BrowserCommand::StartBridge => {
                let port = self.start_bridge_inner()?;
                let state = self.state_payload();
                to_json(&serde_json::json!({
                    "ok": true,
                    "running": true,
                    "port": port,
                    "state": state,
                }))
            }
            BrowserCommand::StopBridge => {
                self.stop_bridge_inner();
                let state = self.state_payload();
                to_json(&serde_json::json!({
                    "ok": true,
                    "running": false,
                    "state": state,
                }))
            }
            BrowserCommand::FocusOrOpenTab { url, match_mode } => {
                let trimmed = url.trim();
                if trimmed.is_empty() || trimmed.len() > MAX_TAB_URL_BYTES {
                    return Err(Error::InvalidArgument { what: "url" });
                }
                let result = self.focus_or_open_tab(trimmed, match_mode.as_deref());
                to_json(&serde_json::json!({
                    "ok": true,
                    "handled": result.handled,
                    "action": result.action,
                    "browser": result.browser,
                    "tabId": result.tab_id,
                    "windowId": result.window_id,
                }))
            }
            BrowserCommand::FocusTab {
                browser,
                tab_id,
                window_id,
            } => {
                let result = self.focus_tab(browser.as_deref(), tab_id, window_id);
                to_json(&serde_json::json!({
                    "ok": true,
                    "handled": result.handled,
                    "action": result.action,
                    "browser": result.browser,
                    "tabId": result.tab_id,
                    "windowId": result.window_id,
                }))
            }
            BrowserCommand::ActiveTab { include_markdown } => {
                let snap = self.active_tab(include_markdown);
                match snap {
                    Some(tab) => to_json(&serde_json::json!({
                        "ok": true,
                        "available": true,
                        "browser": tab.browser,
                        "url": tab.url,
                        "title": tab.title,
                        "markdown": tab.markdown,
                        "tabId": tab.tab_id,
                        "windowId": tab.window_id,
                        "incognito": tab.incognito,
                    })),
                    None => to_json(&serde_json::json!({
                        "ok": true,
                        "available": false,
                    })),
                }
            }
            BrowserCommand::ListTabs => {
                let tabs = self.list_tabs();
                to_json(&serde_json::json!({
                    "ok": true,
                    "tabs": tabs,
                }))
            }
            BrowserCommand::PushFocusRules => {
                let session = lock(&self.last_focus_session).clone();
                self.sync_focus_session(session.as_ref());
                let rules: FocusRulesPayload = lock(&self.hub.focus_rules).clone();
                to_json(&serde_json::json!({
                    "ok": true,
                    "active": rules.active,
                    "mode": rules.mode,
                    "domainCount": rules.domains.len(),
                }))
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn set_cached_active_tab_for_test(&self, tab: Option<ActiveTabSnapshot>) {
        *lock(&self.hub.active_tab) = tab;
    }

    #[cfg(test)]
    pub(crate) fn set_cached_tabs_for_test(&self, tabs: Vec<BridgeTabInfo>) {
        self.hub.replace_cached_tabs_from_list(tabs);
    }
}

fn to_json<T: Serialize>(value: &T) -> Result<String, Error> {
    serde_json::to_string(value).map_err(|_| Error::InvalidArgument {
        what: "browser bridge json response",
    })
}
