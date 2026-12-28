//! Token-driven CSS for the floating Markdown Notes & Tasks window.
//! Every literal value cites `NotesMetrics` (`ThemeMetrics.swift`) or `FlashTokens`.

use crate::settings::palette::ResolvedPalette;
use crate::theme::{GLASS_BLUR, UNBLURRED_FILL_ALPHA, rgba};
use crate::tokens;

/// `ThemeMetrics.swift`: `NotesMetrics.windowWidth` (860 pt).
pub const WINDOW_WIDTH: i32 = 860;
/// `ThemeMetrics.swift`: `NotesMetrics.windowHeight` (580 pt).
pub const WINDOW_HEIGHT: i32 = 580;
/// `ThemeMetrics.swift`: `NotesMetrics.sidebarWidth` (244 pt).
pub const SIDEBAR_WIDTH: i32 = 244;
/// `ThemeMetrics.swift`: `NotesMetrics.toolbarHeight` (46 pt).
pub const TOOLBAR_HEIGHT: f64 = 46.0;
/// `ThemeMetrics.swift`: `NotesMetrics.footerHeight` (32 pt).
pub const FOOTER_HEIGHT: f64 = 32.0;
/// `ThemeMetrics.swift`: `NotesMetrics.editorPadding` (24 pt).
pub const EDITOR_PADDING: f64 = 24.0;
/// `ThemeMetrics.swift`: `NotesMetrics.editorMaxWidth` (680 pt).
pub const EDITOR_MAX_WIDTH: i32 = 680;
/// `ThemeMetrics.swift`: `NotesMetrics.taskRowHeight` (`FlashTokens.Notes.taskRowHeight` = 44 pt).
pub const TASK_ROW_HEIGHT: f64 = tokens::notes::TASK_ROW_HEIGHT;
/// `ThemeMetrics.swift`: `NotesMetrics.quickAddHeight` (36 pt).
pub const QUICK_ADD_HEIGHT: f64 = 36.0;
/// `ThemeMetrics.swift`: `NotesMetrics.searchFieldHeight` (30 pt).
pub const SEARCH_FIELD_HEIGHT: f64 = 30.0;
/// `ThemeMetrics.swift`: `NotesMetrics.badgeRadius` (`FlashTokens.Notes.badgeRadius` = 6 pt).
pub const BADGE_RADIUS: f64 = tokens::notes::BADGE_RADIUS;
/// `ThemeMetrics.swift`: `NotesMetrics.checkboxSize` (`FlashTokens.Notes.checkboxSize` = 18 pt).
pub const CHECKBOX_SIZE: i32 = tokens::notes::CHECKBOX_SIZE as i32;
/// `ThemeMetrics.swift`: `NotesMetrics.spaceExtraSmall` (`FlashTokens.Space.xs` = 4 pt).
pub const SPACE_XS: f64 = tokens::space::XS;
/// `ThemeMetrics.swift`: `NotesMetrics.spaceSmall` (`FlashTokens.Space.s` = 8 pt).
pub const SPACE_S: f64 = tokens::space::S;
/// `ThemeMetrics.swift`: `NotesMetrics.spaceMedium` (`FlashTokens.Space.m` = 12 pt).
pub const SPACE_M: f64 = tokens::space::M;
/// `ThemeMetrics.swift`: `NotesMetrics.controlRadius` (`FlashTokens.Radius.control` = 8 pt).
pub const CONTROL_RADIUS: f64 = tokens::radius::CONTROL;
/// `ThemeMetrics.swift`: `NotesMetrics.pillRadius` (7 pt).
pub const PILL_RADIUS: f64 = 7.0;
/// `ThemeMetrics.swift`: `NotesMetrics.pillHeight` (26 pt).
pub const PILL_HEIGHT: f64 = 26.0;
/// `ThemeMetrics.swift`: `NotesMetrics.pillPadH` (10 pt).
pub const PILL_PAD_H: f64 = 10.0;
/// `ThemeMetrics.swift`: `NotesMetrics.statusDotSize` (6 pt).
pub const STATUS_DOT_SIZE: f64 = 6.0;
/// `ThemeMetrics.swift`: `NotesMetrics.badgeOpacity`.
pub const BADGE_OPACITY: f64 = 0.16;
/// `SettingsChrome.swift`: window corner radius (14 pt for floating utility window).
pub const WINDOW_RADIUS: f64 = 14.0;
/// `ThemeMetrics.swift`: `PageMetrics.quoteBarWidth` (3 pt).
pub const QUOTE_BAR_WIDTH: i32 = 3;

pub fn build_notes_css(p: &ResolvedPalette, blurred: bool, ui_font: &str) -> String {
    let dark = p.dark;
    let divider_w = tokens::launcher::DIVIDER_WIDTH;
    let regular = tokens::font::weight::REGULAR;
    let medium = tokens::font::weight::MEDIUM;
    let semibold = 600;
    let backdrop_filter = if blurred {
        format!("backdrop-filter: blur({GLASS_BLUR}px);")
    } else {
        String::new()
    };
    let window_bg = rgba(
        p.bg_window,
        if blurred { 0.96 } else { UNBLURRED_FILL_ALPHA },
    );
    let window_border = rgba(p.stroke_overlay, 1.0);
    let elevated_bg = rgba(p.bg_elevated, 1.0);
    let sidebar_bg = rgba(p.bg_sidebar, 1.0);
    let card_bg = rgba(p.bg_card, 1.0);
    let divider = rgba(p.stroke_divider, 1.0);
    let control_fill = rgba(p.fill_control, 1.0);
    let control_hover = rgba(p.fill_hover, 1.0);
    let control_stroke = rgba(p.stroke_control, 1.0);
    let selected_fill = rgba(p.fill_selected, 1.0);
    let field_bg = rgba(p.bg_window, if dark { 0.65 } else { 0.92 });
    let focus_border = rgba(p.accent_fill, 0.75);
    let primary_fg = rgba(p.text_primary, 1.0);
    let secondary_fg = rgba(p.text_secondary, 1.0);
    let tertiary_fg = rgba(p.text_tertiary, 1.0);
    let accent_fill = rgba(p.accent_fill, 1.0);
    let accent_fg = rgba(p.accent_text, 1.0);
    let primary_btn_bg = rgba(p.text_primary, 1.0);
    let primary_btn_fg = rgba(p.bg_window, 1.0);
    let success_fg = rgba(p.status_success, 1.0);
    let warning_fg = rgba(p.status_warning, 1.0);
    let danger_fg = rgba(p.status_danger, 1.0);
    let badge_high_bg = rgba(p.status_danger, BADGE_OPACITY);
    let badge_med_bg = rgba(p.status_warning, BADGE_OPACITY);
    let badge_low_bg = rgba(p.text_secondary, BADGE_OPACITY);
    let scroll_thumb = rgba(p.highlight, if dark { 0.16 } else { 0.14 });
    let popover_shadow = rgba(p.shadow, if dark { 0.45 } else { 0.16 });
    let dot_r = STATUS_DOT_SIZE / 2.0;

    format!(
        r#"
window.flash-notes-window,
window.flash-notes-window > widget {{
    background: transparent;
    border: none;
    box-shadow: none;
    padding: 0;
    margin: 0;
}}

.flash-notes-shell button,
.flash-notes-shell entry,
.flash-notes-shell menubutton,
.flash-notes-shell menubutton > button,
.flash-notes-shell scrolledwindow,
.flash-notes-shell textview {{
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

.flash-notes-shell {{
    background: {window_bg};
    {backdrop_filter}
    border-radius: {WINDOW_RADIUS}px;
    border: {divider_w}px solid {window_border};
    font-family: "{ui_font}", "Inter", sans-serif;
    color: {primary_fg};
}}

.flash-notes-toolbar {{
    min-height: {TOOLBAR_HEIGHT}px;
    padding-left: {SPACE_M}px;
    padding-right: {SPACE_M}px;
    background: {elevated_bg};
}}

.flash-notes-hairline {{
    min-height: {divider_w}px;
    background: {divider};
}}

.flash-notes-vhairline {{
    min-width: {divider_w}px;
    background: {divider};
}}

.flash-notes-switcher {{
    background: {card_bg};
    border-radius: {CONTROL_RADIUS}px;
    padding: {SPACE_XS}px;
}}

.flash-notes-shell .flash-notes-tab {{
    min-height: {PILL_HEIGHT}px;
    padding: 0 {PILL_PAD_H}px;
    border-radius: {PILL_RADIUS}px;
    border: {divider_w}px solid transparent;
    font-size: 11.5px;
    font-weight: {regular};
    color: {secondary_fg};
    background-color: transparent;
}}

.flash-notes-shell .flash-notes-tab:hover {{
    background-color: {control_hover};
    color: {primary_fg};
}}

.flash-notes-shell .flash-notes-tab.active {{
    background-color: {selected_fill};
    border-color: {control_stroke};
    font-weight: {medium};
    color: {primary_fg};
}}

.flash-notes-shell .flash-notes-pill {{
    min-height: {PILL_HEIGHT}px;
    padding: 0 {PILL_PAD_H}px;
    border-radius: {PILL_RADIUS}px;
    border: {divider_w}px solid transparent;
    background-color: {control_fill};
    color: {secondary_fg};
    font-size: 11.5px;
    font-weight: {regular};
}}

.flash-notes-shell .flash-notes-pill:hover {{
    background-color: {control_hover};
    color: {primary_fg};
}}

.flash-notes-shell .flash-notes-pill.active {{
    background-color: {selected_fill};
    border-color: {control_stroke};
    color: {primary_fg};
}}

.flash-notes-shell .flash-notes-icon-btn {{
    min-width: {PILL_HEIGHT}px;
    min-height: {PILL_HEIGHT}px;
    border-radius: {PILL_RADIUS}px;
    background-color: transparent;
    color: {secondary_fg};
}}

.flash-notes-shell .flash-notes-icon-btn:hover {{
    background-color: {control_hover};
}}

.flash-notes-shell .flash-notes-icon-btn.active {{
    background-color: {selected_fill};
    color: {accent_fg};
}}

.flash-notes-shell .flash-notes-primary-btn {{
    min-height: {PILL_HEIGHT}px;
    padding: 0 {PILL_PAD_H}px;
    border-radius: {PILL_RADIUS}px;
    background-color: {primary_btn_bg};
    color: {primary_btn_fg};
    font-size: 12px;
    font-weight: {medium};
}}

.flash-notes-shell .flash-notes-primary-btn:disabled {{
    opacity: 0.45;
}}

.flash-notes-status-banner {{
    background: {card_bg};
    padding: {SPACE_XS}px {SPACE_M}px;
}}

.flash-notes-status-text {{
    font-size: 11.5px;
    color: {secondary_fg};
}}

.flash-notes-sidebar {{
    background: {sidebar_bg};
}}

.flash-notes-search-wrap {{
    min-height: {SEARCH_FIELD_HEIGHT}px;
    padding: 0 {SPACE_S}px;
    border-radius: {PILL_RADIUS}px;
    background: {field_bg};
    border: {divider_w}px solid {divider};
}}

.flash-notes-search-wrap:focus-within {{
    border-color: {focus_border};
}}

.flash-notes-shell .flash-notes-search-entry {{
    font-size: 11.5px;
    color: {primary_fg};
    caret-color: {accent_fill};
}}

.flash-notes-shell .flash-notes-search-entry text placeholder {{
    color: {tertiary_fg};
}}

.flash-notes-row {{
    border-radius: {CONTROL_RADIUS}px;
    border: {divider_w}px solid transparent;
    background: transparent;
}}

.flash-notes-row:hover {{
    background: {control_hover};
}}

.flash-notes-row.selected {{
    background: {selected_fill};
    border-color: {control_stroke};
}}

.flash-notes-shell .flash-notes-row-hit {{
    padding: {SPACE_S}px;
    background-color: transparent;
}}

.flash-notes-row-title {{
    font-size: 11.5px;
    font-weight: {regular};
    color: {primary_fg};
}}

.flash-notes-row.selected .flash-notes-row-title {{
    font-weight: {medium};
}}

.flash-notes-row-preview {{
    font-size: 11px;
    color: {tertiary_fg};
}}

.flash-notes-titlebar {{
    padding: {SPACE_M}px {EDITOR_PADDING}px;
}}

.flash-notes-shell .flash-notes-title-entry {{
    font-size: 20px;
    font-weight: {semibold};
    color: {primary_fg};
    caret-color: {accent_fill};
}}

.flash-notes-shell .flash-notes-title-entry text placeholder {{
    color: {tertiary_fg};
}}

.flash-notes-shell .flash-notes-editor,
.flash-notes-shell .flash-notes-editor text {{
    background: transparent;
    color: {primary_fg};
    caret-color: {accent_fill};
    font-size: 13px;
}}

.flash-notes-preview-wrap {{
    padding: {EDITOR_PADDING}px;
}}

.flash-notes-md-h1 {{
    font-size: 20px;
    font-weight: {semibold};
    color: {primary_fg};
}}

.flash-notes-md-h2 {{
    font-size: 16px;
    font-weight: {semibold};
    color: {primary_fg};
}}

.flash-notes-md-h3 {{
    font-size: 14px;
    font-weight: {medium};
    color: {primary_fg};
}}

.flash-notes-md-body {{
    font-size: 13px;
    color: {primary_fg};
}}

.flash-notes-md-quote {{
    font-size: 13px;
    color: {secondary_fg};
}}

.flash-notes-md-quote-bar {{
    background: {accent_fill};
    min-width: {QUOTE_BAR_WIDTH}px;
}}

.flash-notes-md-code {{
    font-family: monospace;
    font-size: 12px;
    color: {primary_fg};
    background: {card_bg};
    border-radius: {CONTROL_RADIUS}px;
    padding: {SPACE_S}px;
}}

.flash-notes-quickadd-bar {{
    padding: {SPACE_S}px {SPACE_M}px;
    background: {elevated_bg};
}}

.flash-notes-quickadd-wrap {{
    min-height: {QUICK_ADD_HEIGHT}px;
    padding: 0 {SPACE_M}px;
    border-radius: {CONTROL_RADIUS}px;
    background: {field_bg};
    border: {divider_w}px solid {divider};
}}

.flash-notes-quickadd-wrap:focus-within {{
    border-color: {focus_border};
}}

.flash-notes-shell .flash-notes-quickadd-entry {{
    font-size: 13px;
    color: {primary_fg};
    caret-color: {accent_fill};
}}

.flash-notes-shell .flash-notes-quickadd-entry text placeholder {{
    color: {tertiary_fg};
}}

.flash-notes-shell .flash-notes-menu-btn > button {{
    min-height: {PILL_HEIGHT}px;
    padding: 0 {PILL_PAD_H}px;
    border-radius: {PILL_RADIUS}px;
    color: {secondary_fg};
    font-size: 11.5px;
    background-color: transparent;
}}

.flash-notes-shell .flash-notes-menu-btn > button:hover {{
    background-color: {control_hover};
    color: {primary_fg};
}}

.flash-notes-filter-bar {{
    padding: {SPACE_S}px {SPACE_M}px;
}}

.flash-notes-task-row {{
    min-height: {TASK_ROW_HEIGHT}px;
    padding: 0 {SPACE_M}px;
    border-radius: {CONTROL_RADIUS}px;
    background: {card_bg};
    border: {divider_w}px solid transparent;
}}

.flash-notes-task-row:hover {{
    background: {control_hover};
}}

.flash-notes-task-row.focused {{
    background: {selected_fill};
    border-color: {control_stroke};
}}

.flash-notes-task-title {{
    font-size: 13px;
    color: {primary_fg};
}}

.flash-notes-task-title.done {{
    color: {tertiary_fg};
}}

.flash-notes-task-notes {{
    font-size: 11.5px;
    color: {secondary_fg};
}}

.flash-notes-task-due {{
    font-size: 10.5px;
    font-weight: {medium};
    color: {secondary_fg};
    font-variant-numeric: tabular-nums;
}}

.flash-notes-task-due.overdue {{
    color: {danger_fg};
}}

.flash-notes-priority-badge {{
    border-radius: {BADGE_RADIUS}px;
    padding: 2px 7px;
    font-size: 10.5px;
    font-weight: {medium};
}}

.flash-notes-priority-badge.high {{
    background: {badge_high_bg};
    color: {danger_fg};
}}

.flash-notes-priority-badge.medium {{
    background: {badge_med_bg};
    color: {warning_fg};
}}

.flash-notes-priority-badge.low {{
    background: {badge_low_bg};
    color: {secondary_fg};
}}

.flash-notes-footer {{
    min-height: {FOOTER_HEIGHT}px;
    padding-left: {SPACE_M}px;
    padding-right: {SPACE_M}px;
    background: {elevated_bg};
}}

.flash-notes-status-dot {{
    min-width: {STATUS_DOT_SIZE}px;
    min-height: {STATUS_DOT_SIZE}px;
    border-radius: {dot_r}px;
    background: {success_fg};
}}

.flash-notes-status-dot.dirty {{
    background: {warning_fg};
}}

.flash-notes-footer-text {{
    font-size: 11px;
    color: {secondary_fg};
    font-variant-numeric: tabular-nums;
}}

.flash-notes-footer-muted {{
    font-size: 11px;
    color: {tertiary_fg};
}}

.flash-notes-empty {{
    font-size: 13px;
    color: {secondary_fg};
}}

.flash-notes-popover contents {{
    background: {elevated_bg};
    border: {divider_w}px solid {control_stroke};
    border-radius: 10px;
    padding: 4px;
    box-shadow: 0 10px 28px {popover_shadow};
    color: {primary_fg};
}}

.flash-notes-popover button {{
    min-height: 26px;
    padding: 0 8px;
    border-radius: 6px;
    background: transparent;
    border: none;
    box-shadow: none;
    color: {primary_fg};
    font-size: 12px;
}}

.flash-notes-popover button:hover {{
    background: {selected_fill};
}}

.flash-notes-scroll > scrollbar {{
    background: transparent;
    border: none;
}}

.flash-notes-scroll > scrollbar slider {{
    min-width: 4px;
    border-radius: 4px;
    background: {scroll_thumb};
}}
"#
    )
}
