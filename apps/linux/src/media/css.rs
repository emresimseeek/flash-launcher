//! CSS for Now Playing Media Controller (`SurfaceCraftMetrics` in `SurfaceCraftMetrics.swift`).

use crate::settings::palette::ResolvedPalette;
use crate::theme::rgba;
use crate::tokens;

pub fn build_css(p: &ResolvedPalette) -> String {
    let divider_w = tokens::launcher::DIVIDER_WIDTH;
    let primary = rgba(p.text_primary, 1.0);
    let secondary = rgba(p.text_secondary, 1.0);
    let tertiary = rgba(p.text_tertiary, 1.0);
    let card_bg = rgba(p.bg_card, if p.dark { 0.85 } else { 0.94 });
    let border = if p.dark {
        rgba(p.highlight, 0.085)
    } else {
        rgba(p.stroke_divider, 1.0)
    };
    let accent = rgba(p.accent_fill, 1.0);
    let on_accent = rgba(p.accent_on_fill, 1.0);
    let control = rgba(p.fill_control, 1.0);
    let control_hover = rgba(p.fill_control_pressed, 1.0);
    let ok = rgba(p.status_success, 1.0);
    // SurfaceCraftMetrics.mediaBackdropAlphaDark / Light
    let backdrop_alpha = if p.dark { "0.34" } else { "0.22" };
    let scrim_start = rgba(p.bg_window, if p.dark { 0.62 } else { 0.72 });
    let scrim_end = rgba(p.bg_window, if p.dark { 0.84 } else { 0.88 });

    // SurfaceCraftMetrics: mediaPadH 22, mediaPadV 18, mediaArtworkRadius 14,
    // mediaPlayButtonSize 46 (radius 23), mediaStepButtonSize 36 (radius 18),
    // mediaPillHeight 26, mediaPillPadH 11, mediaPillRadius 7
    format!(
        r#"
.flash-media-root {{
    padding: 18px 22px 18px 22px;
}}

.flash-media-dot {{
    border-radius: 4px;
    background: {tertiary};
}}

.flash-media-dot.playing {{
    background: {ok};
}}

.flash-media-eyebrow {{
    font-size: 10.5px;
    font-weight: 600;
    letter-spacing: 0.6px;
    color: {tertiary};
}}

.flash-media-pill {{
    min-height: 26px;
    padding: 0 11px;
    border-radius: 7px;
    font-size: 11px;
    font-weight: 500;
    background: {control};
    background-image: none;
    border: {divider_w}px solid {border};
    color: {secondary};
    box-shadow: none;
}}

.flash-media-pill.active {{
    background: {accent};
    color: {on_accent};
    border-color: transparent;
}}

.flash-media-artwork {{
    background: {card_bg};
    border: {divider_w}px solid {border};
    border-radius: 14px;
}}

.flash-media-art-placeholder {{
    font-size: 44px;
    color: {tertiary};
}}

.flash-media-title {{
    font-size: 18px;
    font-weight: 600;
    color: {primary};
}}

.flash-media-subtitle {{
    font-size: 13px;
    color: {secondary};
}}

.flash-media-time {{
    font-size: 11px;
    color: {tertiary};
    font-variant-numeric: tabular-nums;
}}

.flash-media-scrubber trough {{
    min-height: 4px;
    border-radius: 2px;
    background: {control};
    border: none;
}}

.flash-media-scrubber highlight {{
    border-radius: 2px;
    background: {accent};
}}

.flash-media-scrubber slider {{
    min-width: 12px;
    min-height: 12px;
    border-radius: 6px;
    background: {primary};
    border: none;
    box-shadow: none;
}}

.flash-media-step-btn {{
    border-radius: 18px;
    background: {control};
    background-image: none;
    border: {divider_w}px solid {border};
    color: {primary};
    font-size: 13.5px;
    box-shadow: none;
}}

.flash-media-step-btn:hover {{
    background: {control_hover};
}}

.flash-media-play-btn {{
    border-radius: 23px;
    background: {accent};
    background-image: none;
    border: none;
    color: {on_accent};
    font-size: 17px;
    box-shadow: none;
}}

.flash-media-play-btn:hover {{
    opacity: 0.92;
}}

.flash-media-backdrop {{
    opacity: {backdrop_alpha};
}}

.flash-media-scrim {{
    background: linear-gradient(135deg, {scrim_start}, {scrim_end});
}}

.flash-media-divider {{
    background: {border};
    min-width: {divider_w}px;
}}

.flash-media-lyrics-badge {{
    font-size: 9.5px;
    font-weight: 600;
    letter-spacing: 0.5px;
    padding: 2px 6px;
    border-radius: 5px;
    background: {control};
    color: {tertiary};
}}

.flash-media-lyric-line {{
    background: transparent;
    background-image: none;
    border: none;
    box-shadow: none;
    padding: 2px 0;
    font-size: 13px;
    font-weight: 400;
    color: {tertiary};
}}

.flash-media-lyric-line.active {{
    font-size: 14.5px;
    font-weight: 600;
    color: {primary};
}}

.flash-media-lyrics-plain {{
    font-size: 12.5px;
    color: {secondary};
}}
"#
    )
}
