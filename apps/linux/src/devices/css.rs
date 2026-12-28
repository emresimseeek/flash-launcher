//! CSS for Bluetooth Battery HUD (`BluetoothHudMetrics` in `BluetoothHudMetrics.swift`).

use crate::settings::palette::ResolvedPalette;
use crate::theme::rgba;
use crate::tokens;

pub fn build_css(p: &ResolvedPalette) -> String {
    let divider_w = tokens::launcher::DIVIDER_WIDTH;
    let panel_bg = rgba(p.bg_window, 0.96); // BluetoothHudMetrics.backgroundAlpha = 0.96
    let border = rgba(p.stroke_overlay, 1.0);
    let primary = rgba(p.text_primary, 1.0);
    let secondary = rgba(p.text_secondary, 1.0);
    let tertiary = rgba(p.text_tertiary, 1.0);
    let accent_text = rgba(p.accent_text, 1.0);
    let accent_soft = rgba(p.accent_fill, if p.dark { 0.20 } else { 0.14 });
    let btn_bg = rgba(p.fill_control, 1.0);
    let btn_hover = rgba(p.fill_control_pressed, 1.0);
    let row_bg = rgba(p.bg_card, if p.dark { 0.65 } else { 0.92 });
    let ok = rgba(p.status_success, 1.0);
    let ok_bg = rgba(p.status_success, if p.dark { 0.16 } else { 0.12 });
    let low = rgba(p.status_warning, 1.0);
    let low_bg = rgba(p.status_warning, if p.dark { 0.18 } else { 0.14 });

    // BluetoothHudMetrics: panelCornerRadius 14, padding 12, rowCornerRadius 9,
    // rowPadX 10, rowPadY 7, badgeCornerRadius 8, buttonCornerRadius 7
    format!(
        r#"
.flash-bthud-window {{
    background: transparent;
}}

.flash-bthud-card {{
    background: {panel_bg};
    border: {divider_w}px solid {border};
    border-radius: 14px;
    padding: 12px;
}}

.flash-bthud-title {{
    font-size: 12px;
    font-weight: 600;
    color: {primary};
    font-variant-numeric: tabular-nums;
}}

.flash-bthud-tab {{
    background: {btn_bg};
    background-image: none;
    border: none;
    border-radius: 7px;
    font-size: 11px;
    font-weight: 500;
    color: {primary};
    padding: 0 8px;
    min-height: 24px;
    box-shadow: none;
}}

.flash-bthud-tab.active {{
    background: {accent_soft};
    font-weight: 600;
    color: {accent_text};
}}

.flash-bthud-row {{
    background: {row_bg};
    border: {divider_w}px solid {border};
    border-radius: 9px;
    padding: 7px 10px;
}}

.flash-bthud-row-title {{
    font-size: 12px;
    font-weight: 600;
    color: {primary};
}}

.flash-bthud-meta {{
    font-size: 10px;
    font-weight: 500;
    color: {tertiary};
}}

.flash-bthud-meta.connected {{
    color: {ok};
}}

.flash-bthud-badge {{
    border-radius: 8px;
    font-size: 10px;
    font-weight: 700;
    font-variant-numeric: tabular-nums;
}}

.flash-bthud-badge.ok {{
    background: {ok_bg};
    color: {ok};
}}

.flash-bthud-badge.low {{
    background: {low_bg};
    color: {low};
}}

.flash-bthud-btn {{
    background: {btn_bg};
    background-image: none;
    border: none;
    border-radius: 7px;
    font-size: 11px;
    font-weight: 500;
    color: {secondary};
    padding: 0 6px;
    min-height: 24px;
    box-shadow: none;
}}

.flash-bthud-btn:hover {{
    background: {btn_hover};
}}

.flash-bthud-btn.connect {{
    color: {accent_text};
}}
"#
    )
}
