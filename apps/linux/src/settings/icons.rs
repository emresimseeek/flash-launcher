//! Cairo-drawn sidebar badges, avatar orb, theme swatches, and small chrome glyphs for Settings.

use std::f64::consts::PI;

use gtk4::cairo::{
    Context, Format, ImageSurface, LineCap, LineJoin, LinearGradient, RadialGradient,
};
use gtk4::gdk;

use crate::icons::{self, circle_path, rounded_path, set_rgba, surface_to_texture, tile, vgrad};

/// `SettingsChrome.swift`: `SettingsSidebarMetrics.iconRadius` (5 pt) on 20x20.
const MONO_TILE_RADIUS: f64 = 25.0; // 5 / 20 * 100

/// Draws the warm coral/amber/violet account orb (`FlashStyle.settingsAvatarGradient`).
pub fn avatar_orb_texture(logical_px: i32) -> Option<gdk::Texture> {
    let side = (logical_px * 2).max(32);
    let mut surface = ImageSurface::create(Format::ARgb32, side, side).ok()?;
    {
        let cr = Context::new(&surface).ok()?;
        let s = side as f64;
        let r = s / 2.0 - 0.5;
        circle_path(&cr, s / 2.0, s / 2.0, r);
        let grad = LinearGradient::new(0.0, 0.0, s, s);
        let (r0, g0, b0) = icons::rgb_tuple(0xFFB347);
        let (r1, g1, b1) = icons::rgb_tuple(0xF2725B);
        let (r2, g2, b2) = icons::rgb_tuple(0x9D8CFF);
        grad.add_color_stop_rgba(0.0, r0, g0, b0, 1.0);
        grad.add_color_stop_rgba(0.5, r1, g1, b1, 1.0);
        grad.add_color_stop_rgba(1.0, r2, g2, b2, 1.0);
        let _ = cr.set_source(grad);
        let _ = cr.fill_preserve();

        let sheen = RadialGradient::new(s * 0.3, s * 0.25, 0.0, s * 0.3, s * 0.25, s * 0.55);
        sheen.add_color_stop_rgba(0.0, 1.0, 1.0, 1.0, 0.55);
        sheen.add_color_stop_rgba(1.0, 1.0, 1.0, 1.0, 0.0);
        let _ = cr.set_source(sheen);
        let _ = cr.fill_preserve();

        let rim = LinearGradient::new(0.0, 0.0, 0.0, s);
        rim.add_color_stop_rgba(0.0, 1.0, 1.0, 1.0, 0.34);
        rim.add_color_stop_rgba(1.0, 1.0, 1.0, 1.0, 0.06);
        let _ = cr.set_source(rim);
        cr.set_line_width(1.5);
        let _ = cr.stroke();
    }
    surface.flush();
    surface_to_texture(&mut surface, side, side)
}

/// Draws a quiet neutral glass tile for core sidebar pages (`SettingsMonoIcon`).
pub fn mono_sidebar_icon(name: &str, dark: bool, logical_px: i32) -> Option<gdk::Texture> {
    let side = (logical_px * 2).max(24);
    let mut surface = ImageSurface::create(Format::ARgb32, side, side).ok()?;
    {
        let cr = Context::new(&surface).ok()?;
        let scale = side as f64 / 100.0;
        cr.scale(scale, scale);

        rounded_path(&cr, 2.0, 2.0, 96.0, 96.0, MONO_TILE_RADIUS);
        let (top_a, bot_a, rgb) = if dark {
            (0.17, 0.09, 0xFFFFFF)
        } else {
            (0.07, 0.11, 0x000000)
        };
        let _ = cr.set_source(vgrad(rgb, top_a, rgb, bot_a, 2.0, 98.0));
        let _ = cr.fill_preserve();
        let _ = cr.set_source(vgrad(0xFFFFFF, 0.34, 0xFFFFFF, 0.06, 2.0, 98.0));
        cr.set_line_width(4.0);
        let _ = cr.stroke();

        let (glyph_rgb, glyph_a) = if dark {
            (0xFFFFFF, 0.86)
        } else {
            (0x4A4A52, 1.0)
        };
        set_rgba(&cr, glyph_rgb, glyph_a);
        cr.set_line_width(7.0);
        cr.set_line_cap(LineCap::Round);
        cr.set_line_join(LineJoin::Round);

        match name {
            "general" => draw_gear_glyph(&cr),
            "shortcuts" => draw_command_glyph(&cr),
            "advanced" => draw_ellipsis_glyph(&cr),
            "import-export" => draw_import_export_glyph(&cr),
            _ => {}
        }
    }
    surface.flush();
    surface_to_texture(&mut surface, side, side)
}

/// Coral squircle icon for the `Search` sidebar page (`FlashIconTone.coral`).
pub fn search_tile_texture(logical_px: i32) -> Option<gdk::Texture> {
    let side = (logical_px * 2).max(24);
    let mut surface = ImageSurface::create(Format::ARgb32, side, side).ok()?;
    {
        let cr = Context::new(&surface).ok()?;
        let scale = side as f64 / 100.0;
        cr.scale(scale, scale);
        tile(&cr, 0xF0716C, 0xC8444C, 0.32, 0.14);
        set_rgba(&cr, 0xFFFFFF, 1.0);
        cr.set_line_width(8.5);
        cr.set_line_cap(LineCap::Round);
        circle_path(&cr, 44.0, 44.0, 18.0);
        let _ = cr.stroke();
        cr.move_to(57.5, 57.5);
        cr.line_to(72.0, 72.0);
        let _ = cr.stroke();
    }
    surface.flush();
    surface_to_texture(&mut surface, side, side)
}

/// Teal squircle waveform icon for the `Dictation` sidebar page (`FlashIconTone.teal`).
pub fn waveform_tile_texture(logical_px: i32) -> Option<gdk::Texture> {
    let side = (logical_px * 2).max(24);
    let mut surface = ImageSurface::create(Format::ARgb32, side, side).ok()?;
    {
        let cr = Context::new(&surface).ok()?;
        let scale = side as f64 / 100.0;
        cr.scale(scale, scale);
        tile(&cr, 0x4CC9B8, 0x198A7E, 0.32, 0.14);
        set_rgba(&cr, 0xFFFFFF, 1.0);
        cr.set_line_width(7.5);
        cr.set_line_cap(LineCap::Round);
        for [x, h] in [
            [26.0, 18.0],
            [38.0, 38.0],
            [50.0, 52.0],
            [62.0, 32.0],
            [74.0, 18.0],
        ] {
            cr.move_to(x, 50.0 - h / 2.0);
            cr.line_to(x, 50.0 + h / 2.0);
            let _ = cr.stroke();
        }
    }
    surface.flush();
    surface_to_texture(&mut surface, side, side)
}

/// Violet squircle 2x2 grid icon for the `Widgets` sidebar page (`square.grid.2x2`, `FlashIconTone.violet`).
pub fn widgets_tile_texture(logical_px: i32) -> Option<gdk::Texture> {
    let side = (logical_px * 2).max(24);
    let mut surface = ImageSurface::create(Format::ARgb32, side, side).ok()?;
    {
        let cr = Context::new(&surface).ok()?;
        let scale = side as f64 / 100.0;
        cr.scale(scale, scale);
        tile(&cr, 0xA675EC, 0x6D44C2, 0.32, 0.14);
        set_rgba(&cr, 0xFFFFFF, 1.0);
        for [x, y] in [[25.0, 25.0], [54.0, 25.0], [25.0, 54.0], [54.0, 54.0]] {
            rounded_path(&cr, x, y, 21.0, 21.0, 5.0);
            let _ = cr.fill();
        }
    }
    surface.flush();
    surface_to_texture(&mut surface, side, side)
}

/// Violet squircle palette icon for the `Theme Studio` sidebar page (`paintpalette`, `FlashIconTone.violet`).
pub fn theme_studio_tile_texture(logical_px: i32) -> Option<gdk::Texture> {
    let side = (logical_px * 2).max(24);
    let mut surface = ImageSurface::create(Format::ARgb32, side, side).ok()?;
    {
        let cr = Context::new(&surface).ok()?;
        let scale = side as f64 / 100.0;
        cr.scale(scale, scale);
        tile(&cr, 0xA675EC, 0x6D44C2, 0.32, 0.14);
        set_rgba(&cr, 0xFFFFFF, 0.96);
        circle_path(&cr, 50.0, 50.0, 26.0);
        let _ = cr.fill();
        // Cut out thumb hole and paint dots using the tile's dark violet tint.
        set_rgba(&cr, 0x7B50CC, 1.0);
        circle_path(&cr, 61.0, 61.0, 7.0);
        let _ = cr.fill();
        for [x, y] in [[40.0, 38.0], [55.0, 35.0], [64.0, 46.0], [37.0, 54.0]] {
            circle_path(&cr, x, y, 4.8);
            let _ = cr.fill();
        }
    }
    surface.flush();
    surface_to_texture(&mut surface, side, side)
}

/// Teal squircle puzzle-piece icon for the `Integrations` sidebar page (`puzzlepiece.extension`, `FlashIconTone.teal`).
pub fn integrations_tile_texture(logical_px: i32) -> Option<gdk::Texture> {
    let side = (logical_px * 2).max(24);
    let mut surface = ImageSurface::create(Format::ARgb32, side, side).ok()?;
    {
        let cr = Context::new(&surface).ok()?;
        let scale = side as f64 / 100.0;
        cr.scale(scale, scale);
        tile(&cr, 0x4CC9B8, 0x198A7E, 0.32, 0.14);
        set_rgba(&cr, 0xFFFFFF, 1.0);
        rounded_path(&cr, 27.0, 34.0, 40.0, 40.0, 7.0);
        let _ = cr.fill();
        circle_path(&cr, 47.0, 30.0, 8.5);
        let _ = cr.fill();
        circle_path(&cr, 71.0, 54.0, 8.5);
        let _ = cr.fill();
        set_rgba(&cr, 0x269F91, 1.0);
        circle_path(&cr, 47.0, 69.0, 7.5);
        let _ = cr.fill();
    }
    surface.flush();
    surface_to_texture(&mut surface, side, side)
}

/// Azure squircle connected-apps icon for the `App Actions` sidebar page (`app.connected.to.app.below.fill`, `FlashIconTone.azure`).
pub fn app_actions_tile_texture(logical_px: i32) -> Option<gdk::Texture> {
    let side = (logical_px * 2).max(24);
    let mut surface = ImageSurface::create(Format::ARgb32, side, side).ok()?;
    {
        let cr = Context::new(&surface).ok()?;
        let scale = side as f64 / 100.0;
        cr.scale(scale, scale);
        tile(&cr, 0x5F9DEE, 0x3067C4, 0.32, 0.14);
        set_rgba(&cr, 0xFFFFFF, 1.0);
        rounded_path(&cr, 24.0, 26.0, 24.0, 24.0, 6.0);
        let _ = cr.fill();
        rounded_path(&cr, 52.0, 52.0, 24.0, 24.0, 6.0);
        let _ = cr.fill();
        cr.set_line_width(6.5);
        cr.set_line_cap(LineCap::Round);
        cr.set_line_join(LineJoin::Round);
        cr.move_to(36.0, 56.0);
        cr.line_to(36.0, 64.0);
        cr.line_to(46.0, 64.0);
        let _ = cr.stroke();
        cr.move_to(54.0, 36.0);
        cr.line_to(64.0, 36.0);
        cr.line_to(64.0, 46.0);
        let _ = cr.stroke();
    }
    surface.flush();
    surface_to_texture(&mut surface, side, side)
}

/// Amber squircle icon for the `Fallbacks` sidebar page (`FlashIconTone.amber`).
pub fn fallbacks_tile_texture(logical_px: i32) -> Option<gdk::Texture> {
    let side = (logical_px * 2).max(24);
    let mut surface = ImageSurface::create(Format::ARgb32, side, side).ok()?;
    {
        let cr = Context::new(&surface).ok()?;
        let scale = side as f64 / 100.0;
        cr.scale(scale, scale);
        tile(&cr, 0xF2AE52, 0xCB7230, 0.32, 0.14);
        set_rgba(&cr, 0xFFFFFF, 1.0);
        cr.set_line_width(8.5);
        cr.set_line_cap(LineCap::Round);
        cr.set_line_join(LineJoin::Round);
        cr.move_to(29.0, 31.0);
        cr.line_to(29.0, 56.0);
        cr.line_to(69.0, 56.0);
        let _ = cr.stroke();
        cr.move_to(57.0, 43.0);
        cr.line_to(71.0, 56.0);
        cr.line_to(57.0, 69.0);
        let _ = cr.stroke();
    }
    surface.flush();
    surface_to_texture(&mut surface, side, side)
}

/// Draws a theme preview swatch disc (`SettingsSidebarMetrics.themeSwatch = 14`, inner = 6).
pub fn theme_swatch_texture(
    bg_rgb: u32,
    accent_rgb: u32,
    stroke_rgb: u32,
    logical_px: i32,
) -> Option<gdk::Texture> {
    let side = (logical_px * 2).max(20);
    let mut surface = ImageSurface::create(Format::ARgb32, side, side).ok()?;
    {
        let cr = Context::new(&surface).ok()?;
        let s = side as f64;
        let cx = s / 2.0;
        let cy = s / 2.0;
        circle_path(&cr, cx, cy, s * 0.44);
        set_rgba(&cr, bg_rgb, 1.0);
        let _ = cr.fill_preserve();
        set_rgba(&cr, stroke_rgb, 0.85);
        cr.set_line_width(1.5);
        let _ = cr.stroke();

        circle_path(&cr, cx, cy, s * (6.0 / 14.0) * 0.5);
        set_rgba(&cr, accent_rgb, 1.0);
        let _ = cr.fill();
    }
    surface.flush();
    surface_to_texture(&mut surface, side, side)
}

/// Renders Flash's app icon (`design/icon/svg/flash-kor*.svg`) for `"Open Flash"` on Shortcuts.
pub fn brand_icon_texture(dark: bool, logical_px: i32) -> Option<gdk::Texture> {
    let raw = if dark {
        include_str!("../../../../design/icon/svg/flash-kor.svg")
    } else {
        include_str!("../../../../design/icon/svg/flash-kor-light.svg")
    };
    let px = (logical_px * 2).max(24);
    let out = raw.replace(
        "width=\"1024\" height=\"1024\"",
        &format!("width=\"{px}\" height=\"{px}\""),
    );
    gdk::Texture::from_bytes(&gtk4::glib::Bytes::from(out.as_bytes())).ok()
}

/// Renders a monochrome symbol matching `CommandSymbols.byIconKey` for a Shortcuts row.
pub fn command_symbol_texture(
    item_key: &str,
    color_rgb: u32,
    logical_px: i32,
) -> Option<gdk::Texture> {
    let key = item_key.strip_prefix("commands:").unwrap_or(item_key);
    let side = (logical_px * 2).max(16);
    let mut surface = ImageSurface::create(Format::ARgb32, side, side).ok()?;
    {
        let cr = Context::new(&surface).ok()?;
        let scale = side as f64 / 100.0;
        cr.scale(scale, scale);
        set_rgba(&cr, color_rgb, 0.92);
        cr.set_line_width(8.0);
        cr.set_line_cap(LineCap::Round);
        cr.set_line_join(LineJoin::Round);

        if key == "system.lock" {
            rounded_path(&cr, 24.0, 44.0, 52.0, 38.0, 8.0);
            let _ = cr.stroke();
            cr.new_path();
            cr.arc(50.0, 42.0, 16.0, PI, 2.0 * PI);
            let _ = cr.stroke();
        } else if key == "system.sleep" {
            cr.new_path();
            cr.arc(56.0, 50.0, 28.0, PI * 0.65, PI * 1.85);
            cr.arc(40.0, 44.0, 22.0, PI * 1.8, PI * 0.72);
            cr.close_path();
            let _ = cr.stroke();
        } else if key == "system.empty_trash" {
            cr.move_to(24.0, 30.0);
            cr.line_to(76.0, 30.0);
            let _ = cr.stroke();
            cr.move_to(40.0, 20.0);
            cr.line_to(60.0, 20.0);
            let _ = cr.stroke();
            rounded_path(&cr, 30.0, 30.0, 40.0, 50.0, 6.0);
            let _ = cr.stroke();
            cr.move_to(44.0, 44.0);
            cr.line_to(44.0, 66.0);
            cr.move_to(56.0, 44.0);
            cr.line_to(56.0, 66.0);
            let _ = cr.stroke();
        } else if key.starts_with("clipboard.") {
            rounded_path(&cr, 26.0, 26.0, 48.0, 56.0, 7.0);
            let _ = cr.stroke();
            rounded_path(&cr, 38.0, 18.0, 24.0, 14.0, 4.0);
            let _ = cr.stroke();
        } else if key == "system.restart" || key == "flash.reload_apps" {
            cr.new_path();
            cr.arc(50.0, 50.0, 26.0, -PI * 0.35, PI * 1.35);
            let _ = cr.stroke();
            cr.move_to(62.0, 18.0);
            cr.line_to(74.0, 32.0);
            cr.line_to(56.0, 36.0);
            let _ = cr.stroke();
        } else if key == "system.shut_down" {
            cr.move_to(50.0, 18.0);
            cr.line_to(50.0, 46.0);
            let _ = cr.stroke();
            cr.new_path();
            cr.arc(50.0, 54.0, 26.0, -PI * 0.28, PI * 1.28);
            let _ = cr.stroke();
        } else if key == "system.log_out" {
            cr.move_to(46.0, 22.0);
            cr.line_to(24.0, 22.0);
            cr.line_to(24.0, 78.0);
            cr.line_to(46.0, 78.0);
            let _ = cr.stroke();
            cr.move_to(44.0, 50.0);
            cr.line_to(78.0, 50.0);
            cr.move_to(64.0, 36.0);
            cr.line_to(78.0, 50.0);
            cr.line_to(64.0, 64.0);
            let _ = cr.stroke();
        } else if key == "system.screen_saver" || key == "system.sleep_displays" {
            rounded_path(&cr, 18.0, 24.0, 64.0, 42.0, 6.0);
            let _ = cr.stroke();
            cr.move_to(50.0, 66.0);
            cr.line_to(50.0, 78.0);
            cr.move_to(34.0, 78.0);
            cr.line_to(66.0, 78.0);
            let _ = cr.stroke();
        } else if key == "system.eject_all" {
            cr.new_path();
            cr.move_to(50.0, 22.0);
            cr.line_to(76.0, 58.0);
            cr.line_to(24.0, 58.0);
            cr.close_path();
            let _ = cr.stroke();
            cr.move_to(24.0, 74.0);
            cr.line_to(76.0, 74.0);
            let _ = cr.stroke();
        } else if key == "flash.settings" {
            draw_gear_glyph(&cr);
        } else if key == "flash.whats_new" {
            cr.move_to(50.0, 18.0);
            cr.line_to(58.0, 42.0);
            cr.line_to(82.0, 50.0);
            cr.line_to(58.0, 58.0);
            cr.line_to(50.0, 82.0);
            cr.line_to(42.0, 58.0);
            cr.line_to(18.0, 50.0);
            cr.line_to(42.0, 42.0);
            cr.close_path();
            let _ = cr.stroke();
        } else if key == "flash.quit" {
            circle_path(&cr, 50.0, 50.0, 30.0);
            let _ = cr.stroke();
            cr.move_to(38.0, 38.0);
            cr.line_to(62.0, 62.0);
            cr.move_to(62.0, 38.0);
            cr.line_to(38.0, 62.0);
            let _ = cr.stroke();
        } else if key.starts_with("files.") {
            circle_path(&cr, 44.0, 44.0, 20.0);
            let _ = cr.stroke();
            cr.move_to(59.0, 59.0);
            cr.line_to(76.0, 76.0);
            let _ = cr.stroke();
        } else if key.starts_with("quicklinks:") {
            rounded_path(&cr, 20.0, 38.0, 32.0, 24.0, 12.0);
            let _ = cr.stroke();
            rounded_path(&cr, 48.0, 38.0, 32.0, 24.0, 12.0);
            let _ = cr.stroke();
        } else {
            draw_command_glyph(&cr);
        }
    }
    surface.flush();
    surface_to_texture(&mut surface, side, side)
}

/// Draws crisp monochrome UI glyphs (`chevron-left`, `chevron-right`, `chevron-down`, `chevron-up`, `check`, `x`, `search`, `command`).
pub fn ui_glyph_texture(
    name: &str,
    color_rgb: u32,
    alpha: f64,
    logical_px: i32,
) -> Option<gdk::Texture> {
    let side = (logical_px * 2).max(16);
    let mut surface = ImageSurface::create(Format::ARgb32, side, side).ok()?;
    {
        let cr = Context::new(&surface).ok()?;
        let scale = side as f64 / 100.0;
        cr.scale(scale, scale);
        set_rgba(&cr, color_rgb, alpha);
        cr.set_line_width(8.5);
        cr.set_line_cap(LineCap::Round);
        cr.set_line_join(LineJoin::Round);
        match name {
            "chevron-left" => {
                cr.move_to(62.0, 22.0);
                cr.line_to(34.0, 50.0);
                cr.line_to(62.0, 78.0);
                let _ = cr.stroke();
            }
            "chevron-right" => {
                cr.move_to(38.0, 22.0);
                cr.line_to(66.0, 50.0);
                cr.line_to(38.0, 78.0);
                let _ = cr.stroke();
            }
            "chevron-down" => {
                cr.move_to(24.0, 38.0);
                cr.line_to(50.0, 64.0);
                cr.line_to(76.0, 38.0);
                let _ = cr.stroke();
            }
            "chevron-up" => {
                cr.move_to(24.0, 64.0);
                cr.line_to(50.0, 38.0);
                cr.line_to(76.0, 64.0);
                let _ = cr.stroke();
            }
            "check" => {
                cr.move_to(20.0, 52.0);
                cr.line_to(40.0, 72.0);
                cr.line_to(80.0, 28.0);
                let _ = cr.stroke();
            }
            "x" => {
                cr.move_to(28.0, 28.0);
                cr.line_to(72.0, 72.0);
                cr.move_to(72.0, 28.0);
                cr.line_to(28.0, 72.0);
                let _ = cr.stroke();
            }
            "search" => {
                circle_path(&cr, 44.0, 44.0, 23.0);
                let _ = cr.stroke();
                cr.move_to(61.0, 61.0);
                cr.line_to(80.0, 80.0);
                let _ = cr.stroke();
            }
            "command" => draw_command_glyph(&cr),
            "minus-circle" => {
                circle_path(&cr, 50.0, 50.0, 34.0);
                let _ = cr.stroke();
                cr.move_to(34.0, 50.0);
                cr.line_to(66.0, 50.0);
                let _ = cr.stroke();
            }
            _ => {}
        }
    }
    surface.flush();
    surface_to_texture(&mut surface, side, side)
}

fn draw_gear_glyph(cr: &Context) {
    circle_path(cr, 50.0, 50.0, 14.0);
    let _ = cr.stroke();
    let teeth = 8;
    for i in 0..teeth {
        let a = i as f64 * 2.0 * PI / teeth as f64;
        cr.move_to(50.0 + a.cos() * 21.0, 50.0 + a.sin() * 21.0);
        cr.line_to(50.0 + a.cos() * 30.0, 50.0 + a.sin() * 30.0);
        let _ = cr.stroke();
    }
}

fn draw_command_glyph(cr: &Context) {
    let lo = 32.0;
    let hi = 68.0;
    let corners = [(lo, lo), (hi, lo), (hi, hi), (lo, hi)];
    for (cx, cy) in corners {
        circle_path(cr, cx, cy, 10.0);
        let _ = cr.stroke();
    }
    cr.rectangle(42.0, 42.0, 16.0, 16.0);
    let _ = cr.stroke();
}

fn draw_ellipsis_glyph(cr: &Context) {
    for cx in [30.0, 50.0, 70.0] {
        circle_path(cr, cx, 50.0, 5.5);
        let _ = cr.fill();
    }
}

fn draw_import_export_glyph(cr: &Context) {
    rounded_path(cr, 25.0, 42.0, 50.0, 34.0, 7.0);
    let _ = cr.stroke();
    cr.move_to(50.0, 22.0);
    cr.line_to(50.0, 56.0);
    let _ = cr.stroke();
    cr.move_to(38.0, 34.0);
    cr.line_to(50.0, 22.0);
    cr.line_to(62.0, 34.0);
    let _ = cr.stroke();
}
