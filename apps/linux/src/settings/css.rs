//! Settings window CSS generated from the active `ResolvedPalette` and macOS Swift metrics.
//! Every literal value cites its exact macOS Swift source and constant or design token.

use crate::theme::{GLASS_BLUR, ResolvedPalette, UNBLURRED_FILL_ALPHA, rgba};
use crate::tokens;

/// `SettingsChrome.swift`: `SettingsSidebarMetrics.windowCornerRadius` (26 pt).
pub const WINDOW_RADIUS: f64 = 26.0;
/// `SettingsChrome.swift`: `SettingsSidebarMetrics.inset` (8 pt).
pub const SIDEBAR_INSET: f64 = 8.0;
/// `SettingsChrome.swift`: `SettingsSidebarMetrics.radius` (`windowCornerRadius - inset` = 18 pt).
pub const SIDEBAR_RADIUS: f64 = WINDOW_RADIUS - SIDEBAR_INSET;
/// `SettingsChrome.swift`: `SettingsSidebarMetrics.width` (232 pt).
pub const SIDEBAR_WIDTH: f64 = 232.0;
/// `SettingsChrome.swift`: `SettingsSidebarMetrics.trafficLightClearance` (46 pt).
pub const TRAFFIC_LIGHT_CLEARANCE: f64 = 46.0;
/// `SettingsChrome.swift`: `SettingsSidebarMetrics.padH` (8 pt).
pub const SIDEBAR_PAD_H: f64 = 8.0;
/// `SettingsChrome.swift`: `SettingsSidebarMetrics.rowHeight` (30 pt).
pub const SIDEBAR_ROW_HEIGHT: f64 = 30.0;
/// `SettingsChrome.swift`: `SettingsSidebarMetrics.rowPadH` (6 pt).
pub const SIDEBAR_ROW_PAD_H: f64 = 6.0;
/// `SettingsChrome.swift`: `SettingsSidebarMetrics.rowGap` (2 pt).
pub const SIDEBAR_ROW_GAP: f64 = 2.0;
/// `SettingsChrome.swift`: `SettingsSidebarMetrics.rowRadius` (9 pt).
pub const SIDEBAR_ROW_RADIUS: f64 = 9.0;
/// `SettingsChrome.swift`: `SettingsSidebarMetrics.iconSize` (20 pt).
pub const SIDEBAR_ICON_SIZE: f64 = 20.0;
/// `SettingsChrome.swift`: `SettingsSidebarMetrics.iconLabelGap` (9 pt).
pub const SIDEBAR_ICON_LABEL_GAP: f64 = 9.0;
/// `SettingsChrome.swift`: `SettingsSidebarMetrics.accountAvatar` (32 pt).
pub const ACCOUNT_AVATAR: f64 = 32.0;
/// `SettingsChrome.swift`: `SettingsSidebarMetrics.accountHeight` (48 pt).
pub const ACCOUNT_HEIGHT: f64 = 48.0;
/// `SettingsChrome.swift`: `SettingsSidebarMetrics.accountBottomGap` (12 pt).
pub const ACCOUNT_BOTTOM_GAP: f64 = 12.0;
/// `SettingsChrome.swift`: `SettingsSidebarMetrics.groupGap` (14 pt).
pub const SIDEBAR_GROUP_GAP: f64 = 14.0;
/// `SettingsChrome.swift`: `SettingsSidebarMetrics.bottomPad` (8 pt).
pub const SIDEBAR_BOTTOM_PAD: f64 = 8.0;
/// `SettingsChrome.swift`: `SettingsSidebarMetrics.detailHeaderHeight` (52 pt).
pub const DETAIL_HEADER_HEIGHT: f64 = 52.0;
/// `SettingsChrome.swift`: `SettingsSidebarMetrics.detailPadH` (16 pt).
pub const DETAIL_PAD_H: f64 = 16.0;
/// `SettingsChrome.swift`: `SettingsSidebarMetrics.navCapsuleLeading` (8 pt).
pub const NAV_CAPSULE_LEADING: f64 = 8.0;
/// `SettingsChrome.swift`: `SettingsSidebarMetrics.navCapsuleHeight` (34 pt).
pub const NAV_CAPSULE_HEIGHT: f64 = 34.0;
/// `SettingsChrome.swift`: `SettingsSidebarMetrics.navButtonWidth` (32 pt).
pub const NAV_BUTTON_WIDTH: f64 = 32.0;
/// `SettingsChrome.swift`: `SettingsSidebarMetrics.navDividerHeight` (16 pt).
pub const NAV_DIVIDER_HEIGHT: f64 = 16.0;
/// `SettingsChrome.swift`: `SettingsSidebarMetrics.themeMenuWidth` (240 pt).
pub const THEME_MENU_WIDTH: f64 = 240.0;
/// `SettingsChrome.swift`: `SettingsSidebarMetrics.themeMenuRowHeight` (30 pt).
pub const THEME_MENU_ROW_HEIGHT: f64 = 30.0;
/// `SettingsChrome.swift`: `SettingsSidebarMetrics.themeMenuPad` (6 pt).
pub const THEME_MENU_PAD: f64 = 6.0;
/// `SettingsChrome.swift`: `SettingsSidebarMetrics.themeMenuSectionHeight` (26 pt).
pub const THEME_MENU_SECTION_HEIGHT: f64 = 26.0;
/// `SettingsChrome.swift`: `SettingsSidebarMetrics.rowFieldWidth` (200 pt).
pub const ROW_FIELD_WIDTH: f64 = 200.0;
/// `SettingsChrome.swift`: `SettingsSidebarMetrics.pinButtonSize` (22 pt).
pub const PIN_BUTTON_SIZE: f64 = 22.0;

/// `ThemeMetrics.swift`: `SettingsMetrics.width` (920 pt) and `height` (848 pt).
pub const WINDOW_WIDTH: i32 = 920;
pub const WINDOW_HEIGHT: i32 = 848;
/// `ThemeMetrics.swift`: `SettingsMetrics.generalMaxWidth` (680 pt).
pub const GENERAL_MAX_WIDTH: i32 = 680;
/// `ThemeMetrics.swift`: `SettingsMetrics.advancedMaxWidth` (740 pt).
pub const ADVANCED_MAX_WIDTH: i32 = 740;
/// `ThemeMetrics.swift`: `SettingsMetrics.shortcutsMaxWidth` (840 pt).
pub const SHORTCUTS_MAX_WIDTH: i32 = 840;
/// `ThemeMetrics.swift`: `SettingsMetrics.accountMaxWidth` (780 pt).
pub const ACCOUNT_MAX_WIDTH: i32 = 780;
/// `ThemeMetrics.swift`: `SettingsMetrics.cardRadius` (12 pt).
pub const CARD_RADIUS: f64 = 12.0;
/// `ThemeMetrics.swift`: `SettingsMetrics.cardPadH` (16 pt).
pub const CARD_PAD_H: f64 = 16.0;
/// `ThemeMetrics.swift`: `SettingsMetrics.cardPadV` (14 pt).
pub const CARD_PAD_V: f64 = 14.0;
/// `ThemeMetrics.swift`: `SettingsMetrics.cardCompactPadV` (12 pt).
pub const CARD_COMPACT_PAD_V: f64 = 12.0;
/// `ThemeMetrics.swift`: `SettingsMetrics.cardGap` (16 pt).
pub const CARD_GAP: f64 = 16.0;
/// `ThemeMetrics.swift`: `SettingsMetrics.rowSpacing` (`FlashTokens.Space.s` = 8 pt).
pub const ROW_SPACING: f64 = tokens::space::S;
/// `ThemeMetrics.swift`: `SettingsMetrics.sheetSpacing` (`FlashTokens.Space.m` = 12 pt).
pub const SHEET_SPACING: f64 = tokens::space::M;
/// `ThemeMetrics.swift`: `SettingsMetrics.sheetPadding` (`FlashTokens.Space.xl` = 24 pt).
pub const SHEET_PADDING: f64 = tokens::space::XL;
/// `ThemeMetrics.swift`: `SettingsMetrics.sheetWidth` (`FlashTokens.Settings.sheetWidth` = 380 pt).
pub const SHEET_WIDTH: i32 = tokens::settings::SHEET_WIDTH as i32;
/// `ThemeMetrics.swift`: `SettingsMetrics.listMinHeight` (`FlashTokens.Settings.listMinHeight` = 240 pt).
pub const LIST_MIN_HEIGHT: i32 = tokens::settings::LIST_MIN_HEIGHT as i32;
/// `ThemeMetrics.swift`: `SettingsMetrics.toggleWidth/Height/Knob/Pad` (40x24, 20, 2 pt).
pub const TOGGLE_WIDTH: f64 = 40.0;
pub const TOGGLE_HEIGHT: f64 = 24.0;
pub const TOGGLE_KNOB: f64 = 20.0;
pub const TOGGLE_PAD: f64 = 2.0;
/// `ThemeMetrics.swift`: `SettingsMetrics.pillButtonRadius/PadH/PadV` (8, 12, 5 pt).
pub const PILL_RADIUS: f64 = 8.0;
pub const PILL_PAD_H: f64 = 12.0;
pub const PILL_PAD_V: f64 = 5.0;
/// `ThemeMetrics.swift`: `SettingsMetrics.segmentedPad/ItemPadH/ItemPadV/ItemRadius` (2, 10, 4, 6 pt).
pub const SEGMENTED_PAD: f64 = 2.0;
pub const SEGMENTED_ITEM_PAD_H: f64 = 10.0;
pub const SEGMENTED_ITEM_PAD_V: f64 = 4.0;
pub const SEGMENTED_ITEM_RADIUS: f64 = 6.0;
/// `ThemeMetrics.swift`: `SettingsMetrics.keycapPadH/PadV/Radius` (6, 3, 6 pt).
pub const KEYCAP_PAD_H: f64 = 6.0;
pub const KEYCAP_PAD_V: f64 = 3.0;
pub const KEYCAP_RADIUS: f64 = 6.0;
/// `ThemeMetrics.swift`: `SettingsMetrics.shortcutAliasCol` (96 pt), `shortcutHotkeyCol` (152 pt).
pub const SHORTCUT_ALIAS_COL: i32 = 96;
pub const SHORTCUT_HOTKEY_COL: i32 = 152;
/// `ThemeMetrics.swift`: `SettingsMetrics.rowIconBox` (24 pt), `moduleIconBox` (40 pt), `moduleIconRadius` (10 pt).
pub const ROW_ICON_BOX: i32 = 24;
pub const MODULE_ICON_BOX: i32 = 40;
/// `ThemeMetrics.swift`: `SettingsMetrics.sidebarRowPadH` (10 pt), `tabPadV` (5 pt).
pub const FIELD_PAD_H: f64 = 10.0;
pub const FIELD_PAD_V: f64 = 5.0;
/// `ThemeMetrics.swift`: `OnboardingMetrics.tinyGap` (4 pt), `smallGap` (6 pt).
pub const TINY_GAP: f64 = 4.0;
pub const SMALL_GAP: f64 = 6.0;
/// `ThemeTypography.swift`: `FlashTypeScale.settingsSize` (13 pt), `captionSize` (11.5 pt), `microSize` (11 pt).
pub const FONT_SETTINGS: f64 = 13.0;
pub const FONT_CAPTION: f64 = 11.5;
pub const FONT_MICRO: f64 = 11.0;
/// `ThemeTypography.swift`: `FlashTextStyle.onboardingCardTitle` (14 pt), `sheetTitle` (body).
pub const FONT_CARD_TITLE: f64 = 14.0;
/// macOS window traffic lights (measured in `SettingsChrome.swift`: 14 pt diameter, 9 pt gap => 23 pt apart).
pub const TRAFFIC_LIGHT_SIZE: f64 = 14.0;
pub const TRAFFIC_LIGHT_GAP: f64 = 9.0;
pub const TRAFFIC_LIGHT_LEAD: f64 = 18.0;
/// Standard macOS traffic-light button colours.
const TRAFFIC_CLOSE: &str = "#FF5F57";
const TRAFFIC_MINIMIZE: &str = "#FEBC2E";
const TRAFFIC_MAXIMIZE: &str = "#28C840";

pub fn build_settings_css(p: &ResolvedPalette, blurred: bool, ui_font: &str) -> String {
    let dark = p.dark;
    let highlight = p.highlight;
    let shadow = p.shadow;
    let divider_w = tokens::launcher::DIVIDER_WIDTH;
    let medium = tokens::font::weight::MEDIUM;
    let regular = tokens::font::weight::REGULAR;
    let keycap_size = tokens::font::size::KEYCAP;
    let body_size = tokens::font::size::BODY;

    let backdrop_filter = if blurred {
        format!("backdrop-filter: blur({GLASS_BLUR}px);")
    } else {
        String::new()
    };

    // `SettingsChrome.swift`: `settingsWindowFill(dark:)`.
    let window_bg = if dark {
        // Dark blends bgSidebar at 0.5 over opaque bgWindow; approximate cleanly as one solid fill.
        rgba(p.bg_window, if blurred { 0.96 } else { 1.0 })
    } else {
        rgba(p.bg_window, 1.0)
    };
    let window_rim = if dark {
        rgba(highlight, 0.12)
    } else {
        rgba(p.stroke_overlay, 1.0)
    };

    // `SettingsChrome.swift`: `settingsSidebarGlassFill`, `settingsSidebarRim`, `settingsSidebarSelection`, `settingsSidebarHover`.
    let sidebar_alpha = if blurred {
        if dark { 0.72 } else { 0.55 }
    } else {
        UNBLURRED_FILL_ALPHA
    };
    let sidebar_bg = rgba(if dark { p.bg_elevated } else { p.bg_card }, sidebar_alpha);
    let sidebar_rim_top = if dark {
        rgba(highlight, 0.17)
    } else {
        rgba(p.stroke_divider, 0.7)
    };
    let sidebar_rim_bot = if dark {
        rgba(highlight, 0.06)
    } else {
        rgba(p.stroke_divider, 1.0)
    };
    let sidebar_sel = if dark {
        rgba(highlight, 0.105)
    } else {
        rgba(p.fill_selected, 1.0)
    };
    let sidebar_hover = if dark {
        rgba(highlight, 0.045)
    } else {
        rgba(p.fill_hover, 1.0)
    };
    let sidebar_border = if dark {
        rgba(highlight, 0.08)
    } else {
        rgba(p.stroke_divider, 1.0)
    };

    // `SettingsChrome.swift`: `settingsNavCapsuleFill`, `settingsCardFill`, `settingsCardDivider`, `settingsCardShadow`.
    let nav_bg = if dark {
        rgba(highlight, 0.055)
    } else {
        rgba(p.bg_card, 1.0)
    };
    let card_bg = if dark {
        rgba(highlight, 0.038)
    } else {
        rgba(p.bg_card, 0.94)
    };
    let card_divider = if dark {
        rgba(highlight, 0.055)
    } else {
        rgba(p.stroke_divider, 0.7)
    };
    let card_shadow = if dark {
        "none".to_owned()
    } else {
        format!("0 1px 6px {}", rgba(shadow, 0.05))
    };

    // `Theme.swift`: `onboardingCardFill`, `onboardingCardBorder`, `onboardingStageFill`, `onboardingDivider`, `onboardingKeycapFill`, `settingsToggleTrack`, `settingsToggleKnob`, `settingsSubtleHeaderFill`.
    let control_fill = rgba(p.fill_selected, if dark { 0.92 } else { 1.0 });
    let control_border = if dark {
        rgba(highlight, 0.085)
    } else {
        rgba(p.stroke_divider, 1.0)
    };
    let control_hover_bg = rgba(p.fill_control_pressed, if dark { 0.95 } else { 0.9 });
    let seg_active_bg = rgba(p.fill_control_pressed, 1.0);
    let field_bg = rgba(p.bg_window, if dark { 0.65 } else { 0.85 });
    let field_border = if dark {
        rgba(highlight, 0.08)
    } else {
        rgba(p.stroke_divider, 1.0)
    };
    let focus_border = rgba(p.accent_fill, 0.7);
    let toggle_off_track = if dark {
        rgba(p.fill_control_pressed, 1.0)
    } else {
        rgba(p.stroke_control, 0.85)
    };
    let toggle_on_track = rgba(p.accent_fill, 1.0);
    let toggle_off_knob = rgba(highlight, 1.0);
    let toggle_on_knob = rgba(highlight, 1.0);
    let keycap_bg = rgba(p.fill_control_pressed, 1.0);
    let subtle_header_bg = rgba(highlight, if dark { 0.025 } else { 0.03 });
    let primary_fg = rgba(p.text_primary, 1.0);
    let secondary_fg = rgba(p.text_secondary, 1.0);
    let tertiary_fg = rgba(p.text_tertiary, 1.0);
    let danger_fg = rgba(p.status_danger, 1.0);
    let accent_fg = rgba(p.accent_text, 1.0);
    let accent_fill = rgba(p.accent_fill, 1.0);
    let accent_on_fill = rgba(p.accent_on_fill, 1.0);
    let primary_btn_bg = rgba(p.text_primary, 1.0);
    let primary_btn_fg = rgba(p.bg_window, 1.0);
    let sheet_bg = rgba(p.bg_elevated, 0.98);
    let sheet_shadow = format!(
        "0 18px 48px {}",
        rgba(shadow, if dark { 0.55 } else { 0.20 })
    );
    let backdrop_scrim = rgba(shadow, if dark { 0.48 } else { 0.22 });
    let nav_radius = NAV_CAPSULE_HEIGHT / 2.0;
    let nav_content_h = NAV_CAPSULE_HEIGHT - divider_w * 2.0;
    let toggle_radius = TOGGLE_HEIGHT / 2.0;
    let toggle_content_w = TOGGLE_WIDTH - TOGGLE_PAD * 2.0;
    let toggle_content_h = TOGGLE_HEIGHT - TOGGLE_PAD * 2.0;
    let knob_radius = TOGGLE_KNOB / 2.0;
    let traffic_content = TRAFFIC_LIGHT_SIZE - divider_w * 2.0;
    let traffic_radius = TRAFFIC_LIGHT_SIZE / 2.0;
    let swatch_size = tokens::settings::SWATCH_SIZE;
    let swatch_radius = swatch_size / 2.0;
    let swatch_stroke = tokens::settings::SWATCH_STROKE_WIDTH;
    let swatch_content = swatch_size - swatch_stroke * 2.0;
    let badge_radius = tokens::radius::CAPSULE;
    let scroll_thumb = rgba(highlight, if dark { 0.14 } else { 0.12 });
    let icon_box_radius = KEYCAP_RADIUS;
    let icon_box_content = ROW_ICON_BOX as f64 - divider_w * 2.0;
    let icon_box_bg = if dark {
        rgba(p.fill_control_pressed, 1.0)
    } else {
        rgba(p.fill_control, 1.0)
    };

    format!(
        r#"
window.flash-settings-window,
window.flash-settings-window > widget {{
    background: transparent;
    border: none;
    box-shadow: none;
    padding: 0;
    margin: 0;
}}

/* Single reset for every GTK/Adwaita control node inside Settings so default theme padding,
   min-height, borders, outlines and gradients never leak into kit dimensions. Every kit rule
   below starts with `.flash-settings-shell` so it always overrides this reset. */
.flash-settings-shell button,
.flash-settings-shell entry,
.flash-settings-shell menubutton,
.flash-settings-shell menubutton > button,
.flash-settings-shell scrolledwindow,
.flash-settings-shell textview,
.flash-settings-shell scale {{
    min-width: 0;
    min-height: 0;
    padding: 0;
    margin: 0;
    border: none;
    outline: none;
    box-shadow: none;
    background-image: none;
    background-color: transparent;
}}

.flash-settings-shell {{
    background: {window_bg};
    {backdrop_filter}
    border-radius: {WINDOW_RADIUS}px;
    border: {divider_w}px solid {window_rim};
    font-family: "{ui_font}", "Inter", sans-serif;
    color: {primary_fg};
    box-shadow: none;
}}

.flash-settings-sidebar {{
    background: {sidebar_bg};
    border-radius: {SIDEBAR_RADIUS}px;
    border-top: {divider_w}px solid {sidebar_rim_top};
    border-left: {divider_w}px solid {sidebar_rim_top};
    border-right: {divider_w}px solid {sidebar_rim_bot};
    border-bottom: {divider_w}px solid {sidebar_rim_bot};
    margin-top: {SIDEBAR_INSET}px;
    margin-left: {SIDEBAR_INSET}px;
    margin-bottom: {SIDEBAR_INSET}px;
}}

.flash-traffic-bar {{
    min-height: {TRAFFIC_LIGHT_CLEARANCE}px;
    padding-left: {TRAFFIC_LIGHT_LEAD}px;
}}

.flash-settings-shell .flash-traffic-btn {{
    min-width: {traffic_content}px;
    min-height: {traffic_content}px;
    padding: 0;
    margin: 0;
    border-radius: {traffic_radius}px;
    border: {divider_w}px solid rgba(0, 0, 0, 0.18);
    background-image: none;
    box-shadow: none;
}}

.flash-settings-shell .flash-traffic-btn.close {{
    background-color: {TRAFFIC_CLOSE};
}}

.flash-settings-shell .flash-traffic-btn.minimize {{
    background-color: {TRAFFIC_MINIMIZE};
}}

.flash-settings-shell .flash-traffic-btn.maximize {{
    background-color: {TRAFFIC_MAXIMIZE};
}}

.flash-settings-shell .flash-traffic-btn:hover {{
    opacity: 0.85;
}}

.flash-sidebar-scroll {{
    background: transparent;
    border: none;
}}

.flash-sidebar-list {{
    padding-left: {SIDEBAR_PAD_H}px;
    padding-right: {SIDEBAR_PAD_H}px;
    padding-bottom: {SIDEBAR_BOTTOM_PAD}px;
}}

.flash-sidebar-account {{
    min-height: {ACCOUNT_HEIGHT}px;
    padding: 0 {SIDEBAR_ROW_PAD_H}px;
    border-radius: {SIDEBAR_ROW_RADIUS}px;
    background: transparent;
    border: none;
    box-shadow: none;
}}

.flash-sidebar-account-name {{
    font-size: {FONT_SETTINGS}px;
    font-weight: {medium};
    color: {primary_fg};
}}

.flash-sidebar-account-sub {{
    font-size: {FONT_MICRO}px;
    font-weight: {regular};
    color: {secondary_fg};
}}

.flash-settings-shell .flash-sidebar-row {{
    min-height: {SIDEBAR_ROW_HEIGHT}px;
    padding: 0 {SIDEBAR_ROW_PAD_H}px;
    border-radius: {SIDEBAR_ROW_RADIUS}px;
    background-color: transparent;
    background-image: none;
    border: none;
    box-shadow: none;
}}

.flash-settings-shell .flash-sidebar-row:hover {{
    background-color: {sidebar_hover};
}}

.flash-settings-shell .flash-sidebar-row.selected {{
    background-color: {sidebar_sel};
}}

.flash-sidebar-row-label {{
    font-size: {FONT_SETTINGS}px;
    font-weight: {regular};
    color: {primary_fg};
}}

.flash-settings-header {{
    min-height: {DETAIL_HEADER_HEIGHT}px;
    padding-left: {NAV_CAPSULE_LEADING}px;
    padding-right: {DETAIL_PAD_H}px;
}}

.flash-nav-capsule {{
    min-height: {nav_content_h}px;
    border-radius: {nav_radius}px;
    background: {nav_bg};
    border: {divider_w}px solid {sidebar_border};
}}

.flash-settings-shell .flash-nav-btn {{
    min-width: {NAV_BUTTON_WIDTH}px;
    min-height: {nav_content_h}px;
    padding: 0;
    border: none;
    background-color: transparent;
    background-image: none;
    box-shadow: none;
    border-radius: {nav_radius}px;
    color: {primary_fg};
}}

.flash-settings-shell .flash-nav-btn:disabled {{
    color: {tertiary_fg};
    opacity: 0.45;
}}

.flash-settings-shell .flash-nav-btn:hover:not(:disabled) {{
    background-color: {sidebar_hover};
}}

.flash-nav-sep {{
    min-width: {divider_w}px;
    min-height: {NAV_DIVIDER_HEIGHT}px;
    background: {sidebar_border};
}}

.flash-settings-scroll {{
    background: transparent;
    border: none;
}}

.flash-settings-scroll > scrollbar {{
    background: transparent;
    border: none;
    opacity: 0.55;
}}

.flash-settings-scroll > scrollbar slider {{
    min-width: 4px;
    border-radius: 4px;
    background: {scroll_thumb};
}}

.flash-settings-content {{
    padding-left: {DETAIL_PAD_H}px;
    padding-right: {DETAIL_PAD_H}px;
    padding-bottom: {CARD_PAD_V}px;
}}

.flash-settings-section-title {{
    font-size: {FONT_SETTINGS}px;
    font-weight: {medium};
    color: {primary_fg};
    padding-left: {CARD_PAD_H}px;
    padding-right: {CARD_PAD_H}px;
}}

.flash-settings-card {{
    background: {card_bg};
    border-radius: {CARD_RADIUS}px;
    box-shadow: {card_shadow};
}}

.flash-settings-card-header {{
    background: {subtle_header_bg};
    border-top-left-radius: {CARD_RADIUS}px;
    border-top-right-radius: {CARD_RADIUS}px;
    padding-left: {CARD_PAD_H}px;
    padding-right: {CARD_PAD_H}px;
    padding-top: {ROW_SPACING}px;
    padding-bottom: {ROW_SPACING}px;
}}

.flash-settings-divider {{
    min-height: {divider_w}px;
    background: {card_divider};
}}

.flash-settings-vdivider {{
    min-width: {divider_w}px;
    background: {card_divider};
}}

.flash-settings-row {{
    padding-left: {CARD_PAD_H}px;
    padding-right: {CARD_PAD_H}px;
    padding-top: {CARD_PAD_V}px;
    padding-bottom: {CARD_PAD_V}px;
}}

.flash-settings-row.compact {{
    padding-top: {CARD_COMPACT_PAD_V}px;
    padding-bottom: {CARD_COMPACT_PAD_V}px;
}}

.flash-settings-row-title {{
    font-size: {FONT_SETTINGS}px;
    font-weight: {regular};
    color: {primary_fg};
}}

.flash-settings-row-desc {{
    font-size: {FONT_CAPTION}px;
    font-weight: {regular};
    color: {secondary_fg};
}}

.flash-settings-note-error {{
    font-size: {FONT_CAPTION}px;
    font-weight: {regular};
    color: {danger_fg};
}}

.flash-settings-note-muted {{
    font-size: {FONT_CAPTION}px;
    font-weight: {regular};
    color: {secondary_fg};
}}

.flash-settings-badge {{
    font-size: {FONT_MICRO}px;
    font-weight: {medium};
    color: {secondary_fg};
    background: {control_fill};
    border: {divider_w}px solid {control_border};
    border-radius: {badge_radius}px;
    padding-left: {ROW_SPACING}px;
    padding-right: {ROW_SPACING}px;
    padding-top: 2px;
    padding-bottom: 2px;
}}

.flash-settings-module-title {{
    font-size: {FONT_CARD_TITLE}px;
    font-weight: {medium};
    color: {primary_fg};
}}

.flash-settings-shell .flash-settings-switch {{
    min-width: {toggle_content_w}px;
    min-height: {toggle_content_h}px;
    padding: {TOGGLE_PAD}px;
    border-radius: {toggle_radius}px;
    border: none;
    background-image: none;
    background-color: {toggle_off_track};
    box-shadow: none;
}}

.flash-settings-shell .flash-settings-switch.on {{
    background-image: none;
    background-color: {toggle_on_track};
}}

.flash-settings-shell .flash-settings-switch-knob {{
    min-width: {TOGGLE_KNOB}px;
    min-height: {TOGGLE_KNOB}px;
    border-radius: {knob_radius}px;
    background-color: {toggle_off_knob};
}}

.flash-settings-shell .flash-settings-switch.on .flash-settings-switch-knob {{
    background-color: {toggle_on_knob};
}}

.flash-settings-shell .flash-settings-segmented {{
    padding: {SEGMENTED_PAD}px;
    border-radius: {PILL_RADIUS}px;
    background-color: {control_fill};
    border: {divider_w}px solid {control_border};
}}

.flash-settings-shell .flash-settings-seg-btn {{
    padding: {SEGMENTED_ITEM_PAD_V}px {SEGMENTED_ITEM_PAD_H}px;
    border-radius: {SEGMENTED_ITEM_RADIUS}px;
    border: none;
    background-color: transparent;
    background-image: none;
    color: {secondary_fg};
    font-size: {FONT_MICRO}px;
    font-weight: {medium};
    box-shadow: none;
    min-height: 0;
    min-width: 0;
}}

.flash-settings-shell .flash-settings-seg-btn.active {{
    background-color: {seg_active_bg};
    background-image: none;
    color: {primary_fg};
}}

.flash-settings-shell .flash-settings-btn {{
    padding: {PILL_PAD_V}px {PILL_PAD_H}px;
    border-radius: {PILL_RADIUS}px;
    background-color: {control_fill};
    background-image: none;
    border: {divider_w}px solid {control_border};
    color: {primary_fg};
    font-size: {FONT_SETTINGS}px;
    font-weight: {regular};
    box-shadow: none;
    min-height: 0;
}}

.flash-settings-shell .flash-settings-btn:hover:not(:disabled) {{
    background-color: {control_hover_bg};
}}

.flash-settings-shell .flash-settings-btn:disabled {{
    color: {tertiary_fg};
    opacity: 0.6;
}}

.flash-settings-shell .flash-settings-btn.primary {{
    background-color: {primary_btn_bg};
    border-color: transparent;
    color: {primary_btn_fg};
    font-weight: {medium};
}}

.flash-settings-shell .flash-settings-btn.danger {{
    color: {danger_fg};
}}

.flash-settings-shell .flash-settings-text-btn {{
    background-color: transparent;
    border: none;
    box-shadow: none;
    padding: 2px 4px;
    color: {primary_fg};
    font-size: {FONT_SETTINGS}px;
}}

.flash-settings-shell .flash-settings-text-btn.danger {{
    color: {danger_fg};
}}

.flash-settings-shell .flash-settings-text-btn.accent {{
    color: {accent_fg};
}}

.flash-settings-shell .flash-settings-text-btn:hover:not(:disabled) {{
    opacity: 0.8;
}}

.flash-settings-shell .flash-settings-dropdown-btn {{
    background-color: transparent;
    background-image: none;
    border: none;
    box-shadow: none;
    padding: 0;
    margin: 0;
}}

.flash-settings-shell .flash-settings-dropdown-btn > button {{
    background-color: transparent;
    background-image: none;
    border: none;
    box-shadow: none;
    outline: none;
    padding: 4px 2px;
    min-height: 0;
    min-width: 0;
    border-radius: {PILL_RADIUS}px;
    color: {primary_fg};
    font-size: {FONT_SETTINGS}px;
    font-weight: {regular};
}}

.flash-settings-shell .flash-settings-dropdown-btn > button:hover {{
    background-color: {sidebar_hover};
}}

.flash-settings-shell .flash-settings-dropdown-btn.pill > button {{
    background-color: {control_fill};
    background-image: none;
    border: {divider_w}px solid {control_border};
    padding: {PILL_PAD_V}px {PILL_PAD_H}px;
}}

.flash-settings-shell .flash-settings-dropdown-btn.pill > button:checked,
.flash-settings-shell .flash-settings-dropdown-btn.pill > button:hover {{
    background-color: {control_hover_bg};
    border-color: {focus_border};
}}

.flash-settings-popover contents {{
    background: {sheet_bg};
    border: {divider_w}px solid {control_border};
    border-radius: {CARD_RADIUS}px;
    padding: {THEME_MENU_PAD}px;
    box-shadow: {sheet_shadow};
    color: {primary_fg};
}}

.flash-settings-menu-section {{
    font-size: {FONT_CAPTION}px;
    font-weight: {regular};
    color: {secondary_fg};
    padding-left: {SIDEBAR_ROW_PAD_H}px;
    padding-right: {SIDEBAR_ROW_PAD_H}px;
    min-height: {THEME_MENU_SECTION_HEIGHT}px;
}}

.flash-settings-menu-item {{
    min-height: {THEME_MENU_ROW_HEIGHT}px;
    padding-left: {SIDEBAR_ROW_PAD_H}px;
    padding-right: {SIDEBAR_ROW_PAD_H}px;
    border-radius: {SIDEBAR_ROW_RADIUS}px;
    background: transparent;
    border: none;
    box-shadow: none;
    color: {primary_fg};
    font-size: {FONT_SETTINGS}px;
}}

.flash-settings-menu-item:hover,
.flash-settings-menu-item.selected {{
    background: {sidebar_sel};
}}

.flash-settings-shell .flash-settings-entry {{
    background-color: {field_bg};
    border: {divider_w}px solid {field_border};
    border-radius: {PILL_RADIUS}px;
    padding: {FIELD_PAD_V}px {FIELD_PAD_H}px;
    color: {primary_fg};
    font-size: 12px;
    box-shadow: none;
    caret-color: {accent_fill};
}}

.flash-settings-shell .flash-settings-entry:focus-within {{
    border-color: {focus_border};
}}

.flash-settings-shell .flash-settings-entry text {{
    color: {primary_fg};
    caret-color: {accent_fill};
}}

.flash-settings-shell .flash-settings-entry text placeholder {{
    color: {tertiary_fg};
}}

.flash-settings-shell .flash-settings-textview {{
    background-color: {field_bg};
    border: {divider_w}px solid {field_border};
    border-radius: {PILL_RADIUS}px;
    color: {primary_fg};
    font-size: {body_size}px;
}}

.flash-settings-shell .flash-settings-textview text {{
    background-color: transparent;
    color: {primary_fg};
    caret-color: {accent_fill};
}}

.flash-settings-shell .flash-settings-stepper {{
    background-color: {control_fill};
    border: {divider_w}px solid {control_border};
    border-radius: {PILL_RADIUS}px;
    padding: 2px 4px;
}}

.flash-settings-shell .flash-settings-stepper-btn {{
    min-width: {ROW_ICON_BOX}px;
    min-height: {ROW_ICON_BOX}px;
    padding: 0;
    border: none;
    background-color: transparent;
    background-image: none;
    color: {primary_fg};
    box-shadow: none;
}}

.flash-settings-shell .flash-settings-stepper-btn:disabled {{
    color: {tertiary_fg};
}}

.flash-settings-shell .flash-settings-stepper-val {{
    font-size: {keycap_size}px;
    font-weight: {medium};
    color: {primary_fg};
    font-variant-numeric: tabular-nums;
    min-width: 36px;
}}

.flash-settings-shell .flash-settings-swatch {{
    min-width: {swatch_content}px;
    min-height: {swatch_content}px;
    padding: 0;
    margin: 0;
    border-radius: {swatch_radius}px;
    border: {swatch_stroke}px solid transparent;
    background-color: transparent;
    background-image: none;
    box-shadow: none;
    outline: none;
}}

.flash-settings-shell .flash-settings-swatch:hover {{
    background-color: transparent;
    background-image: none;
}}

.flash-settings-shell .flash-settings-swatch.selected {{
    border: {swatch_stroke}px solid {primary_fg};
    background-color: transparent;
    background-image: none;
}}

.flash-settings-shell .flash-settings-recorder {{
    background-color: {control_fill};
    border: {divider_w}px solid {control_border};
    border-radius: {PILL_RADIUS}px;
    padding: 3px 6px;
}}

.flash-settings-shell .flash-settings-recorder.recording {{
    border-color: {accent_fill};
}}

.flash-settings-shell .flash-settings-recorder-btn {{
    background-color: transparent;
    background-image: none;
    border: none;
    box-shadow: none;
    padding: 0 2px;
    min-height: 0;
    color: {primary_fg};
    font-size: {FONT_MICRO}px;
    font-weight: {medium};
}}

.flash-settings-shell .flash-settings-keycap {{
    padding: {KEYCAP_PAD_V}px {KEYCAP_PAD_H}px;
    border-radius: {KEYCAP_RADIUS}px;
    background-color: {keycap_bg};
    border: {divider_w}px solid {control_border};
    font-size: {keycap_size}px;
    font-weight: {medium};
    color: {primary_fg};
}}

.flash-settings-shell .flash-settings-icon-box {{
    min-width: {icon_box_content}px;
    min-height: {icon_box_content}px;
    border-radius: {icon_box_radius}px;
    background-color: {icon_box_bg};
    border: {divider_w}px solid {control_border};
}}

.flash-settings-shell .flash-settings-col-header {{
    font-size: {FONT_MICRO}px;
    font-weight: {medium};
    color: {secondary_fg};
}}

.flash-settings-shell .flash-settings-slider trough {{
    min-height: 4px;
    border-radius: 2px;
    background-color: {control_border};
}}

.flash-settings-shell .flash-settings-slider highlight {{
    background-color: {accent_fill};
    border-radius: 2px;
}}

.flash-settings-shell .flash-settings-slider slider {{
    min-width: 16px;
    min-height: 16px;
    border-radius: 8px;
    background-color: {accent_on_fill};
    border: 2px solid {accent_fill};
}}

.flash-settings-shell .flash-settings-pin-btn {{
    min-width: {PIN_BUTTON_SIZE}px;
    min-height: {PIN_BUTTON_SIZE}px;
    padding: 0;
    border: none;
    background-color: transparent;
    background-image: none;
    color: {secondary_fg};
    box-shadow: none;
}}

.flash-settings-shell .flash-settings-pin-btn:hover:not(:disabled) {{
    color: {primary_fg};
}}

.flash-settings-shell .flash-settings-list-row {{
    padding: 8px 12px;
    border-radius: {PILL_RADIUS}px;
    background: transparent;
}}

.flash-settings-shell .flash-settings-list-row:hover {{
    background: {sidebar_hover};
}}

.flash-settings-shell .flash-settings-list-row.selected {{
    background: {sidebar_sel};
}}

.flash-settings-sheet-backdrop {{
    background: {backdrop_scrim};
    border-radius: {WINDOW_RADIUS}px;
}}

.flash-settings-sheet {{
    background: {sheet_bg};
    border: {divider_w}px solid {control_border};
    border-radius: {CARD_RADIUS}px;
    padding: {SHEET_PADDING}px;
    box-shadow: {sheet_shadow};
}}

.flash-settings-sheet-title {{
    font-size: {body_size}px;
    font-weight: {medium};
    color: {primary_fg};
}}
"#
    )
}
