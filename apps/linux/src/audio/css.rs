//! CSS for Audio Device Mixer (`AudioMixerMetrics`) and Mic Mute LED pill (`MicMuteMetrics`).
//! Every color is resolved from `ResolvedPalette` so dark, light, and accents all apply cleanly.

use crate::settings::palette::ResolvedPalette;
use crate::theme::rgba;
use crate::tokens;

pub fn build_css(p: &ResolvedPalette) -> String {
    let divider_w = tokens::launcher::DIVIDER_WIDTH;
    let panel_bg = rgba(p.bg_window, 0.96); // AudioMixerMetrics.panelBackgroundAlpha = 0.96
    let border = rgba(p.stroke_overlay, 1.0);
    let primary = rgba(p.text_primary, 1.0);
    let secondary = rgba(p.text_secondary, 1.0);
    let tertiary = rgba(p.text_tertiary, 1.0);
    let accent = rgba(p.accent_fill, 1.0);
    let accent_text = rgba(p.accent_text, 1.0);
    let accent_soft = rgba(p.accent_fill, if p.dark { 0.22 } else { 0.14 });
    let row_sel_bg = rgba(p.accent_fill, if p.dark { 0.14 } else { 0.10 });
    let row_bg = rgba(p.bg_card, if p.dark { 0.65 } else { 0.92 });
    let tab_track = rgba(p.fill_control, 1.0);
    let btn_bg = rgba(p.fill_control, 1.0);
    let btn_hover = rgba(p.fill_control_pressed, 1.0);
    let danger = rgba(p.status_danger, 1.0);
    let danger_soft = rgba(p.status_danger, if p.dark { 0.24 } else { 0.14 });
    let blue = rgba(
        tokens::color::accent_palette::blue::FILL.rgb(p.dark),
        if p.dark { 0.18 } else { 0.14 },
    );
    let blue_text = rgba(tokens::color::accent_palette::blue::TEXT.rgb(p.dark), 1.0);
    let pill_bg = rgba(p.bg_window, 0.92); // MicMuteMetrics.backgroundAlpha = 0.92

    // AudioMixerMetrics: panelCornerRadius 16, panelPadding 16, tabCornerRadius 9,
    // rowCornerRadius 11, rowPadX 12, rowPadY 10, actionButtonCornerRadius 6, pillCornerRadius 9
    // MicMuteMetrics: pillCornerRadius 18, horizontalPadding 14, ledSize 9 (radius 4.5)
    format!(
        r#"
.flash-mixer-window {{
    background: transparent;
}}

.flash-mixer-card {{
    background: {panel_bg};
    border: {divider_w}px solid {border};
    border-radius: 16px;
    padding: 16px;
}}

.flash-mixer-header {{
    font-size: 14px;
    font-weight: 600;
    color: {primary};
}}

.flash-mixer-close {{
    background: {btn_bg};
    background-image: none;
    border: none;
    border-radius: 6px;
    color: {secondary};
    font-size: 13px;
    font-weight: 600;
    padding: 0;
    min-width: 22px;
    min-height: 22px;
    box-shadow: none;
}}

.flash-mixer-close:hover {{
    background: {btn_hover};
    color: {primary};
}}

.flash-mixer-tabs {{
    background: {tab_track};
    border-radius: 9px;
    padding: 3px;
}}

.flash-mixer-tab {{
    background: transparent;
    background-image: none;
    border: none;
    border-radius: 6px;
    font-size: 12px;
    font-weight: 600;
    color: {secondary};
    padding: 0 8px;
    min-height: 0;
    box-shadow: none;
}}

.flash-mixer-tab.active {{
    background: {accent_soft};
    color: {accent_text};
}}

.flash-mixer-btn-text {{
    font-size: 11px;
    font-weight: 500;
    color: {secondary};
}}

.flash-mixer-btn {{
    background: {btn_bg};
    background-image: none;
    border: {divider_w}px solid {border};
    border-radius: 6px;
    font-size: 11px;
    font-weight: 500;
    color: {primary};
    padding: 0 8px;
    min-height: 24px;
    box-shadow: none;
}}

.flash-mixer-btn:hover {{
    background: {btn_hover};
}}

.flash-mixer-btn.muted {{
    background: {danger_soft};
    border-color: transparent;
    color: {danger};
}}

.flash-mixer-row {{
    background: {row_bg};
    border: {divider_w}px solid {border};
    border-radius: 11px;
    padding: 10px 12px;
}}

.flash-mixer-row.selected {{
    background: {row_sel_bg};
    border: 1.5px solid {accent};
}}

.flash-mixer-row-title {{
    font-size: 13px;
    font-weight: 600;
    color: {primary};
}}

.flash-mixer-pill {{
    border-radius: 9px;
    padding: 2px 8px;
    font-size: 10px;
    font-weight: 600;
}}

.flash-mixer-pill.transport {{
    background: {blue};
    color: {blue_text};
}}

.flash-mixer-pill.default {{
    background: {accent_soft};
    color: {accent_text};
}}

.flash-mixer-volume {{
    font-size: 11px;
    font-weight: 600;
    color: {secondary};
    font-variant-numeric: tabular-nums;
}}

.flash-mixer-slider trough {{
    min-height: 4px;
    border-radius: 2px;
    background: {btn_bg};
    border: none;
}}

.flash-mixer-slider highlight {{
    border-radius: 2px;
    background: {accent};
}}

.flash-mixer-slider slider {{
    min-width: 14px;
    min-height: 14px;
    border-radius: 7px;
    background: {primary};
    border: none;
    box-shadow: none;
}}

.flash-mixer-empty {{
    font-size: 13px;
    font-weight: 500;
    color: {secondary};
}}

.flash-mixer-footer {{
    font-size: 11px;
    color: {tertiary};
}}

.flash-micmute-window {{
    background: transparent;
}}

.flash-micmute-pill {{
    background: {pill_bg};
    border: {divider_w}px solid {border};
    border-radius: 18px;
    padding: 0 14px;
}}

.flash-micmute-led {{
    background: {danger};
    border-radius: 4.5px;
    box-shadow: 0 0 5px {danger};
}}

.flash-micmute-label {{
    font-family: monospace;
    font-size: 12px;
    font-weight: 600;
    color: {primary};
}}
"#
    )
}
