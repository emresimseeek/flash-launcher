//! Token-driven CSS for QR overlay, Grid/Emoji view, Shell output, Form view, Page view,
//! confirmation dialog, and Clean Keyboard overlay.
//! Every colour comes strictly from `ResolvedPalette` so theme, accent, light, and dark all apply.
//! Every GTK/Adwaita control default (gradients, blue focus ring, shadows, min sizes) is reset.

use crate::settings::palette::ResolvedPalette;
use crate::theme::{self, rgba};
use crate::tokens;

pub fn build_css(p: &ResolvedPalette) -> String {
    let dark = p.dark;
    let highlight = p.highlight;
    let shadow = p.shadow;

    let fg = rgba(p.text_primary, 1.0);
    let fg_sec = rgba(p.text_secondary, 1.0);
    let fg_ter = rgba(p.text_tertiary, 1.0);
    let divider = rgba(p.stroke_divider, 1.0);
    let ctrl_border = rgba(p.stroke_control, 1.0);
    let overlay_border = rgba(p.stroke_overlay, 1.0);
    let stitch_border = if dark {
        rgba(highlight, 0.11) // StitchMetrics.stitchBorder(dark: true)
    } else {
        divider.clone()
    };
    let stitch_hairline = if dark {
        rgba(highlight, 0.07) // StitchMetrics.stitchHairline(dark: true)
    } else {
        divider.clone()
    };
    let card_bg = rgba(p.bg_card, if dark { 0.90 } else { 0.96 });
    let modal_bg = rgba(p.bg_elevated, if dark { 0.96 } else { 0.98 });
    let scrim_bg = rgba(shadow, if dark { 0.52 } else { 0.24 });
    let sel_bg = rgba(p.fill_selected, 1.0);
    let hover_bg = rgba(p.fill_hover, 1.0);
    let ctrl_bg = rgba(p.fill_control, 1.0);
    let ctrl_pressed_bg = rgba(p.fill_control_pressed, 1.0);
    // `Theme.swift`: `onboardingStageFill(dark:selected:true)` for form inputs.
    let field_bg = rgba(p.bg_window, if dark { 0.65 } else { 0.85 });
    // Subtle translucent code well instead of pitch-black `fill.code`.
    let code_bg = if dark {
        rgba(highlight, 0.055)
    } else {
        rgba(p.fill_control, 0.65)
    };
    let shell_bg = if dark {
        rgba(highlight, 0.04)
    } else {
        rgba(p.fill_control, 0.50)
    };
    let accent_bg = rgba(p.accent_fill, 1.0);
    let accent_fg = rgba(p.accent_on_fill, 1.0);
    let focus_border = rgba(p.accent_fill, if dark { 0.72 } else { 0.80 });
    let danger_fg = rgba(p.status_danger, 1.0);
    let danger_bg = rgba(p.status_danger, 0.14);
    let danger_border = rgba(p.status_danger, 0.45);
    let success_fg = rgba(p.status_success, 1.0);
    let qr_plate_bg = rgba(tokens::color::qr::BACKGROUND.rgb(dark), 1.0);
    let qr_card_border = if dark {
        rgba(highlight, 0.085) // StitchMetrics.stitchCardBorder(for:)
    } else {
        divider.clone()
    };
    let rim = rgba(highlight, theme::RIM_ALPHA);
    let meta_sidebar_bg = if dark {
        rgba(highlight, 0.028)
    } else {
        rgba(shadow, 0.025)
    };

    // Toggle switch tokens matching `SettingsMetrics.toggleWidth/Height/Knob/Pad` (40x24, 20, 2)
    // and `Theme.swift:738-748` (`settingsToggleTrack` / `settingsToggleKnob`: white ON knob).
    let toggle_pad = 2.0;
    let toggle_content_w = 40.0 - toggle_pad * 2.0;
    let toggle_content_h = 24.0 - toggle_pad * 2.0;
    let toggle_radius = 12.0;
    let knob_size = 20.0;
    let knob_radius = 10.0;
    let toggle_off_track = if dark {
        rgba(p.fill_control_pressed, 1.0)
    } else {
        rgba(p.stroke_control, 0.85)
    };
    let toggle_off_knob = rgba(highlight, 1.0);
    let toggle_on_knob = rgba(highlight, 1.0);

    let div_w = tokens::launcher::DIVIDER_WIDTH;
    let space_xs = tokens::space::XS;
    let space_s = tokens::space::S;
    let space_m = tokens::space::M;
    let space_l = tokens::space::L;
    let body_size = tokens::font::size::BODY; // 14
    let caption_size = tokens::font::size::FOOTER; // 13
    let keycap_size = tokens::font::size::KEYCAP; // 11
    let regular = tokens::font::weight::REGULAR;
    let medium = tokens::font::weight::MEDIUM;
    let semibold = tokens::font::weight::MATCH;

    // `StitchClipArgsMetrics` (QRCodeView.swift / StitchMetrics.swift)
    let qr_card_radius = 14.0;
    let qr_card_pad = 16.0;
    let qr_plate_radius = 12.0;
    let qr_plate_pad = 10.0;
    let btn_h_content = 30.0 - div_w * 2.0; // buttonHeight (30) minus top/bottom 1px border
    let btn_pad_h = 14.0 - div_w; // buttonPadH (14) minus 1px border
    let btn_radius = 8.0; // buttonRadius

    // `EmojiGridMetrics` (ThemeCatalog.swift) / `tokens::emoji`
    let emoji_cell_r = tokens::emoji::CELL_RADIUS; // 10
    let emoji_pill_h_content = tokens::emoji::PILL_HEIGHT - div_w * 2.0; // 26 minus 2px border
    let emoji_pill_pad_h = tokens::emoji::PILL_PAD_H - div_w; // 10 minus 1px border
    let emoji_pill_r = tokens::emoji::PILL_RADIUS; // 7
    let emoji_sel_bw = tokens::emoji::SELECTION_BORDER_WIDTH; // 2
    let emoji_bar_h = tokens::emoji::PREVIEW_BAR_HEIGHT; // 42
    let emoji_badge_sz = tokens::emoji::PREVIEW_BADGE_SIZE; // 30
    let emoji_preview_glyph = tokens::emoji::PREVIEW_GLYPH_SIZE; // 24
    let emoji_glyph_sz = 30.0; // EmojiGridMetrics.glyphFont

    // `StitchPagesMetrics` (StitchMetrics.swift / FormView.swift / DocumentPane.swift)
    let form_pad = 20.0; // formPad
    let form_input_r = 8.0; // formInputRadius
    let form_input_pad_v = 5.0; // SettingsMetrics.tabPadV (StitchInputFieldStyle)
    let form_input_pad_h = 10.0; // SettingsMetrics.sidebarRowPadH (StitchInputFieldStyle)
    let form_ta_pad = 10.0; // formTextEditorPad
    let form_submit_pad_h = 16.0; // formSubmitPadH
    let form_submit_pad_v = 8.0; // formSubmitPadV
    let form_sec_pad_h = 12.0; // SettingsMetrics.pillButtonPadH
    let form_sec_pad_v = 5.0; // SettingsMetrics.pillButtonPadV
    let detail_pad = 20.0; // detailPad
    let page_quote_w = tokens::page::QUOTE_BAR_WIDTH; // 3

    // `tokens::clean_keyboard`
    let ck_pad = tokens::clean_keyboard::PADDING;
    let ck_radius = tokens::clean_keyboard::RADIUS;
    let ck_gap = tokens::clean_keyboard::GAP;

    let bot_clear = theme::LIST_BOTTOM_INSET; // 52
    let popover_radius = tokens::radius::POPOVER;
    let row_radius = tokens::radius::ROW;
    let popover_shadow = rgba(shadow, if dark { 0.35 } else { 0.14 });

    format!(
        r#"
.flash-overlay-scrim {{
    background: {scrim_bg};
}}

/* Reset GTK4/Adwaita button styling across all launcher feature views. */
.flash-window .flash-pill-btn {{
    min-width: 0;
    min-height: {btn_h_content}px;
    padding: 0 {btn_pad_h}px;
    border-radius: {btn_radius}px;
    background-color: {ctrl_bg};
    background-image: none;
    box-shadow: none;
    outline: none;
    border: {div_w}px solid {stitch_border};
    color: {fg};
    font-size: 12px;
    font-weight: {medium};
    text-shadow: none;
}}

.flash-window .flash-pill-btn:hover {{
    background-color: {ctrl_pressed_bg};
    background-image: none;
}}

.flash-window .flash-pill-btn:active {{
    background-color: {hover_bg};
    background-image: none;
}}

.flash-window .flash-pill-btn:focus,
.flash-window .flash-pill-btn:focus-visible {{
    outline: none;
    box-shadow: none;
    border-color: {focus_border};
}}

.flash-window .flash-pill-btn:disabled {{
    opacity: 0.55;
}}

.flash-window .flash-pill-btn.primary {{
    background-color: {accent_bg};
    background-image: none;
    border-color: transparent;
    color: {accent_fg};
}}

.flash-window .flash-pill-btn.primary:hover {{
    background-color: {accent_bg};
    opacity: 0.92;
}}

.flash-window .flash-pill-btn.danger {{
    background-color: {danger_bg};
    background-image: none;
    border-color: {danger_border};
    color: {danger_fg};
}}

.flash-window .flash-pill-btn.danger:hover {{
    background-color: {danger_bg};
    border-color: {danger_fg};
}}

/* Form submit/cancel bar buttons (`StitchPagesMetrics.formSubmitPadH/V`, `StitchSecondaryButtonStyle`) */
.flash-window .flash-form-submit-btn {{
    min-width: 0;
    min-height: 0;
    padding: {form_submit_pad_v}px {form_submit_pad_h}px;
    border-radius: {form_input_r}px;
    background-color: {accent_bg};
    background-image: none;
    box-shadow: none;
    outline: none;
    border: none;
    color: {accent_fg};
    font-size: 12px;
    font-weight: {medium};
    text-shadow: none;
}}

.flash-window .flash-form-submit-btn:hover {{
    opacity: 0.92;
}}

.flash-window .flash-form-cancel-btn {{
    min-width: 0;
    min-height: 0;
    padding: {form_sec_pad_v}px {form_sec_pad_h}px;
    border-radius: {form_input_r}px;
    background-color: {card_bg};
    background-image: none;
    box-shadow: none;
    outline: none;
    border: {div_w}px solid {stitch_border};
    color: {fg};
    font-size: 12px;
    font-weight: {regular};
    text-shadow: none;
}}

.flash-window .flash-form-cancel-btn:hover {{
    background-color: {ctrl_pressed_bg};
}}

/* QR Overlay (`QRCodeView.swift` / `StitchClipArgsMetrics`) */
.flash-qr-card {{
    background: {modal_bg};
    border: {div_w}px solid {qr_card_border};
    border-radius: {qr_card_radius}px;
    padding: {qr_card_pad}px;
    box-shadow: 0 8px 24px {popover_shadow};
}}

.flash-qr-eyebrow {{
    font-size: {keycap_size}px;
    font-weight: {semibold};
    letter-spacing: 0.06em;
    color: {fg_sec};
}}

.flash-qr-version {{
    font-family: monospace;
    font-size: {keycap_size}px;
    font-weight: {medium};
    color: {success_fg};
}}

.flash-qr-plate {{
    background: {qr_plate_bg};
    border-radius: {qr_plate_radius}px;
    padding: {qr_plate_pad}px;
}}

.flash-qr-caption {{
    font-size: {keycap_size}px;
    color: {fg_sec};
}}

/* Grid / Emoji View (`EmojiGridView.swift`) */
.flash-grid-root {{
    background: transparent;
}}

.flash-grid-pills {{
    padding-left: {space_l}px;
    padding-right: {space_l}px;
}}

.flash-window .flash-grid-pill {{
    min-width: 0;
    min-height: {emoji_pill_h_content}px;
    padding: 0 {emoji_pill_pad_h}px;
    border-radius: {emoji_pill_r}px;
    background-color: transparent;
    background-image: none;
    box-shadow: none;
    outline: none;
    border: {div_w}px solid transparent;
    color: {fg_sec};
    font-size: 12px;
    font-weight: {regular};
    text-shadow: none;
}}

.flash-window .flash-grid-pill:hover {{
    background-color: {hover_bg};
    background-image: none;
    color: {fg};
}}

.flash-window .flash-grid-pill.active {{
    background-color: {sel_bg};
    background-image: none;
    border-color: {ctrl_border};
    color: {fg};
    font-weight: {medium};
}}

.flash-grid-divider {{
    background: {divider};
}}

.flash-grid-scroll-content {{
    padding: {space_m}px {space_l}px;
}}

.flash-emoji-tile {{
    border-radius: {emoji_cell_r}px;
    background: transparent;
    border: {emoji_sel_bw}px solid transparent;
}}

.flash-emoji-tile.hovered {{
    background: {hover_bg};
}}

.flash-emoji-tile.selected {{
    background: {sel_bg};
    border-color: {ctrl_border};
}}

.flash-emoji-glyph {{
    font-size: {emoji_glyph_sz}px;
}}

.flash-emoji-preview {{
    min-height: {emoji_bar_h}px;
    padding-left: {space_l}px;
    padding-right: {space_l}px;
    margin-bottom: {bot_clear}px;
}}

.flash-emoji-preview-badge {{
    min-width: {emoji_badge_sz}px;
    min-height: {emoji_badge_sz}px;
    border-radius: {emoji_pill_r}px;
    background: {ctrl_bg};
    font-size: {emoji_preview_glyph}px;
}}

.flash-emoji-preview-name {{
    font-size: 12px;
    font-weight: {medium};
    color: {fg};
}}

.flash-emoji-preview-code {{
    font-family: monospace;
    font-size: {keycap_size}px;
    color: {fg_ter};
}}

.flash-emoji-preview-cat {{
    font-size: {keycap_size}px;
    color: {fg_sec};
    background: {ctrl_bg};
    border-radius: {emoji_pill_r}px;
    padding: {space_xs}px {space_s}px;
}}

/* Shell Output View (`Scope::Output`) */
.flash-shell-root {{
    padding: {space_m}px {space_l}px {space_l}px {space_l}px;
}}

.flash-shell-header {{
    background: {card_bg};
    border: {div_w}px solid {stitch_border};
    border-radius: {btn_radius}px;
    padding: {space_s}px {space_m}px;
}}

.flash-shell-cmd {{
    font-family: monospace;
    font-size: {body_size}px;
    font-weight: {medium};
    color: {fg};
}}

.flash-shell-badge {{
    font-size: {keycap_size}px;
    font-weight: {medium};
    padding: 2px {space_s}px;
    border-radius: {emoji_pill_r}px;
    background: {ctrl_bg};
    color: {fg_sec};
}}

.flash-shell-badge.ok {{
    color: {success_fg};
}}

.flash-shell-badge.err {{
    color: {danger_fg};
}}

.flash-shell-output-card {{
    background: {shell_bg};
    border: {div_w}px solid {stitch_hairline};
    border-radius: {btn_radius}px;
    padding: {space_m}px;
}}

.flash-shell-text,
.flash-shell-text text {{
    font-family: monospace;
    font-size: {caption_size}px;
    background: transparent;
    color: {fg};
}}

/* Generic Form View (`FormView.swift` / `StitchPagesMetrics`) */
.flash-form-root {{
    background: transparent;
}}

.flash-form-scroll-content {{
    padding: {form_pad}px;
}}

.flash-form-submit-bar {{
    padding: {space_s}px {form_pad}px;
}}

.flash-form-divider {{
    min-height: {div_w}px;
    background: {stitch_hairline};
}}

.flash-form-label {{
    font-size: 13px;
    font-weight: {medium};
    color: {fg_sec};
}}

.flash-window .flash-form-input {{
    min-height: 0;
    background-color: {field_bg};
    background-image: none;
    border: {div_w}px solid {stitch_border};
    border-radius: {form_input_r}px;
    padding: {form_input_pad_v}px {form_input_pad_h}px;
    color: {fg};
    font-size: 12px;
    box-shadow: none;
    outline: none;
    caret-color: {accent_bg};
}}

.flash-window .flash-form-input:focus,
.flash-window .flash-form-input:focus-within {{
    border-color: {focus_border};
    box-shadow: none;
    outline: none;
}}

.flash-window .flash-form-input text {{
    background: transparent;
    color: {fg};
    caret-color: {accent_bg};
}}

.flash-window .flash-form-input text placeholder {{
    color: {fg_ter};
}}

.flash-window .flash-form-textarea {{
    background-color: {card_bg};
    background-image: none;
    border: {div_w}px solid {stitch_border};
    border-radius: {form_input_r}px;
    padding: {form_ta_pad}px;
    color: {fg};
    font-size: {body_size}px;
    box-shadow: none;
    outline: none;
}}

.flash-window .flash-form-textarea:focus,
.flash-window .flash-form-textarea:focus-within {{
    border-color: {focus_border};
    box-shadow: none;
    outline: none;
}}

.flash-window .flash-form-textarea text {{
    background: transparent;
    color: {fg};
    caret-color: {accent_bg};
}}

/* Shared pill toggle (`settings::kit::controls::switch`, `StitchToggle` 40x24, 20 knob, 2 pad) */
.flash-window .flash-settings-switch {{
    min-width: {toggle_content_w}px;
    min-height: {toggle_content_h}px;
    padding: {toggle_pad}px;
    border-radius: {toggle_radius}px;
    border: none;
    background-color: {toggle_off_track};
    background-image: none;
    box-shadow: none;
    outline: none;
}}

.flash-window .flash-settings-switch.on {{
    background-color: {accent_bg};
    background-image: none;
}}

.flash-window .flash-settings-switch-knob {{
    min-width: {knob_size}px;
    min-height: {knob_size}px;
    border-radius: {knob_radius}px;
    background-color: {toggle_off_knob};
}}

.flash-window .flash-settings-switch.on .flash-settings-switch-knob {{
    background-color: {toggle_on_knob};
}}

.flash-form-toggle-label {{
    font-size: 13px;
    font-weight: {regular};
    color: {fg};
}}

/* Custom flat dropdown (`StitchMenuPillLabel`) */
.flash-window .flash-form-dropdown {{
    background: transparent;
    border: none;
    box-shadow: none;
    outline: none;
    padding: 0;
}}

.flash-window .flash-form-dropdown > button {{
    min-height: 0;
    min-width: 0;
    background-color: {field_bg};
    background-image: none;
    border: {div_w}px solid {stitch_border};
    border-radius: {form_input_r}px;
    padding: {form_input_pad_v}px {form_input_pad_h}px;
    color: {fg};
    font-size: 12px;
    font-weight: {regular};
    box-shadow: none;
    outline: none;
    text-shadow: none;
}}

.flash-window .flash-form-dropdown > button:hover {{
    background-color: {hover_bg};
    background-image: none;
}}

.flash-window .flash-form-dropdown > button:checked,
.flash-window .flash-form-dropdown > button:focus,
.flash-window .flash-form-dropdown > button:focus-visible {{
    background-color: {field_bg};
    background-image: none;
    border-color: {focus_border};
    box-shadow: none;
    outline: none;
}}

.flash-window .flash-form-dropdown > button label,
.flash-window .flash-form-dropdown > button image {{
    color: {fg};
}}

.flash-form-dropdown popover contents {{
    background: {modal_bg};
    border: {div_w}px solid {overlay_border};
    border-radius: {popover_radius}px;
    padding: 4px;
    box-shadow: 0 8px 24px {popover_shadow};
    color: {fg};
}}

.flash-form-dropdown popover listview {{
    background: transparent;
}}

.flash-form-dropdown popover listview row {{
    border-radius: {row_radius}px;
    padding: 5px 8px;
    color: {fg};
}}

.flash-form-dropdown popover listview row:hover,
.flash-form-dropdown popover listview row:selected {{
    background: {sel_bg};
    color: {fg};
}}

.flash-form-desc {{
    font-size: 12px;
    color: {fg_sec};
}}

.flash-form-error {{
    font-size: {keycap_size}px;
    color: {danger_fg};
}}

/* Generic Document / Page View (`DocumentPane.swift` / `StitchPagesMetrics`) */
.flash-page-root {{
    background: transparent;
}}

.flash-page-topbar {{
    padding: {space_s}px {detail_pad}px;
}}

.flash-page-topbar-divider {{
    min-height: {div_w}px;
    background: {stitch_hairline};
}}

.flash-page-body-content {{
    padding: {detail_pad}px;
}}

.flash-page-meta-sidebar {{
    background: {meta_sidebar_bg};
}}

.flash-page-meta-content {{
    padding: {detail_pad}px;
}}

.flash-page-meta-divider {{
    min-width: {div_w}px;
    background: {stitch_hairline};
}}

.flash-page-meta-rule {{
    min-height: {div_w}px;
    background: {stitch_hairline};
}}

.flash-page-title {{
    font-size: 20px;
    font-weight: {semibold};
    color: {fg};
}}

.flash-page-h1 {{
    font-size: 20px;
    font-weight: {semibold};
    color: {fg};
    margin-top: {space_xs}px;
}}

.flash-page-h2 {{
    font-size: 17px;
    font-weight: {semibold};
    color: {fg};
    margin-top: {space_xs}px;
}}

.flash-page-h3 {{
    font-size: 15px;
    font-weight: {semibold};
    color: {fg};
}}

.flash-page-body {{
    font-size: {body_size}px;
    color: {fg};
}}

.flash-page-meta-key {{
    font-size: 10px;
    font-weight: {semibold};
    letter-spacing: 0.4px;
    color: {fg_sec};
}}

.flash-page-meta-val {{
    font-size: 12px;
    font-weight: {medium};
    color: {fg};
}}

.flash-page-meta-val.positive {{
    color: {success_fg};
}}

.flash-page-quote {{
    border-left: {page_quote_w}px solid {stitch_border};
    padding-left: {space_m}px;
    color: {fg_sec};
}}

.flash-page-code {{
    background: {code_bg};
    border: {div_w}px solid {stitch_hairline};
    border-radius: {btn_radius}px;
    padding: {space_s}px {space_m}px;
    font-family: monospace;
    font-size: 13px;
    color: {fg};
}}

.flash-page-table-cell {{
    padding: {space_xs}px {space_s}px;
    border-bottom: {div_w}px solid {divider};
    font-size: {caption_size}px;
    color: {fg};
}}

.flash-page-table-header {{
    font-weight: {semibold};
    color: {fg_sec};
}}

/* Confirmation Dialog & Clean Keyboard Card */
.flash-confirm-card {{
    background: {modal_bg};
    border: {div_w}px solid {overlay_border};
    border-radius: {qr_card_radius}px;
    padding: {space_l}px;
    box-shadow: 0 8px 24px {popover_shadow};
}}

.flash-confirm-title {{
    font-size: 15px;
    font-weight: {semibold};
    color: {fg};
}}

.flash-confirm-body {{
    font-size: {caption_size}px;
    color: {fg_sec};
}}

.flash-clean-kb-backdrop {{
    background: {scrim_bg};
}}

.flash-clean-kb-card {{
    background: {modal_bg};
    border: {div_w}px solid {rim};
    border-radius: {ck_radius}px;
    padding: {ck_pad}px;
    margin: {ck_gap}px;
}}
"#
    )
}
