//! Core-backed plugin system & desktop capability provider (`api >= 1.9`, `permissions.system`).
//!
//! Serves `apps.list`, `files.search`, and `clipboard.history` directly from Core's in-RAM
//! snapshots, and serves live desktop / OS operations through [`PluginHostRpc`] (`Event::PluginHostCall`).
//! Every call enters [`HostGate`] so `Core::shutdown` drains active workers before tearing down
//! memory-mapped views, SQLite readers, or the writer thread.

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use flash_index::qos::with_materialization_off;
use flash_plugin_capabilities::CapError;
use flash_plugin_capabilities::path::{is_link_or_reparse, resolve_no_links, validate_rel_path};
use flash_plugin_capabilities::system::{HandleRecord, SystemCapContext, SystemCapsProvider};
use flash_plugin_host::ProcessHost;
use flash_plugin_protocol::capability::{CapMethod, ChannelKind};
use flash_plugin_protocol::system_caps::{
    AppInfo, AppsListResult, AppsOpenWithParams, AudioListResult, AudioSetParams,
    BrowserBookmarksParams, BrowserBookmarksResult, BrowserTabsResult, ClipItemInfo,
    ClipboardHistoryParams, ClipboardHistoryResult, ClipboardImageResult, FileHandleInfo,
    FileSelectionResult, FilesPickParams, FilesPickResult, FilesSearchParams, FilesSearchResult,
    FilesTrashParams, FrontAppResult, FrontTabResult, NotifySendParams, NowPlayingCommandParams,
    NowPlayingResult, WindowFocusParams, WindowPlaceParams, WindowsListResult,
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::host_gate::HostGate;
use super::host_rpc::{
    HOST_RPC_DEFAULT_TIMEOUT, HOST_RPC_PICKER_TIMEOUT, PluginHostOp, PluginHostRpc,
};
use crate::plugins::apps::AppsPlugin;
use crate::plugins::clipboard::ClipboardPlugin;
use crate::plugins::files::FilesPlugin;

const MAX_HANDLE_FILES: usize = 16;
const MAX_QUERY_BYTES: usize = 256;
const MAX_ID_BYTES: usize = 256;
const MAX_NOTIFY_TITLE_BYTES: usize = 128;
const MAX_NOTIFY_BODY_BYTES: usize = 512;

/// Core plugins attached after `Core::start_threads` completes (two-stage attach).
pub(crate) struct CoreCapsRefs {
    pub(crate) apps: Option<Arc<AppsPlugin>>,
    pub(crate) files: Option<Arc<FilesPlugin>>,
    pub(crate) clipboard: Option<Arc<ClipboardPlugin>>,
    pub(crate) home_dir: Option<PathBuf>,
    pub(crate) data: super::data_caps::DataCapsRefs,
    pub(crate) commands: super::commands_meta::CommandCapsRefs,
}

/// Implements [`SystemCapsProvider`] for `CoreCapabilityServer`.
pub(crate) struct CoreSystemCaps {
    enabled: bool,
    gate: Arc<HostGate>,
    rpc: Arc<PluginHostRpc>,
    host: Arc<dyn ProcessHost>,
    refs: OnceLock<CoreCapsRefs>,
}

impl CoreSystemCaps {
    #[must_use]
    pub(crate) fn new(
        enabled: bool,
        gate: Arc<HostGate>,
        rpc: Arc<PluginHostRpc>,
        host: Arc<dyn ProcessHost>,
    ) -> Self {
        Self {
            enabled,
            gate,
            rpc,
            host,
            refs: OnceLock::new(),
        }
    }

    /// Second-stage attachment called after `Core::start_threads` finishes.
    pub(crate) fn attach_refs(&self, refs: CoreCapsRefs) {
        let _ = self.refs.set(refs);
    }

    fn is_path_blocked(&self, path: &Path) -> bool {
        let Some(refs) = self.refs.get() else {
            return false;
        };
        let Some(files) = &refs.files else {
            return false;
        };
        let path_str = path.to_string_lossy();
        files.shared().blocked.load().covers(&path_str)
    }

    fn home_dir(&self) -> Option<&Path> {
        self.refs.get().and_then(|r| r.home_dir.as_deref())
    }

    fn handle_apps_list(&self) -> Result<Value, CapError> {
        let apps = self
            .refs
            .get()
            .and_then(|r| r.apps.as_ref())
            .map_or_default(|p| {
                p.snapshot_apps()
                    .into_iter()
                    .map(|a| AppInfo {
                        id: a.stable_id,
                        name: a.name,
                        path: a.launch,
                    })
                    .collect()
            });
        serde_json::to_value(AppsListResult { apps })
            .map_err(|_| CapError::internal("failed to encode apps list"))
    }

    fn handle_files_search(&self, params_json: Option<&str>) -> Result<Value, CapError> {
        let params: FilesSearchParams = parse_optional_params(params_json)?;
        if params.query.len() > MAX_QUERY_BYTES {
            return Err(CapError::invalid_params("query exceeds 256 bytes"));
        }
        let limit = usize::try_from(params.limit.unwrap_or(25).clamp(1, 100)).unwrap_or(25);
        let files = self
            .refs
            .get()
            .and_then(|r| r.files.as_ref())
            .map_or_default(|p| p.search_metadata(&params.query, limit));
        serde_json::to_value(FilesSearchResult { files })
            .map_err(|_| CapError::internal("failed to encode files search"))
    }

    fn handle_clipboard_history(
        &self,
        ctx: &SystemCapContext<'_>,
        params_json: Option<&str>,
    ) -> Result<Value, CapError> {
        let params: ClipboardHistoryParams = parse_optional_params(params_json)?;
        if params.query.len() > MAX_QUERY_BYTES {
            return Err(CapError::invalid_params("query exceeds 256 bytes"));
        }
        let limit = usize::try_from(params.limit.unwrap_or(20).clamp(1, 50)).unwrap_or(20);
        let raw_entries = self
            .refs
            .get()
            .and_then(|r| r.clipboard.as_ref())
            .map_or_default(|p| p.snapshot_for_plugin(&params.query, limit));

        let mut items = Vec::with_capacity(raw_entries.len());
        let mut clip_handles = Vec::new();
        for entry in raw_entries {
            let mut image_ref = None;
            if let Some(img_path) = entry.image_path
                && let Some((file, _len)) = self.open_verified_regular_file(&img_path)
            {
                let key = format!("clip:{}", entry.id);
                clip_handles.push((key.clone(), HandleRecord { file, path: None }));
                image_ref = Some(key);
            }
            items.push(ClipItemInfo {
                id: entry.id,
                kind: entry.kind,
                title: entry.title,
                text: entry.text,
                pinned: entry.pinned,
                last_used_ms: entry.last_used_ms,
                image_ref,
            });
        }
        if !clip_handles.is_empty() {
            for (k, rec) in clip_handles {
                ctx.handles.insert(k, rec);
            }
        }
        serde_json::to_value(ClipboardHistoryResult { items })
            .map_err(|_| CapError::internal("failed to encode clipboard history"))
    }

    fn open_verified_regular_file(&self, path: &Path) -> Option<(Arc<File>, u64)> {
        if !path.is_absolute() || self.is_path_blocked(path) {
            return None;
        }
        with_materialization_off(|| {
            let meta = fs::symlink_metadata(path).ok()?;
            if is_link_or_reparse(&meta) || !meta.is_file() {
                return None;
            }
            let file = File::open(path).ok()?;
            let opened_meta = file.metadata().ok()?;
            if !opened_meta.is_file() {
                return None;
            }
            Some((Arc::new(file), opened_meta.len()))
        })
    }

    fn mint_handles(
        &self,
        ctx: &SystemCapContext<'_>,
        prefix: &str,
        paths: &[String],
    ) -> Vec<FileHandleInfo> {
        let mut infos = Vec::new();
        let mut records = Vec::new();
        for raw in paths.iter().take(MAX_HANDLE_FILES) {
            let path = PathBuf::from(raw);
            let Some((file, size_bytes)) = self.open_verified_regular_file(&path) else {
                continue;
            };
            let idx = records.len() + 1;
            let ref_id = format!("{prefix}{idx}");
            let name = path
                .file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            let mime_type = guess_mime_from_ext(&path).map(str::to_owned);
            let exposed_path = (ctx.channel == ChannelKind::Local).then(|| raw.clone());
            records.push((
                ref_id.clone(),
                HandleRecord {
                    file,
                    path: Some(path),
                },
            ));
            infos.push(FileHandleInfo {
                ref_id,
                name,
                size_bytes,
                mime_type,
                path: exposed_path,
            });
        }
        ctx.handles.replace_prefix(prefix, records);
        infos
    }

    fn handle_file_selection(&self, ctx: &SystemCapContext<'_>) -> Result<Value, CapError> {
        let reply = self.rpc.call(
            ctx.plugin_id,
            PluginHostOp::FileSelection,
            "{}".to_owned(),
            HOST_RPC_DEFAULT_TIMEOUT,
        )?;
        let parsed: HostPathsReply =
            serde_json::from_str(&reply).map_err(|_| CapError::internal("invalid host reply"))?;
        let files = self.mint_handles(ctx, "sel:", &parsed.paths);
        serde_json::to_value(FileSelectionResult { files })
            .map_err(|_| CapError::internal("failed to encode file selection"))
    }

    fn handle_files_pick(
        &self,
        ctx: &SystemCapContext<'_>,
        params_json: Option<&str>,
    ) -> Result<Value, CapError> {
        let mut params: FilesPickParams = parse_optional_params(params_json)?;
        if params.prompt.as_ref().is_some_and(|p| p.len() > 128) {
            return Err(CapError::invalid_params("prompt exceeds 128 bytes"));
        }
        if ctx.channel == ChannelKind::Box {
            params.directories = false;
        }
        if params.extensions.len() > 32 {
            return Err(CapError::invalid_params("too many extensions"));
        }
        let payload = serde_json::to_string(&params)
            .map_err(|_| CapError::internal("failed to encode picker params"))?;
        let reply = self.rpc.call(
            ctx.plugin_id,
            PluginHostOp::FilesPick,
            payload,
            HOST_RPC_PICKER_TIMEOUT,
        )?;
        let parsed: HostPickReply =
            serde_json::from_str(&reply).map_err(|_| CapError::internal("invalid host reply"))?;
        let files = if parsed.cancelled {
            Vec::new()
        } else {
            self.mint_handles(ctx, "pick:", &parsed.paths)
        };
        serde_json::to_value(FilesPickResult {
            cancelled: parsed.cancelled,
            files,
        })
        .map_err(|_| CapError::internal("failed to encode pick result"))
    }

    fn handle_clipboard_image(&self, ctx: &SystemCapContext<'_>) -> Result<Value, CapError> {
        let reply = self.rpc.call(
            ctx.plugin_id,
            PluginHostOp::ClipboardImage,
            "{}".to_owned(),
            HOST_RPC_DEFAULT_TIMEOUT,
        )?;
        let parsed: HostClipboardImageReply =
            serde_json::from_str(&reply).map_err(|_| CapError::internal("invalid host reply"))?;
        let Some(raw_path) = parsed.path else {
            ctx.handles.remove("clip:img");
            return serde_json::to_value(ClipboardImageResult { image: None })
                .map_err(|_| CapError::internal("failed to encode clipboard image"));
        };
        let path = PathBuf::from(&raw_path);
        let Some((file, size_bytes)) = self.open_verified_regular_file(&path) else {
            return serde_json::to_value(ClipboardImageResult { image: None })
                .map_err(|_| CapError::internal("failed to encode clipboard image"));
        };
        ctx.handles
            .insert("clip:img".to_owned(), HandleRecord { file, path: None });
        let info = FileHandleInfo {
            ref_id: "clip:img".to_owned(),
            name: "clipboard.png".to_owned(),
            size_bytes,
            mime_type: Some("image/png".to_owned()),
            path: None,
        };
        serde_json::to_value(ClipboardImageResult { image: Some(info) })
            .map_err(|_| CapError::internal("failed to encode clipboard image"))
    }

    fn resolve_handle_or_plugin_file(
        ctx: &SystemCapContext<'_>,
        ref_id: &str,
    ) -> Result<PathBuf, CapError> {
        if ref_id.starts_with("sel:") || ref_id.starts_with("pick:") {
            return ctx
                .handles
                .get_path(ref_id)
                .ok_or_else(|| CapError::not_found("file handle not found"));
        }
        if ref_id.starts_with("att:") || ref_id.starts_with("clip:") {
            return Err(CapError::denied(
                "handle kind not permitted for this operation",
            ));
        }
        let parts = validate_rel_path(ref_id)?;
        resolve_no_links(ctx.data_dir, &parts)
    }

    fn handle_files_trash(
        &self,
        ctx: &SystemCapContext<'_>,
        params_json: Option<&str>,
    ) -> Result<Value, CapError> {
        let params: FilesTrashParams = parse_required_params(params_json)?;
        let path = Self::resolve_handle_or_plugin_file(ctx, &params.ref_id)?;
        if !is_safe_trash_target(&path, self.home_dir()) || self.is_path_blocked(&path) {
            return Err(CapError::denied("path cannot be moved to trash"));
        }
        let is_regular = with_materialization_off(|| {
            fs::symlink_metadata(&path).is_ok_and(|m| !is_link_or_reparse(&m) && m.is_file())
        });
        if !is_regular {
            return Err(CapError::denied("target is not a regular file"));
        }
        let payload = json!({ "path": path.to_string_lossy() }).to_string();
        let _ = self.rpc.call(
            ctx.plugin_id,
            PluginHostOp::FilesTrash,
            payload,
            HOST_RPC_DEFAULT_TIMEOUT,
        )?;
        ctx.handles.remove(&params.ref_id);
        Ok(json!({}))
    }

    fn handle_apps_open_with(
        &self,
        ctx: &SystemCapContext<'_>,
        params_json: Option<&str>,
    ) -> Result<Value, CapError> {
        let params: AppsOpenWithParams = parse_required_params(params_json)?;
        if params.app_id.is_empty() || params.app_id.len() > MAX_ID_BYTES {
            return Err(CapError::invalid_params("invalid appId"));
        }
        let resolved_target = if params.target.starts_with("https://") {
            if params.target.len() > 2048 || params.target.chars().any(char::is_control) {
                return Err(CapError::invalid_params("invalid target url"));
            }
            params.target
        } else {
            let path = Self::resolve_handle_or_plugin_file(ctx, &params.target)?;
            if self.is_path_blocked(&path) {
                return Err(CapError::denied("target path blocked"));
            }
            path.to_string_lossy().into_owned()
        };
        let payload = json!({ "target": resolved_target, "appId": params.app_id }).to_string();
        let _ = self.rpc.call(
            ctx.plugin_id,
            PluginHostOp::AppsOpenWith,
            payload,
            HOST_RPC_DEFAULT_TIMEOUT,
        )?;
        Ok(json!({}))
    }

    fn handle_notify_send(
        &self,
        ctx: &SystemCapContext<'_>,
        params_json: Option<&str>,
    ) -> Result<Value, CapError> {
        let params: NotifySendParams = parse_required_params(params_json)?;
        if params.title.is_empty()
            || params.title.len() > MAX_NOTIFY_TITLE_BYTES
            || params.title.chars().any(char::is_control)
        {
            return Err(CapError::invalid_params("invalid notification title"));
        }
        if params.body.len() > MAX_NOTIFY_BODY_BYTES || params.body.contains('\0') {
            return Err(CapError::invalid_params("invalid notification body"));
        }
        self.rpc.try_charge_notify(ctx.plugin_id)?;
        let payload = serde_json::to_string(&params)
            .map_err(|_| CapError::internal("failed to encode notify params"))?;
        let _ = self.rpc.call(
            ctx.plugin_id,
            PluginHostOp::NotifySend,
            payload,
            HOST_RPC_DEFAULT_TIMEOUT,
        )?;
        Ok(json!({}))
    }

    fn call_rpc_typed<T: serde::de::DeserializeOwned + serde::Serialize>(
        &self,
        plugin_id: &str,
        op: PluginHostOp,
        payload: String,
    ) -> Result<Value, CapError> {
        let reply = self
            .rpc
            .call(plugin_id, op, payload, HOST_RPC_DEFAULT_TIMEOUT)?;
        let parsed: T =
            serde_json::from_str(&reply).map_err(|_| CapError::internal("invalid host reply"))?;
        serde_json::to_value(parsed).map_err(|_| CapError::internal("failed to encode host reply"))
    }
    fn handle_browser_bookmarks(
        &self,
        plugin_id: &str,
        params_json: Option<&str>,
    ) -> Result<Value, CapError> {
        let params: BrowserBookmarksParams = parse_optional_params(params_json)?;
        if params.query.len() > MAX_QUERY_BYTES {
            return Err(CapError::invalid_params("query exceeds 256 bytes"));
        }
        let limit = params.limit.unwrap_or(50).clamp(1, 100);
        let payload = json!({ "query": params.query, "limit": limit }).to_string();
        self.call_rpc_typed::<BrowserBookmarksResult>(
            plugin_id,
            PluginHostOp::BrowserBookmarks,
            payload,
        )
    }

    fn handle_window_place(
        &self,
        plugin_id: &str,
        params_json: Option<&str>,
    ) -> Result<Value, CapError> {
        let params: WindowPlaceParams = parse_required_params(params_json)?;
        if params.id.is_empty()
            || params.id.len() > MAX_ID_BYTES
            || !is_valid_window_placement(&params.placement)
        {
            return Err(CapError::invalid_params("invalid window placement params"));
        }
        let payload = serde_json::to_string(&params)
            .map_err(|_| CapError::internal("failed to encode window params"))?;
        let _ = self.rpc.call(
            plugin_id,
            PluginHostOp::WindowsPlace,
            payload,
            HOST_RPC_DEFAULT_TIMEOUT,
        )?;
        Ok(json!({}))
    }

    fn handle_window_focus(
        &self,
        plugin_id: &str,
        params_json: Option<&str>,
    ) -> Result<Value, CapError> {
        let params: WindowFocusParams = parse_required_params(params_json)?;
        if params.id.is_empty() || params.id.len() > MAX_ID_BYTES {
            return Err(CapError::invalid_params("invalid window id"));
        }
        let payload = serde_json::to_string(&params)
            .map_err(|_| CapError::internal("failed to encode window params"))?;
        let _ = self.rpc.call(
            plugin_id,
            PluginHostOp::WindowsFocus,
            payload,
            HOST_RPC_DEFAULT_TIMEOUT,
        )?;
        Ok(json!({}))
    }

    fn handle_now_playing_command(
        &self,
        plugin_id: &str,
        params_json: Option<&str>,
    ) -> Result<Value, CapError> {
        let params: NowPlayingCommandParams = parse_required_params(params_json)?;
        if !matches!(params.command.as_str(), "playPause" | "next" | "previous") {
            return Err(CapError::invalid_params("invalid media command"));
        }
        let payload = serde_json::to_string(&params)
            .map_err(|_| CapError::internal("failed to encode media command"))?;
        let _ = self.rpc.call(
            plugin_id,
            PluginHostOp::NowPlayingCommand,
            payload,
            HOST_RPC_DEFAULT_TIMEOUT,
        )?;
        Ok(json!({}))
    }

    fn handle_audio_set(
        &self,
        plugin_id: &str,
        params_json: Option<&str>,
    ) -> Result<Value, CapError> {
        let params: AudioSetParams = parse_required_params(params_json)?;
        if params.id.is_empty()
            || params.id.len() > MAX_ID_BYTES
            || !matches!(params.kind.as_str(), "output" | "input")
        {
            return Err(CapError::invalid_params("invalid audio device params"));
        }
        let payload = serde_json::to_string(&params)
            .map_err(|_| CapError::internal("failed to encode audio params"))?;
        let _ = self.rpc.call(
            plugin_id,
            PluginHostOp::AudioSet,
            payload,
            HOST_RPC_DEFAULT_TIMEOUT,
        )?;
        Ok(json!({}))
    }
}

impl SystemCapsProvider for CoreSystemCaps {
    fn call(
        &self,
        ctx: &SystemCapContext<'_>,
        method: CapMethod,
        params_json: Option<&str>,
    ) -> Result<Value, CapError> {
        let Some(_gate_guard) = self.gate.try_enter() else {
            return Err(CapError::denied("core shutting down"));
        };
        if method.requires_interactive() && !self.host.is_interactive(ctx.plugin_id) {
            return Err(CapError::denied("action requires active user interaction"));
        }
        if method.is_command_cap() {
            let Some(refs) = self.refs.get() else {
                return Err(CapError::busy("core command capabilities not attached"));
            };
            return super::commands_meta::call_command_cap(
                &refs.commands,
                &self.host,
                ctx,
                method,
                params_json,
            );
        }
        if !self.enabled {
            return Err(CapError::denied("core system capabilities disabled"));
        }
        if method.required_data_permission().is_some() {
            let Some(refs) = self.refs.get() else {
                return Err(CapError::busy("core data capabilities not attached"));
            };
            return super::data_caps::call_data_cap(
                &refs.data,
                &self.rpc,
                ctx,
                method,
                params_json,
            );
        }

        let pid = ctx.plugin_id;
        match method {
            CapMethod::AppsList => self.handle_apps_list(),
            CapMethod::AppsOpenWith => self.handle_apps_open_with(ctx, params_json),
            CapMethod::FilesSearch => self.handle_files_search(params_json),
            CapMethod::FilesPick => self.handle_files_pick(ctx, params_json),
            CapMethod::FilesTrash => self.handle_files_trash(ctx, params_json),
            CapMethod::ClipboardHistory => self.handle_clipboard_history(ctx, params_json),
            CapMethod::ContextFrontApp => {
                self.call_rpc_typed::<FrontAppResult>(pid, PluginHostOp::FrontApp, "{}".to_owned())
            }
            CapMethod::ContextFrontTab => {
                self.call_rpc_typed::<FrontTabResult>(pid, PluginHostOp::FrontTab, "{}".to_owned())
            }
            CapMethod::ContextFileSelection => self.handle_file_selection(ctx),
            CapMethod::ContextClipboardImage => self.handle_clipboard_image(ctx),
            CapMethod::BrowsersTabs => self.call_rpc_typed::<BrowserTabsResult>(
                pid,
                PluginHostOp::BrowserTabs,
                "{}".to_owned(),
            ),
            CapMethod::BrowsersBookmarks => self.handle_browser_bookmarks(pid, params_json),
            CapMethod::WindowsList => self.call_rpc_typed::<WindowsListResult>(
                pid,
                PluginHostOp::WindowsList,
                "{}".to_owned(),
            ),
            CapMethod::WindowsPlace => self.handle_window_place(pid, params_json),
            CapMethod::WindowsFocus => self.handle_window_focus(pid, params_json),
            CapMethod::NowPlayingGet => self.call_rpc_typed::<NowPlayingResult>(
                pid,
                PluginHostOp::NowPlayingGet,
                "{}".to_owned(),
            ),
            CapMethod::NowPlayingCommand => self.handle_now_playing_command(pid, params_json),
            CapMethod::AudioList => self.call_rpc_typed::<AudioListResult>(
                pid,
                PluginHostOp::AudioList,
                "{}".to_owned(),
            ),
            CapMethod::AudioSet => self.handle_audio_set(pid, params_json),
            CapMethod::NotifySend => self.handle_notify_send(ctx, params_json),
            _ => Err(CapError::denied("not a system capability")),
        }
    }

    fn cancel_plugin(&self, plugin_id: &str) {
        self.rpc.cancel_plugin(plugin_id);
    }
}

#[derive(Deserialize)]
struct HostPathsReply {
    #[serde(default)]
    paths: Vec<String>,
}

#[derive(Deserialize)]
struct HostPickReply {
    #[serde(default)]
    cancelled: bool,
    #[serde(default)]
    paths: Vec<String>,
}

#[derive(Deserialize)]
struct HostClipboardImageReply {
    #[serde(default)]
    path: Option<String>,
}

pub(super) fn parse_optional_params<T: Default + serde::de::DeserializeOwned>(
    raw: Option<&str>,
) -> Result<T, CapError> {
    match raw {
        Some(s) if !s.trim().is_empty() && s.trim() != "null" => {
            serde_json::from_str(s).map_err(|_| CapError::invalid_params("invalid params"))
        }
        _ => Ok(T::default()),
    }
}

pub(super) fn parse_required_params<T: serde::de::DeserializeOwned>(
    raw: Option<&str>,
) -> Result<T, CapError> {
    let s = raw.ok_or_else(|| CapError::invalid_params("missing params"))?;
    serde_json::from_str(s).map_err(|_| CapError::invalid_params("invalid params"))
}

fn is_valid_window_placement(placement: &str) -> bool {
    matches!(
        placement,
        "leftHalf"
            | "rightHalf"
            | "topHalf"
            | "bottomHalf"
            | "maximize"
            | "center"
            | "firstThird"
            | "centerThird"
            | "lastThird"
    )
}

fn is_safe_trash_target(path: &Path, home_dir: Option<&Path>) -> bool {
    if !path.is_absolute() || path.parent().is_none() {
        return false;
    }
    if let Some(home) = home_dir
        && path == home
    {
        return false;
    }
    let text = path.to_string_lossy();
    let lower = text.to_ascii_lowercase().replace('\\', "/");
    for forbidden in [
        "/",
        "/system",
        "/library",
        "/applications",
        "/usr",
        "/bin",
        "/sbin",
        "/etc",
        "/var",
        "/private",
        "/users",
        "c:/",
        "c:/windows",
        "c:/program files",
        "c:/program files (x86)",
        "c:/programdata",
        "c:/users",
    ] {
        if lower == forbidden {
            return false;
        }
        if matches!(
            forbidden,
            "/system" | "/usr" | "/bin" | "/sbin" | "/etc" | "c:/windows"
        ) && lower.starts_with(&format!("{forbidden}/"))
        {
            return false;
        }
    }
    true
}

fn guess_mime_from_ext(path: &Path) -> Option<&'static str> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "gif" => Some("image/gif"),
        "webp" => Some("image/webp"),
        "svg" => Some("image/svg+xml"),
        "pdf" => Some("application/pdf"),
        "json" => Some("application/json"),
        "txt" | "md" => Some("text/plain"),
        "csv" => Some("text/csv"),
        "zip" => Some("application/zip"),
        _ => None,
    }
}

impl super::ExternalPlugins {
    /// Second-stage attachment called after `Core::start_threads` finishes so RAM-backed
    /// capabilities (`apps`, `files`, `clipboard`) see live initialized services.
    pub(crate) fn attach_core_caps(&self, refs: CoreCapsRefs) {
        if let Some(wired) = self.wired.get() {
            wired.core_caps.attach_refs(refs);
        }
    }

    /// Cancels all pending OS RPC calls and drains every in-flight Core capability worker before
    /// `Core::shutdown` tears down memory-mapped views, SQLite readers, or the writer thread.
    pub(crate) fn drain_core_caps(&self, deadline: std::time::Instant) {
        if let Some(wired) = self.wired.get() {
            wired.host_rpc.cancel_all();
            let _ = wired.host_gate.close_and_drain(deadline);
        }
    }

    /// Delivers an asynchronous app reply to a pending `Event::PluginHostCall` request.
    pub(crate) fn reply_host_call(
        &self,
        req_id: u64,
        status: super::host_rpc::PluginHostReplyStatus,
        payload: String,
    ) {
        if let Some(wired) = self.wired.get() {
            wired.host_rpc.reply(req_id, status, payload);
        }
    }

    /// Updates the host environment (`theme`, `locale`, `timezone`, `hourCycle`) and forwards
    /// `envChanged` to running plugins.
    pub(crate) fn set_env(&self, env: flash_plugin_protocol::system_caps::EnvInfo) {
        if let Some(wired) = self.wired.get() {
            wired.host.set_env(env);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trash_guard_blocks_roots_home_and_system_dirs() {
        #[cfg(windows)]
        let (home, safe_target) = (
            Path::new("C:\\Users\\tester"),
            Path::new("C:\\Users\\tester\\Downloads\\report.pdf"),
        );
        #[cfg(not(windows))]
        let (home, safe_target) = (
            Path::new("/Users/tester"),
            Path::new("/Users/tester/Downloads/report.pdf"),
        );
        assert!(!is_safe_trash_target(Path::new("/"), Some(home)));
        assert!(!is_safe_trash_target(home, Some(home)));
        assert!(!is_safe_trash_target(
            Path::new("/System/Library/CoreServices/Finder.app"),
            Some(home)
        ));
        assert!(!is_safe_trash_target(Path::new("/usr/bin/env"), Some(home)));
        assert!(!is_safe_trash_target(
            Path::new("C:\\Windows\\System32\\cmd.exe"),
            Some(home)
        ));
        assert!(!is_safe_trash_target(
            Path::new("C:/Windows/System32/cmd.exe"),
            Some(home)
        ));
        assert!(is_safe_trash_target(safe_target, Some(home)));
    }
}
