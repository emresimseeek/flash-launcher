//! The v1 messages: a strict JSON-RPC 2.0 subset without batches.
//!
//! Flash sends the requests `start`, `query` and `action` and the notifications `cancel`,
//! `settingsChanged` and `shutdown`; a plugin sends one response per request and the
//! notifications `loading` and `log`. A query's id is its query number, `start`'s is `"start"`, an
//! action's is `"a<n>"`.

use std::collections::BTreeMap;
use std::fmt;

#[cfg(feature = "schema")]
use schemars::JsonSchema;
use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use crate::capability::CapCancelParams;
use crate::limits::{MAX_ID, ROWS_PER_REPLY};
use crate::menu::{ActionOrigin, InputParams, MenuBarParams, MenuBarResult, MenuId};
use crate::pages::{FormValues, Layout, Recipient};
use crate::rich_ui::{EmptyView, HudParams, ListFilter, Pagination, ToastParams};
use crate::row::{ActionResult, FollowUp, Lenient, LenientObject, QueryResult, Row};

/// The plugin API this Flash speaks; a plugin.json `api` above it is refused.
pub const API_VERSION: &str = "1.0";

/// The `jsonrpc` member: always `"2.0"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub enum JsonRpc {
    /// JSON-RPC 2.0.
    #[default]
    #[serde(rename = "2.0")]
    V2,
}

/// The id of `start`: always `"start"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub enum StartId {
    /// The one `start` of a process.
    #[default]
    #[serde(rename = "start")]
    Start,
}

/// An action's id, `"a<n>"`, with n counting from 1 per process.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ActionId(pub u64);

impl fmt::Display for ActionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "a{}", self.0)
    }
}

impl ActionId {
    /// Reads `"a<n>"` with n from 1 to the largest id; anything else is not an action id.
    #[must_use]
    pub fn parse(text: &str) -> Option<ActionId> {
        let digits = text.strip_prefix('a')?;
        if digits.is_empty()
            || digits.starts_with('0')
            || !digits.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        let n: u64 = digits.parse().ok()?;
        (n <= MAX_ID).then_some(ActionId(n))
    }
}

impl Serialize for ActionId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for ActionId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<ActionId, D::Error> {
        let text = <std::borrow::Cow<'de, str>>::deserialize(deserializer)?;
        ActionId::parse(&text).ok_or_else(|| de::Error::custom("an action id is \"a<n>\""))
    }
}

#[cfg(feature = "schema")]
impl JsonSchema for ActionId {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "ActionId".into()
    }
    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({ "type": "string", "pattern": "^a[1-9][0-9]*$" })
    }
}

/// A form submit's id, `"f<n>"`, with n counting from 1 per process.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SubmitId(pub u64);

impl fmt::Display for SubmitId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "f{}", self.0)
    }
}

impl SubmitId {
    /// Reads `"f<n>"` with n from 1 to the largest id.
    #[must_use]
    pub fn parse(text: &str) -> Option<SubmitId> {
        parse_prefixed_id(text, 'f').map(SubmitId)
    }
}

impl Serialize for SubmitId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for SubmitId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<SubmitId, D::Error> {
        let text = <std::borrow::Cow<'de, str>>::deserialize(deserializer)?;
        SubmitId::parse(&text).ok_or_else(|| de::Error::custom("a submit id is \"f<n>\""))
    }
}

#[cfg(feature = "schema")]
impl JsonSchema for SubmitId {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "SubmitId".into()
    }
    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({ "type": "string", "pattern": "^f[1-9][0-9]*$" })
    }
}

/// A recipient suggestion request's id, `"g<n>"`, with n counting from 1 per process.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SuggestId(pub u64);

impl fmt::Display for SuggestId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "g{}", self.0)
    }
}

impl SuggestId {
    /// Reads `"g<n>"` with n from 1 to the largest id.
    #[must_use]
    pub fn parse(text: &str) -> Option<SuggestId> {
        parse_prefixed_id(text, 'g').map(SuggestId)
    }
}

impl Serialize for SuggestId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for SuggestId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<SuggestId, D::Error> {
        let text = <std::borrow::Cow<'de, str>>::deserialize(deserializer)?;
        SuggestId::parse(&text).ok_or_else(|| de::Error::custom("a suggest id is \"g<n>\""))
    }
}

#[cfg(feature = "schema")]
impl JsonSchema for SuggestId {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "SuggestId".into()
    }
    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({ "type": "string", "pattern": "^g[1-9][0-9]*$" })
    }
}

fn parse_prefixed_id(text: &str, prefix: char) -> Option<u64> {
    let digits = text.strip_prefix(prefix)?;
    if digits.is_empty() || digits.starts_with('0') || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let n: u64 = digits.parse().ok()?;
    (n <= MAX_ID).then_some(n)
}

/// Any id Flash sends: `"start"`, a query number, an action id, a submit id, or a suggest id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RequestId {
    /// `"start"`.
    Start,
    /// A query number.
    Query(u64),
    /// `"a<n>"`.
    Action(ActionId),
    /// `"f<n>"`.
    Submit(SubmitId),
    /// `"g<n>"`.
    Suggest(SuggestId),
    /// `"m<n>"`.
    Menu(MenuId),
}

impl Serialize for RequestId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            RequestId::Start => serializer.serialize_str("start"),
            RequestId::Query(n) => serializer.serialize_u64(*n),
            RequestId::Action(a) => a.serialize(serializer),
            RequestId::Submit(f) => f.serialize(serializer),
            RequestId::Suggest(g) => g.serialize(serializer),
            RequestId::Menu(m) => m.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for RequestId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<RequestId, D::Error> {
        match WireId::deserialize(deserializer)? {
            WireId::Number(n) => Ok(RequestId::Query(n)),
            WireId::Text(text) if text == "start" => Ok(RequestId::Start),
            WireId::Text(text) => ActionId::parse(&text)
                .map(RequestId::Action)
                .or_else(|| SubmitId::parse(&text).map(RequestId::Submit))
                .or_else(|| SuggestId::parse(&text).map(RequestId::Suggest))
                .or_else(|| MenuId::parse(&text).map(RequestId::Menu))
                .ok_or_else(|| de::Error::custom("not an id Flash sends")),
        }
    }
}

#[cfg(feature = "schema")]
impl JsonSchema for RequestId {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "RequestId".into()
    }
    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "anyOf": [
                { "type": "integer", "minimum": 0, "maximum": MAX_ID },
                { "type": "string" }
            ]
        })
    }
}

/// An id exactly as a plugin wrote it: an integer up to [`MAX_ID`] or a string. A fraction, a
/// negative number, a larger integer or any other type fails, which makes the envelope broken.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WireId<'a> {
    /// An integer id.
    Number(u64),
    /// A string id.
    Text(std::borrow::Cow<'a, str>),
}

impl<'de: 'a, 'a> Deserialize<'de> for WireId<'a> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<WireId<'a>, D::Error> {
        struct IdVisitor<'a>(std::marker::PhantomData<&'a ()>);
        impl<'de: 'a, 'a> Visitor<'de> for IdVisitor<'a> {
            type Value = WireId<'a>;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an integer id up to 2^53-1 or a string id")
            }
            fn visit_u64<E: de::Error>(self, n: u64) -> Result<WireId<'a>, E> {
                if n > MAX_ID {
                    return Err(E::custom("an id above 2^53-1"));
                }
                Ok(WireId::Number(n))
            }
            fn visit_i64<E: de::Error>(self, n: i64) -> Result<WireId<'a>, E> {
                u64::try_from(n)
                    .map_err(|_| E::custom("a negative id"))
                    .and_then(|n| self.visit_u64(n))
            }
            fn visit_f64<E: de::Error>(self, _: f64) -> Result<WireId<'a>, E> {
                Err(E::custom("an id with a fraction or an exponent"))
            }
            fn visit_borrowed_str<E: de::Error>(self, s: &'de str) -> Result<WireId<'a>, E> {
                Ok(WireId::Text(std::borrow::Cow::Borrowed(s)))
            }
            fn visit_str<E: de::Error>(self, s: &str) -> Result<WireId<'a>, E> {
                Ok(WireId::Text(std::borrow::Cow::Owned(s.to_owned())))
            }
            fn visit_string<E: de::Error>(self, s: String) -> Result<WireId<'a>, E> {
                Ok(WireId::Text(std::borrow::Cow::Owned(s)))
            }
        }
        deserializer.deserialize_any(IdVisitor(std::marker::PhantomData))
    }
}

/// The OS a plugin runs on, sent in `start`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum Os {
    /// macOS.
    Macos,
    /// Windows.
    Windows,
}

impl Os {
    /// The OS this build runs on; any other unix counts as macOS, the protocol's only unix.
    #[must_use]
    pub const fn current() -> Os {
        if cfg!(windows) {
            Os::Windows
        } else {
            Os::Macos
        }
    }

    /// The lowercase protocol name (`"macos"` or `"windows"`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Os::Macos => "macos",
            Os::Windows => "windows",
        }
    }

    /// Parses `"macos"` or `"windows"` (exact lowercase).
    #[must_use]
    pub fn parse(text: &str) -> Option<Os> {
        match text {
            "macos" => Some(Os::Macos),
            "windows" => Some(Os::Windows),
            _ => None,
        }
    }

    /// User-facing message when a plugin is restricted to the other OS.
    #[must_use]
    pub const fn other_os_message(self) -> &'static str {
        match self {
            Os::Macos => "This plugin is made for Windows only.",
            Os::Windows => "This plugin is made for macOS only.",
        }
    }
}

/// `start`'s params.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct StartParams {
    /// The plugin API Flash speaks, `"1.0"`.
    pub api: String,
    /// Flash's build version.
    pub flash: String,
    /// The OS.
    pub os: Os,
    /// The plugin's own writable folder, which is also its working directory.
    pub data_dir: String,
    /// The plugin's settings.
    pub settings: Map<String, Value>,
    /// After this many milliseconds unsettled, the TS runner sends `loading` for a query itself.
    pub loading_ms: u64,
    /// View layouts and page kinds this Flash draws (empty when plugin views are disabled).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub views: Vec<String>,
    /// Action kinds this Flash performs for this plugin under its host policy.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<String>,
    /// Live host environment snapshot (`theme`, `locale`, `timezone`, `hourCycle`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub env: Option<crate::system_caps::EnvInfo>,
}

/// `query`'s params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct QueryParams {
    /// The search text, at most 1024 bytes, or 16 KiB once this scope's reply asked for
    /// `multiline` input; may be empty.
    pub text: String,
    /// Optional command id when the plugin declares `commands[]`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// Optional positional inline argument values passed when opening this command.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    /// Optional selected header dropdown filter value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter: Option<String>,
    /// Optional cursor token when loading the next page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
    /// Optional dynamic `Page::List` page id when querying a pushed list page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view: Option<String>,
}

/// `action`'s params: which row, page, or menu item's `run` action to perform.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct ActionParams {
    /// Where the action came from (`"scope"` when omitted, or `"menu"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<ActionOrigin>,
    /// Optional command id when triggered inside a declared command scope.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// The row's id (empty for a page's or menu item's action).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub row: String,
    /// The page's id when triggered from a pushed page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view: Option<String>,
    /// The `run` action's id.
    pub action: String,
    /// The `run` action's data, when it had any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

/// `submit`'s params: validated form values for a pushed form page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct SubmitParams {
    /// The form page's id.
    pub view: String,
    /// Field id -> typed value (`description` fields omitted).
    pub values: FormValues,
}

/// `submit`'s result.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct SubmitResult {
    /// Follow-up action to perform.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "schema", schemars(with = "Option<FollowUp>"))]
    pub then: Option<LenientObject<FollowUp>>,
    /// Optional single-line status message shown after `then`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// Optional brief floating HUD text shown after `then`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hud: Option<String>,
    /// Per-field validation errors returned by the plugin (field id -> single-line message).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub errors: BTreeMap<String, String>,
}

/// `suggest`'s params: live recipient suggestions for a `recipients` field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct SuggestParams {
    /// The form page's id.
    pub view: String,
    /// The recipients field's id.
    pub field: String,
    /// Current token text being typed (0-256 bytes).
    pub text: String,
}

/// One suggestion item answered by `suggest`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct SuggestItem {
    /// Display title (1-256 bytes).
    pub title: String,
    /// Recipient value to insert.
    pub value: Recipient,
}

/// `suggest`'s result.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct SuggestResult {
    /// Up to 20 suggestions.
    #[serde(default)]
    pub items: Vec<SuggestItem>,
}

/// The requests Flash sends; each gets exactly one response.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(tag = "method", rename_all = "camelCase")]
pub enum Request {
    /// The first message of every process.
    Start {
        /// `"2.0"`.
        jsonrpc: JsonRpc,
        /// `"start"`.
        id: StartId,
        /// What the plugin needs to know.
        params: StartParams,
    },
    /// Rows for a text.
    Query {
        /// `"2.0"`.
        jsonrpc: JsonRpc,
        /// The query number.
        id: u64,
        /// The text.
        params: QueryParams,
    },
    /// Perform a row or page's `run` action.
    Action {
        /// `"2.0"`.
        jsonrpc: JsonRpc,
        /// `"a<n>"`.
        id: ActionId,
        /// The row/view and the action.
        params: ActionParams,
    },
    /// Submit a form page's values.
    Submit {
        /// `"2.0"`.
        jsonrpc: JsonRpc,
        /// `"f<n>"`.
        id: SubmitId,
        /// The form id and values.
        params: SubmitParams,
    },
    /// Ask for recipient suggestions while typing in a `recipients` field.
    Suggest {
        /// `"2.0"`.
        jsonrpc: JsonRpc,
        /// `"g<n>"`.
        id: SuggestId,
        /// The form id, field id, and typed text.
        params: SuggestParams,
    },
    /// Ask the plugin for its menu-bar / tray item.
    MenuBar {
        /// `"2.0"`.
        jsonrpc: JsonRpc,
        /// `"m<n>"`.
        id: MenuId,
        /// Why Flash asked for a fresh menu.
        params: MenuBarParams,
    },
    /// Invoke a `noView` or scheduled plugin command.
    Command {
        /// `"2.0"`.
        jsonrpc: JsonRpc,
        /// `"a<n>"`.
        id: ActionId,
        /// Target command, positional args, and trigger source.
        params: crate::commands::CommandRunParams,
    },
}

/// `cancel`'s params.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct CancelParams {
    /// The request to give up; it still gets its one response.
    pub id: RequestId,
}

/// `settingsChanged`'s params.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct SettingsParams {
    /// Every setting's current value.
    pub settings: Map<String, Value>,
}

/// Params with no members, `{}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct EmptyParams {}

/// The notifications Flash sends; never answered.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(tag = "method", rename_all = "camelCase")]
pub enum FlashNotification {
    /// Give up a request; its response still follows.
    Cancel {
        /// `"2.0"`.
        jsonrpc: JsonRpc,
        /// Which request.
        params: CancelParams,
    },
    /// The settings changed; sent when the plugin declared `handlesSettingsChanged: true`.
    SettingsChanged {
        /// `"2.0"`.
        jsonrpc: JsonRpc,
        /// The new values.
        params: SettingsParams,
    },
    /// Host environment (`theme`, `locale`, `timezone`, `hourCycle`) changed while running.
    EnvChanged {
        /// `"2.0"`.
        jsonrpc: JsonRpc,
        /// Updated environment snapshot.
        params: crate::system_caps::EnvInfo,
    },
    /// Exit now; stdin closes right after.
    Shutdown {
        /// `"2.0"`.
        jsonrpc: JsonRpc,
        /// `{}`.
        params: EmptyParams,
    },
    /// Deliver or clear invoke-time selection/clipboard input.
    Input {
        /// `"2.0"`.
        jsonrpc: JsonRpc,
        /// `{ source, text, editable? }` to set, `{}` to clear.
        params: InputParams,
    },
}

/// `loading`'s params.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct LoadingParams {
    /// A query (`u64`) or menu-bar (`"m<n>"`) request in flight; its wait grows to the loading cap.
    pub id: RequestId,
}

/// A `log` message's level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    /// Debug.
    Debug,
    /// Info.
    Info,
    /// Warning.
    Warn,
    /// Error.
    Error,
}

impl LogLevel {
    /// The level's wire name, which is also its source column in the plugin log.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            LogLevel::Debug => "debug",
            LogLevel::Info => "info",
            LogLevel::Warn => "warn",
            LogLevel::Error => "error",
        }
    }
}

/// `log`'s params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct LogParams {
    /// How serious.
    pub level: LogLevel,
    /// The text, kept only in the plugin's own log in developer mode.
    pub message: String,
}

/// `update`'s params: stale-then-fresh rows published while a query is in flight.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct UpdateParams {
    /// The in-flight query id.
    pub id: u64,
    /// Preliminary rows to display while the final response is still pending.
    #[cfg_attr(feature = "schema", schemars(with = "Vec<Row>"))]
    pub rows: Lenient<Row, ROWS_PER_REPLY>,
    /// Optional view layout for the updated rows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<Layout>,
    /// Optional header filter dropdown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter: Option<ListFilter>,
    /// Optional rich empty state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub empty_view: Option<EmptyView>,
    /// Optional cursor pagination metadata.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pagination: Option<Pagination>,
    /// Optional row id promoted to the top Hero header.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hero: Option<String>,
    /// Optional responsive window size preset (`default`, `studio`, or `browser`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<crate::pages::WindowPreset>,
    /// Optional multi-filter header groups (up to 4).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub filters: Vec<ListFilter>,
    /// Optional semantic backdrop token.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backdrop: Option<crate::visuals::BackdropToken>,
    /// Optional block-level progress bar.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<crate::visuals::BlockProgress>,
    /// Requests multiline query input (up to 16 KiB).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub multiline: bool,
}

/// The notifications a plugin sends; never answered.
#[expect(
    clippy::large_enum_variant,
    reason = "UpdateParams carries optional API 1.0 layout/backdrop/progress metadata"
)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(tag = "method", rename_all = "camelCase")]
pub enum PluginNotification {
    /// A query takes longer; its wait grows to the loading cap.
    Loading {
        /// `"2.0"`.
        jsonrpc: JsonRpc,
        /// Which query.
        params: LoadingParams,
    },
    /// A line for the plugin's own log.
    Log {
        /// `"2.0"`.
        jsonrpc: JsonRpc,
        /// Level and text.
        params: LogParams,
    },
    /// Preliminary rows for an in-flight query.
    Update {
        /// `"2.0"`.
        jsonrpc: JsonRpc,
        /// Query id and rows.
        params: UpdateParams,
    },
    /// Cancel an in-flight plugin-originated capability request.
    Cancel {
        /// `"2.0"`.
        jsonrpc: JsonRpc,
        /// Capability request id.
        params: CapCancelParams,
    },
    /// Show or update a non-blocking launcher toast.
    Toast {
        /// `"2.0"`.
        jsonrpc: JsonRpc,
        /// Toast parameters.
        params: ToastParams,
    },
    /// Show a brief floating HUD.
    Hud {
        /// `"2.0"`.
        jsonrpc: JsonRpc,
        /// HUD parameters.
        params: HudParams,
    },
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's skip_serializing_if passes a reference"
)]
fn is_false(value: &bool) -> bool {
    !*value
}

/// The reply to `start`; unknown members are ignored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct StartResult {
    /// True when the plugin handles `settingsChanged` notifications without restarting.
    #[serde(default, skip_serializing_if = "is_false")]
    pub handles_settings_changed: bool,
}

/// A response to `start`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct StartResponse {
    /// `"2.0"`.
    pub jsonrpc: JsonRpc,
    /// `"start"`.
    pub id: StartId,
    /// `{}`.
    pub result: StartResult,
}

/// A response to a query.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct QueryResponse {
    /// `"2.0"`.
    pub jsonrpc: JsonRpc,
    /// The query number, echoed.
    pub id: u64,
    /// The rows.
    pub result: QueryResult,
}

/// A response to an action.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct ActionResponse {
    /// `"2.0"`.
    pub jsonrpc: JsonRpc,
    /// The action id, echoed.
    pub id: ActionId,
    /// What Flash does next.
    pub result: ActionResult,
}

/// A response to a form submit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct SubmitResponse {
    /// `"2.0"`.
    pub jsonrpc: JsonRpc,
    /// The submit id, echoed.
    pub id: SubmitId,
    /// Follow-up, message, or field errors.
    pub result: SubmitResult,
}

/// A response to a recipient suggest request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct SuggestResponse {
    /// `"2.0"`.
    pub jsonrpc: JsonRpc,
    /// The suggest id, echoed.
    pub id: SuggestId,
    /// Suggestion items.
    pub result: SuggestResult,
}

/// A response to a `menuBar` request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct MenuBarResponse {
    /// `"2.0"`.
    pub jsonrpc: JsonRpc,
    /// The menu request id, echoed.
    pub id: MenuId,
    /// The menu bar status and items.
    pub result: MenuBarResult,
}

/// The `error` member of an error response.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct ErrorObject {
    /// One of [`error_code`]'s values.
    pub code: i64,
    /// Kept only in the plugin's own log, cut at 4 KiB.
    pub message: String,
    /// Anything more; ignored by Flash.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

/// The error codes a plugin or capability reply may answer.
pub mod error_code {
    /// The request was cancelled (as LSP's `RequestCancelled`).
    pub const CANCELLED: i64 = -32800;
    /// The handler failed.
    pub const INTERNAL: i64 = -32603;
    /// Bad params.
    pub const INVALID_PARAMS: i64 = -32602;
    /// Unknown method.
    pub const METHOD_NOT_FOUND: i64 = -32601;
    /// A policy rule refused the request (host, address, path, or action).
    pub const DENIED: i64 = -32001;
    /// A size, key count, or storage/file quota was exceeded.
    pub const QUOTA: i64 = -32002;
    /// Network failure (DNS, connect, TLS, timeout, or reset).
    pub const NETWORK: i64 = -32003;
    /// Concurrency limit, write rate limit, or thread spawn limit reached.
    pub const BUSY: i64 = -32004;
    /// Precompiled code does not match the running helper's engine hash.
    pub const STALE_CODE: i64 = -32005;
    /// Requested file or folder does not exist.
    pub const NOT_FOUND: i64 = -32006;
    /// Plugin requires the user to sign in (or sign in again) before obtaining an access token.
    pub const SIGN_IN_REQUIRED: i64 = -32007;

    /// Symbolic name for a capability or protocol error code.
    #[must_use]
    pub const fn name(code: i64) -> Option<&'static str> {
        match code {
            CANCELLED => Some("CANCELLED"),
            INTERNAL => Some("INTERNAL"),
            INVALID_PARAMS => Some("INVALID_PARAMS"),
            METHOD_NOT_FOUND => Some("METHOD_NOT_FOUND"),
            DENIED => Some("DENIED"),
            QUOTA => Some("QUOTA"),
            NETWORK => Some("NETWORK"),
            BUSY => Some("BUSY"),
            STALE_CODE => Some("STALE_CODE"),
            NOT_FOUND => Some("NOT_FOUND"),
            SIGN_IN_REQUIRED => Some("SIGN_IN_REQUIRED"),
            _ => None,
        }
    }
}

/// An error response to any request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct ErrorResponse {
    /// `"2.0"`.
    pub jsonrpc: JsonRpc,
    /// The request's id, echoed.
    pub id: RequestId,
    /// What went wrong.
    pub error: ErrorObject,
}

/// Every response a plugin sends. The shapes overlap (`{"result":{}}` answers both `start` and an
/// action), so Flash decodes a response by the kind of the request its id names, never by shape.
#[expect(
    clippy::large_enum_variant,
    reason = "QueryResponse carries optional API 1.0 layout/backdrop/progress metadata"
)]
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(untagged)]
pub enum Response {
    /// To `start`.
    Start(StartResponse),
    /// To a query.
    Query(QueryResponse),
    /// To an action.
    Action(ActionResponse),
    /// To a form submit.
    Submit(SubmitResponse),
    /// To a recipient suggest request.
    Suggest(SuggestResponse),
    /// To a `menuBar` request.
    MenuBar(MenuBarResponse),
    /// To any request.
    Error(ErrorResponse),
}

/// Every v1 message, the root of the messages schema.
#[cfg(feature = "schema")]
#[derive(JsonSchema)]
#[serde(untagged)]
pub enum Message {
    /// Flash to plugin, answered.
    Request(Request),
    /// Flash to plugin, never answered.
    FlashNotification(FlashNotification),
    /// Plugin to Flash, never answered.
    PluginNotification(PluginNotification),
    /// Plugin to Flash, one per request.
    Response(Response),
}

#[cfg(test)]
#[path = "message_tests.rs"]
mod tests;
