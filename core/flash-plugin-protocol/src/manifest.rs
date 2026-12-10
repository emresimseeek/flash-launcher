//! plugin.json: its fields and every rule that needs no file system.
//!
//! Whether a path resolves inside the folder (links resolved) needs the file system, so the host
//! checks that after [`Manifest::check`].

use std::collections::{BTreeMap, HashSet};
use std::path::{Component, Path};

#[cfg(feature = "schema")]
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::commands::CommandSpec;
use crate::limits::{
    MENU_INTERVAL_MAX_MINUTES, MENU_INTERVAL_MIN_MINUTES, SECRET_VALUE_BYTES, SETTING_TEXT_BYTES,
};
use crate::menu::InputSource;
use crate::message::{API_VERSION, Os};
use crate::pages::WindowPreset;

#[path = "manifest_checks.rs"]
mod manifest_checks;

/// A plugin's plugin.json. Unknown fields are ignored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct Manifest {
    /// `author/name`, each part `[a-z0-9][a-z0-9-]{0,31}`.
    pub id: String,
    /// 1-64 bytes.
    pub name: String,
    /// 1-32 bytes.
    pub version: String,
    /// At most 256 bytes.
    #[serde(default)]
    pub description: String,
    /// At most 64 bytes.
    #[serde(default)]
    pub author: String,
    /// The lowest plugin API it needs, `"1.0"`.
    pub api: String,
    /// Optional OS restriction (`"macos"`, `"windows"`); absent means both.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platforms: Option<Vec<String>>,
    /// 1-16 letters, digits or `-`; typed in the root list it ranks the plugin first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keyword: Option<String>,
    /// A PNG inside the folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// `"node"`, together with `main`; or leave it out and give `exec`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime: Option<Runtime>,
    /// A `.ts`, `.mts` or `.mjs` file inside the folder, run by Node.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub main: Option<String>,
    /// The program per OS, inside the folder; a missing key means no build for that OS.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exec: Option<ExecPaths>,
    /// What it reaches; informational for local plugins.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permissions: Option<Permissions>,
    /// Its settings; their defaults are sent in `start`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub settings: Vec<Setting>,
    /// Optional menu-bar (macOS) or tray (Windows) item declaration.
    #[serde(default, rename = "menuBar", skip_serializing_if = "Option::is_none")]
    pub menu_bar: Option<MenuBar>,
    /// Optional OAuth sign-in declaration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oauth: Option<ManifestOAuth>,
    /// Multi-command declarations (at most 32).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub commands: Vec<CommandSpec>,
    /// When true, typing `<keyword><space>` in the root launcher enters the plugin scope immediately
    /// without pressing Enter (opt-in for read-only instant commands only).
    #[serde(default)]
    pub instant: bool,
    /// Optional responsive launcher window size preset (`default`, `studio`, or `browser`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<WindowPreset>,
}

fn default_true() -> bool {
    true
}

fn default_space() -> String {
    " ".to_owned()
}

/// OAuth sign-in declaration in `plugin.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ManifestOAuth {
    /// Registration id (`"google-calendar"`, `"microsoft"`, `"slack"`, `"notion"`, `"linear"`,
    /// `"github"`, `"spotify"`, or `"custom"`).
    pub registration: String,
    /// Requested OAuth scopes (empty allowed for `"notion"`).
    #[serde(default)]
    pub scopes: Vec<String>,
    /// When true (default), the plugin requires sign-in before running.
    #[serde(default = "default_true")]
    pub required: bool,
    /// Optional key of a declared `text` setting supplying the user's own Client ID.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_id_setting: Option<String>,
    /// Custom OAuth endpoints (only with `registration == "custom"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom: Option<ManifestOAuthCustom>,
}

/// Custom PKCE OAuth endpoints declared by a community plugin (`registration == "custom"`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ManifestOAuthCustom {
    /// HTTPS authorization endpoint URL.
    pub authorize: String,
    /// HTTPS token endpoint URL.
    pub token: String,
    /// Optional HTTPS revocation endpoint URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revoke: Option<String>,
    /// Optional static client ID (1..=128 printable ASCII; alternative to `clientIdSetting`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,
    /// Separator used when joining `scopes` (defaults to `" "`).
    #[serde(default = "default_space")]
    pub scope_separator: String,
}

/// Optional menu-bar / tray item declaration in `plugin.json`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct MenuBar {
    /// Optional periodic refresh interval in minutes (`5..=1440`). Absent means on-demand only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interval_minutes: Option<u32>,
    /// Optional monochrome template PNG inside the plugin folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

/// The runtime a `main` file runs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum Runtime {
    /// Node.js 24.12 or newer.
    Node,
}

/// An exec plugin's program per OS.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct ExecPaths {
    /// The macOS program.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub macos: Option<String>,
    /// The Windows program.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub windows: Option<String>,
}

/// Opt-in local network endpoints (`host:port`), split into loopback vs LAN so loopback-only
/// plugins never trigger macOS's Local Network TCC prompt.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct LocalNetworkPermissions {
    /// Loopback `host:port` endpoints (`127.0.0.1:11434`, `localhost:8080`, `[::1]:3000`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub loopback: Vec<String>,
    /// Private LAN `host:port` endpoints (`192.168.1.50:8123`, `nas.local:8080`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lan: Vec<String>,
}

impl LocalNetworkPermissions {
    /// True when neither `loopback` nor `lan` lists any endpoints.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.loopback.is_empty() && self.lan.is_empty()
    }
}

pub use crate::data_caps::DataPermission;
pub use crate::system_caps::SystemPermission;

/// What a plugin says it reaches.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct Permissions {
    /// Hosts.
    #[serde(default)]
    pub network: Vec<String>,
    /// Folders.
    #[serde(default)]
    pub files: Vec<String>,
    /// Invoke-time input sources (`"selection"` and/or `"clipboard"`), enforced for every plugin.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub input: Vec<InputSource>,
    /// Permission to run measured network transfers (`ctx.transfer`).
    #[serde(default, skip_serializing_if = "is_false")]
    pub measure: bool,
    /// Opt-in local loopback and/or private LAN `host:port` endpoints.
    #[serde(
        default,
        rename = "localNetwork",
        skip_serializing_if = "Option::is_none"
    )]
    pub local_network: Option<LocalNetworkPermissions>,
    /// Opt-in least-privilege system & desktop capabilities.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub system: Vec<SystemPermission>,
    /// Opt-in least-privilege Flash personal-data & utility capabilities.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub data: Vec<DataPermission>,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's skip_serializing_if passes a reference"
)]
fn is_false(value: &bool) -> bool {
    !*value
}

/// One setting.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct Setting {
    /// 1-64 bytes, unique in the manifest.
    pub key: String,
    /// What kind of value.
    #[serde(rename = "type")]
    pub kind: SettingKind,
    /// Its label, 1-256 bytes.
    pub title: String,
    /// Sent in `start` when given; its type follows `type`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<Value>,
    /// For `choice`: the values to pick from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub choices: Option<Vec<String>>,
    /// Must be entered by the user before the plugin can run (unless a default is given).
    #[serde(default, skip_serializing_if = "is_false")]
    pub required: bool,
    /// One-line help text under the control, at most 256 bytes, no control characters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Empty-field hint for `text`, `secret`, and `number`, at most 64 bytes, no control characters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placeholder: Option<String>,
}

/// Why a setting value is refused by [`Setting::accepts`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueRefusal {
    /// The JSON value type does not match the setting's `type`.
    WrongType,
    /// A text or secret string contains a NUL byte.
    ContainsNul,
    /// A secret string is empty.
    EmptySecret,
    /// A text or secret string exceeds its maximum byte length.
    TooLong {
        /// Maximum allowed length in bytes.
        max_bytes: usize,
    },
    /// A number is not finite.
    NonFiniteNumber,
    /// A choice value is not in the setting's `choices` list.
    UnknownChoice,
}

impl ValueRefusal {
    /// Short, user-facing error message without echoing the refused value.
    #[must_use]
    pub const fn message(self) -> &'static str {
        match self {
            ValueRefusal::WrongType => "value does not match setting type",
            ValueRefusal::ContainsNul => "value must not contain NUL",
            ValueRefusal::EmptySecret => "secret value must not be empty",
            ValueRefusal::TooLong { .. } => "value exceeds maximum length",
            ValueRefusal::NonFiniteNumber => "number must be finite",
            ValueRefusal::UnknownChoice => "value is not one of the declared choices",
        }
    }
}

impl Setting {
    /// Validates a candidate JSON value against this setting's type and caps.
    pub fn accepts(&self, value: &Value) -> Result<(), ValueRefusal> {
        match self.kind {
            SettingKind::Text => {
                let s = value.as_str().ok_or(ValueRefusal::WrongType)?;
                if s.contains('\0') {
                    return Err(ValueRefusal::ContainsNul);
                }
                if s.len() > SETTING_TEXT_BYTES {
                    return Err(ValueRefusal::TooLong {
                        max_bytes: SETTING_TEXT_BYTES,
                    });
                }
                Ok(())
            }
            SettingKind::Secret => {
                let s = value.as_str().ok_or(ValueRefusal::WrongType)?;
                if s.is_empty() {
                    return Err(ValueRefusal::EmptySecret);
                }
                if s.contains('\0') {
                    return Err(ValueRefusal::ContainsNul);
                }
                if s.len() > SECRET_VALUE_BYTES {
                    return Err(ValueRefusal::TooLong {
                        max_bytes: SECRET_VALUE_BYTES,
                    });
                }
                Ok(())
            }
            SettingKind::Number => {
                let n = value.as_f64().ok_or(ValueRefusal::WrongType)?;
                if !n.is_finite() {
                    return Err(ValueRefusal::NonFiniteNumber);
                }
                Ok(())
            }
            SettingKind::Toggle => {
                if value.is_boolean() {
                    Ok(())
                } else {
                    Err(ValueRefusal::WrongType)
                }
            }
            SettingKind::Choice => {
                let s = value.as_str().ok_or(ValueRefusal::WrongType)?;
                let valid = self
                    .choices
                    .as_ref()
                    .is_some_and(|choices| choices.iter().any(|c| c == s));
                if valid {
                    Ok(())
                } else {
                    Err(ValueRefusal::UnknownChoice)
                }
            }
        }
    }
}

/// A setting's value kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum SettingKind {
    /// A string.
    Text,
    /// A string kept secret.
    Secret,
    /// A number.
    Number,
    /// A boolean.
    Toggle,
    /// One of `choices`.
    Choice,
}

/// Why a manifest is refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// A field breaks its rule; the reason names the field, never a path.
    Invalid {
        /// The field.
        field: &'static str,
        /// What is wrong with it.
        reason: &'static str,
    },
    /// Its `api` is above this Flash's; holds the api it asked for.
    NeedsNewerFlash(String),
}

/// What a checked manifest runs on this OS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry<'a> {
    /// `node <runner> <main>`.
    Node {
        /// `main`, relative to the folder.
        main: &'a str,
    },
    /// The program, relative to the folder.
    Exec {
        /// The path.
        program: &'a str,
    },
}

fn invalid(field: &'static str, reason: &'static str) -> Refusal {
    Refusal::Invalid { field, reason }
}

fn id_part_ok(part: &str) -> bool {
    let bytes = part.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 32
        && (bytes[0].is_ascii_lowercase() || bytes[0].is_ascii_digit())
        && bytes
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-')
}

/// Whether `id` has the `author/name` shape.
#[must_use]
pub fn id_ok(id: &str) -> bool {
    id.split_once('/')
        .is_some_and(|(author, name)| id_part_ok(author) && id_part_ok(name))
}

pub use crate::web_url::{is_valid_declared_host, is_valid_hostname};

/// A relative path with no `..`, no root and no prefix: the lexical half of "inside the folder".
#[must_use]
pub fn relative_path_ok(path: &str) -> bool {
    if path.is_empty() || path.contains('\0') {
        return false;
    }
    // Both separators count on every OS, so a manifest reads the same on both.
    let unified = path.replace('\\', "/");
    if unified.starts_with('/') || unified.contains(':') {
        return false;
    }
    Path::new(&unified)
        .components()
        .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
}

fn has_extension(path: &str, allowed: &[&str]) -> bool {
    Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| allowed.iter().any(|a| e.eq_ignore_ascii_case(a)))
}

/// Parses a `"MAJOR.MINOR"` API string.
#[must_use]
pub fn parse_api_version(api: &str) -> Option<(u32, u32)> {
    let (major, minor) = api.split_once('.')?;
    let digits = |p: &str| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit());
    if !digits(major) || !digits(minor) {
        return None;
    }
    Some((major.parse().ok()?, minor.parse().ok()?))
}

fn api_ok(api: &str) -> Result<(), Refusal> {
    let asked = parse_api_version(api).ok_or(invalid("api", "not MAJOR.MINOR"))?;
    let ours = parse_api_version(API_VERSION).ok_or(invalid("api", "not MAJOR.MINOR"))?;
    if asked.0 == 0 {
        return Err(invalid("api", "no such API"));
    }
    if asked > ours {
        return Err(Refusal::NeedsNewerFlash(api.to_owned()));
    }
    Ok(())
}

fn len_ok(text: &str, min: usize, max: usize) -> bool {
    (min..=max).contains(&text.len())
}

pub(crate) fn keyword_ok(keyword: &str) -> bool {
    let count = keyword.chars().count();
    (1..=16).contains(&count) && keyword.chars().all(|c| c.is_alphanumeric() || c == '-')
}

impl Manifest {
    /// Common manifest checks shared by local and box packages.
    pub fn check_common(&self) -> Result<(), Refusal> {
        if !id_ok(&self.id) {
            return Err(invalid(
                "id",
                "not author/name in lowercase letters, digits and -",
            ));
        }
        if !len_ok(&self.name, 1, 64) || self.name.chars().any(char::is_control) {
            return Err(invalid("name", "1-64 bytes without control characters"));
        }
        if !len_ok(&self.version, 1, 32) {
            return Err(invalid("version", "1-32 bytes"));
        }
        if self.description.len() > 256 {
            return Err(invalid("description", "over 256 bytes"));
        }
        if self.author.len() > 64 {
            return Err(invalid("author", "over 64 bytes"));
        }
        api_ok(&self.api)?;
        self.check_platforms()?;
        self.check_menu_bar()?;
        self.check_input_permission()?;
        self.check_local_network_permission()?;
        self.check_system_permissions()?;
        self.check_data_permissions()?;
        self.check_commands()?;
        if let Some(keyword) = &self.keyword
            && !keyword_ok(keyword)
        {
            return Err(invalid("keyword", "1-16 letters, digits or -"));
        }
        if let Some(icon) = &self.icon
            && (!relative_path_ok(icon) || !has_extension(icon, &["png"]))
        {
            return Err(invalid("icon", "a .png path inside the folder"));
        }
        self.check_settings()
    }

    /// Every rule for a local plugin manifest that needs no file system.
    pub fn check(&self) -> Result<(), Refusal> {
        self.check_common()?;
        match (&self.runtime, &self.main, &self.exec) {
            (Some(Runtime::Node), Some(main), None) => {
                if !relative_path_ok(main) || !has_extension(main, &["ts", "mts", "mjs"]) {
                    return Err(invalid(
                        "main",
                        "a .ts, .mts or .mjs path inside the folder",
                    ));
                }
            }
            (None, None, Some(exec)) => {
                for path in [&exec.macos, &exec.windows].into_iter().flatten() {
                    if !relative_path_ok(path) {
                        return Err(invalid("exec", "a path inside the folder"));
                    }
                }
                if self.platforms_exec_missing().is_some() {
                    return Err(invalid(
                        "platforms",
                        "lists an OS for which exec names no program",
                    ));
                }
            }
            (Some(_), None, _) => return Err(invalid("main", "runtime needs main")),
            (None, Some(_), _) => return Err(invalid("runtime", "main needs runtime")),
            _ => return Err(invalid("exec", "exactly one of runtime with main, or exec")),
        }
        Ok(())
    }

    /// Every rule for a box package manifest that needs no file system.
    pub fn check_box(&self) -> Result<(), Refusal> {
        self.check_common()?;
        if self.runtime.is_some() || self.main.is_some() || self.exec.is_some() {
            return Err(invalid(
                "runtime",
                "a box package must not set runtime, main or exec",
            ));
        }
        Ok(())
    }

    /// Validates `commands[]` declarations.
    pub fn check_commands(&self) -> Result<(), Refusal> {
        crate::commands::check_commands(&self.commands)
    }

    /// Validates `permissions.data` for duplicate entries.
    pub fn check_data_permissions(&self) -> Result<(), Refusal> {
        let Some(perms) = &self.permissions else {
            return Ok(());
        };
        let mut seen = HashSet::new();
        for perm in &perms.data {
            if !seen.insert(*perm) {
                return Err(invalid("permissions.data", "duplicate data permission"));
            }
        }
        Ok(())
    }

    /// Validates `permissions.system` for duplicate entries.
    pub fn check_system_permissions(&self) -> Result<(), Refusal> {
        let Some(perms) = &self.permissions else {
            return Ok(());
        };
        let mut seen = HashSet::new();
        for perm in &perms.system {
            if !seen.insert(*perm) {
                return Err(invalid("permissions.system", "duplicate system permission"));
            }
        }
        Ok(())
    }

    fn check_menu_bar(&self) -> Result<(), Refusal> {
        let Some(menu_bar) = &self.menu_bar else {
            return Ok(());
        };
        if let Some(minutes) = menu_bar.interval_minutes
            && !(MENU_INTERVAL_MIN_MINUTES..=MENU_INTERVAL_MAX_MINUTES).contains(&minutes)
        {
            return Err(invalid(
                "menuBar.intervalMinutes",
                "must be between 5 and 1440 minutes",
            ));
        }
        if let Some(icon) = &menu_bar.icon
            && (!relative_path_ok(icon) || !has_extension(icon, &["png"]))
        {
            return Err(invalid("menuBar.icon", "a .png path inside the folder"));
        }
        Ok(())
    }

    fn check_input_permission(&self) -> Result<(), Refusal> {
        let Some(perms) = &self.permissions else {
            return Ok(());
        };
        let mut seen = HashSet::new();
        for source in &perms.input {
            if !seen.insert(*source) {
                return Err(invalid("permissions.input", "duplicate input source"));
            }
        }
        Ok(())
    }

    /// True when this manifest's `platforms` allows `os` (absent means both OSes).
    #[must_use]
    pub fn supports_os(&self, os: Os) -> bool {
        let Some(platforms) = &self.platforms else {
            return true;
        };
        platforms.iter().any(|p| p == os.as_str())
    }

    /// Returns the first OS listed in `platforms` that has no entry in `exec`, if any.
    #[must_use]
    pub fn platforms_exec_missing(&self) -> Option<Os> {
        let platforms = self.platforms.as_ref()?;
        let exec = self.exec.as_ref()?;
        for p in platforms {
            if let Some(os) = Os::parse(p) {
                let present = match os {
                    Os::Macos => exec.macos.is_some(),
                    Os::Windows => exec.windows.is_some(),
                };
                if !present {
                    return Some(os);
                }
            }
        }
        None
    }

    /// Returns an OS present in `exec` that `platforms` leaves out, if any.
    #[must_use]
    pub fn platforms_exec_unused(&self) -> Option<Os> {
        let platforms = self.platforms.as_ref()?;
        let exec = self.exec.as_ref()?;
        if exec.macos.is_some() && !platforms.iter().any(|p| p == "macos") {
            return Some(Os::Macos);
        }
        if exec.windows.is_some() && !platforms.iter().any(|p| p == "windows") {
            return Some(Os::Windows);
        }
        None
    }

    /// What runs on `os`; `None` when exec names no program for it.
    #[must_use]
    pub fn entry(&self, os: Os) -> Option<Entry<'_>> {
        if let Some(main) = &self.main {
            return Some(Entry::Node { main });
        }
        let exec = self.exec.as_ref()?;
        let program = match os {
            Os::Macos => exec.macos.as_deref(),
            Os::Windows => exec.windows.as_deref(),
        }?;
        Some(Entry::Exec { program })
    }

    /// The settings sent in `start`: every given default, by key.
    #[must_use]
    pub fn default_settings(&self) -> Map<String, Value> {
        let sorted: BTreeMap<&str, &Value> = self
            .settings
            .iter()
            .filter_map(|s| s.default.as_ref().map(|d| (s.key.as_str(), d)))
            .collect();
        sorted
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v.clone()))
            .collect()
    }
}
