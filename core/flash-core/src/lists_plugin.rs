//! List block encoders for plugin review, plugin settings, plugin root entries, and store details.

use crate::abi::{PluginSettingKind, ReviewPart, StoreLineKind};
use crate::error::Error;
use crate::lists::{
    ListBuilder, ListKind, OAUTH_GRANT_RECORD_LEN, PLUGIN_ENTRY_RECORD_LEN,
    PLUGIN_REVIEW_RECORD_LEN, PLUGIN_SETTING_RECORD_LEN, STORE_DETAIL_LINE_LEN,
};
use crate::oauth::AuthorizationProgress;
use crate::results::AlignedBytes;

/// One part of a plugin review dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginReviewItem {
    /// Part kind.
    pub part: ReviewPart,
    /// `REVIEW_FLAG_*` bitmask.
    pub flags: u32,
    /// Core-provided row label; may be empty.
    pub label: String,
    /// Core-provided display text.
    pub text: String,
}

/// One setting row returned by `plugin_settings`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginSettingItem {
    /// Setting kind.
    pub kind: PluginSettingKind,
    /// `PLUGIN_SETTING_FLAG_*` bitmask.
    pub flags: u32,
    /// Setting key.
    pub key: String,
    /// Display title.
    pub title: String,
    /// Optional one-line description.
    pub description: String,
    /// Optional empty-field placeholder.
    pub placeholder: String,
    /// Effective value as a TOML fragment (always empty for secrets).
    pub value: String,
    /// Default value as a TOML fragment (empty when none).
    pub default_value: String,
    /// Choice values joined by LF (empty for non-choice settings).
    pub choices: String,
}

/// One root entry returned by `plugin_entries`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginEntryItem {
    /// Item key (`plugins:<id>` or `plugins:scripts/<slug>#<file>`).
    pub item_key: String,
    /// Display title.
    pub title: String,
    /// Keyword (may be empty).
    pub keyword: String,
    /// Subtitle (may be empty).
    pub subtitle: String,
}

/// One typed line returned by `store_detail`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreDetailLine {
    /// Line role for layout.
    pub kind: StoreLineKind,
    /// `STORE_LINE_FLAG_*` bitmask.
    pub flags: u32,
    /// UTF-8 line text.
    pub text: String,
}

/// Encodes `FLASH_LIST_KIND_PLUGIN_REVIEW` (`FlashPluginReviewRecord`, 24 bytes each).
pub fn encode_plugin_review(items: &[PluginReviewItem]) -> Result<AlignedBytes, Error> {
    let mut builder = ListBuilder::new(ListKind::PluginReview, PLUGIN_REVIEW_RECORD_LEN);
    for item in items {
        builder.u32(item.part as u32);
        builder.u32(item.flags);
        builder.text(&item.label)?;
        builder.text(&item.text)?;
        builder.end_record()?;
    }
    builder.finish()
}

/// Encodes `FLASH_LIST_KIND_PLUGIN_SETTINGS` (`FlashPluginSettingRecord`, 64 bytes each).
pub fn encode_plugin_settings(items: &[PluginSettingItem]) -> Result<AlignedBytes, Error> {
    let mut builder = ListBuilder::new(ListKind::PluginSettings, PLUGIN_SETTING_RECORD_LEN);
    for item in items {
        builder.u32(item.kind as u32);
        builder.u32(item.flags);
        builder.text(&item.key)?;
        builder.text(&item.title)?;
        builder.text(&item.description)?;
        builder.text(&item.placeholder)?;
        builder.text(&item.value)?;
        builder.text(&item.default_value)?;
        builder.text(&item.choices)?;
        builder.end_record()?;
    }
    builder.finish()
}

/// Encodes `FLASH_LIST_KIND_PLUGIN_ENTRIES` (`FlashPluginEntryRecord`, 32 bytes each).
pub fn encode_plugin_entries(items: &[PluginEntryItem]) -> Result<AlignedBytes, Error> {
    let mut builder = ListBuilder::new(ListKind::PluginEntries, PLUGIN_ENTRY_RECORD_LEN);
    for item in items {
        builder.text(&item.item_key)?;
        builder.text(&item.title)?;
        builder.text(&item.keyword)?;
        builder.text(&item.subtitle)?;
        builder.end_record()?;
    }
    builder.finish()
}

/// Encodes `FLASH_LIST_KIND_STORE_DETAIL` (`FlashStoreDetailLine`, 16 bytes each).
pub fn encode_store_detail(lines: &[StoreDetailLine]) -> Result<AlignedBytes, Error> {
    let mut builder = ListBuilder::new(ListKind::StoreDetail, STORE_DETAIL_LINE_LEN);
    for line in lines {
        builder.u32(line.kind as u32);
        builder.u32(line.flags);
        builder.text(&line.text)?;
        builder.end_record()?;
    }
    builder.finish()
}

/// Byte size of one `FlashMenuItemRecord` (40 bytes, align 4).
pub const PLUGIN_MENU_RECORD_LEN: usize = 40;

/// Encodes `FLASH_LIST_KIND_PLUGIN_MENU` (`FlashMenuItemRecord`, 40 bytes each).
pub fn encode_plugin_menu(items: &[crate::abi::PluginMenuItem]) -> Result<AlignedBytes, Error> {
    let mut builder = ListBuilder::new(ListKind::PluginMenu, PLUGIN_MENU_RECORD_LEN);
    for item in items {
        builder.u32(item.kind as u32);
        builder.u32(item.depth);
        builder.u32(item.flags);
        builder.u32(item.snapshot);
        builder.text(&item.title)?;
        builder.text(&item.subtitle)?;
        builder.text(&item.icon_path)?;
        builder.end_record()?;
    }
    builder.finish()
}

/// Computes `FLASH_PLUGIN_FLAG_*` bits for one [`crate::plugins::external::installed::PluginEntry`].
#[must_use]
pub(crate) fn plugin_entry_flags(entry: &crate::plugins::external::installed::PluginEntry) -> u32 {
    let mut flags = 0u32;
    if entry.is_running {
        flags |= crate::abi::PLUGIN_FLAG_RUNNING;
    }
    if entry.is_scripts {
        flags |= crate::abi::PLUGIN_FLAG_SCRIPTS;
    }
    if entry.is_box {
        flags |= crate::abi::PLUGIN_FLAG_BOX;
    }
    if entry.is_git {
        flags |= crate::abi::PLUGIN_FLAG_GIT;
    }
    if entry.is_store {
        flags |= crate::abi::PLUGIN_FLAG_STORE;
    }
    if entry.has_menu_bar {
        flags |= crate::abi::PLUGIN_FLAG_MENU_BAR;
    }
    if entry.menu_bar_on {
        flags |= crate::abi::PLUGIN_FLAG_MENU_BAR_ON;
    }
    if entry.input_selection {
        flags |= crate::abi::PLUGIN_FLAG_INPUT_SELECTION;
    }
    if entry.input_clipboard {
        flags |= crate::abi::PLUGIN_FLAG_INPUT_CLIPBOARD;
    }
    if entry.input_allowed {
        flags |= crate::abi::PLUGIN_FLAG_INPUT_ALLOWED;
    }
    if entry.is_dev {
        flags |= crate::abi::PLUGIN_FLAG_DEV;
    }
    if entry.has_sign_in {
        flags |= crate::abi::PLUGIN_FLAG_SIGN_IN;
    }
    if entry.is_instant {
        flags |= crate::abi::PLUGIN_FLAG_INSTANT;
    }
    match entry.window_preset {
        flash_plugin_protocol::pages::WindowPreset::Default => {}
        flash_plugin_protocol::pages::WindowPreset::Studio => {
            flags |= crate::abi::PLUGIN_FLAG_WINDOW_STUDIO;
        }
        flash_plugin_protocol::pages::WindowPreset::Browser => {
            flags |= crate::abi::PLUGIN_FLAG_WINDOW_BROWSER;
        }
    }
    flags
}

/// Encodes one [`AuthorizationProgress`] into a `FLASH_LIST_KIND_PLUGIN_OAUTH` list block.
pub fn encode_plugin_oauth(progress: &AuthorizationProgress) -> Result<AlignedBytes, Error> {
    let mut builder = ListBuilder::new(ListKind::PluginOAuth, OAUTH_GRANT_RECORD_LEN);
    builder.u32(progress.state as u32);
    builder.u32(progress.reason as u32);
    builder.u32(progress.flags);
    builder.push_bytes(&progress.host_status.to_le_bytes());
    builder.push_bytes(&progress.signed_in_at.to_le_bytes());
    builder.push_bytes(&progress.code_expires_at.to_le_bytes());
    builder.text(&progress.provider_name)?;
    builder.text(&progress.open_url)?;
    builder.text(&progress.shown_uri)?;
    builder.text(&progress.user_code)?;
    builder.text(&progress.setup_redirect_uri)?;
    builder.text(&progress.manage_url)?;
    builder.end_record()?;
    builder.finish()
}
