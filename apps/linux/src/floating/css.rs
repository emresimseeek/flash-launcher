//! Token-driven CSS for the three small floating utility windows:
//! Quick Checklist, World Clock Strip, and Floating Timer Pill.
//! Every literal value cites `QuickChecklistMetrics`, `WorldClockMetrics`, or `FloatingTimerMetrics`.

use crate::settings::palette::ResolvedPalette;
use crate::theme::{GLASS_BLUR, UNBLURRED_FILL_ALPHA, rgba};
use crate::tokens;

/// `QuickChecklistMetrics.swift`.
pub const CL_WIDTH: i32 = 336;
pub const CL_HEIGHT: i32 = 360;
pub const CL_RADIUS: f64 = 14.0;
pub const CL_INPUT_RADIUS: f64 = 8.0;
pub const CL_ROW_RADIUS: f64 = 8.0;
pub const CL_BTN_RADIUS: f64 = 7.0;
pub const CL_PROGRESS_RADIUS: f64 = 2.0;
pub const CL_PADDING: f64 = 11.0;
pub const CL_ROW_GAP: f64 = 8.0;
pub const CL_ITEM_GAP: f64 = 6.0;
pub const CL_HEADER_H: f64 = 22.0;
pub const CL_PROGRESS_H: f64 = 4.0;
pub const CL_INPUT_H: f64 = 28.0;
pub const CL_ROW_H: f64 = 30.0;
pub const CL_ROW_PAD_X: f64 = 8.0;
pub const CL_FOOTER_H: f64 = 26.0;
pub const CL_BTN_H: f64 = 24.0;

/// `WorldClockMetrics.swift`.
pub const WC_WIDTH: i32 = 620;
pub const WC_HEIGHT: i32 = 158;
pub const WC_RADIUS: f64 = 16.0;
pub const WC_CARD_RADIUS: f64 = 10.0;
pub const WC_BTN_RADIUS: f64 = 7.0;
pub const WC_BADGE_RADIUS: f64 = 9.0;
pub const WC_PADDING: f64 = 10.0;
pub const WC_ROW_GAP: f64 = 6.0;
pub const WC_CARD_GAP: f64 = 8.0;
pub const WC_CARD_PAD_X: f64 = 10.0;
pub const WC_CARD_PAD_Y: f64 = 6.0;
pub const WC_HEADER_H: f64 = 22.0;
pub const WC_CARDS_H: f64 = 72.0;
pub const WC_CONTROLS_H: f64 = 26.0;
pub const WC_BTN_H: f64 = 24.0;
pub const WC_DOT_SIZE: f64 = 7.0;
pub const WC_BADGE_H: f64 = 18.0;

/// `FloatingTimerMetrics.swift`.
pub const FT_WIDTH: i32 = 440;
pub const FT_HEIGHT: i32 = 56;
pub const FT_RADIUS: f64 = 18.0;
pub const FT_PAD_H: f64 = 14.0;
pub const FT_TOP_PAD: f64 = 6.0;
pub const FT_ITEM_GAP: f64 = 6.0;
pub const FT_CTRL_H: f64 = 26.0;
pub const FT_CTRL_RADIUS: f64 = 13.0;
pub const FT_ICON_W: f64 = 28.0;
pub const FT_EXT_W: f64 = 36.0;
pub const FT_MODE_W: f64 = 46.0;
pub const FT_BAR_H: f64 = 3.0;
pub const FT_BAR_RADIUS: f64 = 1.5;
pub const FT_BAR_BOT: f64 = 5.0;

pub fn build_floating_css(p: &ResolvedPalette, blurred: bool, ui_font: &str) -> String {
    let divider_w = tokens::launcher::DIVIDER_WIDTH;
    let medium = tokens::font::weight::MEDIUM;
    let semibold = 600;
    let bold = 700;
    let backdrop_filter = if blurred {
        format!("backdrop-filter: blur({GLASS_BLUR}px);")
    } else {
        String::new()
    };
    let cl_bg = rgba(
        p.bg_window,
        if blurred { 0.96 } else { UNBLURRED_FILL_ALPHA },
    );
    let ft_bg = rgba(
        p.bg_window,
        if blurred { 0.94 } else { UNBLURRED_FILL_ALPHA },
    );
    let border = rgba(p.stroke_overlay, 1.0);
    let surface = rgba(p.text_primary, 0.08);
    let card_fill = rgba(p.text_primary, 0.05);
    let ctrl_hover = rgba(p.text_primary, 0.14);
    let track = rgba(p.text_primary, 0.14);
    let primary_fg = rgba(p.text_primary, 1.0);
    let secondary_fg = rgba(p.text_secondary, 1.0);
    let tertiary_fg = rgba(p.text_tertiary, 1.0);
    let accent_fill = rgba(p.accent_fill, 1.0);
    let accent_text = rgba(p.accent_text, 1.0);
    let success_fg = rgba(p.status_success, 1.0);
    let success_bg = rgba(p.status_success, 0.16);
    let warning_fg = rgba(p.status_warning, 1.0);
    let dot_r = WC_DOT_SIZE / 2.0;

    format!(
        r#"
window.flash-float-window,
window.flash-float-window > widget {{
    background: transparent;
    border: none;
    box-shadow: none;
    padding: 0;
    margin: 0;
}}

.flash-float-shell button,
.flash-float-shell entry,
.flash-float-shell scale {{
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

.flash-float-shell {{
    font-family: "{ui_font}", "Inter", sans-serif;
    color: {primary_fg};
    {backdrop_filter}
}}

/* Quick Checklist */
.flash-cl-card {{
    background: {cl_bg};
    border: {divider_w}px solid {border};
    border-radius: {CL_RADIUS}px;
    padding: {CL_PADDING}px;
}}

.flash-cl-title {{
    font-size: 12px;
    font-weight: {semibold};
    color: {primary_fg};
    font-variant-numeric: tabular-nums;
}}

.flash-cl-progress-track {{
    min-height: {CL_PROGRESS_H}px;
    border-radius: {CL_PROGRESS_RADIUS}px;
    background: {track};
}}

.flash-cl-progress-fill {{
    min-height: {CL_PROGRESS_H}px;
    border-radius: {CL_PROGRESS_RADIUS}px;
    background: {accent_fill};
}}

.flash-cl-progress-fill.done {{
    background: {success_fg};
}}

.flash-float-shell .flash-cl-input {{
    min-height: {CL_INPUT_H}px;
    padding: 0 9px;
    border-radius: {CL_INPUT_RADIUS}px;
    background: {surface};
    border: {divider_w}px solid {border};
    color: {primary_fg};
    font-size: 12px;
    caret-color: {accent_fill};
}}

.flash-cl-row {{
    min-height: {CL_ROW_H}px;
    padding: 0 {CL_ROW_PAD_X}px;
    border-radius: {CL_ROW_RADIUS}px;
    background: {card_fill};
}}

.flash-cl-row-text {{
    font-size: 12px;
    color: {primary_fg};
}}

.flash-cl-row-text.done {{
    color: {tertiary_fg};
}}

.flash-float-shell .flash-cl-btn {{
    min-height: {CL_BTN_H}px;
    padding: 0 9px;
    border-radius: {CL_BTN_RADIUS}px;
    background: {surface};
    color: {primary_fg};
    font-size: 11px;
    font-weight: {medium};
}}

.flash-float-shell .flash-cl-btn:hover {{
    background: {ctrl_hover};
}}

.flash-float-shell .flash-cl-icon-btn {{
    min-width: 22px;
    min-height: 22px;
    border-radius: {CL_BTN_RADIUS}px;
    color: {secondary_fg};
}}

.flash-float-shell .flash-cl-icon-btn:hover {{
    background: {surface};
    color: {primary_fg};
}}

/* World Clock */
.flash-wc-card {{
    background: {cl_bg};
    border: {divider_w}px solid {border};
    border-radius: {WC_RADIUS}px;
    padding: {WC_PADDING}px;
}}

.flash-wc-title {{
    font-size: 12px;
    font-weight: {semibold};
    color: {primary_fg};
}}

.flash-wc-overlap {{
    min-height: {WC_BADGE_H}px;
    padding: 0 8px;
    border-radius: {WC_BADGE_RADIUS}px;
    background: {success_bg};
    color: {success_fg};
    font-size: 10px;
    font-weight: {bold};
}}

.flash-wc-city {{
    border-radius: {WC_CARD_RADIUS}px;
    background: {card_fill};
    border: {divider_w}px solid {border};
    padding: {WC_CARD_PAD_Y}px {WC_CARD_PAD_X}px;
}}

.flash-wc-code {{
    font-size: 11px;
    font-weight: {bold};
    color: {secondary_fg};
}}

.flash-wc-dot {{
    min-width: {WC_DOT_SIZE}px;
    min-height: {WC_DOT_SIZE}px;
    border-radius: {dot_r}px;
    background: {warning_fg};
}}

.flash-wc-dot.working {{
    background: {success_fg};
}}

.flash-wc-time {{
    font-size: 18px;
    font-weight: {bold};
    color: {primary_fg};
    font-variant-numeric: tabular-nums;
}}

.flash-wc-meta {{
    font-size: 10px;
    font-weight: {medium};
    color: {tertiary_fg};
    font-variant-numeric: tabular-nums;
}}

.flash-wc-meta.delta {{
    color: {accent_text};
}}

.flash-float-shell .flash-wc-btn {{
    min-height: {WC_BTN_H}px;
    padding: 0 8px;
    border-radius: {WC_BTN_RADIUS}px;
    background: {surface};
    color: {primary_fg};
    font-size: 11px;
    font-weight: {medium};
}}

.flash-float-shell .flash-wc-btn:hover {{
    background: {ctrl_hover};
}}

.flash-float-shell scale.flash-wc-slider trough {{
    min-height: 4px;
    border-radius: 2px;
    border: none;
    outline: none;
    box-shadow: none;
    background: {track};
}}

.flash-float-shell scale.flash-wc-slider highlight {{
    border-radius: 2px;
    border: none;
    outline: none;
    box-shadow: none;
    background-image: none;
    background-color: {accent_fill};
}}

.flash-float-shell scale.flash-wc-slider slider {{
    min-width: 12px;
    min-height: 12px;
    margin: -4px 0;
    border-radius: 6px;
    border: none;
    outline: none;
    box-shadow: none;
    background-image: none;
    background-color: {primary_fg};
}}

/* Floating Timer Pill */
.flash-ft-pill {{
    background: {ft_bg};
    border: {divider_w}px solid {border};
    border-radius: {FT_RADIUS}px;
    padding: {FT_TOP_PAD}px {FT_PAD_H}px {FT_BAR_BOT}px {FT_PAD_H}px;
}}

.flash-ft-clock {{
    font-size: 18px;
    font-weight: {semibold};
    color: {primary_fg};
    font-variant-numeric: tabular-nums;
}}

.flash-ft-sub {{
    font-size: 11px;
    font-weight: {medium};
    color: {secondary_fg};
}}

.flash-float-shell .flash-ft-btn {{
    min-height: {FT_CTRL_H}px;
    padding: 0 9px;
    border-radius: {FT_CTRL_RADIUS}px;
    background: {surface};
    color: {primary_fg};
    font-family: monospace;
    font-size: 11px;
    font-weight: {semibold};
}}

.flash-float-shell .flash-ft-btn:hover {{
    background: {ctrl_hover};
}}

.flash-float-shell .flash-ft-icon {{
    min-width: {FT_ICON_W}px;
    min-height: {FT_CTRL_H}px;
    border-radius: {FT_CTRL_RADIUS}px;
    background: {surface};
    color: {primary_fg};
}}

.flash-float-shell .flash-ft-icon:hover {{
    background: {ctrl_hover};
}}

.flash-ft-bar-track {{
    min-height: {FT_BAR_H}px;
    border-radius: {FT_BAR_RADIUS}px;
    background: {track};
}}

.flash-ft-bar-fill {{
    min-height: {FT_BAR_H}px;
    border-radius: {FT_BAR_RADIUS}px;
    background: #D6CFC2;
}}

.flash-ft-bar-fill.done {{
    background: {success_fg};
}}
"#
    )
}
