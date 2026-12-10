//! Plugin settings, secrets, and entry-list C exports: `flash_plugin_settings`,
//! `flash_plugin_setting_set`, `flash_plugin_secret_provide`, and `flash_plugin_entries`.

use crate::boundary::{boundary, str_arg};
use crate::core::core_ref;
use crate::lists::list_export;
use crate::types::{FlashCore, FlashError, FlashListHeader, FlashStatus, FlashTextRef};

/// Value kind of a declared external plugin setting. Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashPluginSettingKind {
    /// UTF-8 string up to 4 096 bytes.
    Text = 1,
    /// Secret string up to 2 560 bytes, kept in the OS keychain.
    Secret = 2,
    /// Finite JSON number.
    Number = 3,
    /// Boolean toggle.
    Toggle = 4,
    /// One string from `choices`.
    Choice = 5,
}

/// `FlashPluginSettingRecord.flags` bit: the manifest marks this setting required.
pub const FLASH_PLUGIN_SETTING_FLAG_REQUIRED: u32 = 1;
/// `FlashPluginSettingRecord.flags` bit: `config.toml` holds a valid stored value.
pub const FLASH_PLUGIN_SETTING_FLAG_STORED: u32 = 2;
/// `FlashPluginSettingRecord.flags` bit: required, with no valid stored value, default, or provided
/// secret.
pub const FLASH_PLUGIN_SETTING_FLAG_MISSING: u32 = 4;
/// `FlashPluginSettingRecord.flags` bit: `config.toml` holds a value that failed validation (or a
/// plain-text secret); it is ignored.
pub const FLASH_PLUGIN_SETTING_FLAG_STORED_INVALID: u32 = 8;
/// `FlashPluginSettingRecord.flags` bit: the core holds a secret value provided by the app.
pub const FLASH_PLUGIN_SETTING_FLAG_SECRET_PROVIDED: u32 = 16;

/// One declared setting in a `FLASH_LIST_KIND_PLUGIN_SETTINGS` list block (64 bytes, align 4).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashPluginSettingRecord {
    /// A `FlashPluginSettingKind` value.
    pub kind: u32,
    /// `FLASH_PLUGIN_SETTING_FLAG_*` bitmask.
    pub flags: u32,
    /// Setting key from `plugin.json`.
    pub key: FlashTextRef,
    /// Display title.
    pub title: FlashTextRef,
    /// Optional one-line description; may be empty.
    pub description: FlashTextRef,
    /// Optional empty-field placeholder; may be empty.
    pub placeholder: FlashTextRef,
    /// Effective value as a TOML fragment; always empty for secrets.
    pub value: FlashTextRef,
    /// Default value as a TOML fragment; empty when none.
    pub default_value: FlashTextRef,
    /// Choice values separated by LF; empty for non-choice settings.
    pub choices: FlashTextRef,
}

/// One root entry in a `FLASH_LIST_KIND_PLUGIN_ENTRIES` list block (32 bytes, align 4).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashPluginEntryRecord {
    /// Root item key (`plugins:<id>` or `plugins:scripts/<slug>#<file>`).
    pub item_key: FlashTextRef,
    /// Display title.
    pub title: FlashTextRef,
    /// Keyword; may be empty.
    pub keyword: FlashTextRef,
    /// Subtitle; may be empty.
    pub subtitle: FlashTextRef,
}

const _: () = assert!(
    std::mem::size_of::<FlashPluginSettingRecord>() == flash_core::lists::PLUGIN_SETTING_RECORD_LEN
);
const _: () = assert!(std::mem::align_of::<FlashPluginSettingRecord>() == 4);
const _: () = assert!(std::mem::offset_of!(FlashPluginSettingRecord, kind) == 0);
const _: () = assert!(std::mem::offset_of!(FlashPluginSettingRecord, flags) == 4);
const _: () = assert!(std::mem::offset_of!(FlashPluginSettingRecord, key) == 8);
const _: () = assert!(std::mem::offset_of!(FlashPluginSettingRecord, title) == 16);
const _: () = assert!(std::mem::offset_of!(FlashPluginSettingRecord, description) == 24);
const _: () = assert!(std::mem::offset_of!(FlashPluginSettingRecord, placeholder) == 32);
const _: () = assert!(std::mem::offset_of!(FlashPluginSettingRecord, value) == 40);
const _: () = assert!(std::mem::offset_of!(FlashPluginSettingRecord, default_value) == 48);
const _: () = assert!(std::mem::offset_of!(FlashPluginSettingRecord, choices) == 56);

const _: () = assert!(
    std::mem::size_of::<FlashPluginEntryRecord>() == flash_core::lists::PLUGIN_ENTRY_RECORD_LEN
);
const _: () = assert!(std::mem::align_of::<FlashPluginEntryRecord>() == 4);
const _: () = assert!(std::mem::offset_of!(FlashPluginEntryRecord, item_key) == 0);
const _: () = assert!(std::mem::offset_of!(FlashPluginEntryRecord, title) == 8);
const _: () = assert!(std::mem::offset_of!(FlashPluginEntryRecord, keyword) == 16);
const _: () = assert!(std::mem::offset_of!(FlashPluginEntryRecord, subtitle) == 24);

const _: () =
    assert!(FLASH_PLUGIN_SETTING_FLAG_REQUIRED == flash_core::abi::PLUGIN_SETTING_FLAG_REQUIRED);
const _: () =
    assert!(FLASH_PLUGIN_SETTING_FLAG_STORED == flash_core::abi::PLUGIN_SETTING_FLAG_STORED);
const _: () =
    assert!(FLASH_PLUGIN_SETTING_FLAG_MISSING == flash_core::abi::PLUGIN_SETTING_FLAG_MISSING);
const _: () = assert!(
    FLASH_PLUGIN_SETTING_FLAG_STORED_INVALID == flash_core::abi::PLUGIN_SETTING_FLAG_STORED_INVALID
);
const _: () = assert!(
    FLASH_PLUGIN_SETTING_FLAG_SECRET_PROVIDED
        == flash_core::abi::PLUGIN_SETTING_FLAG_SECRET_PROVIDED
);
const _: () =
    assert!(FlashPluginSettingKind::Text as u32 == flash_core::abi::PluginSettingKind::Text as u32);
const _: () = assert!(
    FlashPluginSettingKind::Choice as u32 == flash_core::abi::PluginSettingKind::Choice as u32
);

/// Writes one `FlashPluginSettingRecord` per declared setting of installed plugin `plugin`, in
/// manifest order, as a `FLASH_LIST_KIND_PLUGIN_SETTINGS` list block (freed with `flash_list_free`).
/// RAM only, thread-safe, allowed inside the event callback.
///
/// # Safety
///
/// `core`, `out_list`, and `out_err` must be valid pointers (or NULL). `plugin` must be readable
/// for `plugin_len` bytes when non-zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_plugin_settings(
    core: *const FlashCore,
    plugin: *const u8,
    plugin_len: usize,
    out_list: *mut *mut FlashListHeader,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: Caller upholds pointer validity for core, plugin, out_list, and out_err.
    unsafe {
        list_export(core, out_list, out_err, |c| {
            let plugin = str_arg(plugin, plugin_len, "plugin")?;
            c.plugin_settings(plugin)
        })
    }
}

/// Sets (or clears when `value_len == 0`) one non-secret setting of installed plugin `plugin` in
/// `[plugin_settings."<plugin>"]` of config.toml. `value` is a single TOML value fragment.
/// Thread-safe. Allowed on the UI thread.
///
/// # Safety
///
/// `core` and `out_err` must be valid pointers (or NULL). `plugin`, `key`, and `value` must be
/// readable for their given byte lengths when non-zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_plugin_setting_set(
    core: *const FlashCore,
    plugin: *const u8,
    plugin_len: usize,
    key: *const u8,
    key_len: usize,
    value: *const u8,
    value_len: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: Caller upholds pointer validity for core, plugin, key, value, and out_err.
    unsafe {
        boundary(out_err, || {
            let c = core_ref(core)?;
            let plugin = str_arg(plugin, plugin_len, "plugin")?;
            let key = str_arg(key, key_len, "key")?;
            let value = str_arg(value, value_len, "value")?;
            c.plugin_setting_set(plugin, key, value)
        })
    }
}

/// Provides (or clears when `value_len == 0`) one secret setting in RAM for installed plugin
/// `plugin`. `value` is raw UTF-8 (never a TOML fragment), copied before returning, and never
/// logged or echoed in errors. RAM only, thread-safe, allowed inside the event callback.
///
/// # Safety
///
/// `core` and `out_err` must be valid pointers (or NULL). `plugin`, `key`, and `value` must be
/// readable for their given byte lengths when non-zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_plugin_secret_provide(
    core: *const FlashCore,
    plugin: *const u8,
    plugin_len: usize,
    key: *const u8,
    key_len: usize,
    value: *const u8,
    value_len: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: Caller upholds pointer validity for core, plugin, key, value, and out_err.
    unsafe {
        boundary(out_err, || {
            let c = core_ref(core)?;
            let plugin = str_arg(plugin, plugin_len, "plugin")?;
            let key = str_arg(key, key_len, "key")?;
            let value = str_arg(value, value_len, "value")?;
            c.plugin_secret_provide(plugin, key, value)
        })
    }
}

/// Writes the root entries of installed plugin or script folder `plugin` as a
/// `FLASH_LIST_KIND_PLUGIN_ENTRIES` list block (freed with `flash_list_free`).
/// RAM only, thread-safe, allowed inside the event callback.
///
/// # Safety
///
/// `core`, `out_list`, and `out_err` must be valid pointers (or NULL). `plugin` must be readable
/// for `plugin_len` bytes when non-zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_plugin_entries(
    core: *const FlashCore,
    plugin: *const u8,
    plugin_len: usize,
    out_list: *mut *mut FlashListHeader,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: Caller upholds pointer validity for core, plugin, out_list, and out_err.
    unsafe {
        list_export(core, out_list, out_err, |c| {
            let plugin = str_arg(plugin, plugin_len, "plugin")?;
            c.plugin_entries(plugin)
        })
    }
}
