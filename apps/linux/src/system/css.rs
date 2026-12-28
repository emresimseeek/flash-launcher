//! CSS for System Monitor Bento strip and Root Search Widget strip.
//! Every literal cites `StitchMonitorMetrics` (`StitchMetrics.swift`) or `WidgetMetrics` (`WidgetMetrics.swift`).

use crate::settings::palette::ResolvedPalette;
use crate::theme::rgba;
use crate::tokens;

pub fn build_css(p: &ResolvedPalette) -> String {
    let divider_w = tokens::launcher::DIVIDER_WIDTH;
    let card_bg = rgba(p.bg_card, if p.dark { 0.88 } else { 0.94 });
    let card_border = if p.dark {
        rgba(p.highlight, 0.085)
    } else {
        rgba(p.stroke_divider, 1.0)
    };
    let card_hover = rgba(p.fill_hover, 1.0);
    let primary = rgba(p.text_primary, 1.0);
    let secondary = rgba(p.text_secondary, 1.0);
    let tertiary = rgba(p.text_tertiary, 1.0);
    let ok = rgba(p.status_success, 1.0);
    let accent = rgba(p.accent_text, 1.0);
    let inset = tokens::launcher::CONTENT_INSET;

    // StitchMonitorMetrics: cardRadius 14, cardPad 12, cardGap 10
    // FlashFont: stitchMonitorEyebrow 11 medium, stitchMonitorBadgeMono 11 medium,
    //            stitchMonitorValueMono 20 semibold, stitchMonitorRateMono 12 medium
    // WidgetMetrics: stripPadTop/Bottom, cardRadius, cardPaddingH/V, eyebrow/title/subtitle sizes
    let w_pad_top = tokens::widgets::STRIP_PAD_TOP;
    let w_pad_bot = tokens::widgets::STRIP_PAD_BOTTOM;
    let w_radius = tokens::widgets::CARD_RADIUS;
    let w_pad_h = tokens::widgets::CARD_PADDING_H;
    let w_pad_v = tokens::widgets::CARD_PADDING_V;
    let w_gap = tokens::widgets::CARD_GAP;
    let w_eye = tokens::widgets::EYEBROW_FONT_SIZE;
    let w_title = tokens::widgets::TITLE_FONT_SIZE;
    let w_sub = tokens::widgets::SUBTITLE_FONT_SIZE;
    let w_micro = tokens::widgets::MICRO_FONT_SIZE;
    let w_keycap = tokens::widgets::KEYCAP_FONT_SIZE;
    let w_pill_h = tokens::widgets::INLINE_PILL_HEIGHT;
    let w_pill_pad_h = tokens::widgets::INLINE_PILL_PAD_H;
    let w_pill_r = tokens::widgets::INLINE_PILL_RADIUS;
    let w_icon_r = tokens::widgets::ICON_BOX_RADIUS;

    let ctrl_bg = rgba(p.fill_control, if p.dark { 0.85 } else { 0.90 });
    let sel_bg = rgba(p.fill_selected, 1.0);
    let accent_fill = rgba(p.accent_fill, 1.0);
    let accent_on = rgba(p.accent_on_fill, 1.0);
    let accent_soft = rgba(p.accent_fill, if p.dark { 0.20 } else { 0.13 });
    let ok_soft = rgba(p.status_success, if p.dark { 0.20 } else { 0.14 });
    let warn_fg = rgba(p.status_warning, 1.0);
    let danger_fg = rgba(p.status_danger, 1.0);
    let danger_soft = rgba(p.status_danger, if p.dark { 0.22 } else { 0.14 });
    let danger_border = rgba(p.status_danger, 0.40);
    let divider = rgba(p.stroke_divider, 1.0);
    let keycap_bg = if p.dark {
        rgba(p.bg_window, 0.88)
    } else {
        rgba(p.bg_card, 0.95)
    };
    let canvas_bg = if p.dark {
        rgba(p.bg_window, 0.94)
    } else {
        rgba(p.bg_window, 0.96)
    };
    let overlay_glass = if p.dark {
        rgba(p.bg_elevated, 0.90)
    } else {
        rgba(p.bg_card, 0.96)
    };
    let board_row_bg = if p.dark {
        rgba(p.highlight, 0.055)
    } else {
        rgba(p.bg_card, 0.94)
    };
    let board_row_border = if p.dark {
        rgba(p.highlight, 0.11)
    } else {
        rgba(p.stroke_control, 0.75)
    };

    format!(
        r#"
.flash-monitor-bento {{
    padding: 8px {inset}px 8px {inset}px;
}}

.flash-monitor-card {{
    background: {card_bg};
    border: {divider_w}px solid {card_border};
    border-radius: 14px;
    padding: 12px;
    min-height: 92px;
}}

.flash-monitor-eyebrow {{
    font-size: 11px;
    font-weight: 500;
    color: {secondary};
}}

.flash-monitor-meta {{
    font-size: 11px;
    font-weight: 500;
    color: {secondary};
    font-variant-numeric: tabular-nums;
}}

.flash-monitor-meta.ok {{
    color: {ok};
}}

.flash-monitor-value {{
    font-size: 20px;
    font-weight: 600;
    color: {primary};
    font-variant-numeric: tabular-nums;
}}

.flash-monitor-rate {{
    font-size: 12px;
    font-weight: 500;
    color: {primary};
    font-variant-numeric: tabular-nums;
}}

.flash-widget-strip {{
    padding: {w_pad_top}px {inset}px {w_pad_bot}px {inset}px;
}}

.flash-widget-strip.preview {{
    padding: {w_pad_top}px {w_pad_h}px {w_pad_v}px {w_pad_h}px;
}}

.flash-widget-card {{
    background: {card_bg};
    background-image: none;
    border: {divider_w}px solid {card_border};
    border-radius: {w_radius}px;
    padding: {w_pad_v}px {w_pad_h}px;
    box-shadow: none;
    outline: none;
}}

.flash-widget-card:hover {{
    background: {card_hover};
}}

.flash-widget-card.live {{
    border-color: {accent_soft};
}}

.flash-widget-card.urgent {{
    border-color: {danger_border};
}}

.flash-widget-eyebrow {{
    font-size: {w_eye}px;
    font-weight: 600;
    letter-spacing: 0.4px;
    color: {tertiary};
}}

.flash-widget-badge {{
    font-size: {w_eye}px;
    font-weight: 600;
    color: {secondary};
    background: {ctrl_bg};
    border-radius: 5px;
    padding: 2px 5px;
    font-variant-numeric: tabular-nums;
}}

.flash-widget-badge.live {{
    background: {accent_soft};
    color: {accent};
}}

.flash-widget-badge.urgent {{
    background: {danger_soft};
    color: {danger_fg};
}}

.flash-widget-badge.done {{
    background: {ok_soft};
    color: {ok};
}}

.flash-widget-title {{
    font-size: {w_title}px;
    font-weight: 600;
    color: {primary};
}}

.flash-widget-subtitle {{
    font-size: {w_sub}px;
    font-weight: 400;
    color: {secondary};
    font-variant-numeric: tabular-nums;
}}

.flash-widget-hero {{
    font-size: 16px;
    font-weight: 700;
    color: {primary};
    font-variant-numeric: tabular-nums;
}}

.flash-widget-micro {{
    font-size: {w_micro}px;
    font-weight: 500;
    color: {secondary};
    font-variant-numeric: tabular-nums;
}}

.flash-widget-micro.warn {{
    color: {warn_fg};
}}

.flash-widget-keycap {{
    font-family: monospace;
    font-size: {w_keycap}px;
    font-weight: 600;
    color: {primary};
    background: {keycap_bg};
    border: {divider_w}px solid {card_border};
    border-radius: 5px;
    padding: 1px 5px;
}}

.flash-widget-accent-bar {{
    min-width: 3px;
    border-radius: 2px;
    background: {accent_fill};
}}

.flash-widget-icon-tile {{
    border-radius: {w_icon_r}px;
    background: {ctrl_bg};
}}

.flash-widget-inline-pill {{
    min-width: 0;
    min-height: {w_pill_h}px;
    padding: 0 {w_pill_pad_h}px;
    border-radius: {w_pill_r}px;
    background-color: {ctrl_bg};
    background-image: none;
    border: none;
    box-shadow: none;
    color: {primary};
    font-size: {w_micro}px;
    font-weight: 600;
}}

.flash-widget-inline-pill:hover {{
    background-color: {sel_bg};
}}

.flash-widget-inline-pill.primary {{
    background-color: {accent_fill};
    color: {accent_on};
}}

.flash-widget-inline-pill.added {{
    background-color: {ok_soft};
    color: {ok};
}}

.flash-widget-canvas {{
    background: {canvas_bg};
    border: {divider_w}px solid {board_row_border};
    border-radius: 16px;
}}

.flash-widget-canvas-search {{
    min-height: 40px;
    padding: 0 {w_pad_h}px;
    border-bottom: {divider_w}px solid {divider};
}}

.flash-widget-canvas-dim {{
    opacity: 0.45;
}}

.flash-widget-canvas-overlay {{
    background-color: {overlay_glass};
    background-image: none;
    border: {divider_w}px solid {board_row_border};
    border-radius: 999px;
    padding: 9px 16px;
    color: {primary};
    font-size: {w_title}px;
    font-weight: 600;
    box-shadow: none;
}}

.flash-widget-board-row {{
    background: {board_row_bg};
    border: {divider_w}px solid {board_row_border};
    border-radius: 12px;
    padding: 8px 10px;
}}

.flash-widget-gallery-card {{
    background: {board_row_bg};
    border: {divider_w}px solid {board_row_border};
    border-radius: 12px;
    padding: 12px;
}}

.flash-widget-gallery-preview {{
    background: {card_bg};
    border: {divider_w}px solid {card_border};
    border-radius: {w_radius}px;
    padding: 10px;
    min-height: 82px;
}}

.flash-widget-size-group {{
    background: {ctrl_bg};
    border: {divider_w}px solid {board_row_border};
    border-radius: {w_pill_r}px;
    padding: 2px;
}}

.flash-widget-size-pill {{
    min-width: 24px;
    min-height: 22px;
    padding: 0;
    border-radius: 5px;
    border: none;
    background-color: transparent;
    background-image: none;
    color: {tertiary};
    font-size: {w_keycap}px;
    font-weight: 600;
    box-shadow: none;
}}

.flash-widget-size-pill.active {{
    background-color: {sel_bg};
    color: {primary};
}}

.flash-widget-pager {{
    margin-top: {w_gap}px;
}}

.flash-widget-pager-dot {{
    min-width: 5px;
    min-height: 5px;
    border-radius: 999px;
    background: {ctrl_bg};
}}

.flash-widget-pager-dot.active {{
    min-width: 14px;
    background: {accent_fill};
}}
"#
    )
}
