//! Token-driven CSS for desktop tool windows and overlays.
//! Every colour comes strictly from `ResolvedPalette` / `tokens`; every numeric constant cites
//! its matching macOS Swift `*Metrics.swift` definition.

use crate::settings::palette::ResolvedPalette;
use crate::theme::{GLASS_BLUR, UNBLURRED_FILL_ALPHA, rgba};
use crate::tokens;

pub fn build_tools_css(p: &ResolvedPalette, blurred: bool, ui_font: &str) -> String {
    let divider_w = tokens::launcher::DIVIDER_WIDTH;
    let backdrop_filter = if blurred {
        format!("backdrop-filter: blur({GLASS_BLUR}px);")
    } else {
        String::new()
    };
    let panel_bg = rgba(
        p.bg_window,
        if blurred { 0.96 } else { UNBLURRED_FILL_ALPHA },
    ); // DisplayInspectorMetrics.backgroundAlpha
    let pill_bg = rgba(
        p.bg_window,
        if blurred { 0.94 } else { UNBLURRED_FILL_ALPHA },
    ); // ReadAloudMetrics.backgroundAlpha
    let curtain_bg = rgba(p.bg_window, 0.86); // BreakCurtainMetrics.curtainAlpha
    let curtain_card_bg = rgba(p.bg_window, 0.94); // BreakCurtainMetrics.cardAlpha
    let cam_toolbar_bg = rgba(p.bg_window, 0.86); // CameraMirrorMetrics.toolbarAlpha
    let border = rgba(p.stroke_overlay, 1.0);
    let surface = rgba(p.text_primary, 0.08); // DisplayInspectorMetrics.surfaceFillAlpha
    let surface_hover = rgba(p.text_primary, 0.14);
    let card_fill = rgba(p.text_primary, 0.05); // DisplayInspectorMetrics.cardFillAlpha
    let row_fill = rgba(p.text_primary, 0.06); // FileLocksmithMetrics.rowSurfaceAlpha
    let track = rgba(p.text_primary, 0.14); // VideoToolsMetrics.progressTrackAlpha
    let primary_fg = rgba(p.text_primary, 1.0);
    let secondary_fg = rgba(p.text_secondary, 1.0);
    let tertiary_fg = rgba(p.text_tertiary, 1.0);
    let accent_fill = rgba(p.accent_fill, 1.0);
    let accent_on = rgba(p.accent_on_fill, 1.0);
    let accent_soft = rgba(p.accent_fill, 0.20); // VideoToolsMetrics.selectedFillAlpha
    let accent_selected = rgba(p.accent_fill, 0.18); // VisualSwitcherMetrics.cardSelectedFillAlpha
    let accent_border = rgba(p.accent_fill, 0.45); // DisplayInspectorMetrics.primaryBorderAlpha
    let accent_focus_band = rgba(p.accent_fill, 0.07); // TeleprompterMetrics.focusBandAlpha
    let accent_focus_line = rgba(p.accent_fill, 0.65); // TeleprompterMetrics.focusLineAlpha
    let success_fg = rgba(p.status_success, 1.0);
    let success_soft = rgba(p.status_success, 0.22); // MonitorBrightnessMetrics.hardwarePillAlpha
    let warning_fg = rgba(p.status_warning, 1.0);
    let warning_soft = rgba(p.status_warning, 0.18); // BatteryHealthMetrics.alertFillAlpha
    let danger_fg = rgba(p.status_danger, 1.0);
    let danger_soft = rgba(p.status_danger, 0.24); // FileLocksmithMetrics.dangerFillAlpha
    let day_soft = rgba(p.accent_fill, 0.24); // AutoThemeMetrics.dayFillAlpha
    let night_soft = rgba(p.accent_fill, 0.12); // fallback tint matching AutoThemeMetrics.nightFillAlpha
    let ring_light = rgba(p.text_primary, 0.95); // CameraMirrorMetrics.ringLightAlpha
    let medium = tokens::font::weight::MEDIUM;

    format!(
        r#"
window.flash-tool-window,
window.flash-tool-window > widget,
window.flash-tool-overlay,
window.flash-tool-overlay > widget {{
    background: transparent;
    border: none;
    box-shadow: none;
    padding: 0;
    margin: 0;
}}

.flash-tool-shell {{
    font-family: "{ui_font}", "Inter", sans-serif;
    color: {primary_fg};
    background: {panel_bg};
    border: {divider_w}px solid {border};
    border-radius: 16px; /* DisplayInspectorMetrics.panelCornerRadius */
    {backdrop_filter}
}}

.flash-tool-shell.compact {{
    border-radius: 14px; /* VideoToolsMetrics.panelCornerRadius */
}}

.flash-tool-shell.pill {{
    background: {pill_bg};
    border-radius: 22px; /* ReadAloudMetrics.pillCornerRadius */
}}

.flash-tool-shell button,
.flash-tool-shell entry,
.flash-tool-shell textview,
.flash-tool-shell scale {{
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

.flash-tool-title {{
    font-size: 13px; /* DisplayInspectorMetrics.titleFont */
    font-weight: 600;
    color: {primary_fg};
}}

.flash-tool-subtitle {{
    font-size: 11px; /* DisplayInspectorMetrics.statusFont */
    color: {secondary_fg};
}}

.flash-tool-muted {{
    font-size: 11px;
    color: {tertiary_fg};
}}

.flash-tool-mono {{
    font-family: monospace;
    font-size: 11px; /* DisplayInspectorMetrics.specFont */
    font-weight: {medium};
    color: {secondary_fg};
    font-variant-numeric: tabular-nums;
}}

.flash-tool-hero {{
    font-size: 24px;
    font-weight: 700;
    color: {primary_fg};
    font-variant-numeric: tabular-nums;
}}

.flash-tool-card {{
    background: {card_fill};
    border: {divider_w}px solid {border};
    border-radius: 10px; /* DisplayInspectorMetrics.cardCornerRadius */
    padding: 10px 12px; /* DisplayInspectorMetrics.cardPaddingY/X */
}}

.flash-tool-card.primary {{
    border-color: {accent_border};
}}

.flash-tool-row {{
    background: {row_fill};
    border: {divider_w}px solid {border};
    border-radius: 10px; /* FileLocksmithMetrics.rowCornerRadius */
    padding: 8px 12px; /* FileLocksmithMetrics.rowPadY/X */
}}

.flash-tool-row.selected {{
    background: {accent_soft};
    border-color: {accent_border};
}}

.flash-tool-drop {{
    background: {row_fill};
    border: 1.5px dashed {border}; /* FileLocksmithMetrics.dropBorderWidth */
    border-radius: 12px; /* FileLocksmithMetrics.dropZoneCornerRadius */
    padding: 10px 12px;
}}

.flash-tool-drop.active {{
    background: {accent_soft};
    border-color: {accent_fill};
}}

.flash-tool-shell .flash-tool-btn {{
    min-height: 24px; /* DisplayInspectorMetrics.smallButtonHeight */
    padding: 0 10px;
    border-radius: 7px; /* VideoToolsMetrics.buttonCornerRadius */
    background: {surface};
    color: {primary_fg};
    font-size: 11px;
    font-weight: {medium};
}}

.flash-tool-shell .flash-tool-btn:hover {{
    background: {surface_hover};
}}

.flash-tool-shell .flash-tool-btn:disabled {{
    opacity: 0.5;
}}

.flash-tool-shell .flash-tool-btn.active,
.flash-tool-shell .flash-tool-btn.accent {{
    background: {accent_soft};
    color: {accent_fill};
    font-weight: 600;
}}

.flash-tool-shell .flash-tool-btn.solid {{
    background: {accent_fill};
    color: {accent_on};
    font-weight: 600;
}}

.flash-tool-shell .flash-tool-btn.danger {{
    background: {danger_soft};
    color: {danger_fg};
    font-weight: 600;
}}

.flash-tool-shell .flash-tool-btn.icon {{
    min-width: 24px; /* DisplayInspectorMetrics.iconButtonWidth */
    padding: 0;
    border-radius: 12px;
}}

.flash-tool-badge {{
    border-radius: 6px; /* DisplayInspectorMetrics.badgeCornerRadius */
    padding: 2px 7px;
    font-size: 10px; /* DisplayInspectorMetrics.badgeFont */
    font-weight: 700;
    background: {surface};
    color: {secondary_fg};
}}

.flash-tool-badge.accent {{
    background: {accent_fill};
    color: {accent_on};
}}

.flash-tool-badge.success {{
    background: {success_soft};
    color: {success_fg};
}}

.flash-tool-badge.warning {{
    background: {warning_soft};
    color: {warning_fg};
}}

.flash-tool-badge.danger {{
    background: {danger_soft};
    color: {danger_fg};
}}

.flash-tool-badge.day {{
    background: {day_soft};
    color: {accent_fill};
}}

.flash-tool-badge.night {{
    background: {night_soft};
    color: {secondary_fg};
}}

.flash-tool-banner {{
    background: {warning_soft};
    border-radius: 8px; /* BatteryHealthMetrics.bannerCornerRadius */
    padding: 5px 10px;
    color: {warning_fg};
    font-size: 11px;
    font-weight: {medium};
}}

.flash-tool-progress-track {{
    min-height: 6px; /* VideoToolsMetrics.progressHeight */
    border-radius: 3px; /* VideoToolsMetrics.progressCornerRadius */
    background: {track};
}}

.flash-tool-progress-fill {{
    min-height: 6px;
    border-radius: 3px;
    background: {accent_fill};
}}

.flash-tool-progress-fill.success {{
    background: {success_fg};
}}

.flash-tool-progress-fill.warning {{
    background: {warning_fg};
}}

.flash-tool-progress-fill.danger {{
    background: {danger_fg};
}}

.flash-tool-shell .flash-tool-input {{
    min-height: 26px; /* VideoToolsMetrics.inputHeight */
    padding: 0 8px;
    border-radius: 7px; /* VideoToolsMetrics.inputCornerRadius */
    background: {surface};
    border: {divider_w}px solid {border};
    color: {primary_fg};
    font-size: 11px;
}}

.flash-tool-shell scale trough {{
    min-height: 4px;
    border-radius: 2px;
    background: {track};
}}

.flash-tool-shell scale highlight {{
    min-height: 4px;
    border-radius: 2px;
    background: {accent_fill};
}}

.flash-tool-shell scale slider {{
    min-width: 14px;
    min-height: 14px;
    border-radius: 7px;
    background: {primary_fg};
}}

.flash-tool-dot {{
    min-width: 8px; /* ReadAloudMetrics.dotSize */
    min-height: 8px;
    border-radius: 4px;
    background: {tertiary_fg};
}}

.flash-tool-dot.speaking {{
    background: {success_fg};
}}

.flash-tool-dot.paused {{
    background: {warning_fg};
}}

.flash-tool-curtain-bg {{
    background: {curtain_bg};
}}

.flash-tool-curtain-card {{
    background: {curtain_card_bg};
    border: {divider_w}px solid {border};
    border-radius: 22px; /* BreakCurtainMetrics.cardCornerRadius */
    padding: 24px; /* BreakCurtainMetrics.padding */
}}

.flash-tool-prompter-band {{
    background: {accent_focus_band};
    border-left: 4px solid {accent_focus_line}; /* TeleprompterMetrics.focusMarkerWidth */
    border-radius: 2px;
}}

.flash-tool-cam-frame {{
    background: {panel_bg};
    border: {divider_w}px solid {border};
    border-radius: 18px; /* CameraMirrorMetrics.roundedRectCornerRadius */
}}

.flash-tool-cam-frame.circle {{
    border-radius: 999px;
}}

.flash-tool-cam-frame.ring-light {{
    border: 10px solid {ring_light}; /* CameraMirrorMetrics.ringLightBorderWidth */
}}

.flash-tool-cam-toolbar {{
    background: {cam_toolbar_bg};
    border: {divider_w}px solid {border};
    border-radius: 10px; /* CameraMirrorMetrics.toolbarCornerRadius */
    padding: 4px 6px; /* CameraMirrorMetrics.toolbarPadY/X */
}}

.flash-tool-switcher-card {{
    background: {row_fill};
    border: {divider_w}px solid {border};
    border-radius: 12px; /* VisualSwitcherMetrics.cardCornerRadius */
    padding: 10px;
}}

.flash-tool-switcher-card.selected {{
    background: {accent_selected};
    border: 2px solid {accent_fill}; /* VisualSwitcherMetrics.cardSelectedBorderWidth */
}}

.flash-tool-timeline-night {{
    background: {night_soft};
    border-radius: 4px; /* AutoThemeMetrics.timelineCornerRadius */
    min-height: 10px; /* AutoThemeMetrics.timelineHeight */
}}

.flash-tool-timeline-day {{
    background: {day_soft};
    border-radius: 4px;
    min-height: 10px;
}}
"#
    )
}
