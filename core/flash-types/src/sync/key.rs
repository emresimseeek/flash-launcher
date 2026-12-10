//! Validated sync item keys and their kind and OS scope.

use std::cmp::Ordering;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::limits::ITEM_KEY_BYTES;
use crate::store::PluginId;

/// Length in lowercase hex characters of a 128-bit record identifier.
const RECORD_ID_HEX_LEN: usize = 32;

/// Category of a synced item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum ItemKind {
    Setting,
    PluginSettings,
    Snippet,
    Quicklink,
    Plugin,
    Note,
    Task,
    /// A kind newer than this crate. Writers never emit it.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl ItemKind {
    /// Wire name in snake case.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Setting => "setting",
            Self::PluginSettings => "plugin_settings",
            Self::Snippet => "snippet",
            Self::Quicklink => "quicklink",
            Self::Plugin => "plugin",
            Self::Note => "note",
            Self::Task => "task",
            Self::Unknown => "unknown",
        }
    }
}

/// Which operating systems a synced item applies to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Scope {
    All,
    Macos,
    Windows,
    /// A scope newer than this crate. Writers never emit it.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl Scope {
    /// Wire name in snake case.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Macos => "macos",
            Self::Windows => "windows",
            Self::Unknown => "unknown",
        }
    }
}

/// Input string is not a valid sync item key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemKeyError(());

impl fmt::Display for ItemKeyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("invalid sync item key")
    }
}

impl std::error::Error for ItemKeyError {}

/// A validated sync item key naming one setting, plugin settings table, snippet, quicklink or
/// installed plugin.
#[derive(Clone)]
pub struct ItemKey {
    raw: String,
    kind: ItemKind,
    scope: Scope,
}

impl ItemKey {
    /// Strict parser for server intake: accepts only the five known key forms.
    pub fn parse(text: &str) -> Result<Self, ItemKeyError> {
        parse_inner(text, false)
    }

    /// Lenient parser for client pull paths: accepts unknown item kinds as [`ItemKind::Unknown`]
    /// with [`Scope::Unknown`] so an older client skips a newer kind instead of failing the page.
    pub fn parse_lenient(text: &str) -> Result<Self, ItemKeyError> {
        parse_inner(text, true)
    }

    /// Full raw key text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.raw
    }

    /// Item kind named by the key's leading segment.
    #[must_use]
    pub const fn kind(&self) -> ItemKind {
        self.kind
    }

    /// OS scope of this item.
    #[must_use]
    pub const fn scope(&self) -> Scope {
        self.scope
    }
}

fn parse_inner(text: &str, allow_unknown_kind: bool) -> Result<ItemKey, ItemKeyError> {
    if text.is_empty() || text.len() > ITEM_KEY_BYTES {
        return Err(ItemKeyError(()));
    }
    // `is_ascii_graphic` accepts 0x21..=0x7E, rejecting spaces, control bytes and non-ASCII.
    if !text.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(ItemKeyError(()));
    }
    if text.split('/').any(str::is_empty) {
        return Err(ItemKeyError(()));
    }

    let Some((head, rest)) = text.split_once('/') else {
        return Err(ItemKeyError(()));
    };

    let (kind, scope) = match head {
        "setting" => (ItemKind::Setting, parse_setting_rest(rest)?),
        "plugin_settings" => (ItemKind::PluginSettings, parse_plugin_settings_rest(rest)?),
        "snippet" => {
            validate_record_id(rest)?;
            (ItemKind::Snippet, Scope::All)
        }
        "quicklink" => {
            validate_record_id(rest)?;
            (ItemKind::Quicklink, Scope::All)
        }
        "plugin" => {
            validate_plugin_segments(rest)?;
            (ItemKind::Plugin, Scope::All)
        }
        "note" => {
            validate_record_id(rest)?;
            (ItemKind::Note, Scope::All)
        }
        "task" => {
            validate_record_id(rest)?;
            (ItemKind::Task, Scope::All)
        }
        _ if allow_unknown_kind => (ItemKind::Unknown, Scope::Unknown),
        _ => return Err(ItemKeyError(())),
    };

    Ok(ItemKey {
        raw: text.to_owned(),
        kind,
        scope,
    })
}

fn parse_os_scope(segment: &str) -> Result<Scope, ItemKeyError> {
    match segment {
        "macos" => Ok(Scope::Macos),
        "windows" => Ok(Scope::Windows),
        _ => Err(ItemKeyError(())),
    }
}

fn parse_setting_rest(rest: &str) -> Result<Scope, ItemKeyError> {
    let Some((os, setting)) = rest.split_once('/') else {
        return Err(ItemKeyError(()));
    };
    if setting.contains('/') {
        return Err(ItemKeyError(()));
    }
    let scope = parse_os_scope(os)?;
    let mut parts = setting.split('.');
    let first = parts.next();
    let second = parts.next();
    if first.is_none_or(str::is_empty)
        || second.is_none_or(str::is_empty)
        || parts.any(str::is_empty)
    {
        return Err(ItemKeyError(()));
    }
    Ok(scope)
}

fn parse_plugin_settings_rest(rest: &str) -> Result<Scope, ItemKeyError> {
    let Some((os, plugin_id)) = rest.split_once('/') else {
        return Err(ItemKeyError(()));
    };
    let scope = parse_os_scope(os)?;
    validate_plugin_segments(plugin_id)?;
    Ok(scope)
}

fn validate_plugin_segments(rest: &str) -> Result<(), ItemKeyError> {
    let Some((author, name)) = rest.split_once('/') else {
        return Err(ItemKeyError(()));
    };
    if name.contains('/') {
        return Err(ItemKeyError(()));
    }
    if PluginId::is_valid_part(author) && PluginId::is_valid_part(name) {
        Ok(())
    } else {
        Err(ItemKeyError(()))
    }
}

fn validate_record_id(id: &str) -> Result<(), ItemKeyError> {
    if id.len() == RECORD_ID_HEX_LEN
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
    {
        Ok(())
    } else {
        Err(ItemKeyError(()))
    }
}

impl fmt::Debug for ItemKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.raw, f)
    }
}

impl fmt::Display for ItemKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.raw)
    }
}

impl PartialEq for ItemKey {
    fn eq(&self, other: &Self) -> bool {
        self.raw == other.raw
    }
}

impl Eq for ItemKey {}

impl PartialOrd for ItemKey {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for ItemKey {
    fn cmp(&self, other: &Self) -> Ordering {
        self.raw.cmp(&other.raw)
    }
}

impl Hash for ItemKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.raw.hash(state);
    }
}

impl FromStr for ItemKey {
    type Err = ItemKeyError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

impl Serialize for ItemKey {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.raw)
    }
}

impl<'de> Deserialize<'de> for ItemKey {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).map_err(serde::de::Error::custom)
    }
}

#[cfg(feature = "openapi")]
impl utoipa::PartialSchema for ItemKey {
    fn schema() -> utoipa::openapi::RefOr<utoipa::openapi::schema::Schema> {
        String::schema()
    }
}

#[cfg(feature = "openapi")]
impl utoipa::ToSchema for ItemKey {}
