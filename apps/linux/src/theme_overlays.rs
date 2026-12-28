//! Launcher overlay CSS (actions popover, clipboard/files previews, calculator hero,
//! argument strip, clip/QR/save/info/quicklook overlays, and dropdown controls), kept separate
//! from `theme.rs` to stay under the 1,000-line file cap.

use crate::settings::palette::ResolvedPalette;
use crate::theme::{
    ACTIONS_FILL_ALPHA, CAPSULE_SHADOW_OFFSET_Y, CAPSULE_SHADOW_OPACITY, CAPSULE_SHADOW_RADIUS,
    FLOATING_SHADOW_ALPHA_LIGHT, LIST_BOTTOM_INSET, MUTED_ALPHA, ROW_FONT_SIZE,
    ROW_HOVER_ALPHA_DARK, ROW_HOVER_ALPHA_LIGHT, SECTION_FONT_SIZE, SUBTITLE_ALPHA,
    UNBLURRED_FILL_ALPHA, rgba,
};
use crate::tokens;

pub fn build_overlay_css(p: &ResolvedPalette, blurred: bool) -> String {
    let dark = p.dark;
    let highlight = p.highlight;
    let shadow = p.shadow;
    let divider_w = tokens::launcher::DIVIDER_WIDTH;
    let divider = rgba(p.stroke_divider, 1.0);
    let row_radius = tokens::radius::ROW;
    let keycap_radius = tokens::radius::KEYCAP;
    let row_inset = tokens::launcher::ROW_INSET;
    let content_inset = tokens::launcher::CONTENT_INSET;
    let row_lead = content_inset - row_inset;
    let footer_size = tokens::font::size::FOOTER;
    let keycap_size = tokens::font::size::KEYCAP;
    let body_size = tokens::font::size::BODY;
    let regular = tokens::font::weight::REGULAR;
    let medium = tokens::font::weight::MEDIUM;
    let space_xs = tokens::space::XS;
    let space_s = tokens::space::S;
    let space_m = tokens::space::M;

    let fill_alpha = |glass: f64| if blurred { glass } else { UNBLURRED_FILL_ALPHA };
    let primary_fg = rgba(p.text_primary, 1.0);
    let status_fg = rgba(p.text_secondary, 1.0);
    let caret_fg = rgba(p.accent_fill, 1.0);
    let danger_fg = rgba(p.status_danger, 1.0);
    let on_sel_fg = rgba(p.text_on_selection, 1.0);
    let (row_hover, muted, placeholder, hint) = if dark {
        (
            rgba(highlight, ROW_HOVER_ALPHA_DARK),
            rgba(highlight, MUTED_ALPHA),
            rgba(highlight, SUBTITLE_ALPHA),
            rgba(highlight, MUTED_ALPHA),
        )
    } else {
        (
            rgba(shadow, ROW_HOVER_ALPHA_LIGHT),
            rgba(p.text_secondary, 1.0),
            rgba(p.text_tertiary, 1.0),
            rgba(p.text_tertiary, 1.0),
        )
    };
    let capsule_shadow = if dark {
        rgba(shadow, CAPSULE_SHADOW_OPACITY)
    } else {
        rgba(shadow, FLOATING_SHADOW_ALPHA_LIGHT * CAPSULE_SHADOW_OPACITY)
    };

    let actions_bg = if dark {
        rgba(p.bg_elevated, fill_alpha(ACTIONS_FILL_ALPHA))
    } else {
        // GTK4 cannot blur intra-window rows under an overlay popover; keep light Actions nearly opaque.
        rgba(p.bg_elevated, UNBLURRED_FILL_ALPHA)
    };
    let actions_border = rgba(p.stroke_overlay, 1.0);
    let actions_sel_bg = rgba(p.fill_selected_elevated, 1.0);
    let actions_radius = tokens::radius::POPOVER;
    let actions_item_h = tokens::actions::ITEM_HEIGHT;
    let actions_filter_h = tokens::actions::FILTER_HEIGHT;
    // `ThemeMetrics.swift`: `PanelChromeMetrics.actionsIconGap` (9 pt).
    let actions_icon_gap = 9.0;
    // `ThemeMetrics.swift`: `PanelChromeMetrics.actionsFilterIconGap` (8 pt).
    let actions_filter_icon_gap = 8.0;
    // `ClipboardPreviewMetrics.swift` constants.
    let clip_pane_inset_h = 14.0;
    let clip_pane_inset_top = 12.0;
    // Match `PanelChromeMetrics.listBottomInset` (52 pt) so the card clears the floating footer capsule.
    let clip_pane_inset_bot = LIST_BOTTOM_INSET;
    let clip_card_pad = 16.0;
    let clip_card_radius = tokens::radius::POPOVER;
    let clip_swatch_radius = tokens::clipboard::SWATCH_RADIUS;
    let clip_card_bg = if dark {
        rgba(p.bg_card, 0.55)
    } else {
        rgba(p.bg_card, 0.85)
    };
    let control_bg = rgba(p.fill_control, 1.0);
    let control_hover_bg = rgba(p.fill_control_pressed, 1.0);
    let accent_on_fg = rgba(p.accent_on_fill, 1.0);
    let accent_text_fg = rgba(p.accent_text, 1.0);
    let overlay_panel_bg = rgba(p.bg_window, 0.99);
    // GTK4 cannot blur sibling widgets under an overlay; keep elevated cards nearly opaque.
    let overlay_card_bg = rgba(p.bg_elevated, 0.98);
    let overlay_scrim_bg = rgba(p.shadow, if dark { 0.56 } else { 0.24 });
    let overlay_shadow = rgba(shadow, if dark { 0.42 } else { 0.16 });

    let system_css = crate::system::build_css(p);
    let media_css = crate::media::build_css(p);
    let audio_css = crate::audio::build_css(p);
    let devices_css = crate::devices::build_css(p);
    let overlays_css = crate::overlays::build_css(p);

    format!(
        r#"
.flash-actions-scrim {{
    background: transparent;
}}

.flash-actions-panel {{
    background: {actions_bg};
    border: {divider_w}px solid {actions_border};
    border-radius: {actions_radius}px;
    box-shadow: 0 {CAPSULE_SHADOW_OFFSET_Y}px {CAPSULE_SHADOW_RADIUS}px {capsule_shadow};
}}

.flash-actions-header {{
    padding-left: {space_m}px;
    padding-right: {space_m}px;
}}

.flash-actions-title {{
    font-size: {SECTION_FONT_SIZE}px;
    font-weight: {medium};
    color: {muted};
}}

.flash-actions-kind {{
    font-size: {SECTION_FONT_SIZE}px;
    font-weight: {regular};
    color: {hint};
    margin-left: {space_s}px;
}}

.flash-actions-list {{
    padding: {space_xs}px {row_inset}px;
}}

.flash-actions-section {{
    padding-left: {row_lead}px;
    padding-right: {row_lead}px;
    padding-top: {space_xs}px;
    padding-bottom: 2px;
    font-size: {SECTION_FONT_SIZE}px;
    font-weight: {medium};
    color: {hint};
}}

.flash-action-row {{
    min-height: {actions_item_h}px;
    padding-left: {row_lead}px;
    padding-right: {row_lead}px;
    border-radius: {row_radius}px;
    background: transparent;
}}

.flash-action-row.hovered {{
    background: {row_hover};
}}

.flash-action-row.selected {{
    background: {actions_sel_bg};
}}

.flash-action-icon {{
    color: {status_fg};
    margin-right: {actions_icon_gap}px;
}}

.flash-action-title {{
    font-size: {body_size}px;
    font-weight: {regular};
    color: {primary_fg};
}}

.flash-action-row.destructive .flash-action-title,
.flash-action-row.destructive .flash-action-icon {{
    color: {danger_fg};
}}

.flash-action-row.selected .flash-action-title,
.flash-action-row.selected .flash-action-icon {{
    color: {on_sel_fg};
}}

.flash-action-keys {{
    margin-left: {space_s}px;
}}

.flash-actions-empty {{
    font-size: {footer_size}px;
    color: {muted};
}}

.flash-actions-divider {{
    background: {divider};
}}

.flash-actions-filter-strip {{
    min-height: {actions_filter_h}px;
    padding-left: {space_m}px;
    padding-right: {space_m}px;
}}

.flash-actions-filter-icon {{
    color: {status_fg};
    margin-right: {actions_filter_icon_gap}px;
}}

.flash-actions-filter {{
    background: transparent;
    border: none;
    box-shadow: none;
    outline: none;
    padding: 0;
    margin: 0;
    font-size: {body_size}px;
    font-weight: {regular};
    color: {primary_fg};
    caret-color: {caret_fg};
}}

.flash-actions-filter text {{
    background: transparent;
    color: {primary_fg};
    caret-color: {caret_fg};
}}

.flash-actions-filter text placeholder {{
    color: {placeholder};
}}

.flash-clip-divider {{
    background: {divider};
}}

.flash-clip-pane {{
    padding: {clip_pane_inset_top}px {clip_pane_inset_h}px {clip_pane_inset_bot}px {clip_pane_inset_h}px;
}}

.flash-clip-card {{
    background: {clip_card_bg};
    border: {divider_w}px solid {actions_border};
    border-radius: {clip_card_radius}px;
    padding: {clip_card_pad}px;
}}

.flash-clip-link-pill {{
    background: {row_hover};
    border: {divider_w}px solid {divider};
    /* ClipboardPreviewMetrics.linkPillRadius (7 pt), linkPillPadH (9 pt), linkPillGap (10 pt) */
    border-radius: 7px;
    padding: 3px 9px;
    margin-bottom: 10px;
}}

.flash-clip-link-icon {{
    color: {status_fg};
    /* ClipboardPreviewMetrics.infoIconGap (6 pt) */
    margin-right: 6px;
}}

.flash-clip-link-host {{
    font-size: {keycap_size}px;
    font-weight: {medium};
    color: {status_fg};
}}

.flash-clip-swatch {{
    border-radius: {clip_swatch_radius}px;
    border: {divider_w}px solid {actions_border};
    /* ClipboardPreviewMetrics.swatchGap (14 pt) */
    margin-bottom: 14px;
}}

.flash-clip-image {{
    /* ClipboardPreviewMetrics.imageRadius (8 pt) */
    border-radius: 8px;
}}

.flash-clip-text {{
    font-size: {body_size}px;
    color: {primary_fg};
}}

.flash-clip-text.mono {{
    font-family: monospace;
    font-size: {footer_size}px;
}}

.flash-clip-info-divider {{
    background: {divider};
    /* ClipboardPreviewMetrics.footerTopGap / footerInnerTop (10 pt) */
    margin-top: 10px;
    margin-bottom: 10px;
}}

.flash-clip-info-header {{
    /* FlashFont.clipboardInfoHeader (10 pt), ClipboardPreviewMetrics.infoHeaderGap (6 pt) */
    font-size: 10px;
    font-weight: {medium};
    color: {hint};
    margin-bottom: 6px;
}}

.flash-clip-info-row {{
    /* ClipboardPreviewMetrics.infoRowHeight (22 pt) */
    min-height: 22px;
}}

.flash-clip-info-key {{
    font-size: {keycap_size}px;
    color: {hint};
}}

.flash-clip-info-val {{
    font-size: {keycap_size}px;
    font-weight: {medium};
    color: {primary_fg};
}}

.flash-file-preview-name {{
    font-size: {ROW_FONT_SIZE}px;
    font-weight: {medium};
    color: {primary_fg};
    /* ClipboardPreviewMetrics.infoHeaderGap (6 pt) */
    margin-bottom: 6px;
}}

.flash-clip-filter {{
    font-size: {footer_size}px;
}}

.flash-clip-filter > button,
.flash-arg-choice > button {{
    background-color: {control_bg};
    background-image: none;
    border: {divider_w}px solid {divider};
    border-radius: {keycap_radius}px;
    color: {primary_fg};
    box-shadow: none;
    outline: none;
    padding: 4px 10px;
    min-height: 0;
}}

.flash-clip-filter > button:hover,
.flash-clip-filter > button:checked,
.flash-arg-choice > button:hover,
.flash-arg-choice > button:checked {{
    background-color: {control_hover_bg};
    background-image: none;
    color: {primary_fg};
}}

.flash-clip-filter > button label,
.flash-arg-choice > button label,
.flash-clip-filter > button image,
.flash-arg-choice > button image {{
    color: {primary_fg};
}}

.flash-clip-filter popover contents,
.flash-arg-choice popover contents {{
    background: {actions_bg};
    border: {divider_w}px solid {actions_border};
    border-radius: {actions_radius}px;
    color: {primary_fg};
}}

/* CalcHeroView.swift / StitchLookupCalcMetrics */
.flash-calc-hero-wrap {{
    padding-left: {content_inset}px;
    padding-right: {content_inset}px;
    /* StitchLookupCalcMetrics.calcHeroBottomGap (10 pt) */
    padding-top: 10px;
}}

.flash-calc-hero-card {{
    background: {clip_card_bg};
    border: {divider_w}px solid {actions_border};
    /* StitchLookupCalcMetrics.cardRadius (12 pt), cardPad (20 pt) */
    border-radius: 12px;
    padding: 0 20px;
}}

.flash-calc-col {{
    /* StitchLookupCalcMetrics.calcRowGap (5 pt) */
    margin: 5px 0;
}}

.flash-calc-micro {{
    /* FlashFont.stitchCalcMicroLabel (10 pt semibold) */
    font-size: 10px;
    font-weight: 600;
    color: {hint};
    letter-spacing: 0.4px;
}}

.flash-calc-micro.live {{
    color: {caret_fg};
}}

.flash-calc-cat-row {{
    margin-bottom: 2px;
}}

.flash-calc-dot {{
    /* StitchLookupCalcMetrics.calcDotSize (6 pt), calcDotGap (5 pt) */
    border-radius: 3px;
    background: {caret_fg};
    margin-right: 5px;
}}

.flash-calc-expr {{
    /* FlashFont.stitchCalcExprBig (18 pt medium) */
    font-size: 18px;
    font-weight: {medium};
    color: {status_fg};
    font-variant-numeric: tabular-nums;
}}

.flash-calc-expr.compact {{
    /* FlashFont.stitchCalcExprCompact (15 pt medium) */
    font-size: 15px;
}}

.flash-calc-answer {{
    /* FlashFont.stitchCalcHeroBig (27 pt semibold) */
    font-size: 27px;
    font-weight: 600;
    color: {primary_fg};
    font-variant-numeric: tabular-nums;
}}

.flash-calc-answer.compact {{
    /* FlashFont.stitchCalcHeroMedium (20 pt semibold) */
    font-size: 20px;
}}

.flash-calc-note {{
    /* FlashFont.stitchCalcNote (11 pt regular) */
    font-size: 11px;
    color: {hint};
}}

.flash-calc-arrow {{
    /* StitchLookupCalcMetrics.calcArrowSize (28 pt), calcArrowRadius (14 pt), cardGap (14 pt) */
    min-width: 28px;
    min-height: 28px;
    border-radius: 14px;
    background: {row_hover};
    border: {divider_w}px solid {divider};
    margin: 0 14px;
}}

.flash-calc-arrow-glyph {{
    font-size: 12px;
    font-weight: {medium};
    color: {hint};
}}

/* ArgumentStripView.swift / StitchClipArgsMetrics */
.flash-arg-strip {{
    margin-left: {space_s}px;
    margin-right: {space_s}px;
}}

.flash-arg-pill {{
    background: {clip_card_bg};
    border: {divider_w}px solid {actions_border};
    /* StitchClipArgsMetrics.argPillRadius (8 pt), argPillPadH (10 pt) */
    border-radius: 8px;
    padding: 0 10px;
}}

.flash-arg-label {{
    /* FlashFont.stitchArgText (12 pt), argInnerGap (5 pt) */
    font-size: 12px;
    color: {status_fg};
    margin-right: 5px;
}}

.flash-arg-entry {{
    background: transparent;
    border: none;
    box-shadow: none;
    outline: none;
    padding: 0;
    font-size: 12px;
    color: {primary_fg};
    caret-color: {caret_fg};
}}

.flash-arg-choice {{
    font-size: 12px;
}}

/* Clip overlays, Save record overlay, File Info, and Quick Look */
.flash-overlay-backdrop {{
    background: {overlay_panel_bg};
    padding: 0;
}}

.flash-overlay-scrim {{
    background: {overlay_scrim_bg};
    padding: 0;
}}

/* StitchClipArgsMetrics.cardRadius (14 pt), outerPad (16 pt), qrCardPad (16 pt) */
.flash-overlay-card {{
    background: {overlay_card_bg};
    border: {divider_w}px solid {actions_border};
    border-radius: 14px;
    padding: 16px;
    box-shadow: 0 12px 32px {overlay_shadow};
}}

.flash-overlay-card-flush {{
    background: {overlay_card_bg};
    border: {divider_w}px solid {actions_border};
    border-radius: 14px;
    padding: 0;
}}

.flash-overlay-eyebrow {{
    /* FlashFont.stitchMonitorEyebrow (10.5 pt semibold uppercase) */
    font-size: 10.5px;
    font-weight: 600;
    letter-spacing: 0.6px;
    color: {hint};
}}

.flash-overlay-badge {{
    /* FlashFont.stitchMonitorBadgeMono (10.5 pt medium mono) */
    font-size: 10.5px;
    font-weight: {medium};
    color: {accent_text_fg};
    font-variant-numeric: tabular-nums;
}}

.flash-overlay-stats {{
    font-size: 11px;
    color: {status_fg};
    font-variant-numeric: tabular-nums;
}}

.flash-overlay-hint {{
    font-size: 11.5px;
    color: {hint};
}}

.flash-overlay-title {{
    font-size: 15px;
    font-weight: 600;
    color: {primary_fg};
}}

.flash-overlay-entry {{
    background: {row_hover};
    border: {divider_w}px solid {actions_border};
    border-radius: 8px;
    padding: 0 10px;
    font-size: 13px;
    color: {primary_fg};
    caret-color: {caret_fg};
    min-height: 30px;
}}

.flash-overlay-entry:focus {{
    border-color: {caret_fg};
}}

/* StitchClipArgsMetrics.qrPlateRadius (12 pt), qrPlatePad (10 pt) — white quiet zone for cameras. */
.flash-qr-plate {{
    background: #ffffff;
    border-radius: 12px;
    padding: 10px;
}}

.flash-editor-textview,
.flash-editor-textview text {{
    /* StitchClipArgsMetrics.editorPad (14 pt) */
    background: transparent;
    color: {primary_fg};
    caret-color: {caret_fg};
    font-size: 13px;
}}

.flash-editor-textview {{
    padding: 14px;
}}

/* StitchClipArgsMetrics.buttonHeight (30 pt), buttonPadH (14 pt), buttonRadius (8 pt) */
.flash-pill-btn {{
    min-height: 30px;
    padding: 0 14px;
    border-radius: 8px;
    font-size: 12.5px;
    font-weight: {medium};
    background: {control_bg};
    border: {divider_w}px solid {actions_border};
    color: {primary_fg};
    box-shadow: none;
}}

.flash-pill-btn:hover {{
    background: {control_hover_bg};
    border-color: {status_fg};
}}

.flash-pill-btn.primary {{
    background: {caret_fg};
    color: {accent_on_fg};
    border-color: transparent;
}}

.flash-pill-btn.primary:hover {{
    opacity: 0.92;
}}

.flash-info-divider {{
    background: {divider};
    min-height: {divider_w}px;
    margin: {space_s}px 0;
}}

.flash-info-key {{
    font-size: 11.5px;
    color: {hint};
    min-width: 88px;
}}

.flash-info-val {{
    font-size: 12px;
    color: {primary_fg};
}}

.flash-quicklook-header {{
    padding: {space_s}px {space_m}px;
    border-bottom: {divider_w}px solid {divider};
}}

.flash-quicklook-text {{
    padding: 12px 14px;
    font-size: 12px;
    color: {primary_fg};
}}

.flash-quicklook-meta {{
    padding: {space_xs}px {space_m}px;
    font-size: 11.5px;
    color: {status_fg};
}}
{system_css}
{media_css}
{audio_css}
{devices_css}
{overlays_css}
"#
    )
}
