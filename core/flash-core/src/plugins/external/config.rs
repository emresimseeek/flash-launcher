//! The `[plugins]` settings section: which folders are installed with which pinned hash, which
//! plugins are off, and the Node.js the user named.

use std::path::Path;

use crate::abi::SettingKind;
use crate::settings::{Schema, SettingDescriptor, SyncRule, Table, Value, string_list};

/// Most plugins one core installs; more would make the root's entry rows a second app list.
pub const MAX_PLUGINS: usize = 64;

/// Most plugins that may show a menu-bar / tray item at once.
pub const MAX_MENU_BAR_ITEMS: usize = 8;

/// Most Create Plugin folders watched for hot reload at once (leaves `FSEvents` stream roots free).
pub const MAX_DEV_FOLDERS: usize = 8;

/// The prefix of a pinned folder hash; the rest is 64 lowercase hex digits.
pub const PIN_PREFIX: &str = "blake3:";

const PIN_HEX_DIGITS: usize = 64;

/// The `[plugins]` section, owned by the entry rows' plugin.
pub const PLUGINS_SCHEMA: Schema = Schema {
    section: "plugins",
    settings: &[
        SettingDescriptor {
            key: "local",
            kind: SettingKind::StringMap,
            default: "{}",
            doc: "Plugin folders installed from this machine, as folder = pinned hash.",
            check: Some(check_local),
            sync: SyncRule::Never,
        },
        SettingDescriptor {
            key: "disabled",
            kind: SettingKind::StringList,
            default: "[]",
            doc: "Installed plugins that are turned off, by plugin id.",
            check: Some(check_disabled),
            sync: SyncRule::Never,
        },
        SettingDescriptor {
            key: "node",
            kind: SettingKind::String,
            default: "\"\"",
            doc: "The Node.js program for TypeScript plugins, as an absolute path; empty finds it.",
            check: Some(check_node),
            sync: SyncRule::Never,
        },
        SettingDescriptor {
            key: "scripts",
            kind: SettingKind::StringMap,
            default: "{}",
            doc: "Script command folders installed from this machine, as folder = pinned hash.",
            check: Some(check_local),
            sync: SyncRule::Never,
        },
        SettingDescriptor {
            key: "box",
            kind: SettingKind::StringMap,
            default: "{}",
            doc: "WebAssembly box package folders installed in developer mode, as folder = pinned hash.",
            check: Some(check_local),
            sync: SyncRule::Never,
        },
        SettingDescriptor {
            key: "store",
            kind: SettingKind::StringMap,
            default: "{}",
            doc: "Plugins installed from the Store, with the version and the check of their files. Install and remove them in the Store.",
            check: Some(check_store),
            sync: SyncRule::Never,
        },
        SettingDescriptor {
            key: "menu_bar",
            kind: SettingKind::StringList,
            default: "[]",
            doc: "Plugin ids whose menu-bar or tray item is turned on (at most 8).",
            check: Some(check_menu_bar),
            sync: SyncRule::Never,
        },
        SettingDescriptor {
            key: "input",
            kind: SettingKind::StringList,
            default: "[]",
            doc: "Plugin ids allowed to receive selected text or clipboard history when opened.",
            check: Some(check_disabled),
            sync: SyncRule::Never,
        },
        SettingDescriptor {
            key: "dev",
            kind: SettingKind::StringList,
            default: "[]",
            doc: "Folders created by Create Plugin that re-pin on save while developer mode is on (at most 8).",
            check: Some(check_dev),
            sync: SyncRule::Never,
        },
        SettingDescriptor {
            key: "author",
            kind: SettingKind::String,
            default: "\"\"",
            doc: "Author id prefix used by Create Plugin; empty uses your account handle or local.",
            check: Some(check_author),
            sync: SyncRule::Never,
        },
        SettingDescriptor {
            key: "create_folder",
            kind: SettingKind::String,
            default: "\"\"",
            doc: "Parent folder where Create Plugin puts new plugins; empty uses Developer/Flash Plugins.",
            check: Some(check_create_folder),
            sync: SyncRule::Never,
        },
        SettingDescriptor {
            key: "editor",
            kind: SettingKind::String,
            default: "\"\"",
            doc: "Editor id Create Plugin opens new folders in; empty picks the first installed editor.",
            check: Some(check_editor),
            sync: SyncRule::Never,
        },
    ],
    check: Some(check_plugins_section),
};

/// The section as the core reads it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PluginsConfig {
    /// `(folder, pin)` in key order: the snapshot's tables are sorted maps, so this order is the
    /// same on every load and in every player.
    pub local: Vec<(String, String)>,
    /// Script command folders `(folder, pin)` in key order.
    pub scripts: Vec<(String, String)>,
    /// WebAssembly box package folders `(folder, pin)` in key order.
    pub box_plugins: Vec<(String, String)>,
    /// Store plugins `(plugin_id, "<version>+<build> blake3:<64 hex>")` in key order.
    pub store: Vec<(String, String)>,
    /// Plugin and script folder ids that are turned off.
    pub disabled: Vec<String>,
    /// The Node.js program, absolute; empty when not set.
    pub node: String,
    /// Plugin ids whose menu-bar / tray item is enabled.
    pub menu_bar: Vec<String>,
    /// Plugin ids allowed to receive invoke-time selection or clipboard input.
    pub input: Vec<String>,
    /// Folders created by Create Plugin eligible for hot reload in developer mode.
    pub dev: Vec<String>,
    /// Author id prefix for Create Plugin; empty falls back to account handle or `"local"`.
    pub author: String,
    /// Parent folder for Create Plugin; empty falls back to `<home>/Developer/Flash Plugins`.
    pub create_folder: String,
    /// Editor id from the editor source table for Create Plugin; empty picks automatically.
    pub editor: String,
}

impl PluginsConfig {
    /// Reads a checked `[plugins]` table.
    #[must_use]
    pub fn from_table(table: &Table) -> PluginsConfig {
        let local = read_folder_map(table, "local");
        let scripts = read_folder_map(table, "scripts");
        let box_plugins = read_folder_map(table, "box");
        let store = read_folder_map(table, "store");
        PluginsConfig {
            local,
            scripts,
            box_plugins,
            store,
            disabled: string_list(table, "disabled")
                .into_iter()
                .map(str::to_owned)
                .collect(),
            node: table
                .get("node")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            menu_bar: string_list(table, "menu_bar")
                .into_iter()
                .map(str::to_owned)
                .collect(),
            input: string_list(table, "input")
                .into_iter()
                .map(str::to_owned)
                .collect(),
            dev: string_list(table, "dev")
                .into_iter()
                .map(str::to_owned)
                .collect(),
            author: table
                .get("author")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            create_folder: table
                .get("create_folder")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            editor: table
                .get("editor")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
        }
    }

    /// Whether the plugin with this id is turned off.
    #[must_use]
    pub fn is_disabled(&self, id: &str) -> bool {
        self.disabled.iter().any(|d| d == id)
    }

    /// Whether the plugin with this id has its menu-bar / tray item enabled.
    #[must_use]
    pub fn is_menu_bar_on(&self, id: &str) -> bool {
        self.menu_bar.iter().any(|m| m == id)
    }

    /// Whether the plugin with this id is allowed to receive invoke-time input.
    #[must_use]
    pub fn is_input_allowed(&self, id: &str) -> bool {
        self.input.iter().any(|i| i == id)
    }

    /// Whether `folder` is listed in `[plugins] dev`.
    #[must_use]
    pub fn is_dev_folder(&self, folder: &str) -> bool {
        let key = folder_key(folder);
        self.dev.iter().any(|d| folder_key(d) == key)
    }
}

/// Whether `folder` is spelled as the core stores folders: absolute, no `~`, this OS's
/// separators, no trailing separator.
#[must_use]
pub fn folder_ok(folder: &str) -> bool {
    let wrong_separator = cfg!(windows) && folder.contains('/');
    Path::new(folder).is_absolute()
        && !folder.starts_with('~')
        && !wrong_separator
        && !folder.chars().any(char::is_control)
        && (folder.len() <= 1 || !folder.ends_with(std::path::is_separator))
}

/// The key two folders compare by: Windows paths are case-insensitive.
#[must_use]
pub fn folder_key(folder: &str) -> String {
    if cfg!(windows) {
        folder.to_lowercase()
    } else {
        folder.to_owned()
    }
}

/// Whether `pin` is empty (never approved) or `blake3:` and 64 lowercase hex digits.
#[must_use]
pub fn pin_ok(pin: &str) -> bool {
    pin.is_empty()
        || pin.strip_prefix(PIN_PREFIX).is_some_and(|hex| {
            hex.len() == PIN_HEX_DIGITS
                && hex
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        })
}

fn check_local(value: &Value) -> Result<(), &'static str> {
    let Some(table) = value.as_table() else {
        return Ok(());
    };
    if table.len() > MAX_PLUGINS {
        return Err("at most 64 plugins");
    }
    let mut seen = std::collections::HashSet::new();
    for (folder, pin) in table {
        if !folder_ok(folder) {
            return Err("a plugin folder is not an absolute path");
        }
        if !seen.insert(folder_key(folder)) {
            return Err("a plugin folder is listed twice");
        }
        if !pin.as_str().is_some_and(pin_ok) {
            return Err("a pinned hash is not blake3: and 64 hex digits");
        }
    }
    Ok(())
}

fn check_disabled(value: &Value) -> Result<(), &'static str> {
    let ids = value.as_array().unwrap_or_default();
    if ids.len() > MAX_PLUGINS {
        return Err("at most 64 plugin ids");
    }
    if ids.iter().any(|id| {
        !id.as_str()
            .is_some_and(flash_plugin_protocol::manifest::id_ok)
    }) {
        return Err("a plugin id is not author/name");
    }
    Ok(())
}

fn read_folder_map(table: &Table, key: &str) -> Vec<(String, String)> {
    table
        .get(key)
        .and_then(Value::as_table)
        .into_iter()
        .flatten()
        .filter_map(|(folder, pin)| Some((folder.clone(), pin.as_str()?.to_owned())))
        .collect()
}

fn check_plugins_section(table: &Table) -> Result<(), (&'static str, &'static str)> {
    let local_count = table
        .get("local")
        .and_then(Value::as_table)
        .map_or(0, std::collections::BTreeMap::len);
    let scripts_count = table
        .get("scripts")
        .and_then(Value::as_table)
        .map_or(0, std::collections::BTreeMap::len);
    let box_count = table
        .get("box")
        .and_then(Value::as_table)
        .map_or(0, std::collections::BTreeMap::len);
    let store_count = table
        .get("store")
        .and_then(Value::as_table)
        .map_or(0, std::collections::BTreeMap::len);
    if local_count + scripts_count + box_count + store_count > MAX_PLUGINS {
        return Err(("box", "at most 64 plugins, box packages and script folders"));
    }
    Ok(())
}

fn check_store(value: &Value) -> Result<(), &'static str> {
    let Some(table) = value.as_table() else {
        return Ok(());
    };
    if table.len() > MAX_PLUGINS {
        return Err("at most 64 plugins");
    }
    for (id, entry) in table {
        if !flash_plugin_protocol::manifest::id_ok(id) {
            return Err("a store plugin id is not author/name");
        }
        if entry
            .as_str()
            .is_none_or(|v| crate::store::catalog::parse_store_config_value(v).is_none())
        {
            return Err("a store plugin entry is not <version>+<build> blake3:<64 hex>");
        }
    }
    Ok(())
}

fn check_node(value: &Value) -> Result<(), &'static str> {
    match value.as_str() {
        Some("") | None => Ok(()),
        Some(path) if Path::new(path).is_absolute() => Ok(()),
        Some(_) => Err("node is not an absolute path"),
    }
}

fn check_menu_bar(value: &Value) -> Result<(), &'static str> {
    let ids = value.as_array().unwrap_or_default();
    if ids.len() > MAX_MENU_BAR_ITEMS {
        return Err("8 plugins already show a menu-bar item");
    }
    if ids.iter().any(|id| {
        !id.as_str()
            .is_some_and(flash_plugin_protocol::manifest::id_ok)
    }) {
        return Err("a plugin id is not author/name");
    }
    Ok(())
}

fn check_dev(value: &Value) -> Result<(), &'static str> {
    let folders = value.as_array().unwrap_or_default();
    if folders.len() > MAX_DEV_FOLDERS {
        return Err("at most 8 Create Plugin folders");
    }
    if folders.iter().any(|f| !f.as_str().is_some_and(folder_ok)) {
        return Err("a dev plugin folder is not an absolute path");
    }
    Ok(())
}

fn check_author(value: &Value) -> Result<(), &'static str> {
    match value.as_str() {
        Some("") | None => Ok(()),
        Some(author) => {
            if flash_plugin_protocol::manifest::id_ok(&format!("{author}/a")) {
                Ok(())
            } else {
                Err("author must use lowercase letters, digits, or - (1-32 characters)")
            }
        }
    }
}

fn check_create_folder(value: &Value) -> Result<(), &'static str> {
    match value.as_str() {
        Some("") | None => Ok(()),
        Some(path) if folder_ok(path) => Ok(()),
        Some(_) => Err("create_folder is not an absolute path"),
    }
}

fn check_editor(value: &Value) -> Result<(), &'static str> {
    match value.as_str() {
        Some("") | None => Ok(()),
        Some(id) if id.len() <= 64 && !id.chars().any(char::is_control) => Ok(()),
        Some(_) => Err("editor id is invalid"),
    }
}
