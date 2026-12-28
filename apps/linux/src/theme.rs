//! Token-driven CSS stylesheet, runtime theme/accent switching, and font selection for Flash Linux.
//! Every literal value cites its exact macOS Swift source and constant or design token.

use std::cell::RefCell;
use std::process::Command;

use gtk4::gdk;
use gtk4::prelude::*;

use crate::settings::css as settings_css;
pub use crate::settings::palette::{
    AccentChoice, ResolvedPalette, StudioGlass, StudioPalette, ThemeChoice,
};
use crate::tokens;

/// `ThemeTypography.swift`: `FlashTypeScale.rowSize` (14.5 pt).
pub const ROW_FONT_SIZE: f64 = 14.5;
/// `ThemeTypography.swift`: `FlashTypeScale.sectionSize` (12.0 pt).
pub const SECTION_FONT_SIZE: f64 = 12.0;

/// `ThemeMetrics.swift`: `PanelChromeMetrics.sheenHeight` (130 pt).
pub const SHEEN_HEIGHT: f64 = 130.0;
/// `ThemeMetrics.swift`: `PanelChromeMetrics.bottomScrimHeight` (68 pt).
pub const BOTTOM_SCRIM_HEIGHT: f64 = 68.0;
/// `ThemeMetrics.swift`: `PanelChromeMetrics.listBottomInset` (52 pt).
pub const LIST_BOTTOM_INSET: f64 = 52.0;
/// `ThemeMetrics.swift`: `PanelChromeMetrics.capsulePadH` (`FlashTokens.Space.xs` = 4 pt).
pub const CAPSULE_PAD_H: f64 = tokens::space::XS;
/// `ThemeMetrics.swift`: `PanelChromeMetrics.capsulePadV` (5 pt).
pub const CAPSULE_PAD_V: f64 = 5.0;
/// `ThemeMetrics.swift`: `PanelChromeMetrics.capsuleInsetRight` (8 pt).
pub const CAPSULE_INSET_RIGHT: f64 = 8.0;
/// `ThemeMetrics.swift`: `PanelChromeMetrics.capsuleInsetBottom` (8 pt).
pub const CAPSULE_INSET_BOTTOM: f64 = 8.0;
/// `ThemeMetrics.swift`: `PanelChromeMetrics.capsuleHeight` (`footerButtonHeight + capsulePadV * 2` = 36 pt).
pub const CAPSULE_HEIGHT: f64 = tokens::launcher::FOOTER_BUTTON_HEIGHT + CAPSULE_PAD_V * 2.0;
/// `ThemeMetrics.swift`: `PanelChromeMetrics.capsuleCornerRadius` (`capsuleHeight / 2` = 18 pt).
pub const CAPSULE_RADIUS: f64 = CAPSULE_HEIGHT / 2.0;
/// `ThemeMetrics.swift`: `PanelChromeMetrics.capsuleShadowRadius` (10 pt).
pub const CAPSULE_SHADOW_RADIUS: f64 = 10.0;
/// `ThemeMetrics.swift`: `PanelChromeMetrics.capsuleShadowOffsetY` (`-2` in AppKit bottom-up = `+2` in CSS top-down).
pub const CAPSULE_SHADOW_OFFSET_Y: f64 = 2.0;
/// `ThemeMetrics.swift`: `PanelChromeMetrics.capsuleShadowOpacity`, 0.35.
pub const CAPSULE_SHADOW_OPACITY: f64 = 0.35;
/// `ThemeMetrics.swift`: `PanelChromeMetrics.rowTextGap` (12 pt).
pub const ROW_TEXT_GAP: f64 = 12.0;
/// `ThemeMetrics.swift`: `PanelChromeMetrics.rowSubtitleGap` (12 pt).
pub const ROW_SUBTITLE_GAP: f64 = 12.0;
/// `ResultsTable.swift`: `RowLayout.keycapWidth` (`FlashTokens.Launcher.rowKeycapWidth` = 26 pt).
pub const ROW_KEYCAP_WIDTH: f64 = tokens::launcher::ROW_KEYCAP_WIDTH;
/// `LauncherPanel.swift`: `FooterButton` corner radius (`footerButtonHeight / 2` = 13 pt).
pub const FOOTER_BUTTON_RADIUS: f64 = tokens::launcher::FOOTER_BUTTON_HEIGHT / 2.0;
/// `PanelContentView.swift`: `layoutFooter` separator height (`FlashTokens.Space.l` = 16 pt).
pub const FOOTER_SEP_HEIGHT: f64 = tokens::space::L;
/// `ResultsTable.swift`: `HintCellView` text start (`contentInset - rowInset + rowIconSize + rowTextGap` = 46 pt).
pub const HINT_TEXT_START: f64 = tokens::launcher::CONTENT_INSET - tokens::launcher::ROW_INSET
    + tokens::launcher::ROW_ICON_SIZE
    + ROW_TEXT_GAP;

/// `LauncherGlass.swift`: smoked dark glass and launcher-only ink alphas.
pub const DARK_FILL_TOP_ALPHA: f64 = 0.72;
pub const DARK_FILL_BOTTOM_ALPHA: f64 = 0.88;
/// Elevated popover fill alpha. macOS uses `LauncherGlass.actionsFillAlpha`, 0.86, over live
/// NSGlassEffectView blur; GTK4 cannot blur transparent sibling widgets without letting the
/// unblurred `"Command"` labels and keycaps bleed through the overlay, so we raise the fill
/// until the text underneath is unreadable.
pub const ACTIONS_FILL_ALPHA: f64 = 0.98;
/// macOS lifts by 0.055 over a glass that glows by itself: over pure black its panel still measures
/// about 31 of 255, while a compositor's blur adds nothing. This lift gives the same floor and the
/// same share of light from behind.
pub const DARK_LIFT_ALPHA: f64 = 0.12;
/// macOS light glass whitens what is behind it by itself; a compositor's blur does not, and grey ink
/// vanishes over a dark wallpaper. Estimated, not measured: it keeps the panel's floor near 200 of 255.
pub const LIGHT_LIFT_ALPHA: f64 = 0.80;
/// Background blur radius. The compositor uses its own strength; GTK only asks for the effect.
pub const GLASS_BLUR: f64 = 30.0;
/// The fill where nothing blurs the desktop: sharp shapes behind the rows would make them unreadable.
pub const UNBLURRED_FILL_ALPHA: f64 = 0.96;
pub const CAPSULE_FILL_ALPHA: f64 = 0.72;
pub const RIM_ALPHA: f64 = 0.12;
pub const CAPSULE_RIM_ALPHA: f64 = 0.12;
pub const MUTED_ALPHA: f64 = 0.45;
pub const SUBTITLE_ALPHA: f64 = 0.40;
pub const MUTED_SELECTED_ALPHA: f64 = 0.60;
pub const MARK_ALPHA: f64 = 0.48;
pub const LIGHT_MARK_ALPHA: f64 = 0.45;
pub const KEYCAP_BORDER_ALPHA: f64 = 0.20;

/// `Theme.swift`: `FlashColor` alpha constants.
pub const LIGHT_BOTTOM_ALPHA_ADD: f64 = 0.14;
pub const LIGHT_BOTTOM_ALPHA_MAX: f64 = 0.95;
pub const LIGHT_CAPSULE_FILL_ALPHA: f64 = 0.30;
pub const DARK_SHEEN_ALPHA: f64 = 0.025;
pub const ROW_SELECTION_ALPHA_DARK: f64 = 0.10;
pub const ROW_SELECTION_ALPHA_LIGHT: f64 = 0.07;
pub const ROW_HOVER_ALPHA_DARK: f64 = 0.05;
pub const ROW_HOVER_ALPHA_LIGHT: f64 = 0.035;
pub const KEYCAP_BG_ALPHA_DARK: f64 = 0.035;
pub const RESTING_KEYCAP_ALPHA: f64 = 0.24;
pub const FLOATING_SHADOW_ALPHA_LIGHT: f64 = 0.14;

/// GTK-only overlay scrollbar aesthetics (no macOS CSS counterpart; AppKit renders native overlay scroller).
const SCROLLBAR_OPACITY: f64 = 0.45;
const SCROLLBAR_SLIDER_WIDTH: f64 = 4.0;

struct ThemeRuntime {
    provider: gtk4::CssProvider,
    ui_font: &'static str,
    display_font: &'static str,
    blurred: bool,
    choice: ThemeChoice,
    accent: AccentChoice,
    system_dark: bool,
    active_studio: Option<StudioPalette>,
    preview_studio: Option<StudioPalette>,
    palette: ResolvedPalette,
}

impl ThemeRuntime {
    fn studio_glass(&self) -> Option<StudioGlass> {
        self.preview_studio
            .as_ref()
            .or(self.active_studio.as_ref())
            .map(|s| StudioGlass {
                opacity: s.glass_opacity,
                tint_alpha: s.glass_tint_alpha,
                clear: s.blur_style == "clear",
            })
    }

    fn reload(&mut self) {
        let base = ResolvedPalette::from_choice(self.choice, self.accent, self.system_dark);
        let effective = match self.preview_studio.as_ref().or(self.active_studio.as_ref()) {
            Some(s) => base.with_studio(s),
            None => base,
        };
        let glass = self.studio_glass();
        self.palette = effective;
        self.provider.load_from_string(&build_full_css(
            &effective,
            self.blurred,
            self.ui_font,
            self.display_font,
            glass,
        ));
    }
}

thread_local! {
    static THEME_RUNTIME: RefCell<Option<ThemeRuntime>> = const { RefCell::new(None) };
}

/// Picks `"SF Pro Text"` / `"SF Pro Display"` when installed, else `"Inter"`.
pub fn detect_ui_fonts() -> (&'static str, &'static str) {
    let out = Command::new("fc-list")
        .args([":", "family"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    let has_sf_text = out.lines().any(|l| {
        l.split(',')
            .any(|f| f.trim().eq_ignore_ascii_case("SF Pro Text"))
    });
    let has_sf_display = out.lines().any(|l| {
        l.split(',')
            .any(|f| f.trim().eq_ignore_ascii_case("SF Pro Display"))
    });
    if has_sf_text && has_sf_display {
        ("SF Pro Text", "SF Pro Display")
    } else if has_sf_text {
        ("SF Pro Text", "SF Pro Text")
    } else {
        ("Inter", "Inter")
    }
}

pub fn rgba(rgb: u32, alpha: f64) -> String {
    let r = (rgb >> 16) & 0xFF;
    let g = (rgb >> 8) & 0xFF;
    let b = rgb & 0xFF;
    format!("rgba({r}, {g}, {b}, {alpha:.3})")
}

/// Whether this desktop blurs what is behind the panel: GTK passes `backdrop-filter` on to the
/// compositor since 4.24, and the compositor has to offer the protocol for it.
pub fn has_background_blur(display: &gdk::Display) -> bool {
    (gtk4::major_version(), gtk4::minor_version()) >= (4, 24)
        && display
            .downcast_ref::<gdk4_wayland::WaylandDisplay>()
            .is_some_and(|d| d.query_registry("ext_background_effect_manager_v1"))
}

/// Loads the stylesheet once per display using `dark` as initial fallback polarity.
pub fn install(display: &gdk::Display, dark: bool, blurred: bool) {
    let choice = if dark {
        ThemeChoice::Default
    } else {
        ThemeChoice::Light
    };
    install_choice(display, choice, AccentChoice::Default, dark, blurred);
}

/// Installs the single application `CssProvider` with an explicit theme and accent.
pub fn install_choice(
    display: &gdk::Display,
    choice: ThemeChoice,
    accent: AccentChoice,
    system_dark: bool,
    blurred: bool,
) {
    let palette = ResolvedPalette::from_choice(choice, accent, system_dark);
    THEME_RUNTIME.with(|slot| {
        if let Some(rt) = slot.borrow_mut().as_mut() {
            rt.blurred = blurred;
            rt.choice = choice;
            rt.accent = accent;
            rt.system_dark = system_dark;
            rt.reload();
            return;
        }
        let (ui_font, display_font) = detect_ui_fonts();
        let provider = gtk4::CssProvider::new();
        provider.load_from_string(&build_full_css(
            &palette,
            blurred,
            ui_font,
            display_font,
            None,
        ));
        gtk4::style_context_add_provider_for_display(
            display,
            &provider,
            gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
        *slot.borrow_mut() = Some(ThemeRuntime {
            provider,
            ui_font,
            display_font,
            blurred,
            choice,
            accent,
            system_dark,
            active_studio: None,
            preview_studio: None,
            palette,
        });
    });
}

/// Re-applies theme and accent immediately across every open Flash window.
pub fn apply(choice: ThemeChoice, accent: AccentChoice, system_dark: bool) -> ResolvedPalette {
    let mut out = ResolvedPalette::from_choice(choice, accent, system_dark);
    THEME_RUNTIME.with(|slot| {
        if let Some(rt) = slot.borrow_mut().as_mut() {
            if rt.choice == choice && rt.accent == accent && rt.system_dark == system_dark {
                out = rt.palette;
                return;
            }
            rt.choice = choice;
            rt.accent = accent;
            rt.system_dark = system_dark;
            rt.reload();
            out = rt.palette;
        }
    });
    out
}

/// Applies the persisted active custom `.flashtheme` (`None` restores the built-in theme).
pub fn apply_studio_active(studio: Option<StudioPalette>) -> ResolvedPalette {
    let mut out = current_palette();
    THEME_RUNTIME.with(|slot| {
        if let Some(rt) = slot.borrow_mut().as_mut() {
            if rt.active_studio == studio {
                out = rt.palette;
                return;
            }
            rt.active_studio = studio;
            rt.reload();
            out = rt.palette;
        }
    });
    out
}

/// Applies a transient live-preview `.flashtheme` override across every open window.
pub fn set_studio_preview(studio: Option<StudioPalette>) -> ResolvedPalette {
    let mut out = current_palette();
    THEME_RUNTIME.with(|slot| {
        if let Some(rt) = slot.borrow_mut().as_mut() {
            if rt.preview_studio == studio {
                out = rt.palette;
                return;
            }
            rt.preview_studio = studio;
            rt.reload();
            out = rt.palette;
        }
    });
    out
}

/// Clears any transient Theme Studio live preview and reverts to the active theme.
pub fn clear_studio_preview() -> ResolvedPalette {
    set_studio_preview(None)
}

pub fn current_palette() -> ResolvedPalette {
    THEME_RUNTIME.with(|slot| {
        slot.borrow().as_ref().map_or_else(
            || ResolvedPalette::from_choice(ThemeChoice::Default, AccentChoice::Default, true),
            |rt| rt.palette,
        )
    })
}

pub fn current_choice() -> (ThemeChoice, AccentChoice, bool) {
    THEME_RUNTIME.with(|slot| {
        slot.borrow()
            .as_ref()
            .map_or((ThemeChoice::Default, AccentChoice::Default, true), |rt| {
                (rt.choice, rt.accent, rt.system_dark)
            })
    })
}

fn build_full_css(
    palette: &ResolvedPalette,
    blurred: bool,
    ui_font: &str,
    display_font: &str,
    glass: Option<StudioGlass>,
) -> String {
    let mut css = build_css_with_palette(palette, blurred, ui_font, display_font, glass);
    css.push_str(&crate::theme_overlays::build_overlay_css(palette, blurred));
    css.push_str(&crate::feature_css::build_css(palette));
    css.push_str(&settings_css::build_settings_css(palette, blurred, ui_font));
    css.push_str(&crate::notes::css::build_notes_css(
        palette, blurred, ui_font,
    ));
    css.push_str(&crate::calendar::css::build_calendar_css(
        palette, blurred, ui_font,
    ));
    css.push_str(&crate::floating::css::build_floating_css(
        palette, blurred, ui_font,
    ));
    css.push_str(&crate::tools::build_tools_css(palette, blurred, ui_font));
    css.push_str(&crate::dictation::build_dictation_css(palette, blurred));
    css
}

/// Builds the full GTK4 CSS driven exclusively by generated tokens and macOS Swift values.
#[allow(dead_code)]
pub fn build_css(dark: bool, blurred: bool, ui_font: &str, display_font: &str) -> String {
    let choice = if dark {
        ThemeChoice::Default
    } else {
        ThemeChoice::Light
    };
    let palette = ResolvedPalette::from_choice(choice, AccentChoice::Default, dark);
    build_css_with_palette(&palette, blurred, ui_font, display_font, None)
}

pub fn build_css_with_palette(
    p: &ResolvedPalette,
    blurred: bool,
    ui_font: &str,
    display_font: &str,
    glass: Option<StudioGlass>,
) -> String {
    let dark = p.dark;
    let shadow = p.shadow;
    let highlight = p.highlight;
    let bg_window = p.bg_window;
    let bg_card = p.bg_card;
    let text_primary = p.text_primary;
    let text_secondary = p.text_secondary;
    let text_tertiary = p.text_tertiary;
    let accent_fill = p.accent_fill;
    let sheen = p.sheen;
    let divider = rgba(p.stroke_divider, 1.0);
    let stroke_overlay = p.stroke_overlay;
    let fill_keycap_light = p.fill_keycap;

    let fill_alpha = |default_glass: f64| {
        if blurred {
            glass.map_or(default_glass, |g| g.opacity.clamp(0.20, 0.95))
        } else {
            UNBLURRED_FILL_ALPHA
        }
    };
    let effective_blur = glass.map_or(GLASS_BLUR, |g| {
        if g.clear {
            GLASS_BLUR * 0.5
        } else {
            GLASS_BLUR
        }
    });
    let backdrop_filter = if blurred {
        format!("backdrop-filter: blur({effective_blur}px);")
    } else {
        String::new()
    };

    // `LauncherGlass.panelFillTop` / `panelFillBottom` / `panelRim` / `lift` and `FlashColor.panelSheenColors`.
    let (panel_top, panel_bot, rim, sheen_peak) = if dark {
        let base = if glass.is_none() && p.theme == ThemeChoice::Default {
            shadow
        } else {
            bg_window
        };
        let bot_a = glass.map_or(fill_alpha(DARK_FILL_BOTTOM_ALPHA), |g| {
            fill_alpha((g.opacity + g.tint_alpha * 0.5).min(0.95))
        });
        (
            rgba(base, fill_alpha(DARK_FILL_TOP_ALPHA)),
            rgba(base, bot_a),
            rgba(highlight, RIM_ALPHA),
            rgba(sheen, DARK_SHEEN_ALPHA),
        )
    } else {
        let bot_a = glass.map_or(
            fill_alpha(
                (tokens::launcher::TINT_OPACITY + LIGHT_BOTTOM_ALPHA_ADD)
                    .min(LIGHT_BOTTOM_ALPHA_MAX),
            ),
            |g| fill_alpha((g.opacity + g.tint_alpha * 0.5).min(LIGHT_BOTTOM_ALPHA_MAX)),
        );
        (
            rgba(bg_window, fill_alpha(tokens::launcher::TINT_OPACITY)),
            rgba(bg_window, bot_a),
            rgba(stroke_overlay, 1.0),
            "transparent".to_owned(),
        )
    };
    let lift = if let Some(g) = glass {
        rgba(p.accent_fill, g.tint_alpha.clamp(0.0, 0.40) * 0.35)
    } else if dark {
        rgba(highlight, DARK_LIFT_ALPHA)
    } else if blurred {
        rgba(highlight, LIGHT_LIFT_ALPHA)
    } else {
        "transparent".to_owned()
    };

    // `LauncherGlass.swift` launcher ink + `Theme.swift` `rowSelectionFill` / `rowHoverFill`.
    let (row_sel, row_hover, muted, subtitle, muted_sel, placeholder, hint, resting_key_fg) =
        if dark {
            (
                rgba(highlight, ROW_SELECTION_ALPHA_DARK),
                rgba(highlight, ROW_HOVER_ALPHA_DARK),
                rgba(highlight, MUTED_ALPHA),
                rgba(highlight, SUBTITLE_ALPHA),
                rgba(highlight, MUTED_SELECTED_ALPHA),
                rgba(highlight, SUBTITLE_ALPHA),
                rgba(highlight, MUTED_ALPHA),
                rgba(highlight, RESTING_KEYCAP_ALPHA),
            )
        } else {
            (
                rgba(shadow, ROW_SELECTION_ALPHA_LIGHT),
                rgba(shadow, ROW_HOVER_ALPHA_LIGHT),
                rgba(text_secondary, 1.0),
                rgba(text_secondary, 1.0),
                rgba(p.text_on_selection_secondary, 1.0),
                rgba(text_tertiary, 1.0),
                rgba(text_tertiary, 1.0),
                rgba(text_tertiary, 1.0),
            )
        };

    // `Theme.swift` `keycapBackground` / `keycapBorder` + `LauncherPanel.swift` `KeycapView` label color.
    let (keycap_bg, keycap_border, keycap_fg) = if dark {
        (
            rgba(highlight, KEYCAP_BG_ALPHA_DARK),
            rgba(highlight, KEYCAP_BORDER_ALPHA),
            rgba(text_secondary, 1.0),
        )
    } else {
        (
            rgba(fill_keycap_light, 1.0),
            divider.clone(),
            rgba(text_secondary, 1.0),
        )
    };

    // `LauncherGlass.capsuleFill` (dark: `black` at 0.72; light: `bgCard` at 0.30) and `FlashColor.capsuleBorder` (white 0.12).
    // `Theme.swift` `floatingShadowColor`, 0.45 dark and 0.14 light, times `PanelChromeMetrics.capsuleShadowOpacity`, 0.35.
    let (capsule_bg, capsule_border, capsule_shadow) = if dark {
        (
            rgba(shadow, CAPSULE_FILL_ALPHA),
            rgba(highlight, CAPSULE_RIM_ALPHA),
            rgba(shadow, CAPSULE_SHADOW_OPACITY),
        )
    } else {
        (
            rgba(bg_card, LIGHT_CAPSULE_FILL_ALPHA),
            rgba(highlight, CAPSULE_RIM_ALPHA),
            rgba(shadow, FLOATING_SHADOW_ALPHA_LIGHT * CAPSULE_SHADOW_OPACITY),
        )
    };

    let panel_radius = tokens::radius::WINDOW;
    let row_radius = tokens::radius::ROW;
    let keycap_radius = tokens::radius::KEYCAP;
    let keycap_h = tokens::launcher::KEYCAP_HEIGHT;
    let keycap_min_w = tokens::launcher::KEYCAP_MIN_WIDTH;
    let keycap_pad_h = tokens::space::XS;
    let row_h = tokens::launcher::ROW_HEIGHT;
    let row_inset = tokens::launcher::ROW_INSET;
    let content_inset = tokens::launcher::CONTENT_INSET;
    let row_lead = content_inset - row_inset;
    let list_top_pad = tokens::launcher::LIST_TOP_PADDING;
    let search_h = tokens::launcher::SEARCH_HEIGHT;
    let search_field_h = tokens::launcher::SEARCH_FIELD_HEIGHT;
    let header_h = tokens::launcher::SECTION_HEADER_HEIGHT;
    let section_gap = tokens::launcher::SECTION_GAP;
    let divider_w = tokens::launcher::DIVIDER_WIDTH;
    let search_size = tokens::font::size::SEARCH;
    let footer_size = tokens::font::size::FOOTER;
    let keycap_size = tokens::font::size::KEYCAP;
    let body_size = tokens::font::size::BODY;
    let regular = tokens::font::weight::REGULAR;
    let medium = tokens::font::weight::MEDIUM;
    let space_xs = tokens::space::XS;
    let space_s = tokens::space::S;
    let space_m = tokens::space::M;
    let footer_btn_h = tokens::launcher::FOOTER_BUTTON_HEIGHT;
    let status_fg = rgba(text_secondary, 1.0);
    let primary_fg = rgba(text_primary, 1.0);
    let caret_fg = rgba(accent_fill, 1.0);
    let scroll_thumb = rgba(
        highlight,
        if dark {
            RIM_ALPHA
        } else {
            ROW_SELECTION_ALPHA_LIGHT
        },
    );

    format!(
        r#"
window.flash-window,
window.flash-window > widget {{
    background: transparent;
    border: none;
    box-shadow: none;
}}

.flash-panel {{
    background-image:
        linear-gradient(180deg, {sheen_peak} 0%, transparent {SHEEN_HEIGHT}px),
        linear-gradient(180deg, {lift} 0%, {lift} 100%),
        linear-gradient(180deg, {panel_top} 0%, {panel_bot} 100%);
    {backdrop_filter}
    border-radius: {panel_radius}px;
    border: {divider_w}px solid {rim};
    font-family: "{ui_font}", "Inter", sans-serif;
    color: {primary_fg};
    box-shadow: none;
}}

.flash-search-row {{
    min-height: {search_h}px;
    padding-left: {content_inset}px;
    padding-right: {content_inset}px;
}}

.flash-search-entry {{
    background: transparent;
    border: none;
    box-shadow: none;
    outline: none;
    padding: 0;
    margin: 0;
    margin-left: {space_m}px;
    margin-right: {space_m}px;
    font-family: "{display_font}", "{ui_font}", "Inter", sans-serif;
    font-size: {search_size}px;
    font-weight: {regular};
    color: {primary_fg};
    caret-color: {caret_fg};
    min-height: {search_field_h}px;
}}

.flash-search-entry text {{
    background: transparent;
    color: {primary_fg};
    caret-color: {caret_fg};
}}

.flash-search-entry text placeholder {{
    color: {placeholder};
}}

.flash-search-entry text selection {{
    background: {row_sel};
    color: {primary_fg};
}}

.flash-search-hint {{
    font-size: {footer_size}px;
    font-weight: {regular};
    color: {hint};
}}

.flash-list-scroll {{
    background: transparent;
    border: none;
}}

.flash-list-scroll > scrollbar {{
    background: transparent;
    border: none;
    opacity: {SCROLLBAR_OPACITY};
}}

.flash-list-scroll > scrollbar slider {{
    min-width: {SCROLLBAR_SLIDER_WIDTH}px;
    border-radius: {SCROLLBAR_SLIDER_WIDTH}px;
    background: {scroll_thumb};
}}

.flash-list-box {{
    background: transparent;
    padding-top: {list_top_pad}px;
    padding-bottom: {LIST_BOTTOM_INSET}px;
    padding-left: {row_inset}px;
    padding-right: {row_inset}px;
}}

.flash-section-header {{
    min-height: {header_h}px;
    padding-left: {row_lead}px;
    padding-right: {row_lead}px;
    font-size: {SECTION_FONT_SIZE}px;
    font-weight: {medium};
    color: {muted};
}}

.flash-section-header.spaced {{
    padding-top: {section_gap}px;
}}

.flash-hint-row {{
    min-height: {row_h}px;
    padding-left: {HINT_TEXT_START}px;
    padding-right: {row_lead}px;
    font-size: {body_size}px;
    font-weight: {regular};
    color: {placeholder};
}}

.flash-row {{
    min-height: {row_h}px;
    padding-left: {row_lead}px;
    padding-right: {row_lead}px;
    border-radius: {row_radius}px;
    background: transparent;
    transition: none;
}}

.flash-row.hovered {{
    background: {row_hover};
}}

.flash-row.selected {{
    background: {row_sel};
}}

.flash-row-title {{
    font-size: {ROW_FONT_SIZE}px;
    font-weight: {regular};
    color: {primary_fg};
    margin-left: {ROW_TEXT_GAP}px;
}}

.flash-row-subtitle {{
    font-size: {ROW_FONT_SIZE}px;
    font-weight: {regular};
    color: {subtitle};
    margin-left: {ROW_SUBTITLE_GAP}px;
}}

.flash-row.selected .flash-row-subtitle,
.flash-row.hovered .flash-row-subtitle {{
    color: {muted_sel};
}}

.flash-row-kind {{
    font-size: {ROW_FONT_SIZE}px;
    font-weight: {regular};
    color: {muted};
    margin-left: {space_m}px;
}}

.flash-row.selected .flash-row-kind,
.flash-row.hovered .flash-row-kind {{
    color: {muted_sel};
}}

.flash-keycap-slot {{
    min-width: {ROW_KEYCAP_WIDTH}px;
    margin-left: {space_s}px;
}}

.flash-keycap {{
    min-height: {keycap_h}px;
    min-width: {keycap_min_w}px;
    padding-left: {keycap_pad_h}px;
    padding-right: {keycap_pad_h}px;
    border-radius: {keycap_radius}px;
    background: {keycap_bg};
    border: {divider_w}px solid {keycap_border};
    font-size: {keycap_size}px;
    font-weight: {medium};
    color: {keycap_fg};
}}

.flash-keycap.ghost {{
    background: transparent;
    border-color: transparent;
    color: {resting_key_fg};
}}

.flash-footer-zone {{
    padding-right: {CAPSULE_INSET_RIGHT}px;
    padding-bottom: {CAPSULE_INSET_BOTTOM}px;
    padding-left: {content_inset}px;
}}

.flash-footer-capsule {{
    min-height: {CAPSULE_HEIGHT}px;
    padding-left: {CAPSULE_PAD_H}px;
    padding-right: {CAPSULE_PAD_H}px;
    border-radius: {CAPSULE_RADIUS}px;
    background: {capsule_bg};
    border: {divider_w}px solid {capsule_border};
    box-shadow: 0 {CAPSULE_SHADOW_OFFSET_Y}px {CAPSULE_SHADOW_RADIUS}px {capsule_shadow};
}}

.flash-footer-btn {{
    min-height: {footer_btn_h}px;
    padding-left: {space_s}px;
    padding-right: {space_s}px;
    border-radius: {FOOTER_BUTTON_RADIUS}px;
    background: transparent;
    border: none;
    box-shadow: none;
}}

.flash-footer-btn:hover {{
    background: {row_hover};
}}

.flash-footer-action-label {{
    font-size: {footer_size}px;
    font-weight: {medium};
    color: {primary_fg};
    margin-right: {space_s}px;
}}

.flash-footer-actions-label {{
    font-size: {footer_size}px;
    font-weight: {regular};
    color: {status_fg};
    margin-right: {space_s}px;
}}

.flash-footer-alt-label {{
    font-size: {footer_size}px;
    font-weight: {regular};
    color: {status_fg};
    margin-left: {space_m}px;
    margin-right: {space_m}px;
}}

.flash-footer-sep {{
    min-width: {divider_w}px;
    min-height: {FOOTER_SEP_HEIGHT}px;
    background: {divider};
    margin-left: {space_xs}px;
    margin-right: {space_xs}px;
}}

.flash-status-message {{
    font-size: {body_size}px;
    color: {status_fg};
}}

.flash-footer-status {{
    font-size: {footer_size}px;
    color: {status_fg};
}}

"#
    )
}
