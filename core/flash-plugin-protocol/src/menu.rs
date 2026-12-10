//! Menu-bar items, menu actions, and invoke-time input notifications.
//!
//! A `menuBar` reply's `items` and each submenu's `items` are decoded one element at a time: a
//! malformed item, a disallowed `pasteText` action, a nested submenu, or an item past the 64-item
//! cap is dropped and counted without failing the whole reply.

use std::fmt;

#[cfg(feature = "schema")]
use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use serde_json::Value;
use serde_json::value::RawValue;

use crate::decode::Broken;
use crate::limits::{
    CLIP_TEXT_BYTES, MAX_ID, MENU_ITEMS_MAX, MENU_TEXT_BYTES, MENU_TITLE_BYTES, MENU_TOOLTIP_BYTES,
    QUERY_TEXT_BYTES, RUN_DATA_BYTES, RUN_ID_BYTES,
};
use crate::row::{Lenient, LenientObject, box_path_ok, cut, is_object, path_ok, url_ok};

/// A `menuBar` request's id, `"m<n>"`, with `n` counting from 1 per process.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct MenuId(pub u64);

impl fmt::Display for MenuId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "m{}", self.0)
    }
}

impl MenuId {
    /// Reads `"m<n>"` with `n` from 1 to [`MAX_ID`]; anything else is not a menu id.
    #[must_use]
    pub fn parse(text: &str) -> Option<MenuId> {
        let digits = text.strip_prefix('m')?;
        if digits.is_empty()
            || digits.starts_with('0')
            || !digits.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        let n: u64 = digits.parse().ok()?;
        (n <= MAX_ID).then_some(MenuId(n))
    }
}

impl Serialize for MenuId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for MenuId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<MenuId, D::Error> {
        let text = <std::borrow::Cow<'de, str>>::deserialize(deserializer)?;
        MenuId::parse(&text).ok_or_else(|| de::Error::custom("a menu id is \"m<n>\""))
    }
}

#[cfg(feature = "schema")]
impl JsonSchema for MenuId {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "MenuId".into()
    }
    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({ "type": "string", "pattern": "^m[1-9][0-9]*$" })
    }
}

/// Why Flash asked the plugin for a fresh menu-bar item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum MenuReason {
    /// Scheduled interval elapsed.
    Interval,
    /// The user opened the menu or the plugin's scope.
    Open,
    /// The user turned the menu-bar item on with no stored snapshot.
    Enable,
    /// A menu `run` action replied with `refresh: true`.
    Action,
    /// A hot reload updated a Create Plugin folder.
    Reload,
    /// Automatic single retry after a timeout or error reply.
    Retry,
}

impl MenuReason {
    /// Wire string for this reason.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            MenuReason::Interval => "interval",
            MenuReason::Open => "open",
            MenuReason::Enable => "enable",
            MenuReason::Action => "action",
            MenuReason::Reload => "reload",
            MenuReason::Retry => "retry",
        }
    }
}

/// `menuBar`'s params.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct MenuBarParams {
    /// Why Flash asked for a fresh menu.
    pub reason: MenuReason,
}

/// Where an `action` request originated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum ActionOrigin {
    /// A row or pushed page in the launcher scope (default when omitted).
    #[default]
    Scope,
    /// An item in the plugin's menu-bar or tray menu.
    Menu,
}

/// Where invoke-time input text came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum InputSource {
    /// Selected text in the frontmost application.
    Selection,
    /// Newest text entry in Flash's clipboard history.
    Clipboard,
}

impl InputSource {
    /// Wire string for this source.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            InputSource::Selection => "selection",
            InputSource::Clipboard => "clipboard",
        }
    }
}

/// `input` notification params: `{ source, text, editable? }` to set, or `{}` to clear.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct InputParams {
    /// Source of the text; absent on clear.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<InputSource>,
    /// UTF-8 text up to 256 KiB; absent on clear.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Set to `Some(false)` only when the app knows the source cannot take a paste.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub editable: Option<bool>,
}

/// Action attached to a menu item. `pasteText` is intentionally absent because a menu has no
/// chosen target application.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum MenuAction {
    /// Open an `http:`, `https:` or `mailto:` URL.
    OpenUrl {
        /// Destination URL.
        url: String,
    },
    /// Open a local file (refused for sandboxed box plugins).
    OpenFile {
        /// Absolute file path.
        path: String,
    },
    /// Reveal a file in the OS file manager.
    RevealFile {
        /// Absolute path (local) or relative files-dir path (box).
        path: String,
    },
    /// Copy plain text to the clipboard.
    CopyText {
        /// UTF-8 text up to 256 KiB.
        text: String,
    },
    /// Copy an image file to the clipboard.
    CopyImage {
        /// Image path (absolute for local, relative for box).
        path: String,
    },
    /// Copy a file reference to the clipboard.
    CopyFile {
        /// File path (absolute for local, relative for box).
        path: String,
    },
    /// Open the plugin's scope with the given search text.
    SetQuery {
        /// Search text up to 1024 bytes.
        text: String,
    },
    /// Call the plugin's `menuAction` handler.
    Run {
        /// Action identifier, 1-128 bytes.
        id: String,
        /// Optional JSON payload up to 4 KiB serialized.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        data: Option<Value>,
    },
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's skip_serializing_if passes a reference"
)]
fn is_false(value: &bool) -> bool {
    !*value
}

/// One raw menu item on the wire.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum MenuItem {
    /// A clickable (or disabled when `action` is absent) menu item.
    Item {
        /// Item title, cut to 256 bytes.
        title: String,
        /// Optional subtitle, cut to 256 bytes.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        subtitle: Option<String>,
        /// Displays a checkmark when true.
        #[serde(default, skip_serializing_if = "is_false")]
        checked: bool,
        /// Disables the item when true.
        #[serde(default, skip_serializing_if = "is_false")]
        disabled: bool,
        /// Action performed on click; absent renders the item disabled.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "schema", schemars(with = "Option<MenuAction>"))]
        action: Option<LenientObject<MenuAction>>,
    },
    /// A non-interactive section header.
    Section {
        /// Section title, cut to 256 bytes.
        title: String,
    },
    /// A visual separator line.
    Separator {},
    /// A submenu one level deep; nested submenus inside it are dropped.
    Submenu {
        /// Submenu title, cut to 256 bytes.
        title: String,
        /// Child items (decoded leniently).
        #[serde(default, skip_serializing_if = "Lenient::is_empty")]
        #[cfg_attr(feature = "schema", schemars(with = "Vec<MenuItem>"))]
        items: Lenient<MenuItem, MENU_ITEMS_MAX>,
    },
}

// Internally tagged enums buffer into serde Content, which cannot deserialize `&RawValue` inside
// `Lenient` or `LenientObject`. Deserializing through a flat struct avoids buffering.
impl<'de> Deserialize<'de> for MenuItem {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct RawMenuItem {
            kind: String,
            #[serde(default)]
            title: Option<String>,
            #[serde(default)]
            subtitle: Option<String>,
            #[serde(default)]
            checked: bool,
            #[serde(default)]
            disabled: bool,
            #[serde(default)]
            action: Option<LenientObject<MenuAction>>,
            #[serde(default)]
            items: Lenient<MenuItem, MENU_ITEMS_MAX>,
        }
        let raw = RawMenuItem::deserialize(deserializer)?;
        match raw.kind.as_str() {
            "item" => Ok(MenuItem::Item {
                title: raw.title.ok_or_else(|| de::Error::missing_field("title"))?,
                subtitle: raw.subtitle,
                checked: raw.checked,
                disabled: raw.disabled,
                action: raw.action,
            }),
            "section" => Ok(MenuItem::Section {
                title: raw.title.ok_or_else(|| de::Error::missing_field("title"))?,
            }),
            "separator" => Ok(MenuItem::Separator {}),
            "submenu" => Ok(MenuItem::Submenu {
                title: raw.title.ok_or_else(|| de::Error::missing_field("title"))?,
                items: raw.items,
            }),
            _ => Err(de::Error::unknown_variant(
                &raw.kind,
                &["item", "section", "separator", "submenu"],
            )),
        }
    }
}

/// Raw `menuBar` reply on the wire.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct MenuBarResult {
    /// Short status text beside the menu-bar icon, cut to 64 bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Hover tooltip (and tray label on Windows), cut to 256 bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<String>,
    /// Top-level menu items.
    #[serde(default, skip_serializing_if = "Lenient::is_empty")]
    #[cfg_attr(feature = "schema", schemars(with = "Vec<MenuItem>"))]
    pub items: Lenient<MenuItem, MENU_ITEMS_MAX>,
    /// When true, hides the status item until the next non-hidden reply.
    #[serde(default, skip_serializing_if = "is_false")]
    pub hidden: bool,
}

/// Checked menu item stored in memory and persisted to `menu.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum CheckedMenuItem {
    /// Interactive or disabled item.
    Item {
        /// Checked title.
        title: String,
        /// Optional checked subtitle.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        subtitle: Option<String>,
        /// Checkmark state.
        #[serde(default, skip_serializing_if = "is_false")]
        checked: bool,
        /// Disabled state (also true when `action` is `None`).
        #[serde(default, skip_serializing_if = "is_false")]
        disabled: bool,
        /// Validated action.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        action: Option<MenuAction>,
    },
    /// Non-interactive section header.
    Section {
        /// Checked title.
        title: String,
    },
    /// Visual separator.
    Separator,
    /// Submenu with flat child items (never containing another submenu).
    Submenu {
        /// Checked title.
        title: String,
        /// Checked child items.
        items: Vec<CheckedMenuItem>,
    },
}

/// Checked `menuBar` reply, ready for the host, core snapshot ring, and `menu.json` persistence.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CheckedMenuBar {
    /// Status title (empty string if absent).
    #[serde(default)]
    pub title: String,
    /// Tooltip text (empty string if absent).
    #[serde(default)]
    pub tooltip: String,
    /// Checked top-level items (total count including submenu children is at most `MENU_ITEMS_MAX`).
    #[serde(default)]
    pub items: Vec<CheckedMenuItem>,
    /// True when the plugin asked to hide its status item.
    #[serde(default, skip_serializing_if = "is_false")]
    pub hidden: bool,
    /// Items dropped during decoding or validation (not persisted).
    #[serde(skip)]
    pub dropped_items: usize,
    /// Items skipped past the 64-item cap (not persisted).
    #[serde(skip)]
    pub skipped_items: usize,
    /// First decode or check error message for the plugin log (not persisted).
    #[serde(skip)]
    pub first_error: Option<String>,
}

fn check_menu_action(action: &MenuAction, is_box: bool) -> Result<(), &'static str> {
    match action {
        MenuAction::OpenUrl { url } => url_ok(url).then_some(()).ok_or("url"),
        MenuAction::OpenFile { path } => {
            if is_box {
                return Err("kind");
            }
            path_ok(path).then_some(()).ok_or("path")
        }
        MenuAction::RevealFile { path }
        | MenuAction::CopyImage { path }
        | MenuAction::CopyFile { path } => {
            let ok = if is_box {
                box_path_ok(path)
            } else {
                path_ok(path)
            };
            ok.then_some(()).ok_or("path")
        }
        MenuAction::CopyText { text } => {
            (text.len() <= CLIP_TEXT_BYTES).then_some(()).ok_or("text")
        }
        MenuAction::SetQuery { text } => {
            (text.len() <= QUERY_TEXT_BYTES).then_some(()).ok_or("text")
        }
        MenuAction::Run { id, data } => {
            if id.is_empty() || id.len() > RUN_ID_BYTES {
                return Err("id");
            }
            if let Some(data) = data
                && serde_json::to_string(data).map_or(true, |s| s.len() > RUN_DATA_BYTES)
            {
                return Err("data");
            }
            Ok(())
        }
    }
}

fn sanitize_menu_text(mut text: String, max_bytes: usize) -> String {
    text = text.replace(['\r', '\n', '\0'], " ");
    cut(&mut text, max_bytes);
    text
}

struct MenuBudget {
    used: usize,
    dropped: usize,
    skipped: usize,
    first_error: Option<String>,
}

impl MenuBudget {
    fn note_error(&mut self, msg: String) {
        if self.first_error.is_none() {
            self.first_error = Some(msg);
        }
    }

    fn check_item(
        &mut self,
        item: MenuItem,
        allow_submenu: bool,
        is_box: bool,
    ) -> Option<CheckedMenuItem> {
        if self.used >= MENU_ITEMS_MAX {
            self.skipped += 1;
            return None;
        }
        match item {
            MenuItem::Item {
                title,
                subtitle,
                checked,
                disabled,
                action,
            } => {
                let title = sanitize_menu_text(title, MENU_TEXT_BYTES);
                if title.trim().is_empty() {
                    self.dropped += 1;
                    self.note_error("menu item title is empty".to_owned());
                    return None;
                }
                let subtitle = subtitle
                    .map(|s| sanitize_menu_text(s, MENU_TEXT_BYTES))
                    .filter(|s| !s.is_empty());
                let checked_action = match action {
                    None => None,
                    Some(LenientObject(Ok(act))) => {
                        if let Err(why) = check_menu_action(&act, is_box) {
                            self.dropped += 1;
                            self.note_error(format!("invalid menu action: {why}"));
                            return None;
                        }
                        Some(act)
                    }
                    Some(LenientObject(Err(err))) => {
                        self.dropped += 1;
                        self.note_error(err);
                        return None;
                    }
                };
                self.used += 1;
                let effective_disabled = disabled || checked_action.is_none();
                Some(CheckedMenuItem::Item {
                    title,
                    subtitle,
                    checked,
                    disabled: effective_disabled,
                    action: checked_action,
                })
            }
            MenuItem::Section { title } => {
                let title = sanitize_menu_text(title, MENU_TEXT_BYTES);
                if title.trim().is_empty() {
                    self.dropped += 1;
                    self.note_error("menu section title is empty".to_owned());
                    return None;
                }
                self.used += 1;
                Some(CheckedMenuItem::Section { title })
            }
            MenuItem::Separator {} => {
                self.used += 1;
                Some(CheckedMenuItem::Separator)
            }
            MenuItem::Submenu { title, items } => {
                if !allow_submenu {
                    self.dropped += 1;
                    self.note_error("nested submenu is not allowed".to_owned());
                    return None;
                }
                let title = sanitize_menu_text(title, MENU_TEXT_BYTES);
                if title.trim().is_empty() {
                    self.dropped += 1;
                    self.note_error("submenu title is empty".to_owned());
                    return None;
                }
                self.used += 1;
                self.skipped += items.skipped;
                let mut children = Vec::new();
                for child in items.items {
                    match child {
                        Ok(sub) => {
                            if let Some(checked) = self.check_item(sub, false, is_box) {
                                children.push(checked);
                            }
                        }
                        Err(err) => {
                            self.dropped += 1;
                            self.note_error(err);
                        }
                    }
                }
                Some(CheckedMenuItem::Submenu {
                    title,
                    items: children,
                })
            }
        }
    }
}

/// Validates and truncates a decoded [`MenuBarResult`] under local or box rules.
#[must_use]
pub fn check_menu_bar_for(raw: MenuBarResult, is_box: bool) -> CheckedMenuBar {
    let title = raw
        .title
        .map_or_default(|s| sanitize_menu_text(s, MENU_TITLE_BYTES));
    let tooltip = raw
        .tooltip
        .map_or_default(|s| sanitize_menu_text(s, MENU_TOOLTIP_BYTES));
    let mut budget = MenuBudget {
        used: 0,
        dropped: 0,
        skipped: raw.items.skipped,
        first_error: None,
    };
    let mut items = Vec::new();
    for entry in raw.items.items {
        match entry {
            Ok(item) => {
                if let Some(checked) = budget.check_item(item, true, is_box) {
                    items.push(checked);
                }
            }
            Err(err) => {
                budget.dropped += 1;
                budget.note_error(err);
            }
        }
    }
    CheckedMenuBar {
        title,
        tooltip,
        items,
        hidden: raw.hidden,
        dropped_items: budget.dropped,
        skipped_items: budget.skipped,
        first_error: budget.first_error,
    }
}

/// Decodes a raw `menuBar` reply into a [`CheckedMenuBar`] under local or box rules.
pub fn decode_menu_bar_for(raw: &RawValue, is_box: bool) -> Result<CheckedMenuBar, Broken> {
    if !is_object(raw) {
        return Err(Broken::ResultShape("not an object".to_owned()));
    }
    let parsed: MenuBarResult =
        serde_json::from_str(raw.get()).map_err(|e| Broken::ResultShape(e.to_string()))?;
    Ok(check_menu_bar_for(parsed, is_box))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_ids_parse_only_m_prefix() {
        assert_eq!(MenuId::parse("m1"), Some(MenuId(1)));
        assert_eq!(MenuId::parse("m9007199254740991"), Some(MenuId(MAX_ID)));
        for bad in ["m0", "m", "m01", "a1", "m1x", "1", "m-1"] {
            assert_eq!(MenuId::parse(bad), None, "{bad}");
        }
        assert_eq!(MenuId(5).to_string(), "m5");
    }

    #[test]
    fn menu_items_decode_one_by_one() {
        let mut items = vec![
            serde_json::json!({"kind": "section", "title": "Review requested"}),
            serde_json::json!({"kind": "item", "title": "PR #1", "action": {"kind": "openUrl", "url": "https://example.com/1"}}),
            serde_json::json!({"kind": "item", "title": "Bad paste", "action": {"kind": "pasteText", "text": "nope"}}),
            serde_json::json!("not an object"),
            serde_json::json!({
                "kind": "submenu",
                "title": "More",
                "items": [
                    {"kind": "item", "title": "Child", "action": {"kind": "copyText", "text": "ok"}},
                    {"kind": "submenu", "title": "Nested", "items": []}
                ]
            }),
            serde_json::json!({"kind": "item", "title": "Info only"}),
        ];
        // Pad past the 64-item cap.
        for i in 0..70 {
            items.push(serde_json::json!({"kind": "item", "title": format!("Extra {i}")}));
        }
        let json = serde_json::json!({
            "title": "3",
            "tooltip": "3 reviews",
            "items": items
        })
        .to_string();
        let raw = RawValue::from_string(json).unwrap();
        let checked = decode_menu_bar_for(&raw, false).unwrap();
        assert_eq!(checked.title, "3");
        assert_eq!(checked.tooltip, "3 reviews");
        assert_eq!(checked.dropped_items, 3); // pasteText, non-object, nested submenu
        assert!(checked.skipped_items > 0);
        // Count total items including submenu children: 64 raw top-level elements minus 2 dropped
        // top-level elements plus 1 kept submenu child = 63 (<= MENU_ITEMS_MAX).
        let total: usize = checked
            .items
            .iter()
            .map(|item| match item {
                CheckedMenuItem::Submenu { items, .. } => 1 + items.len(),
                _ => 1,
            })
            .sum();
        assert_eq!(total, 63);
        assert!(total <= MENU_ITEMS_MAX);
        // Info-only item has no action and is disabled.
        assert!(matches!(
            checked.items[3],
            CheckedMenuItem::Item {
                disabled: true,
                action: None,
                ..
            }
        ));
    }

    #[test]
    fn menu_texts_are_cut_on_char_boundaries() {
        let long_title = "ü".repeat(40); // 80 bytes > 64
        let long_item = "ğ".repeat(150); // 300 bytes > 256
        let json = serde_json::json!({
            "title": long_title,
            "tooltip": long_item,
            "items": [{"kind": "item", "title": long_item}]
        })
        .to_string();
        let raw = RawValue::from_string(json).unwrap();
        let checked = decode_menu_bar_for(&raw, false).unwrap();
        assert_eq!(checked.title.len(), 64);
        assert_eq!(checked.tooltip.len(), 256);
        match &checked.items[0] {
            CheckedMenuItem::Item { title, .. } => assert_eq!(title.len(), 256),
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn menu_answer_round_trips() {
        let json = serde_json::json!({
            "title": "2",
            "tooltip": "Two open items",
            "items": [
                {"kind": "section", "title": "Open"},
                {"kind": "item", "title": "First", "subtitle": "sub", "checked": true, "action": {"kind": "run", "id": "refresh"}},
                {"kind": "separator"},
                {"kind": "submenu", "title": "Links", "items": [
                    {"kind": "item", "title": "Docs", "action": {"kind": "openUrl", "url": "https://example.com"}}
                ]}
            ]
        })
        .to_string();
        let raw = RawValue::from_string(json).unwrap();
        let first = decode_menu_bar_for(&raw, false).unwrap();
        let serialized = serde_json::to_string(&first).unwrap();
        let raw2 = RawValue::from_string(serialized).unwrap();
        let second = decode_menu_bar_for(&raw2, false).unwrap();
        assert_eq!(first.title, second.title);
        assert_eq!(first.tooltip, second.tooltip);
        assert_eq!(first.items, second.items);
        assert_eq!(first.hidden, second.hidden);
    }
}
