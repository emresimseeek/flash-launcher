//! Setting schemas, core-owned sections and value validators.

use super::parse::SettingsSnapshot;
use super::value::{Table, Value};
use crate::abi::SettingKind;
use crate::hotkey;
use crate::plugins::fallbacks::FALLBACKS_SCHEMA;
use crate::shortcuts::{folded_alias, valid_item_key};

/// An extra rule for one setting: `Err` carries the reason, never the value.
pub type SettingCheck = fn(&Value) -> Result<(), &'static str>;

/// Where item keys live inside a synced setting's value, for portable record-id translation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemRefs {
    /// The setting value carries no item keys.
    None,
    /// Array elements are item keys (for example `[home] pins`, `[fallbacks] order`).
    ListValues,
    /// Map keys are item keys (for example `[commands] hotkeys`, `[commands] aliases`).
    MapKeys,
}

/// Whether and how a setting participates in account sync.
///
/// Required on every [`SettingDescriptor`] with no default so each new key declares its security
/// boundary at compile time: any key holding a path, folder, origin, proxy, permission grant,
/// device id, or logging/trust switch must be [`SyncRule::Never`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncRule {
    /// Synced per OS under `setting/<os>/<section>.<key>`.
    Sync {
        /// Where item keys live inside the value for portable reference translation.
        refs: ItemRefs,
    },
    /// Synced, but an arriving `true` value is offered rather than enabled silently.
    Offer,
    /// Device-local state or security boundary; never synced.
    Never,
}

impl SyncRule {
    /// Shorthand for a plain preference synced without item-key translation.
    pub const PLAIN: Self = Self::Sync {
        refs: ItemRefs::None,
    };
}

/// One setting a plugin declares.
#[derive(Debug)]
pub struct SettingDescriptor {
    /// The key inside the section, for example `"developer_mode"`.
    pub key: &'static str,
    /// Its value type.
    pub kind: SettingKind,
    /// The default as a TOML value fragment, for example `"false"`.
    pub default: &'static str,
    /// One sentence, shown by the UIs and written as a comment in the default file.
    pub doc: &'static str,
    /// An extra rule (range, non-empty) checked after the kind; the error says why, never the value.
    pub check: Option<SettingCheck>,
    /// Whether this setting syncs, is offered, or stays device-local.
    pub sync: SyncRule,
}

/// A rule across the keys of one section, checked after the per-key checks on the effective
/// values: `Err((key, reason))` names the key to point at and says why, never the value.
pub type SectionCheck = fn(&Table) -> Result<(), (&'static str, &'static str)>;

/// A plugin's `[section]` and its keys in declared order.
#[derive(Debug)]
pub struct Schema {
    /// The section name, for example `"core"`.
    pub section: &'static str,
    /// The keys, in the order the file and the UIs show them.
    pub settings: &'static [SettingDescriptor],
    /// A rule across keys of the section, if any.
    pub check: Option<SectionCheck>,
}

/// The core's own section.
pub const CORE_SCHEMA: Schema = Schema {
    section: "core",
    settings: &[
        SettingDescriptor {
            key: "developer_mode",
            kind: SettingKind::Bool,
            default: "false",
            doc: "Write debug detail to the log file while flash runs.",
            check: None,
            sync: SyncRule::Never,
        },
        // Ranking is a core service, so its switch lives in [core].
        SettingDescriptor {
            key: "learning",
            kind: SettingKind::Bool,
            default: "true",
            doc: "Learn from what you open to rank results first.",
            check: None,
            sync: SyncRule::PLAIN,
        },
    ],
    check: None,
};

/// The core-owned `[commands]` section: read by the shortcuts service, because
/// aliases and hotkeys name items of every plugin.
pub const COMMANDS_SCHEMA: Schema = Schema {
    section: "commands",
    settings: &[
        SettingDescriptor {
            key: "launcher_hotkey",
            kind: SettingKind::String,
            default: "\"alt+Space\"",
            doc: "The shortcut that opens flash.",
            check: Some(check_launcher),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "hotkeys",
            kind: SettingKind::StringMap,
            default: "{}",
            doc: "Shortcuts that run one item each, as item key = shortcut.",
            check: Some(check_hotkeys),
            sync: SyncRule::Sync {
                refs: ItemRefs::MapKeys,
            },
        },
        SettingDescriptor {
            key: "aliases",
            kind: SettingKind::StringListMap,
            default: "{}",
            doc: "Short names that put one item first, as item key = [names].",
            check: Some(check_aliases),
            sync: SyncRule::Sync {
                refs: ItemRefs::MapKeys,
            },
        },
    ],
    check: Some(check_commands),
};

/// The core-owned `[ui]` section: how the apps draw the window. The core only checks the values.
pub const UI_SCHEMA: Schema = Schema {
    section: "ui",
    settings: &[
        SettingDescriptor {
            key: "appearance",
            kind: SettingKind::String,
            default: "\"system\"",
            doc: "Light or dark look: \"system\", \"light\" or \"dark\".",
            check: Some(check_appearance),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "window_mode",
            kind: SettingKind::String,
            default: "\"expanded\"",
            doc: "The empty window: \"expanded\" shows pinned and suggested items, \"compact\" only the search field.",
            check: Some(check_window_mode),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "suggestions",
            kind: SettingKind::Bool,
            default: "true",
            doc: "Suggest apps and commands you open often in the empty window.",
            check: None,
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "suggestion_count",
            kind: SettingKind::Integer,
            default: "6",
            doc: "How many suggestions the empty window shows, 1 to 12.",
            check: Some(check_suggestion_count),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "theme",
            kind: SettingKind::String,
            default: "\"default\"",
            doc: "Curated look: \"system\" (follows the system light or dark mode), \"default\" (Space Black, dark), \"light\" (Warm Cream), \"midnight\", \"nord\", \"warm_paper\", \"high_contrast\", \"sunset\" or \"flash_classic\"; an app that lacks a theme shows its default.",
            check: Some(check_theme),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "accent",
            kind: SettingKind::String,
            default: "\"default\"",
            doc: "Accent colour: \"default\", \"windows\" (the live system accent), \"ember\", \"blue\", \"purple\", \"pink\", \"red\", \"orange\", \"yellow\", \"green\" or \"graphite\".",
            check: Some(check_accent),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "window_size",
            kind: SettingKind::String,
            default: "\"default\"",
            doc: "Launcher window size: \"compact\", \"default\" or \"large\".",
            check: Some(check_window_size),
            sync: SyncRule::PLAIN,
        },
    ],
    check: None,
};

/// Most pins the empty window shows; a longer list would push suggestions off the panel.
pub const MAX_PINS: usize = 20;
/// Most hidden suggestions; each one costs a set lookup every time the empty window is built.
pub const MAX_HIDDEN: usize = 500;
/// Most disabled items; each entry is one slot in a sorted list rebuilt per change, never per key.
pub const MAX_DISABLED: usize = 500;
/// Most root sources that can be listed in `[root] sources_off`: covers every built-in and store source.
pub const MAX_SOURCES_OFF: usize = 32;
/// Longest source name in `[root] sources_off`, matching the plugin-name cap of an item key.
const MAX_SOURCE_NAME_BYTES: usize = 64;
/// Most suggestions one empty window asks for; fits one screenful without scrolling past the panel.
pub const MAX_SUGGESTIONS: i64 = 12;
/// Upper bound for keeping a root search open after the panel hides.
pub const MAX_POP_TO_ROOT_SECONDS: i64 = 180;
/// Longest macOS input source id stored in `[launcher] input_source_macos`.
pub const MAX_INPUT_SOURCE_ID_BYTES: usize = 256;

/// The core-owned `[home]` section: what the empty window pins and what it never suggests.
pub const HOME_SCHEMA: Schema = Schema {
    section: "home",
    settings: &[
        SettingDescriptor {
            key: "pins",
            kind: SettingKind::StringList,
            default: "[]",
            doc: "Items shown first in the empty window, in order, as item keys.",
            check: Some(check_pins),
            sync: SyncRule::Sync {
                refs: ItemRefs::ListValues,
            },
        },
        SettingDescriptor {
            key: "hidden",
            kind: SettingKind::StringList,
            default: "[]",
            doc: "Items the empty window never suggests, as item keys; typing still finds them.",
            check: Some(check_hidden),
            sync: SyncRule::Sync {
                refs: ItemRefs::ListValues,
            },
        },
    ],
    check: None,
};

/// The core-owned `[root]` section: root sources, root matching sensitivity and disabled items.
pub const ROOT_SCHEMA: Schema = Schema {
    section: "root",
    settings: &[
        SettingDescriptor {
            key: "sources_off",
            kind: SettingKind::StringList,
            default: "[]",
            doc: "Sources whose rows the root list leaves out, by name; their own scopes, commands and hotkeys still work.",
            check: Some(check_sources_off),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "sensitivity",
            kind: SettingKind::String,
            default: "\"low\"",
            doc: "How closely a root result must match: \"low\" takes letters in order anywhere and one typo, \"high\" only letters in a row.",
            check: Some(check_sensitivity),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "disabled",
            kind: SettingKind::StringList,
            default: "[]",
            doc: "Items the root list and the empty window never show, as item keys; an alias, a hotkey or a link still reaches them.",
            check: Some(check_disabled),
            sync: SyncRule::Sync {
                refs: ItemRefs::ListValues,
            },
        },
    ],
    check: None,
};

/// The core-owned `[launcher]` section: how the apps open and move. The core only checks the values.
pub const LAUNCHER_SCHEMA: Schema = Schema {
    section: "launcher",
    settings: &[
        SettingDescriptor {
            key: "navigation_keys",
            kind: SettingKind::String,
            default: "\"standard\"",
            doc: if cfg!(target_os = "linux") {
                "Extra keys that move the selection: \"standard\" is Control-N and Control-P; \"vim\" adds Control-J and Control-K."
            } else {
                "Extra keys that move the selection: \"standard\" is macOS's Control-N and Control-P; \"vim\" adds Control-J and Control-K."
            },
            check: Some(check_navigation_keys),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "show_on",
            kind: SettingKind::String,
            default: "\"mouse\"",
            doc: "The screen Flash opens on: the one with the mouse, the one with the window you work in, or the main screen.",
            check: Some(check_show_on),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "pop_to_root_seconds",
            kind: SettingKind::Integer,
            default: "0",
            doc: "Seconds Flash keeps your search after it closes without running anything; 0 starts fresh every time.",
            check: Some(check_pop_to_root_seconds),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "input_source_macos",
            kind: SettingKind::String,
            default: "\"\"",
            doc: if cfg!(target_os = "linux") {
                "Keyboard layout input source id (ignored on this computer)."
            } else {
                "The keyboard layout Flash switches to while it is open on a Mac, by input source id; empty keeps yours."
            },
            check: Some(check_input_source_macos),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "escape_behavior",
            kind: SettingKind::String,
            default: "\"back\"",
            doc: "What pressing Escape does inside a nested view: \"back\" steps back first; \"close\" closes Flash and pops to root immediately.",
            check: Some(check_escape_behavior),
            sync: SyncRule::PLAIN,
        },
    ],
    check: None,
};

fn one_of(value: &Value, allowed: &[&str], why: &'static str) -> Result<(), &'static str> {
    if allowed.contains(&value.as_str().unwrap_or_default()) {
        Ok(())
    } else {
        Err(why)
    }
}

fn check_appearance(value: &Value) -> Result<(), &'static str> {
    one_of(
        value,
        &["system", "light", "dark"],
        "must be \"system\", \"light\" or \"dark\"",
    )
}

fn check_theme(value: &Value) -> Result<(), &'static str> {
    one_of(
        value,
        &[
            "system",
            "default",
            "flash_classic",
            "midnight",
            "sunset",
            "light",
            "nord",
            "warm_paper",
            "high_contrast",
        ],
        "must be \"system\", \"default\", \"light\", \"midnight\", \"nord\", \"warm_paper\", \"high_contrast\", \"sunset\" or \"flash_classic\"",
    )
}

fn check_accent(value: &Value) -> Result<(), &'static str> {
    one_of(
        value,
        &[
            "default", "windows", "ember", "blue", "purple", "pink", "red", "orange", "yellow",
            "green", "graphite",
        ],
        "must be \"default\", \"windows\", \"ember\", \"blue\", \"purple\", \"pink\", \"red\", \"orange\", \"yellow\", \"green\" or \"graphite\"",
    )
}

fn check_window_size(value: &Value) -> Result<(), &'static str> {
    one_of(
        value,
        &["compact", "default", "large"],
        "must be \"compact\", \"default\" or \"large\"",
    )
}

fn check_window_mode(value: &Value) -> Result<(), &'static str> {
    one_of(
        value,
        &["expanded", "compact"],
        "must be \"expanded\" or \"compact\"",
    )
}

fn check_navigation_keys(value: &Value) -> Result<(), &'static str> {
    one_of(
        value,
        &["standard", "vim"],
        "must be \"standard\" or \"vim\"",
    )
}

fn check_escape_behavior(value: &Value) -> Result<(), &'static str> {
    one_of(value, &["back", "close"], "must be \"back\" or \"close\"")
}

fn check_show_on(value: &Value) -> Result<(), &'static str> {
    one_of(
        value,
        &["mouse", "active_window", "primary"],
        "must be \"mouse\", \"active_window\" or \"primary\"",
    )
}

fn check_pop_to_root_seconds(value: &Value) -> Result<(), &'static str> {
    match value.as_integer() {
        Some(n) if (0..=MAX_POP_TO_ROOT_SECONDS).contains(&n) => Ok(()),
        _ => Err("must be 0 to 180"),
    }
}

fn check_input_source_macos(value: &Value) -> Result<(), &'static str> {
    let s = value.as_str().unwrap_or_default();
    if s.len() > MAX_INPUT_SOURCE_ID_BYTES {
        return Err("input source id is longer than 256 bytes");
    }
    if s.chars().any(char::is_control) {
        return Err("input source id contains a control character");
    }
    Ok(())
}

fn check_suggestion_count(value: &Value) -> Result<(), &'static str> {
    match value.as_integer() {
        Some(n) if (1..=MAX_SUGGESTIONS).contains(&n) => Ok(()),
        _ => Err("must be 1 to 12"),
    }
}

/// A list of item keys: at most `cap` entries, each one passing `is_valid`, none twice.
pub(crate) fn check_key_list(
    value: &Value,
    cap: usize,
    too_many: &'static str,
    is_valid: fn(&str) -> bool,
    invalid: &'static str,
) -> Result<(), &'static str> {
    let items = value.as_array().unwrap_or_default();
    if items.len() > cap {
        return Err(too_many);
    }
    let mut seen = std::collections::HashSet::with_capacity(items.len());
    for item in items {
        let key = item.as_str().unwrap_or_default();
        if !is_valid(key) {
            return Err(invalid);
        }
        if !seen.insert(key) {
            return Err("an item key is listed twice");
        }
    }
    Ok(())
}

const NOT_AN_ITEM_KEY: &str = "an item key is not plugin:id";

fn check_item_key(key: &str) -> Result<(), &'static str> {
    if valid_item_key(key) {
        Ok(())
    } else {
        Err(NOT_AN_ITEM_KEY)
    }
}

fn check_pins(value: &Value) -> Result<(), &'static str> {
    check_key_list(
        value,
        MAX_PINS,
        "at most 20 pins",
        valid_item_key,
        NOT_AN_ITEM_KEY,
    )
}

fn check_hidden(value: &Value) -> Result<(), &'static str> {
    check_key_list(
        value,
        MAX_HIDDEN,
        "at most 500 hidden items",
        valid_item_key,
        NOT_AN_ITEM_KEY,
    )
}

fn valid_source_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_SOURCE_NAME_BYTES
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'))
}

fn check_sources_off(value: &Value) -> Result<(), &'static str> {
    let items = value.as_array().unwrap_or_default();
    if items.len() > MAX_SOURCES_OFF {
        return Err("at most 32 sources");
    }
    let mut seen = std::collections::HashSet::with_capacity(items.len());
    for item in items {
        let name = item.as_str().unwrap_or_default();
        if !valid_source_name(name) {
            return Err("invalid source name");
        }
        if matches!(name, "apps" | "commands") {
            return Err("apps and commands always answer in root");
        }
        if !seen.insert(name) {
            return Err("a source is listed twice");
        }
    }
    Ok(())
}

fn check_sensitivity(value: &Value) -> Result<(), &'static str> {
    one_of(value, &["low", "high"], "must be \"low\" or \"high\"")
}

fn valid_disabled_key(key: &str) -> bool {
    if !valid_item_key(key) {
        return false;
    }
    let prefix = key.split_once(':').map_or("", |(p, _)| p);
    !matches!(prefix, "files" | "clipboard" | "calculator" | "fallbacks")
}

fn check_disabled(value: &Value) -> Result<(), &'static str> {
    check_key_list(
        value,
        MAX_DISABLED,
        "at most 500 disabled items",
        valid_disabled_key,
        "item key cannot be disabled",
    )
}

/// The effective `[root]` values of a snapshot: `(sources_off, sensitivity, disabled)`.
pub(crate) fn root_lists(snapshot: &SettingsSnapshot) -> (Vec<&str>, &str, Vec<&str>) {
    snapshot.section(ROOT_SCHEMA.section).map_or_else(
        || (Vec::new(), "low", Vec::new()),
        |table| {
            let sources_off = string_list(table, "sources_off");
            let sensitivity = table
                .get("sensitivity")
                .and_then(Value::as_str)
                .unwrap_or("low");
            let disabled = string_list(table, "disabled");
            (sources_off, sensitivity, disabled)
        },
    )
}

/// The strings of the list `key` of a settings table, in file order; none when it is missing.
pub(crate) fn string_list<'a>(table: &'a Table, key: &str) -> Vec<&'a str> {
    table
        .get(key)
        .and_then(Value::as_array)
        .unwrap_or_default()
        .iter()
        .filter_map(Value::as_str)
        .collect()
}

/// The effective `[home]` lists of a snapshot, in file order.
pub(crate) fn home_lists(snapshot: &SettingsSnapshot) -> (Vec<&str>, Vec<&str>) {
    snapshot.section(HOME_SCHEMA.section).map_or_else(
        || (Vec::new(), Vec::new()),
        |t| (string_list(t, "pins"), string_list(t, "hidden")),
    )
}

/// The effective `[fallbacks]` lists of a snapshot (`order`, `hidden`), in file order.
pub(crate) fn fallback_lists(snapshot: &SettingsSnapshot) -> (Vec<&str>, Vec<&str>) {
    snapshot.section(FALLBACKS_SCHEMA.section).map_or_else(
        || (Vec::new(), Vec::new()),
        crate::plugins::fallbacks::lists_of,
    )
}

fn check_launcher(value: &Value) -> Result<(), &'static str> {
    hotkey::canonical(value.as_str().unwrap_or_default()).map(|_| ())
}

fn check_hotkeys(value: &Value) -> Result<(), &'static str> {
    let mut seen = std::collections::HashSet::new();
    for (item_key, combo) in value.as_table().into_iter().flatten() {
        check_item_key(item_key)?;
        let canonical = hotkey::canonical(combo.as_str().unwrap_or_default())?;
        if !seen.insert(canonical) {
            return Err("two items share a shortcut");
        }
    }
    Ok(())
}

fn check_aliases(value: &Value) -> Result<(), &'static str> {
    let mut seen = std::collections::HashSet::new();
    for (item_key, names) in value.as_table().into_iter().flatten() {
        check_item_key(item_key)?;
        for name in names.as_array().into_iter().flatten() {
            let folded = folded_alias(name.as_str().unwrap_or_default())?;
            if !seen.insert(folded) {
                return Err("an alias names two items");
            }
        }
    }
    Ok(())
}

fn check_commands(section: &Table) -> Result<(), (&'static str, &'static str)> {
    let launcher = section
        .get("launcher_hotkey")
        .and_then(Value::as_str)
        .and_then(|c| hotkey::canonical(c).ok());
    let clash = section
        .get("hotkeys")
        .and_then(Value::as_table)
        .into_iter()
        .flatten()
        .filter_map(|(_, combo)| combo.as_str().and_then(|c| hotkey::canonical(c).ok()))
        .any(|combo| Some(&combo) == launcher.as_ref());
    if clash {
        return Err(("hotkeys", "a shortcut is the launcher shortcut"));
    }
    Ok(())
}

/// The core-owned `[network]` section: proxy choice for Flash's own calls and box plugins.
pub const NETWORK_SCHEMA: Schema = Schema {
    section: "network",
    settings: &[SettingDescriptor {
        key: "proxy",
        kind: SettingKind::String,
        default: "\"system\"",
        doc: "Proxy for Flash's network requests: \"system\", \"off\", or \"http://host:port\".",
        check: Some(check_network_proxy),
        sync: SyncRule::Never,
    }],
    check: None,
};

/// The core-owned `[cloud]` section: development server origin (active only in developer mode).
pub const CLOUD_SCHEMA: Schema = Schema {
    section: "cloud",
    settings: &[SettingDescriptor {
        key: "origin",
        kind: SettingKind::String,
        default: "\"\"",
        doc: "Development account server origin, read only while core.developer_mode is true.",
        check: Some(check_cloud_origin),
        sync: SyncRule::Never,
    }],
    check: None,
};

/// The core-owned `[sync]` section: device-local switches for account sync.
pub const SYNC_SCHEMA: Schema = Schema {
    section: "sync",
    settings: &[
        SettingDescriptor {
            key: "enabled",
            kind: SettingKind::Bool,
            default: "false",
            doc: "Sync settings, shortcuts, snippets, quicklinks and the plugin list with your Flash account.",
            check: None,
            sync: SyncRule::Never,
        },
        SettingDescriptor {
            key: "settings",
            kind: SettingKind::Bool,
            default: "true",
            doc: "Sync settings, aliases, hotkeys and pins.",
            check: None,
            sync: SyncRule::Never,
        },
        SettingDescriptor {
            key: "snippets",
            kind: SettingKind::Bool,
            default: "true",
            doc: "Sync snippets.",
            check: None,
            sync: SyncRule::Never,
        },
        SettingDescriptor {
            key: "quicklinks",
            kind: SettingKind::Bool,
            default: "true",
            doc: "Sync quicklinks.",
            check: None,
            sync: SyncRule::Never,
        },
        SettingDescriptor {
            key: "plugins",
            kind: SettingKind::Bool,
            default: "true",
            doc: "Sync the plugins and optional features you installed.",
            check: None,
            sync: SyncRule::Never,
        },
    ],
    check: None,
};

fn check_network_proxy(v: &Value) -> Result<(), &'static str> {
    let Value::String(s) = v else {
        return Err("expected a string");
    };
    flash_http::parse_network_proxy_setting(s).map(|_| ())
}

fn check_cloud_origin(v: &Value) -> Result<(), &'static str> {
    let Value::String(s) = v else {
        return Err("expected a string");
    };
    crate::cloud::origin::validate_development_origin_setting(s)
}

#[cfg(test)]
mod limit_text_pins {
    use super::{
        COMMANDS_SCHEMA, MAX_HIDDEN, MAX_INPUT_SOURCE_ID_BYTES, MAX_PINS, MAX_POP_TO_ROOT_SECONDS,
        MAX_SUGGESTIONS, check_hidden, check_input_source_macos, check_pins,
        check_pop_to_root_seconds, check_suggestion_count,
    };
    use crate::hotkey::{self, MAX_COMBO_BYTES, MAX_FUNCTION_KEY};
    use crate::plugins::clipboard::{CLIPBOARD_SCHEMA, MAX_ID_BYTES};
    use crate::plugins::snippets::{
        DEFAULT_EXPAND, DEFAULT_PASTE_THRESHOLD, MAX_PASTE_THRESHOLD, SNIPPETS_SCHEMA,
    };
    use crate::settings::Value;
    use crate::shortcuts::{DEFAULT_LAUNCHER, MAX_ALIAS_BYTES, folded_alias};

    #[test]
    fn settings_and_schema_limit_texts_match_constants() {
        assert_eq!(
            check_suggestion_count(&Value::Integer(0)),
            Err(format!("must be 1 to {MAX_SUGGESTIONS}").as_str())
        );
        let too_many_pins = Value::Array(vec![Value::String("apps:a".into()); MAX_PINS + 1]);
        assert_eq!(
            check_pins(&too_many_pins),
            Err(format!("at most {MAX_PINS} pins").as_str())
        );
        let too_many_hidden = Value::Array(vec![Value::String("apps:a".into()); MAX_HIDDEN + 1]);
        assert_eq!(
            check_hidden(&too_many_hidden),
            Err(format!("at most {MAX_HIDDEN} hidden items").as_str())
        );
        assert_eq!(
            COMMANDS_SCHEMA.settings[0].default,
            format!("\"{DEFAULT_LAUNCHER}\"")
        );
        assert_eq!(
            check_pop_to_root_seconds(&Value::Integer(MAX_POP_TO_ROOT_SECONDS + 1)),
            Err(format!("must be 0 to {MAX_POP_TO_ROOT_SECONDS}").as_str())
        );
        assert_eq!(
            check_input_source_macos(&Value::String("a".repeat(MAX_INPUT_SOURCE_ID_BYTES + 1))),
            Err(
                format!("input source id is longer than {MAX_INPUT_SOURCE_ID_BYTES} bytes")
                    .as_str()
            )
        );
    }

    #[test]
    fn shortcut_hotkey_snippet_and_clipboard_limit_texts_match_constants() {
        assert_eq!(
            folded_alias(""),
            Err(format!("an alias is 1 to {MAX_ALIAS_BYTES} bytes").as_str())
        );
        assert_eq!(
            hotkey::canonical(""),
            Err(format!("a shortcut is 1 to {MAX_COMBO_BYTES} bytes").as_str())
        );
        assert_eq!(
            hotkey::canonical("KeyK"),
            Err(format!(
                "a shortcut needs a modifier unless it is F1-F{MAX_FUNCTION_KEY} or PrintScreen"
            )
            .as_str())
        );

        let check_threshold = SNIPPETS_SCHEMA.settings[0].check.unwrap();
        assert_eq!(
            check_threshold(&Value::Integer(0)),
            Err(format!("must be between 1 and {MAX_PASTE_THRESHOLD}").as_str())
        );
        assert_eq!(
            SNIPPETS_SCHEMA.settings[0].default,
            DEFAULT_PASTE_THRESHOLD.to_string()
        );
        assert_eq!(
            SNIPPETS_SCHEMA.settings[1].default,
            DEFAULT_EXPAND.to_string()
        );

        let check_ignored = CLIPBOARD_SCHEMA.settings[0].check.unwrap();
        let bad_app = Value::Array(vec![Value::String("a".repeat(MAX_ID_BYTES + 1))]);
        assert_eq!(
            check_ignored(&bad_app),
            Err(format!("an app id is empty or longer than {MAX_ID_BYTES} bytes").as_str())
        );
    }
}
