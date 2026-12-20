//! Late-registered settings sections in stable merge order so earlier describe indices never shift.

use super::agents_schema::AGENTS_SCHEMA;
use super::ergonomics_schema::{
    AUTO_QUIT_SCHEMA, HYPERKEY_SCHEMA, NOTES_SCHEMA, PASTE_SCHEMA, QUICKLINKS_SCHEMA,
};
use super::m2_schema::CLIPBOARD_HISTORY_SCHEMA;
use super::m3_schema::{
    DICTATION_LOCALE_SCHEMA, DICTATION_SCHEMA, DICTATION_SMART_SCHEMA, FOCUS_SCHEMA,
};
use super::m4_schema::{AI_ROUTING_SCHEMA, AI_SCHEMA};
use super::m5_schema::MCP_SCHEMA;
use super::m6_schema::BROWSER_EXTENSION_SCHEMA;
use super::m7_schema::{
    BACKUP_SCHEMA, BYO_SYNC_SCHEMA, SYNC_E2EE_SCHEMA, THEME_STUDIO_SCHEMA, WIDGETS_LAYOUT_SCHEMA,
    WIDGETS_SCHEMA,
};
use super::schema::{
    CLOUD_SCHEMA, LAUNCHER_SCHEMA, NETWORK_SCHEMA, ROOT_SCHEMA, SYNC_SCHEMA, Schema,
};
use crate::image_text::TEXT_IN_IMAGES_SCHEMA;

/// Sections described after `[home]`, core-owned or plugin-owned, in merge order.
/// New sections append at the end so earlier describe indices never shift.
pub(crate) const LATE_SECTIONS: &[&str] = &[
    "fallbacks",
    "plugins",
    "timers",
    "text",
    "windows",
    "root",
    "devtools",
    "launcher",
    "projects",
    "obsidian",
    "shell",
    "terminals",
    "packages",
    "onepassword",
    "bitwarden",
    "network",
    "cloud",
    "sync",
    "store",
    "browsers",
    "web",
    "screenshots",
    "text_in_images",
    "contacts",
    "calendar",
    "reminders",
    "app_notes",
    "emoji",
    "hyperkey",
    "auto_quit",
    "notes",
    "quicklinks",
    "paste",
    "clipboard_history",
    "focus",
    "dictation",
    "ai",
    "mcp",
    "browser",
    "theme_studio",
    "widgets",
    "backup",
    "byo_sync",
    "sync_e2ee",
    "dictation_locale",
    "ai_routing",
    "widgets_layout",
    "agents",
    "dictation_smart",
];

pub(super) fn late_section_entry(
    section: &str,
    plugin_schemas: &[(&'static Schema, usize)],
) -> Option<(&'static Schema, Option<usize>)> {
    if section == ROOT_SCHEMA.section {
        Some((&ROOT_SCHEMA, None))
    } else if section == LAUNCHER_SCHEMA.section {
        Some((&LAUNCHER_SCHEMA, None))
    } else if section == NETWORK_SCHEMA.section {
        Some((&NETWORK_SCHEMA, None))
    } else if section == CLOUD_SCHEMA.section {
        Some((&CLOUD_SCHEMA, None))
    } else if section == SYNC_SCHEMA.section {
        Some((&SYNC_SCHEMA, None))
    } else if section == TEXT_IN_IMAGES_SCHEMA.section {
        Some((&TEXT_IN_IMAGES_SCHEMA, None))
    } else if section == HYPERKEY_SCHEMA.section {
        Some((&HYPERKEY_SCHEMA, None))
    } else if section == AUTO_QUIT_SCHEMA.section {
        Some((&AUTO_QUIT_SCHEMA, None))
    } else if section == NOTES_SCHEMA.section {
        let owner = plugin_schemas
            .iter()
            .find(|(s, _)| s.section == section)
            .map(|&(_, index)| index);
        Some((&NOTES_SCHEMA, owner))
    } else if section == QUICKLINKS_SCHEMA.section {
        Some((&QUICKLINKS_SCHEMA, None))
    } else if section == PASTE_SCHEMA.section {
        Some((&PASTE_SCHEMA, None))
    } else if section == CLIPBOARD_HISTORY_SCHEMA.section {
        let owner = plugin_schemas
            .iter()
            .find(|(s, _)| s.section == "clipboard")
            .map(|&(_, index)| index);
        Some((&CLIPBOARD_HISTORY_SCHEMA, owner))
    } else if section == FOCUS_SCHEMA.section {
        let owner = plugin_schemas
            .iter()
            .find(|(s, _)| s.section == "focus")
            .map(|&(_, index)| index);
        Some((&FOCUS_SCHEMA, owner))
    } else if section == DICTATION_SCHEMA.section {
        let owner = plugin_schemas
            .iter()
            .find(|(s, _)| s.section == "focus")
            .map(|&(_, index)| index);
        Some((&DICTATION_SCHEMA, owner))
    } else if section == AI_SCHEMA.section {
        Some((&AI_SCHEMA, None))
    } else if section == MCP_SCHEMA.section {
        Some((&MCP_SCHEMA, None))
    } else if section == BROWSER_EXTENSION_SCHEMA.section {
        Some((&BROWSER_EXTENSION_SCHEMA, None))
    } else if section == THEME_STUDIO_SCHEMA.section {
        Some((&THEME_STUDIO_SCHEMA, None))
    } else if section == WIDGETS_SCHEMA.section {
        Some((&WIDGETS_SCHEMA, None))
    } else if section == BACKUP_SCHEMA.section {
        Some((&BACKUP_SCHEMA, None))
    } else if section == BYO_SYNC_SCHEMA.section {
        Some((&BYO_SYNC_SCHEMA, None))
    } else if section == SYNC_E2EE_SCHEMA.section {
        Some((&SYNC_E2EE_SCHEMA, None))
    } else if section == DICTATION_LOCALE_SCHEMA.section {
        Some((&DICTATION_LOCALE_SCHEMA, None))
    } else if section == AI_ROUTING_SCHEMA.section {
        Some((&AI_ROUTING_SCHEMA, None))
    } else if section == WIDGETS_LAYOUT_SCHEMA.section {
        Some((&WIDGETS_LAYOUT_SCHEMA, None))
    } else if section == AGENTS_SCHEMA.section {
        Some((&AGENTS_SCHEMA, None))
    } else if section == DICTATION_SMART_SCHEMA.section {
        Some((&DICTATION_SMART_SCHEMA, None))
    } else {
        plugin_schemas
            .iter()
            .find(|(s, _)| s.section == section)
            .map(|&(schema, index)| (schema, Some(index)))
    }
}
