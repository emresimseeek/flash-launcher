//! Crisp Cairo-rendered vector glyphs and colored checkbox swatches for Calendar.

use gtk4::cairo::{Context, Format, ImageSurface, LineCap, LineJoin};
use gtk4::gdk;

use crate::icons::{circle_path, rounded_path, set_rgba, surface_to_texture};

/// Draws a rounded-square calendar visibility checkbox (`14×14`, radius `4`).
pub fn source_checkbox(
    color_rgb: u32,
    checked: bool,
    border_rgb: u32,
    px: i32,
) -> Option<gdk::Texture> {
    let side = (px * 2).max(20);
    let mut surface = ImageSurface::create(Format::ARgb32, side, side).ok()?;
    {
        let cr = Context::new(&surface).ok()?;
        let s = side as f64;
        cr.scale(s / 100.0, s / 100.0);
        rounded_path(&cr, 8.0, 8.0, 84.0, 84.0, 26.0);
        if checked {
            set_rgba(&cr, color_rgb, 1.0);
            let _ = cr.fill();
            set_rgba(&cr, 0xFFFFFF, 1.0);
            cr.set_line_width(11.0);
            cr.set_line_cap(LineCap::Round);
            cr.set_line_join(LineJoin::Round);
            cr.move_to(27.0, 52.0);
            cr.line_to(43.0, 68.0);
            cr.line_to(74.0, 34.0);
            let _ = cr.stroke();
        } else {
            set_rgba(&cr, border_rgb, 0.5);
            cr.set_line_width(10.0);
            let _ = cr.stroke();
        }
    }
    surface.flush();
    surface_to_texture(&mut surface, side, side)
}

/// Draws a tiny solid dot swatch.
pub fn dot(color_rgb: u32, px: i32) -> Option<gdk::Texture> {
    let side = (px * 2).max(12);
    let mut surface = ImageSurface::create(Format::ARgb32, side, side).ok()?;
    {
        let cr = Context::new(&surface).ok()?;
        let c = side as f64 / 2.0;
        circle_path(&cr, c, c, c * 0.85);
        set_rgba(&cr, color_rgb, 1.0);
        let _ = cr.fill();
    }
    surface.flush();
    surface_to_texture(&mut surface, side, side)
}

/// Draws monochrome Calendar UI glyphs.
pub fn glyph(name: &str, color_rgb: u32, alpha: f64, px: i32) -> Option<gdk::Texture> {
    let side = (px * 2).max(16);
    let mut surface = ImageSurface::create(Format::ARgb32, side, side).ok()?;
    {
        let cr = Context::new(&surface).ok()?;
        cr.scale(side as f64 / 100.0, side as f64 / 100.0);
        set_rgba(&cr, color_rgb, alpha);
        cr.set_line_width(8.0);
        cr.set_line_cap(LineCap::Round);
        cr.set_line_join(LineJoin::Round);
        match name {
            "sidebar" => {
                rounded_path(&cr, 14.0, 18.0, 72.0, 64.0, 10.0);
                let _ = cr.stroke();
                cr.move_to(38.0, 18.0);
                cr.line_to(38.0, 82.0);
                let _ = cr.stroke();
            }
            "refresh" => {
                cr.arc(50.0, 50.0, 29.0, -0.5, 4.4);
                let _ = cr.stroke();
                cr.move_to(62.0, 16.0);
                cr.line_to(78.0, 32.0);
                cr.line_to(58.0, 38.0);
                let _ = cr.stroke();
            }
            "gear" => {
                circle_path(&cr, 50.0, 50.0, 15.0);
                let _ = cr.stroke();
                for i in 0..8 {
                    let a = i as f64 * std::f64::consts::PI / 4.0;
                    cr.move_to(50.0 + a.cos() * 22.0, 50.0 + a.sin() * 22.0);
                    cr.line_to(50.0 + a.cos() * 32.0, 50.0 + a.sin() * 32.0);
                    let _ = cr.stroke();
                }
            }
            "plus" => {
                cr.move_to(50.0, 20.0);
                cr.line_to(50.0, 80.0);
                cr.move_to(20.0, 50.0);
                cr.line_to(80.0, 50.0);
                let _ = cr.stroke();
            }
            "clock" => {
                circle_path(&cr, 50.0, 50.0, 34.0);
                let _ = cr.stroke();
                cr.move_to(50.0, 28.0);
                cr.line_to(50.0, 52.0);
                cr.line_to(66.0, 62.0);
                let _ = cr.stroke();
            }
            "pin" => {
                circle_path(&cr, 50.0, 38.0, 18.0);
                let _ = cr.stroke();
                cr.move_to(35.0, 49.0);
                cr.line_to(50.0, 84.0);
                cr.line_to(65.0, 49.0);
                let _ = cr.stroke();
            }
            "video" => {
                rounded_path(&cr, 12.0, 28.0, 50.0, 44.0, 8.0);
                let _ = cr.fill();
                cr.move_to(66.0, 42.0);
                cr.line_to(88.0, 28.0);
                cr.line_to(88.0, 72.0);
                cr.line_to(66.0, 58.0);
                cr.close_path();
                let _ = cr.fill();
            }
            "calendar" => {
                rounded_path(&cr, 16.0, 22.0, 68.0, 62.0, 10.0);
                let _ = cr.stroke();
                cr.move_to(16.0, 40.0);
                cr.line_to(84.0, 40.0);
                cr.move_to(34.0, 12.0);
                cr.line_to(34.0, 26.0);
                cr.move_to(66.0, 12.0);
                cr.line_to(66.0, 26.0);
                let _ = cr.stroke();
            }
            _ => {}
        }
    }
    surface.flush();
    surface_to_texture(&mut surface, side, side)
}
