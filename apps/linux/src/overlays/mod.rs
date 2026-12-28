//! Native capture/drawing/measurement overlay windows and their token-driven CSS.

pub mod color_loupe;
pub mod pin_overlay;
pub mod screen_draw;
pub mod screen_ruler;

use crate::settings::palette::ResolvedPalette;
use crate::theme::rgba;

/// Builds token-driven CSS for Quick Capture, Screen Draw, Color Loupe, Pin Overlay, and Recorder.
pub fn build_css(p: &ResolvedPalette) -> String {
    let bg = rgba(p.bg_window, 0.95);
    let card_bg = rgba(p.bg_elevated, 0.96);
    let hi = rgba(p.highlight, 0.14);
    let ctrl_bg = rgba(p.highlight, 0.08);
    let ctrl_hover = rgba(p.highlight, 0.15);
    let active_bg = rgba(p.accent_fill, 0.24);
    let active_border = rgba(p.accent_fill, 0.55);
    let fg = rgba(p.text_primary, 1.0);
    let fg_sec = rgba(p.text_secondary, 1.0);
    let accent = rgba(p.accent_fill, 1.0);
    let accent_on = rgba(p.accent_on_fill, 1.0);
    let danger = rgba(p.status_danger, 1.0);
    let danger_bg = rgba(p.status_danger, 0.24);
    let warning = rgba(p.status_warning, 1.0);
    let warning_bg = rgba(p.status_warning, 0.22);
    let success = rgba(p.status_success, 1.0);
    let success_bg = rgba(p.status_success, 0.22);
    let border = rgba(p.stroke_overlay, 1.0);

    format!(
        r#"
window.flash-capture-window,
window.flash-capture-window > widget {{
    background: transparent;
    border: none;
    box-shadow: none;
}}

.flash-capture-text-entry {{
    background: {bg};
    color: {fg};
    border: 1px solid {active_border};
    border-radius: 6px;
    padding: 3px 6px;
    font-size: 14px;
    font-weight: 600;
}}

/* ScreenDrawMetrics.swift: toolbarCornerRadius 12, toolbarHeight 42, buttonCornerRadius 7 */
.flash-draw-toolbar {{
    background: {bg};
    border: 1px solid {hi};
    border-radius: 12px;
    padding: 7px 10px;
}}

.flash-draw-btn {{
    min-height: 26px;
    min-width: 0;
    padding: 0 10px;
    border-radius: 7px;
    background: {ctrl_bg};
    background-image: none;
    border: 1px solid transparent;
    color: {fg};
    font-size: 11px;
    font-weight: 500;
    box-shadow: none;
}}

.flash-draw-btn:hover {{
    background: {ctrl_hover};
}}

.flash-draw-btn.active {{
    background: {active_bg};
    border-color: {active_border};
    color: {accent};
    font-weight: 600;
}}

.flash-draw-btn.primary {{
    background: {accent};
    color: {accent_on};
    font-weight: 600;
}}

.flash-draw-btn.recording {{
    background: {danger_bg};
    border-color: {danger};
    color: {danger};
    font-weight: 600;
}}

.flash-draw-ink {{
    min-width: 20px;
    min-height: 20px;
    padding: 0;
    border-radius: 10px;
    border: 2px solid transparent;
    background-image: none;
    box-shadow: none;
}}

.flash-draw-ink.champagne {{ background-color: {accent}; }}
.flash-draw-ink.amber {{ background-color: {warning}; }}
.flash-draw-ink.crimson {{ background-color: {danger}; }}
.flash-draw-ink.emerald {{ background-color: {success}; }}
.flash-draw-ink.active {{ border-color: {fg}; }}

/* ColorLoupeMetrics.swift: panelCornerRadius 16, padding 14 */
.flash-loupe-window {{
    background: transparent;
}}

.flash-loupe-panel {{
    background: {bg};
    border: 1px solid {border};
    border-radius: 16px;
    padding: 14px;
}}

.flash-loupe-title {{
    font-size: 13px;
    font-weight: 600;
    color: {fg};
}}

.flash-loupe-code {{
    font-family: monospace;
    font-size: 13px;
    font-weight: 600;
    color: {fg};
}}

.flash-loupe-pair {{
    font-size: 11px;
    color: {fg_sec};
}}

.flash-loupe-badge {{
    padding: 3px 10px;
    border-radius: 11px;
    font-family: monospace;
    font-size: 11px;
    font-weight: 700;
    color: {accent_on};
}}

.flash-loupe-badge.ok {{ background: {success}; }}
.flash-loupe-badge.warn {{ background: {warning}; }}
.flash-loupe-badge.fail {{ background: {danger}; }}

.flash-loupe-dot {{
    min-width: 24px;
    min-height: 24px;
    padding: 0;
    border: 1px solid {hi};
    border-radius: 6px;
    background: transparent;
    box-shadow: none;
}}

/* PinOverlayMetrics.swift: cornerRadius popover, hudCornerRadius control */
.flash-pin-window {{
    background: {bg};
    border: 1px solid {border};
    border-radius: 10px;
}}

.flash-pin-hud {{
    background: {card_bg};
    border: 1px solid {hi};
    border-radius: 8px;
    padding: 4px 8px;
}}

.flash-pin-badge {{
    font-family: monospace;
    font-size: 11px;
    font-weight: 600;
    color: {fg};
    margin-right: 4px;
}}

/* ScreenRecorderMetrics.swift: panelCornerRadius 16, panelPadding 16, pillCornerRadius 10 */
.flash-recorder-panel {{
    background: {bg};
    border: 1px solid {border};
    border-radius: 16px;
    padding: 16px;
}}

.flash-recorder-title {{
    font-size: 14px;
    font-weight: 600;
    color: {fg};
}}

.flash-recorder-section {{
    font-size: 11px;
    font-weight: 600;
    color: {fg_sec};
}}

.flash-recorder-pill {{
    padding: 3px 10px;
    border-radius: 10px;
    font-family: monospace;
    font-size: 10px;
    font-weight: 600;
    background: {ctrl_bg};
    color: {fg};
}}

.flash-recorder-pill.recording {{ background: {danger_bg}; color: {danger}; }}
.flash-recorder-pill.warn {{ background: {warning_bg}; color: {warning}; }}
.flash-recorder-pill.saved {{ background: {success_bg}; color: {success}; }}

.flash-recorder-footer {{
    font-size: 11px;
    color: {fg_sec};
}}
"#
    )
}
