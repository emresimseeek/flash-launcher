//! Installed local plugins: install, remove, turn on and off, and the list with each plugin's
//! state; plus the types of the plugin list and of the plugin action event.

use flash_core::Error;

use crate::boundary::{boundary, boundary_with_reset, str_arg};
use crate::core::core_ref;
use crate::lists::list_export;
use crate::string::{NO_ACTION, borrowed_str, owned_action};
use crate::types::{
    FlashAction, FlashCore, FlashError, FlashListHeader, FlashStatus, FlashStr, FlashTextRef,
};

/// An installed plugin's state in a `FlashPluginRecord`. Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashPluginState {
    /// Approved and on; runs when needed.
    Ready = 0,
    /// Turned off by the user (`[plugins] disabled`).
    Off = 1,
    /// Stopped after 3 crashes in 5 minutes; turning it on again retries.
    Crashed = 2,
    /// The folder differs from the pinned hash; installing it again approves it.
    Changed = 3,
    /// plugin.json is missing, broken or refused; `detail` names the field.
    Invalid = 4,
    /// A Node plugin, and no Node.js was found.
    NoNode = 5,
    /// Node.js older than 24.12; `detail` holds the version found.
    OldNode = 6,
    /// Its plugin API is above this Flash's; `detail` holds the API asked for.
    NeedsNewerFlash = 7,
    /// It names no program for this OS.
    NoBuildForOs = 8,
    /// Another folder with the same plugin id came first.
    Duplicate = 9,
    /// plugin.json is not read yet: only `folder` and `detail` are set, and a
    /// `FLASH_EVENT_KIND_PLUGINS_CHANGED` follows when it is.
    Loading = 10,
    /// A sandboxed plugin's compiled code cache is being built on first run.
    Preparing = 11,
    /// The `flash-box` helper is unavailable, so this sandboxed plugin cannot run.
    NoBox = 12,
    /// A required setting has no value; Enter answers `FLASH_ACTION_KIND_OPEN_PLUGIN_SETTINGS`.
    NeedsSetup = 13,
    /// `platforms` leaves out this OS; `detail` names the OS it is made for.
    OtherOs = 14,
    /// Its files are being fetched and verified from the store.
    Downloading = 15,
    /// The store revoked this plugin for safety; it never runs.
    Revoked = 16,
    /// A Create Plugin dev folder failed to start in developer mode; `detail` is the error's first line.
    StartFailed = 17,
}

/// `FlashPluginRecord.flags` bit: a process of the plugin is alive now.
pub const FLASH_PLUGIN_FLAG_RUNNING: u32 = 1;

/// `FlashPluginRecord.flags` bit: this entry is a script folder rather than a plugin.
pub const FLASH_PLUGIN_FLAG_SCRIPTS: u32 = 2;

/// `FlashPluginRecord.flags` bit: this entry is a sandboxed box plugin (`[plugins] box`).
pub const FLASH_PLUGIN_FLAG_BOX: u32 = 4;

/// `FlashPluginRecord.flags` bit: installed from an `https://` git URL into Flash's own folder;
/// `FlashPluginRecordV2.source` holds the URL.
pub const FLASH_PLUGIN_FLAG_GIT: u32 = 8;

/// `FlashPluginRecord.flags` bit: installed from the Flash Store (`[plugins] store`).
pub const FLASH_PLUGIN_FLAG_STORE: u32 = 16;

/// `FlashPluginRecord.flags` bit: `plugin.json` declares a `menuBar` item.
pub const FLASH_PLUGIN_FLAG_MENU_BAR: u32 = 32;

/// `FlashPluginRecord.flags` bit: the user turned the menu-bar / tray item on (`[plugins] menu_bar`).
pub const FLASH_PLUGIN_FLAG_MENU_BAR_ON: u32 = 64;

/// `FlashPluginRecord.flags` bit: `plugin.json` declares `permissions.input` with `"selection"`.
pub const FLASH_PLUGIN_FLAG_INPUT_SELECTION: u32 = 128;

/// `FlashPluginRecord.flags` bit: `plugin.json` declares `permissions.input` with `"clipboard"`.
pub const FLASH_PLUGIN_FLAG_INPUT_CLIPBOARD: u32 = 256;

/// `FlashPluginRecord.flags` bit: `[plugins] input` allows this plugin to receive invoke-time input.
pub const FLASH_PLUGIN_FLAG_INPUT_ALLOWED: u32 = 512;

/// `FlashPluginRecord.flags` bit: folder created by Create Plugin (`[plugins] dev`).
pub const FLASH_PLUGIN_FLAG_DEV: u32 = 1024;
/// `FlashPluginRecord.flags` bit: manifest declares an `oauth` sign-in block.
pub const FLASH_PLUGIN_FLAG_SIGN_IN: u32 = 2048;
/// `FlashPluginRecord.flags` bit: manifest declares `instant: true` for zero-Enter keyword activation.
pub const FLASH_PLUGIN_FLAG_INSTANT: u32 = 4096;
/// `FlashPluginRecord.flags` bit: manifest declares `window: "studio"` responsive preset.
pub const FLASH_PLUGIN_FLAG_WINDOW_STUDIO: u32 = 8192;
/// `FlashPluginRecord.flags` bit: manifest declares `window: "browser"` responsive preset.
pub const FLASH_PLUGIN_FLAG_WINDOW_BROWSER: u32 = 16384;

/// Maximum UTF-8 bytes a plugin's invoke-time input may hold (256 KiB).
pub const FLASH_PLUGIN_INPUT_MAX_BYTES: usize = 262_144;

/// `FlashPluginActionEvent.origin`: originated from a launcher scope row or page.
pub const FLASH_PLUGIN_ACTION_ORIGIN_SCOPE: u32 = 0;

/// `FlashPluginActionEvent.origin`: originated from a menu-bar / tray menu item.
pub const FLASH_PLUGIN_ACTION_ORIGIN_MENU: u32 = 1;

/// One installed plugin in a `FLASH_LIST_KIND_PLUGINS` block (64 bytes, align 4); readers stride by
/// `record_size`. Every text is UTF-8.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashPluginRecord {
    /// A `FlashPluginState`.
    pub state: u32,
    /// `FLASH_PLUGIN_FLAG_*` bits.
    pub flags: u32,
    /// The plugin id, `author/name`; empty while `LOADING`.
    pub id: FlashTextRef,
    /// The display name.
    pub name: FlashTextRef,
    /// The keyword; empty when it has none or another plugin came first with it.
    pub keyword: FlashTextRef,
    /// The description.
    pub description: FlashTextRef,
    /// The plugin folder, absolute, in the core's spelling.
    pub folder: FlashTextRef,
    /// The absolute path of its icon (a PNG); empty when it has none.
    pub icon_path: FlashTextRef,
    /// The words for its state that a status line or a row shows, from the core's one table;
    /// empty when the plugin is `READY`.
    pub detail: FlashTextRef,
}

/// The payload of `FLASH_EVENT_KIND_PLUGIN_ACTION` (56 bytes, align 8): borrowed for the callback
/// only and never freed; copy it there, before any thread hop.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashPluginActionEvent {
    /// `sizeof(FlashPluginActionEvent)` as this library wrote it.
    pub struct_size: u32,
    /// The plugin whose run action this answers.
    pub plugin: FlashStr,
    /// What to do: kind and `arg`, both borrowed.
    pub action: FlashAction,
    /// `FLASH_PLUGIN_ACTION_ORIGIN_*`; read only when `struct_size >= 56`.
    pub origin: u32,
}

/// Bytes of `FlashPluginActionEvent` (with `origin`).
pub(crate) const FLASH_PLUGIN_ACTION_EVENT_V2_SIZE: u32 = 56;

const _: () =
    assert!(std::mem::size_of::<FlashPluginRecord>() == flash_core::lists::PLUGIN_RECORD_LEN);
const _: () = assert!(std::mem::align_of::<FlashPluginRecord>() == 4);
const _: () = assert!(std::mem::offset_of!(FlashPluginRecord, id) == 8);
const _: () = assert!(std::mem::offset_of!(FlashPluginRecord, name) == 16);
const _: () = assert!(std::mem::offset_of!(FlashPluginRecord, keyword) == 24);
const _: () = assert!(std::mem::offset_of!(FlashPluginRecord, description) == 32);
const _: () = assert!(std::mem::offset_of!(FlashPluginRecord, folder) == 40);
const _: () = assert!(std::mem::offset_of!(FlashPluginRecord, icon_path) == 48);
const _: () = assert!(std::mem::offset_of!(FlashPluginRecord, detail) == 56);
const _: () = assert!(
    std::mem::size_of::<FlashPluginActionEvent>() == FLASH_PLUGIN_ACTION_EVENT_V2_SIZE as usize
);
const _: () = assert!(std::mem::align_of::<FlashPluginActionEvent>() == 8);
const _: () = assert!(std::mem::offset_of!(FlashPluginActionEvent, plugin) == 8);
const _: () = assert!(std::mem::offset_of!(FlashPluginActionEvent, action) == 24);
const _: () = assert!(std::mem::offset_of!(FlashPluginActionEvent, origin) == 48);
const _: () = assert!(FLASH_PLUGIN_FLAG_RUNNING == flash_core::abi::PLUGIN_FLAG_RUNNING);
const _: () = assert!(FLASH_PLUGIN_FLAG_SCRIPTS == flash_core::abi::PLUGIN_FLAG_SCRIPTS);
const _: () = assert!(FLASH_PLUGIN_FLAG_BOX == flash_core::abi::PLUGIN_FLAG_BOX);
const _: () = assert!(FLASH_PLUGIN_FLAG_GIT == flash_core::abi::PLUGIN_FLAG_GIT);
const _: () = assert!(FLASH_PLUGIN_FLAG_STORE == flash_core::abi::PLUGIN_FLAG_STORE);
const _: () = assert!(FLASH_PLUGIN_FLAG_MENU_BAR == flash_core::abi::PLUGIN_FLAG_MENU_BAR);
const _: () = assert!(FLASH_PLUGIN_FLAG_MENU_BAR_ON == flash_core::abi::PLUGIN_FLAG_MENU_BAR_ON);
const _: () =
    assert!(FLASH_PLUGIN_FLAG_INPUT_SELECTION == flash_core::abi::PLUGIN_FLAG_INPUT_SELECTION);
const _: () =
    assert!(FLASH_PLUGIN_FLAG_INPUT_CLIPBOARD == flash_core::abi::PLUGIN_FLAG_INPUT_CLIPBOARD);
const _: () =
    assert!(FLASH_PLUGIN_FLAG_INPUT_ALLOWED == flash_core::abi::PLUGIN_FLAG_INPUT_ALLOWED);
const _: () = assert!(FLASH_PLUGIN_FLAG_DEV == flash_core::abi::PLUGIN_FLAG_DEV);
const _: () = assert!(FLASH_PLUGIN_FLAG_SIGN_IN == flash_core::abi::PLUGIN_FLAG_SIGN_IN);
const _: () = assert!(FLASH_PLUGIN_FLAG_INSTANT == flash_core::abi::PLUGIN_FLAG_INSTANT);
const _: () =
    assert!(FLASH_PLUGIN_FLAG_WINDOW_STUDIO == flash_core::abi::PLUGIN_FLAG_WINDOW_STUDIO);
const _: () =
    assert!(FLASH_PLUGIN_FLAG_WINDOW_BROWSER == flash_core::abi::PLUGIN_FLAG_WINDOW_BROWSER);
const _: () = assert!(FLASH_PLUGIN_INPUT_MAX_BYTES == flash_core::abi::PLUGIN_INPUT_MAX_BYTES);
const _: () =
    assert!(FLASH_PLUGIN_ACTION_ORIGIN_SCOPE == flash_core::abi::PLUGIN_ACTION_ORIGIN_SCOPE);
const _: () =
    assert!(FLASH_PLUGIN_ACTION_ORIGIN_MENU == flash_core::abi::PLUGIN_ACTION_ORIGIN_MENU);
const _: () = assert!(
    FlashPluginState::StartFailed as u32 == flash_core::abi::PluginState::StartFailed as u32
);
const _: () =
    assert!(FlashPluginState::Loading as u32 == flash_core::abi::PluginState::Loading as u32);
const _: () =
    assert!(FlashPluginState::Preparing as u32 == flash_core::abi::PluginState::Preparing as u32);
const _: () = assert!(FlashPluginState::NoBox as u32 == flash_core::abi::PluginState::NoBox as u32);
const _: () =
    assert!(FlashPluginState::NeedsSetup as u32 == flash_core::abi::PluginState::NeedsSetup as u32);
const _: () =
    assert!(FlashPluginState::OtherOs as u32 == flash_core::abi::PluginState::OtherOs as u32);
const _: () = assert!(
    crate::types::FlashListKind::Plugins as u32 == flash_core::lists::ListKind::Plugins as u32
);

/// Builds the borrowed payload of a plugin action event and hands it to `fire` for the callback.
pub(crate) fn fire_plugin_action(
    plugin: &str,
    action: flash_core::Action,
    origin: u32,
    fire: impl FnOnce(*const FlashPluginActionEvent),
) {
    let kind = action.kind() as u32;
    let arg = action.into_arg();
    let event = FlashPluginActionEvent {
        struct_size: FLASH_PLUGIN_ACTION_EVENT_V2_SIZE,
        plugin: borrowed_str(plugin),
        action: FlashAction {
            kind,
            arg: borrowed_str(&arg),
        },
        origin,
    };
    fire(&raw const event);
}

/// Installs the plugin folder `folder`: an absolute path, UTF-8, `folder_len` bytes. It reads and
/// checks its plugin.json, hashes the whole folder and pins the hash in `[plugins] local` of
/// config.toml in place (comments kept), which approves the plugin; installing a folder again pins
/// its current contents, which is how a changed plugin is approved again. It returns once
/// config.toml is written, and a `FLASH_EVENT_KIND_PLUGINS_CHANGED` follows.
///
/// It blocks for the hash (up to 256 MiB), so never call it on the UI thread.
///
/// A folder without plugin.json is `FLASH_STATUS_NOT_FOUND`. A broken or refused plugin.json, a
/// link that leaves the folder, a folder over 20 000 files or 256 MiB, an id or keyword another
/// installed plugin has, more than 64 plugins, and a folder that is not absolute UTF-8 are
/// `FLASH_STATUS_INVALID_ARGUMENT`; the error's message names the field or the rule, never the
/// path. A folder that cannot be read is `FLASH_STATUS_IO`. A NULL `core` is
/// `FLASH_STATUS_INVALID_ARGUMENT`; once `flash_core_free` has started it is
/// `FLASH_STATUS_CANCELLED`. Thread-safe. Nothing is logged but counts.
///
/// # Safety
/// `core` must be NULL or a live handle; `folder` must be readable for `folder_len` bytes;
/// `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_plugin_install(
    core: *const FlashCore,
    folder: *const u8,
    folder_len: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        // SAFETY: the caller guarantees `folder_len` readable bytes during this call.
        let folder = unsafe { str_arg(folder, folder_len, "folder") }?;
        core.plugin_install(folder)
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Installs the sandboxed plugin folder `folder`: an absolute path, UTF-8, `folder_len` bytes.
/// Checks `plugin.json` and `plugin.wasm`, hashes the folder, and pins the hash under
/// `[plugins] box` in config.toml. Blocks for the hash, so never call it on the UI thread.
///
/// # Safety
/// `core` must be NULL or a live handle; `folder` must be readable for `folder_len` bytes;
/// `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_plugin_install_box(
    core: *const FlashCore,
    folder: *const u8,
    folder_len: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        // SAFETY: the caller guarantees `folder_len` readable bytes during this call.
        let folder = unsafe { str_arg(folder, folder_len, "folder") }?;
        core.plugin_install_box(folder)
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Installs the script command folder `folder`: an absolute path, UTF-8, `folder_len` bytes. It
/// checks the script headers, hashes the whole folder and pins the hash in `[plugins] scripts` of
/// config.toml in place (comments kept), which approves the folder; installing a folder again pins
/// its current contents. It returns once config.toml is written, and a
/// `FLASH_EVENT_KIND_PLUGINS_CHANGED` follows.
///
/// It blocks for the hash (up to 256 MiB), so never call it on the UI thread.
///
/// A folder with no script commands is `FLASH_STATUS_NOT_FOUND`. A folder containing a
/// `plugin.json`, a link that leaves the folder, a folder over 20 000 files or 256 MiB, a slug
/// collision with another installed plugin or script folder, more than 64 plugins and script
/// folders, and a folder that is not absolute UTF-8 are `FLASH_STATUS_INVALID_ARGUMENT`. A folder
/// that cannot be read is `FLASH_STATUS_IO`. A NULL `core` is `FLASH_STATUS_INVALID_ARGUMENT`;
/// once `flash_core_free` has started it is `FLASH_STATUS_CANCELLED`. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `folder` must be readable for `folder_len` bytes;
/// `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_scripts_install(
    core: *const FlashCore,
    folder: *const u8,
    folder_len: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        // SAFETY: the caller guarantees `folder_len` readable bytes during this call.
        let folder = unsafe { str_arg(folder, folder_len, "folder") }?;
        core.scripts_install(folder)
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Removes the installed plugin `plugin` (its id, UTF-8): drops its folder from `[plugins] local`
/// and its id from `[plugins] disabled`, stops its process, and returns once config.toml is
/// written; a `FLASH_EVENT_KIND_PLUGINS_CHANGED` follows. The plugin's own folder is never
/// touched; its data folder is deleted once its process is gone. An id that is not installed is
/// `FLASH_STATUS_NOT_FOUND`. A NULL `core` is `FLASH_STATUS_INVALID_ARGUMENT`; once
/// `flash_core_free` has started it is `FLASH_STATUS_CANCELLED`. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `plugin` must be readable for `plugin_len` bytes;
/// `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_plugin_remove(
    core: *const FlashCore,
    plugin: *const u8,
    plugin_len: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        // SAFETY: the caller guarantees `plugin_len` readable bytes during this call.
        let plugin = unsafe { str_arg(plugin, plugin_len, "plugin") }?;
        core.plugin_remove(plugin)
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Turns the installed plugin `plugin` (its id, UTF-8) off (`enabled` 0: its id joins
/// `[plugins] disabled` and its process stops) or on (`enabled` 1: its id leaves the list, and a
/// stop after repeated crashes is cleared); a `FLASH_EVENT_KIND_PLUGINS_CHANGED` follows. Any other
/// `enabled` is `FLASH_STATUS_INVALID_ARGUMENT`; an id that is not installed is
/// `FLASH_STATUS_NOT_FOUND`. A NULL `core` is `FLASH_STATUS_INVALID_ARGUMENT`; once
/// `flash_core_free` has started it is `FLASH_STATUS_CANCELLED`. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `plugin` must be readable for `plugin_len` bytes;
/// `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_plugin_set_enabled(
    core: *const FlashCore,
    plugin: *const u8,
    plugin_len: usize,
    enabled: u32,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        // SAFETY: the caller guarantees `plugin_len` readable bytes during this call.
        let plugin = unsafe { str_arg(plugin, plugin_len, "plugin") }?;
        let enabled = match enabled {
            0 => false,
            1 => true,
            _ => return Err(Error::InvalidArgument { what: "enabled" }),
        };
        core.plugin_set_enabled(plugin, enabled)
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Writes every `[plugins] local` entry, in that order, with its state, flags and texts, as one
/// `FLASH_LIST_KIND_PLUGINS` block of `FlashPluginRecord`s to `*out_list`; the app frees it with
/// `flash_list_free`. It reads RAM only, takes no lock an install holds, records nothing, and is
/// allowed inside the event callback. A NULL `core` or `out_list` is
/// `FLASH_STATUS_INVALID_ARGUMENT`; once `flash_core_free` has started it is
/// `FLASH_STATUS_CANCELLED`. `*out_list` is set to NULL first and stays NULL on any failure.
/// Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_list` and `out_err` must each be NULL or valid for
/// writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_plugin_list(
    core: *const FlashCore,
    out_list: *mut *mut FlashListHeader,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: forwarded under this function's own contract.
    unsafe { list_export(core, out_list, out_err, flash_core::Core::plugin_list) }
}

/// Delivers the app's asynchronous reply to a pending `FLASH_EVENT_KIND_PLUGIN_HOST_CALL`
/// request identified by `req_id`. Unknown or already-timed-out request ids succeed as a no-op.
/// `status` must be a valid `FlashPluginHostReplyStatus` (`0..=4`). `payload` may be NULL only
/// when `payload_len` is 0; otherwise it must point to valid UTF-8 JSON (at most 2 MiB).
/// Thread-safe and safe to call from any queue.
///
/// # Safety
/// `core` must be NULL or a live handle; when `payload_len > 0`, `payload` must be readable for
/// `payload_len` bytes; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_plugin_host_reply(
    core: *const FlashCore,
    req_id: u64,
    status: u32,
    payload: *const u8,
    payload_len: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        let status = flash_core::abi::PluginHostReplyStatus::from_u32(status)
            .ok_or(Error::InvalidArgument { what: "status" })?;
        let text = if payload_len == 0 {
            ""
        } else {
            // SAFETY: the caller guarantees `payload_len` readable bytes when non-zero.
            unsafe { str_arg(payload, payload_len, "payload") }?
        };
        core.plugin_host_reply(req_id, status, text)
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Updates the host environment snapshot (`theme`, `locale`, `timezone`, `hour_cycle`) delivered
/// to plugins in `start.env` and live `envChanged` notifications. `env->struct_size` must be at
/// least `sizeof(FlashPluginEnv)` (`72`) and `env->reserved` must be `0`. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `env` must be NULL or readable as a `FlashPluginEnv`
/// whose `FlashStr` slices remain readable for this call; `out_err` must be NULL or valid for
/// writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_plugin_env_set(
    core: *const FlashCore,
    env: *const crate::types::FlashPluginEnv,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        if env.is_null() {
            return Err(Error::InvalidArgument { what: "env" });
        }
        // SAFETY: non-null pointer readable per caller contract; verify `struct_size` before reading.
        let struct_size = unsafe { std::ptr::addr_of!((*env).struct_size).read() };
        if (struct_size as usize) < std::mem::size_of::<crate::types::FlashPluginEnv>() {
            return Err(Error::InvalidArgument {
                what: "env.struct_size",
            });
        }
        // SAFETY: `struct_size >= sizeof(FlashPluginEnv)` verified above.
        let raw = unsafe { &*env };
        if raw.reserved != 0 {
            return Err(Error::InvalidArgument {
                what: "env.reserved",
            });
        }
        // SAFETY: `env.theme` slice is readable for the duration of this call.
        let theme = unsafe { str_arg(raw.theme.ptr, raw.theme.len, "env.theme") }?;
        // SAFETY: `env.locale` slice is readable for the duration of this call.
        let locale = unsafe { str_arg(raw.locale.ptr, raw.locale.len, "env.locale") }?;
        // SAFETY: `env.timezone` slice is readable for the duration of this call.
        let timezone = unsafe { str_arg(raw.timezone.ptr, raw.timezone.len, "env.timezone") }?;
        // SAFETY: `env.hour_cycle` slice is readable for the duration of this call.
        let hour_cycle =
            unsafe { str_arg(raw.hour_cycle.ptr, raw.hour_cycle.len, "env.hour_cycle") }?;
        core.plugin_env_set(flash_core::abi::PluginEnv {
            theme: theme.to_owned(),
            locale: locale.to_owned(),
            timezone: timezone.to_owned(),
            hour_cycle: hour_cycle.to_owned(),
        })
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Runs a declared plugin command (`view` or `noView`) with up to 3 inline argument values,
/// writing the resulting action to `*out_action` (whose `arg` the caller frees with
/// `flash_string_free`). Requires `FLASH_CONFIG_FLAG2_PLUGIN_COMMANDS`.
///
/// `args` may be NULL only when `args_count` is 0; otherwise it points to `args_count` `FlashStr`
/// entries (at most 3). `*out_action` is first reset to `FLASH_ACTION_KIND_NONE` and stays so on
/// error. Thread-safe, and allowed inside the event callback.
///
/// # Safety
/// `core` must be NULL or a live handle; `plugin_id` and `command_id` must be readable for their
/// lengths; when `args_count > 0`, `args` must point to `args_count` readable `FlashStr`s whose
/// byte slices remain readable for this call; `out_action` and `out_err` must each be NULL or
/// valid for writing.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_plugin_command_run(
    core: *const FlashCore,
    plugin_id: *const u8,
    plugin_id_len: usize,
    command_id: *const u8,
    command_id_len: usize,
    args: *const FlashStr,
    args_count: usize,
    out_action: *mut FlashAction,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let reset = || {
        if !out_action.is_null() {
            // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
            unsafe { out_action.write(NO_ACTION) };
        }
    };
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        if out_action.is_null() {
            return Err(Error::InvalidArgument { what: "out_action" });
        }
        // SAFETY: the caller guarantees `plugin_id` readable for `plugin_id_len` bytes.
        let plugin = unsafe { str_arg(plugin_id, plugin_id_len, "plugin_id") }?;
        // SAFETY: the caller guarantees `command_id` readable for `command_id_len` bytes.
        let command = unsafe { str_arg(command_id, command_id_len, "command_id") }?;
        if args_count > 3 {
            return Err(Error::InvalidArgument { what: "args_count" });
        }
        let mut parsed_args: Vec<&str> = Vec::with_capacity(args_count);
        if args_count > 0 {
            if args.is_null() {
                return Err(Error::InvalidArgument { what: "args" });
            }
            // SAFETY: non-null and caller guarantees `args_count` readable `FlashStr` items.
            let slice = unsafe { std::slice::from_raw_parts(args, args_count) };
            for item in slice {
                // SAFETY: caller guarantees each `FlashStr` slice readable for this call.
                let val = unsafe { str_arg(item.ptr, item.len, "args") }?;
                parsed_args.push(val);
            }
        }
        let action = owned_action(core.plugin_command_run(plugin, command, &parsed_args)?);
        // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
        unsafe { out_action.write(action) };
        Ok(())
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}
