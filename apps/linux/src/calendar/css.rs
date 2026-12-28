//! Token-driven CSS for the Calendar window, mini month, toolbar, grid, inspector, and forms.
//! Every literal value cites `CalendarMetrics` (`ThemeMetrics.swift`, `CalendarChrome.swift`)
//! or `FlashTokens.Calendar`.

use crate::settings::palette::ResolvedPalette;
use crate::theme::{GLASS_BLUR, UNBLURRED_FILL_ALPHA, rgba};
use crate::tokens;

/// `FlashTokens.Calendar.windowWidth` (1280 pt).
pub const WINDOW_WIDTH: i32 = tokens::calendar::WINDOW_WIDTH as i32;
/// `FlashTokens.Calendar.windowHeight` (780 pt).
pub const WINDOW_HEIGHT: i32 = tokens::calendar::WINDOW_HEIGHT as i32;
/// `FlashTokens.Calendar.sidebarWidth` (212 pt).
pub const SIDEBAR_WIDTH: i32 = tokens::calendar::SIDEBAR_WIDTH as i32;
/// `CalendarChrome.swift`: `trafficLightClearance` (50 pt).
pub const TRAFFIC_CLEARANCE: f64 = 50.0;
/// `CalendarChrome.swift`: `sidebarPadH` (14 pt).
pub const SIDEBAR_PAD_H: f64 = 14.0;
/// `CalendarChrome.swift`: `sidebarSectionGap` (18 pt).
pub const SIDEBAR_SECTION_GAP: f64 = 18.0;
/// `CalendarChrome.swift`: `sidebarRowHeight` (26 pt).
pub const SIDEBAR_ROW_HEIGHT: f64 = 26.0;
/// `CalendarChrome.swift`: `sidebarRowRadius` (6 pt).
pub const SIDEBAR_ROW_RADIUS: f64 = 6.0;
/// `CalendarChrome.swift`: `sidebarRowPadH` (6 pt).
pub const SIDEBAR_ROW_PAD_H: f64 = 6.0;
/// `CalendarChrome.swift`: `calendarCheckSize` (14 pt).
pub const CHECK_SIZE: i32 = 14;
/// `CalendarChrome.swift`: `chromeToolbarHeight` (52 pt).
pub const TOOLBAR_HEIGHT: f64 = 52.0;
/// `CalendarChrome.swift`: `chromeToolbarPadH` (20 pt).
pub const TOOLBAR_PAD_H: f64 = 20.0;
/// `CalendarChrome.swift`: `chromeControlHeight` (26 pt).
pub const CONTROL_HEIGHT: f64 = 26.0;
/// `CalendarChrome.swift`: `chromeControlRadius` (6 pt).
pub const CONTROL_RADIUS: f64 = 6.0;
/// `CalendarChrome.swift`: `chromeControlPadH` (9 pt).
pub const CONTROL_PAD_H: f64 = 9.0;
/// `CalendarChrome.swift`: `chromeIconButton` (26 pt).
pub const ICON_BTN_SIZE: f64 = 26.0;
/// `CalendarChrome.swift`: `chromeGroupGap` (6 pt).
pub const GROUP_GAP: f64 = 6.0;
/// `CalendarChrome.swift`: `chromeSearchWidth` (168 pt).
pub const SEARCH_WIDTH: i32 = 168;
/// `CalendarChrome.swift`: `chromeDayHeaderHeight` (36 pt).
pub const DAY_HEADER_HEIGHT: f64 = 36.0;
/// `FlashTokens.Calendar.allDayHeight` (26 pt).
pub const ALL_DAY_HEIGHT: f64 = tokens::calendar::ALL_DAY_HEIGHT;
/// `FlashTokens.Calendar.timeColumnWidth` (50 pt).
pub const TIME_COL_WIDTH: i32 = tokens::calendar::TIME_COLUMN_WIDTH as i32;
/// `FlashTokens.Calendar.hourHeight` (60 pt).
pub const HOUR_HEIGHT: f64 = tokens::calendar::HOUR_HEIGHT;
/// `CalendarChrome.swift`: `miniCellSize` (24 pt).
pub const MINI_CELL_SIZE: i32 = 24;
/// `CalendarChrome.swift`: `miniCellRadius` (6 pt).
pub const MINI_CELL_RADIUS: f64 = 6.0;
/// `CalendarChrome.swift`: `miniBandRadius` (7 pt).
pub const MINI_BAND_RADIUS: f64 = 7.0;
/// `CalendarChrome.swift`: `todayBadgeHeight` (20 pt).
pub const TODAY_BADGE_HEIGHT: f64 = 20.0;
/// `CalendarChrome.swift`: `todayBadgeRadius` (5 pt).
pub const TODAY_BADGE_RADIUS: f64 = 5.0;
/// `CalendarChrome.swift`: `todayBadgePadH` (5 pt).
pub const TODAY_BADGE_PAD_H: f64 = 5.0;
/// `CalendarChrome.swift`: `nowPillHeight` (17 pt).
pub const NOW_PILL_HEIGHT: f64 = 17.0;
/// `CalendarChrome.swift`: `nowPillRadius` (5 pt).
pub const NOW_PILL_RADIUS: f64 = 5.0;
/// `FlashTokens.Calendar.popoverWidth` (300 pt).
pub const INSPECTOR_WIDTH: i32 = tokens::calendar::POPOVER_WIDTH as i32;
/// `CalendarMetrics.inspectorCardRadius` (10 pt).
pub const INSPECTOR_CARD_RADIUS: f64 = 10.0;
/// `CalendarMetrics.inspectorCardPad` (12 pt).
pub const INSPECTOR_CARD_PAD: f64 = 12.0;
/// `CalendarMetrics.dotSize` (8 pt).
pub const DOT_SIZE: i32 = tokens::calendar::DOT_SIZE as i32;
/// `CalendarMetrics.closeButtonSize` (24 pt).
pub const CLOSE_BTN_SIZE: f64 = 24.0;
/// Window corner radius matching Settings floating utility windows.
pub const WINDOW_RADIUS: f64 = 14.0;
/// Coral/red "now" indicator matching `calendar-week.png`.
pub const NOW_ACCENT_RGB: u32 = 0xF05656;

pub fn build_calendar_css(p: &ResolvedPalette, blurred: bool, ui_font: &str) -> String {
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
    let sidebar_bg = rgba(p.bg_sidebar, 1.0);
    let elevated_bg = rgba(p.bg_elevated, 1.0);
    let chrome_line = rgba(p.text_primary, if dark { 0.09 } else { 0.11 });
    let ctrl_fill = rgba(p.text_primary, if dark { 0.07 } else { 0.055 });
    let ctrl_hover = rgba(p.text_primary, if dark { 0.11 } else { 0.085 });
    let week_band = rgba(p.text_primary, if dark { 0.07 } else { 0.06 });
    let new_fill = rgba(p.accent_fill, if dark { 0.14 } else { 0.11 });
    let new_hover = rgba(p.accent_fill, if dark { 0.20 } else { 0.17 });
    let primary_fg = rgba(p.text_primary, 1.0);
    let secondary_fg = rgba(p.text_secondary, 1.0);
    let tertiary_fg = rgba(p.text_tertiary, 1.0);
    let accent_fill = rgba(p.accent_fill, 1.0);
    let accent_text = rgba(p.accent_text, 1.0);
    let accent_on = rgba(p.accent_on_fill, 1.0);
    let danger_fg = rgba(p.status_danger, 1.0);
    let danger_bg = rgba(p.status_danger, 0.14);
    let now_bg = rgba(NOW_ACCENT_RGB, 1.0);
    let rsvp_sel_bg = rgba(p.accent_fill, 0.22);
    let field_bg = rgba(p.bg_window, if dark { 0.65 } else { 0.92 });
    let focus_border = rgba(p.accent_fill, 0.75);
    let scrim_bg = rgba(p.shadow, if dark { 0.50 } else { 0.22 });
    let sheet_shadow = rgba(p.shadow, if dark { 0.52 } else { 0.18 });
    let scroll_thumb = rgba(p.highlight, if dark { 0.18 } else { 0.14 });
    let traffic_close = "#FF5F57";
    let traffic_min = "#FEBC2E";
    let traffic_max = "#28C840";

    format!(
        r#"
window.flash-calendar-window,
window.flash-calendar-window > widget {{
    background: transparent;
    border: none;
    box-shadow: none;
    padding: 0;
    margin: 0;
}}

.flash-calendar-shell button,
.flash-calendar-shell entry,
.flash-calendar-shell menubutton,
.flash-calendar-shell menubutton > button,
.flash-calendar-shell scrolledwindow,
.flash-calendar-shell textview {{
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

.flash-calendar-shell {{
    background: {window_bg};
    {backdrop_filter}
    border-radius: {WINDOW_RADIUS}px;
    border: {divider_w}px solid {window_border};
    font-family: "{ui_font}", "Inter", sans-serif;
    color: {primary_fg};
}}

.flash-cal-sidebar {{
    background: {sidebar_bg};
}}

.flash-cal-traffic {{
    min-height: {TRAFFIC_CLEARANCE}px;
    padding-left: 18px;
}}

.flash-calendar-shell .flash-cal-dot {{
    min-width: 12px;
    min-height: 12px;
    border-radius: 7px;
    border: {divider_w}px solid rgba(0, 0, 0, 0.18);
}}

.flash-calendar-shell .flash-cal-dot.close {{ background-color: {traffic_close}; }}
.flash-calendar-shell .flash-cal-dot.min {{ background-color: {traffic_min}; }}
.flash-calendar-shell .flash-cal-dot.max {{ background-color: {traffic_max}; }}

.flash-cal-vhairline {{
    min-width: {divider_w}px;
    background: {chrome_line};
}}

.flash-cal-hairline {{
    min-height: {divider_w}px;
    background: {chrome_line};
}}

.flash-cal-toolbar {{
    min-height: {TOOLBAR_HEIGHT}px;
    padding-left: {TOOLBAR_PAD_H}px;
    padding-right: {TOOLBAR_PAD_H}px;
}}

.flash-cal-month-title {{
    font-size: 20px;
    font-weight: {semibold};
    color: {primary_fg};
}}

.flash-cal-year-title {{
    font-size: 20px;
    font-weight: {regular};
    color: {secondary_fg};
}}

.flash-cal-week-badge {{
    font-size: 12.5px;
    font-weight: {regular};
    color: {tertiary_fg};
    font-variant-numeric: tabular-nums;
}}

.flash-cal-search-wrap {{
    min-width: {SEARCH_WIDTH}px;
    min-height: {CONTROL_HEIGHT}px;
    padding: 0 8px;
    border-radius: {CONTROL_RADIUS}px;
    background: {ctrl_fill};
}}

.flash-cal-search-wrap:focus-within {{
    box-shadow: inset 0 0 0 1px {focus_border};
}}

.flash-calendar-shell .flash-cal-search-entry {{
    font-size: 12px;
    color: {primary_fg};
    caret-color: {accent_fill};
}}

.flash-calendar-shell .flash-cal-search-entry text placeholder {{
    color: {tertiary_fg};
}}

.flash-calendar-shell .flash-cal-mode-btn {{
    min-height: {CONTROL_HEIGHT}px;
    padding: 0 {CONTROL_PAD_H}px;
    border-radius: {CONTROL_RADIUS}px;
    font-size: 12.5px;
    font-weight: {regular};
    color: {secondary_fg};
    background-color: transparent;
}}

.flash-calendar-shell .flash-cal-mode-btn:hover {{
    background-color: {ctrl_fill};
    color: {primary_fg};
}}

.flash-calendar-shell .flash-cal-mode-btn.active {{
    background-color: {ctrl_fill};
    font-weight: {medium};
    color: {primary_fg};
}}

.flash-calendar-shell .flash-cal-today-btn {{
    min-height: {CONTROL_HEIGHT}px;
    padding: 0 {CONTROL_PAD_H}px;
    border-radius: {CONTROL_RADIUS}px;
    font-size: 12.5px;
    font-weight: {medium};
    color: {primary_fg};
    background-color: {ctrl_fill};
}}

.flash-calendar-shell .flash-cal-today-btn:hover {{
    background-color: {ctrl_hover};
}}

.flash-calendar-shell .flash-cal-new-btn {{
    min-height: {CONTROL_HEIGHT}px;
    padding: 0 {CONTROL_PAD_H}px;
    border-radius: {CONTROL_RADIUS}px;
    font-size: 12.5px;
    font-weight: {medium};
    color: {accent_text};
    background-color: {new_fill};
}}

.flash-calendar-shell .flash-cal-new-btn:hover {{
    background-color: {new_hover};
}}

.flash-calendar-shell .flash-cal-icon-btn {{
    min-width: {ICON_BTN_SIZE}px;
    min-height: {ICON_BTN_SIZE}px;
    border-radius: {CONTROL_RADIUS}px;
    background-color: transparent;
    color: {secondary_fg};
}}

.flash-calendar-shell .flash-cal-icon-btn:hover {{
    background-color: {ctrl_fill};
}}

.flash-cal-mini-title {{
    font-size: 13px;
    font-weight: {semibold};
    color: {primary_fg};
}}

.flash-cal-mini-dow {{
    font-size: 10.5px;
    font-weight: {medium};
    color: {tertiary_fg};
}}

.flash-cal-mini-week.active {{
    background: {week_band};
    border-radius: {MINI_BAND_RADIUS}px;
}}

.flash-calendar-shell .flash-cal-mini-day {{
    min-width: {MINI_CELL_SIZE}px;
    min-height: {MINI_CELL_SIZE}px;
    border-radius: {MINI_CELL_RADIUS}px;
    font-size: 11.5px;
    font-weight: {regular};
    font-variant-numeric: tabular-nums;
    color: {primary_fg};
    background-color: transparent;
}}

.flash-calendar-shell .flash-cal-mini-day.out {{
    color: {tertiary_fg};
}}

.flash-calendar-shell .flash-cal-mini-day:hover {{
    background-color: {ctrl_hover};
}}

.flash-calendar-shell .flash-cal-mini-day.today {{
    background-color: {now_bg};
    color: #FFFFFF;
    font-weight: {semibold};
}}

.flash-calendar-shell .flash-cal-mini-day.anchor {{
    box-shadow: inset 0 0 0 1px {accent_fill};
}}

.flash-cal-account-head {{
    font-size: 11px;
    font-weight: {medium};
    color: {tertiary_fg};
    padding: 0 {SIDEBAR_ROW_PAD_H}px;
}}

.flash-calendar-shell .flash-cal-source-row {{
    min-height: {SIDEBAR_ROW_HEIGHT}px;
    padding: 0 {SIDEBAR_ROW_PAD_H}px;
    border-radius: {SIDEBAR_ROW_RADIUS}px;
    color: {primary_fg};
    font-size: 12.5px;
    background-color: transparent;
}}

.flash-calendar-shell .flash-cal-source-row:hover {{
    background-color: {ctrl_fill};
}}

.flash-cal-day-header {{
    min-height: {DAY_HEADER_HEIGHT}px;
}}

.flash-cal-tz-label {{
    font-size: 10px;
    color: {tertiary_fg};
    font-variant-numeric: tabular-nums;
}}

.flash-cal-day-name {{
    font-size: 12.5px;
    font-weight: {regular};
    color: {secondary_fg};
}}

.flash-cal-day-num {{
    font-size: 12.5px;
    font-weight: {semibold};
    color: {primary_fg};
    font-variant-numeric: tabular-nums;
}}

.flash-cal-day-num.today {{
    min-height: {TODAY_BADGE_HEIGHT}px;
    padding: 0 {TODAY_BADGE_PAD_H}px;
    border-radius: {TODAY_BADGE_RADIUS}px;
    background: {now_bg};
    color: #FFFFFF;
}}

.flash-cal-allday-row {{
    min-height: {ALL_DAY_HEIGHT}px;
}}

.flash-cal-inspector {{
    background: {elevated_bg};
}}

.flash-cal-insp-badge {{
    border-radius: 999px;
    padding: 3px 8px;
    font-size: 11px;
    font-weight: {medium};
    color: {primary_fg};
    background: {ctrl_fill};
}}

.flash-cal-insp-title {{
    font-size: 18px;
    font-weight: {semibold};
    color: {primary_fg};
}}

.flash-cal-insp-card {{
    background: {window_bg};
    border: {divider_w}px solid {chrome_line};
    border-radius: {INSPECTOR_CARD_RADIUS}px;
    padding: {INSPECTOR_CARD_PAD}px;
}}

.flash-cal-insp-meta {{
    font-size: 12px;
    color: {primary_fg};
}}

.flash-cal-insp-muted {{
    font-size: 12px;
    color: {secondary_fg};
}}

.flash-calendar-shell .flash-cal-primary-btn {{
    min-height: 30px;
    padding: 0 12px;
    border-radius: {CONTROL_RADIUS}px;
    background-color: {accent_fill};
    color: {accent_on};
    font-size: 12.5px;
    font-weight: {medium};
}}

.flash-calendar-shell .flash-cal-sec-btn {{
    min-height: 28px;
    padding: 0 10px;
    border-radius: {CONTROL_RADIUS}px;
    background-color: {ctrl_fill};
    color: {primary_fg};
    font-size: 12px;
    font-weight: {regular};
}}

.flash-calendar-shell .flash-cal-sec-btn:hover {{
    background-color: {ctrl_hover};
}}

.flash-calendar-shell .flash-cal-rsvp-btn {{
    min-height: 26px;
    padding: 0 10px;
    border-radius: {CONTROL_RADIUS}px;
    background-color: {ctrl_fill};
    color: {secondary_fg};
    font-size: 11.5px;
    font-weight: {medium};
}}

.flash-calendar-shell .flash-cal-rsvp-btn.selected {{
    background-color: {rsvp_sel_bg};
    color: {accent_text};
}}

.flash-calendar-shell .flash-cal-danger-btn {{
    min-height: 28px;
    padding: 0 10px;
    border-radius: {CONTROL_RADIUS}px;
    background-color: {danger_bg};
    color: {danger_fg};
    font-size: 12px;
    font-weight: {medium};
}}

.flash-calendar-shell .flash-settings-switch {{
    min-width: 36px;
    min-height: 20px;
    padding: 2px;
    border-radius: 12px;
    background-color: {ctrl_hover};
}}

.flash-calendar-shell .flash-settings-switch.on {{
    background-color: {accent_fill};
}}

.flash-calendar-shell .flash-settings-switch-knob {{
    min-width: 20px;
    min-height: 20px;
    border-radius: 10px;
    background-color: #FFFFFF;
}}

.flash-calendar-shell .flash-cal-close-btn {{
    min-width: {CLOSE_BTN_SIZE}px;
    min-height: {CLOSE_BTN_SIZE}px;
    border-radius: 12px;
    color: {secondary_fg};
}}

.flash-calendar-shell .flash-cal-close-btn:hover {{
    background-color: {ctrl_hover};
    color: {primary_fg};
}}

.flash-cal-sheet-scrim {{
    background: {scrim_bg};
}}

.flash-cal-sheet {{
    background: {elevated_bg};
    border: {divider_w}px solid {chrome_line};
    border-radius: 12px;
    padding: 20px;
    box-shadow: 0 18px 48px {sheet_shadow};
}}

.flash-cal-sheet-title {{
    font-size: 15px;
    font-weight: {semibold};
    color: {primary_fg};
}}

.flash-cal-field-label {{
    font-size: 11.5px;
    font-weight: {medium};
    color: {secondary_fg};
}}

.flash-calendar-shell .flash-cal-entry {{
    min-height: 28px;
    padding: 0 9px;
    border-radius: {CONTROL_RADIUS}px;
    background-color: {field_bg};
    border: {divider_w}px solid {chrome_line};
    color: {primary_fg};
    font-size: 12.5px;
    caret-color: {accent_fill};
}}

.flash-calendar-shell .flash-cal-entry:focus-within {{
    border-color: {focus_border};
}}

.flash-calendar-shell .flash-cal-textview {{
    background-color: {field_bg};
    border: {divider_w}px solid {chrome_line};
    border-radius: {CONTROL_RADIUS}px;
    color: {primary_fg};
    font-size: 12.5px;
}}

.flash-calendar-shell .flash-cal-textview text {{
    background: transparent;
    color: {primary_fg};
    caret-color: {accent_fill};
}}

.flash-cal-scroll > scrollbar {{
    background: transparent;
    border: none;
}}

.flash-cal-scroll > scrollbar slider {{
    min-width: 6px;
    border-radius: 4px;
    background: {scroll_thumb};
}}
"#
    )
}
