//! The NDJSON line protocol spoken between `#flash/testing` and `flash harness`.

use std::fmt;

#[cfg(feature = "schema")]
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use serde_json::{Map, Value};

use crate::menu::{InputSource, MenuBarResult, MenuReason};
use crate::row::{FollowUp, Row};

/// Harness protocol version; bumped whenever a breaking change is made to the harness lines.
pub const HARNESS_VERSION: u32 = 1;

/// Constant harness protocol number `1` on the wire.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HarnessVersion;

impl Serialize for HarnessVersion {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u32(HARNESS_VERSION)
    }
}

impl<'de> Deserialize<'de> for HarnessVersion {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct VersionVisitor;
        impl Visitor<'_> for VersionVisitor {
            type Value = HarnessVersion;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "harness version {HARNESS_VERSION}")
            }

            fn visit_u64<E: de::Error>(self, value: u64) -> Result<Self::Value, E> {
                if value == u64::from(HARNESS_VERSION) {
                    Ok(HarnessVersion)
                } else {
                    Err(E::custom(format!(
                        "expected harness version {HARNESS_VERSION}"
                    )))
                }
            }
        }
        deserializer.deserialize_u64(VersionVisitor)
    }
}

#[cfg(feature = "schema")]
impl JsonSchema for HarnessVersion {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        std::borrow::Cow::Borrowed("HarnessVersion")
    }

    fn json_schema(_gen: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "integer",
            "const": 1
        })
    }
}

/// First line written by `flash harness` on stdout.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct HarnessHello {
    /// Harness protocol version (always `1`).
    pub harness: HarnessVersion,
    /// Installed Flash build version.
    pub flash: String,
}

/// Plugin state reported by the harness.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum HarnessPluginState {
    /// Runs when needed.
    Ready,
    /// Turned off.
    Off,
    /// Disabled after repeated crashes.
    Crashed,
    /// Folder hash changed.
    Changed,
    /// Manifest invalid.
    Invalid,
    /// No Node.js found.
    NoNode,
    /// Node.js older than 24.12.
    OldNode,
    /// No exec build for this OS.
    NoBuildForOs,
    /// Sandboxed plugin's compiled code cache is being built.
    Preparing,
    /// The `flash-box` helper is unavailable.
    NoBox,
    /// A required setting has no value.
    NeedsSetup,
    /// `platforms` leaves out this OS.
    OtherOs,
    /// A Create Plugin folder's code failed to start in developer mode.
    StartFailed,
}

/// Failure marker on a query reply: `true` for a runtime failure, or a short reason string such as
/// `"needs setup"`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(untagged)]
pub enum HarnessFailed {
    /// Generic runtime failure (`true`).
    Flag(bool),
    /// Named failure reason (for example `"needs setup"`).
    Reason(String),
}

/// One request line sent from `#flash/testing` to `flash harness`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum HarnessRequest {
    /// Ask the plugin for rows matching `text`.
    Query {
        /// Request counter echoed in the reply.
        n: u64,
        /// Query text.
        text: String,
    },
    /// Activate action `action` (index into the row's kept actions) on `row` from the last query.
    Run {
        /// Request counter echoed in the reply.
        n: u64,
        /// Row id from the last `query` reply.
        row: String,
        /// Zero-based index into that row's kept `actions`.
        action: usize,
    },
    /// Drain plugin log lines written since the previous `log` call.
    Log {
        /// Request counter echoed in the reply.
        n: u64,
    },
    /// Read the plugin's current state and running flag.
    State {
        /// Request counter echoed in the reply.
        n: u64,
    },
    /// Set one or more plugin setting values (validated with the manifest rules).
    Settings {
        /// Request counter echoed in the reply.
        n: u64,
        /// Candidate values by setting key; `null` clears a value back to its default.
        values: Map<String, Value>,
    },
    /// Ask the plugin for its menu-bar item.
    Menu {
        /// Request counter echoed in the reply.
        n: u64,
        /// Why Flash asked for the menu.
        reason: MenuReason,
    },
    /// Set or clear invoke-time selection/clipboard input for the session.
    Input {
        /// Request counter echoed in the reply.
        n: u64,
        /// Input source (`None` clears the input).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<InputSource>,
        /// UTF-8 text (`None` clears the input).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
        /// Optional `false` when the source cannot take a paste.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        editable: Option<bool>,
    },
}

/// Reply to a `query` request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct HarnessQueryReply {
    /// Echoed request counter.
    pub n: u64,
    /// Checked rows as Flash keeps them.
    pub rows: Vec<Row>,
    /// Elapsed milliseconds from `want`/`refresh` to rows.
    pub ms: u64,
    /// Plugin state after the query.
    pub state: HarnessPluginState,
    /// Present when the query failed or the plugin could not run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed: Option<HarnessFailed>,
}

/// Reply to a `run` request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct HarnessRunReply {
    /// Echoed request counter.
    pub n: u64,
    /// Follow-up action (or the non-`run` action itself, returned without calling the plugin).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub then: Option<FollowUp>,
    /// Whether the plugin requested a refresh.
    pub refresh: bool,
    /// Refreshed rows when `refresh` is true and a prior `query` existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rows: Option<Vec<Row>>,
    /// Present and true when the action failed or the plugin left `ready`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed: Option<bool>,
}

/// Reply to a `log` request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct HarnessLogReply {
    /// Echoed request counter.
    pub n: u64,
    /// Plugin log lines since the previous `log` call.
    pub lines: Vec<String>,
}

/// Reply to a `state` request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct HarnessStateReply {
    /// Echoed request counter.
    pub n: u64,
    /// Current plugin state.
    pub state: HarnessPluginState,
    /// Whether the plugin process is currently running.
    pub running: bool,
}

/// Reply to a `settings` request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct HarnessSettingsReply {
    /// Echoed request counter.
    pub n: u64,
    /// Present when one or more setting values were refused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed: Option<String>,
}

/// Reply to a `menu` request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct HarnessMenuReply {
    /// Echoed request counter.
    pub n: u64,
    /// Checked menu-bar reply, absent when the request failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub menu: Option<MenuBarResult>,
    /// Present and true when the menu request failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed: Option<bool>,
}

/// Reply to an `input` request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct HarnessInputReply {
    /// Echoed request counter.
    pub n: u64,
    /// Present when the input was refused (for example undeclared source or over cap).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed: Option<String>,
}

/// Error reply when a request refers to an unknown row or out-of-range action index.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct HarnessErrorReply {
    /// Echoed request counter.
    pub n: u64,
    /// Error description.
    pub error: String,
}

/// One reply line written by `flash harness`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(untagged)]
pub enum HarnessReply {
    /// Reply to `query`.
    Query(HarnessQueryReply),
    /// Reply to `run`.
    Run(HarnessRunReply),
    /// Reply to `log`.
    Log(HarnessLogReply),
    /// Reply to `state`.
    State(HarnessStateReply),
    /// Reply to `settings`.
    Settings(HarnessSettingsReply),
    /// Reply to `menu`.
    Menu(HarnessMenuReply),
    /// Reply to `input`.
    Input(HarnessInputReply),
    /// Request error.
    Error(HarnessErrorReply),
}

/// Root schema type covering every line on the harness stream.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(untagged)]
pub enum HarnessMessage {
    /// Initial handshake line.
    Hello(HarnessHello),
    /// Request from `#flash/testing`.
    Request(HarnessRequest),
    /// Reply from `flash harness`.
    Reply(HarnessReply),
}
