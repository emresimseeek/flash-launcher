//! Crisp Cairo-rendered vector glyphs for the Notes & Tasks window.

use gtk4::cairo::{Context, Format, ImageSurface, LineCap, LineJoin};
use gtk4::gdk;

use crate::icons::{circle_path, rounded_path, set_rgba, surface_to_texture};

/// Renders a monochrome stroke/fill glyph at 2× resolution for sharp HiDPI output.
pub fn glyph(name: &str, color_rgb: u32, alpha: f64, logical_px: i32) -> Option<gdk::Texture> {
    let side = (logical_px * 2).max(16);
    let mut surface = ImageSurface::create(Format::ARgb32, side, side).ok()?;
    {
        let cr = Context::new(&surface).ok()?;
        let scale = side as f64 / 100.0;
        cr.scale(scale, scale);
        set_rgba(&cr, color_rgb, alpha);
        cr.set_line_width(7.5);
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
            "new" => {
                rounded_path(&cr, 18.0, 22.0, 60.0, 60.0, 10.0);
                let _ = cr.stroke();
                cr.move_to(50.0, 50.0);
                cr.line_to(82.0, 18.0);
                let _ = cr.stroke();
            }
            "eye" => {
                cr.move_to(12.0, 50.0);
                cr.curve_to(26.0, 24.0, 74.0, 24.0, 88.0, 50.0);
                cr.curve_to(74.0, 76.0, 26.0, 76.0, 12.0, 50.0);
                let _ = cr.stroke();
                circle_path(&cr, 50.0, 50.0, 12.0);
                let _ = cr.stroke();
            }
            "eye-off" => {
                cr.move_to(12.0, 50.0);
                cr.curve_to(26.0, 24.0, 74.0, 24.0, 88.0, 50.0);
                cr.curve_to(74.0, 76.0, 26.0, 76.0, 12.0, 50.0);
                let _ = cr.stroke();
                cr.move_to(18.0, 18.0);
                cr.line_to(82.0, 82.0);
                let _ = cr.stroke();
            }
            "pencil" => {
                cr.move_to(24.0, 76.0);
                cr.line_to(32.0, 56.0);
                cr.line_to(68.0, 20.0);
                cr.line_to(80.0, 32.0);
                cr.line_to(44.0, 68.0);
                cr.close_path();
                let _ = cr.stroke();
            }
            "export" => {
                rounded_path(&cr, 20.0, 44.0, 60.0, 38.0, 8.0);
                let _ = cr.stroke();
                cr.move_to(50.0, 58.0);
                cr.line_to(50.0, 18.0);
                let _ = cr.stroke();
                cr.move_to(36.0, 32.0);
                cr.line_to(50.0, 18.0);
                cr.line_to(64.0, 32.0);
                let _ = cr.stroke();
            }
            "pin" | "pin-fill" => {
                cr.move_to(50.0, 86.0);
                cr.line_to(50.0, 56.0);
                let _ = cr.stroke();
                rounded_path(&cr, 32.0, 20.0, 36.0, 34.0, 8.0);
                if name == "pin-fill" {
                    let _ = cr.fill();
                } else {
                    let _ = cr.stroke();
                }
            }
            "trash" => {
                cr.move_to(20.0, 28.0);
                cr.line_to(80.0, 28.0);
                let _ = cr.stroke();
                cr.move_to(38.0, 28.0);
                cr.line_to(38.0, 18.0);
                cr.line_to(62.0, 18.0);
                cr.line_to(62.0, 28.0);
                let _ = cr.stroke();
                rounded_path(&cr, 28.0, 28.0, 44.0, 54.0, 6.0);
                let _ = cr.stroke();
            }
            "plus" => {
                cr.move_to(50.0, 20.0);
                cr.line_to(50.0, 80.0);
                cr.move_to(20.0, 50.0);
                cr.line_to(80.0, 50.0);
                let _ = cr.stroke();
            }
            "circle" => {
                circle_path(&cr, 50.0, 50.0, 34.0);
                let _ = cr.stroke();
            }
            "check-circle" => {
                circle_path(&cr, 50.0, 50.0, 36.0);
                let _ = cr.fill();
                set_rgba(&cr, 0x0B0B0B, 1.0);
                cr.set_line_width(9.0);
                cr.move_to(32.0, 52.0);
                cr.line_to(45.0, 65.0);
                cr.line_to(69.0, 36.0);
                let _ = cr.stroke();
            }
            "sort-down" | "sort-down-fill" => {
                circle_path(&cr, 50.0, 50.0, 36.0);
                if name == "sort-down-fill" {
                    let _ = cr.fill();
                    set_rgba(&cr, 0x0B0B0B, 1.0);
                } else {
                    let _ = cr.stroke();
                }
                cr.move_to(50.0, 30.0);
                cr.line_to(50.0, 66.0);
                cr.move_to(36.0, 52.0);
                cr.line_to(50.0, 66.0);
                cr.line_to(64.0, 52.0);
                let _ = cr.stroke();
            }
            "ellipsis" => {
                for cx in [30.0, 50.0, 70.0] {
                    circle_path(&cr, cx, 50.0, 5.5);
                    let _ = cr.fill();
                }
            }
            _ => {}
        }
    }
    surface.flush();
    surface_to_texture(&mut surface, side, side)
}
