//! Dark machined graphite command icons and brushed-silver Lucide SVG loader.
//! Ported from `apps/mac/Flash/Sources/FlashKit/Design/FlashCommandIconArt+Machined.swift`.

use std::f64::consts::PI;

use gtk4::cairo::{Context, FillRule, LineCap, LineJoin};
use gtk4::gdk;
use gtk4::glib;

use crate::icons::{circle_path, line, rounded_path, set_rgba, tile, vgrad};

const GRAPHITE_TOP: u32 = 0x2C2C31;
const GRAPHITE_BOTTOM: u32 = 0x1A1A1E;
const SILVER_TOP: u32 = 0xF4F4F7;
const SILVER_BOTTOM: u32 = 0xA9A9B2;
const EMERALD: u32 = 0x34D98A;

pub fn graphite(cr: &Context) {
    tile(cr, GRAPHITE_TOP, GRAPHITE_BOTTOM, 0.42, 0.08);
}

pub fn settings(cr: &Context, _px: f64) {
    graphite(cr);
    let teeth = 8usize;
    let outer = 33.0;
    let inner = 25.5;
    cr.new_path();
    for i in 0..teeth {
        let mid = i as f64 * 2.0 * PI / teeth as f64 - PI / 2.0;
        let pts = [
            (mid - 0.36, inner),
            (mid - 0.20, outer),
            (mid + 0.20, outer),
            (mid + 0.36, inner),
        ];
        for (offset, (angle, radius)) in pts.iter().enumerate() {
            let x = 50.0 + angle.cos() * radius;
            let y = 50.0 + angle.sin() * radius;
            if i == 0 && offset == 0 {
                cr.move_to(x, y);
            } else {
                cr.line_to(x, y);
            }
        }
        let next = mid + 2.0 * PI / teeth as f64 - 0.36;
        cr.arc(50.0, 50.0, inner, mid + 0.36, next);
    }
    cr.close_path();
    cr.new_sub_path();
    cr.arc(50.0, 50.0, 10.5, 0.0, 2.0 * PI);
    cr.close_path();

    cr.set_fill_rule(FillRule::EvenOdd);
    let _ = cr.set_source(vgrad(SILVER_TOP, 1.0, SILVER_BOTTOM, 1.0, 17.0, 83.0));
    let _ = cr.fill();
    cr.set_fill_rule(FillRule::Winding);

    circle_path(cr, 50.0, 50.0, 17.0);
    set_rgba(cr, 0x6E6E78, 0.55);
    cr.set_line_width(2.5);
    let _ = cr.stroke();
}

pub fn lock(cr: &Context, _px: f64) {
    graphite(cr);
    cr.new_path();
    cr.move_to(36.0, 48.0);
    cr.line_to(36.0, 35.0);
    cr.arc(50.0, 35.0, 14.0, PI, 2.0 * PI);
    cr.line_to(64.0, 48.0);
    let _ = cr.set_source(vgrad(SILVER_TOP, 1.0, 0x8E8E98, 1.0, 20.0, 48.0));
    cr.set_line_width(7.0);
    cr.set_line_cap(LineCap::Round);
    cr.set_line_join(LineJoin::Round);
    let _ = cr.stroke();

    rounded_path(cr, 26.0, 47.0, 48.0, 37.0, 8.0);
    set_rgba(cr, 0x000000, 0.35);
    let _ = cr.fill();
    rounded_path(cr, 26.0, 45.0, 48.0, 37.0, 8.0);
    let _ = cr.set_source(vgrad(SILVER_TOP, 1.0, SILVER_BOTTOM, 1.0, 45.0, 82.0));
    let _ = cr.fill();

    circle_path(cr, 50.0, 60.0, 5.5);
    set_rgba(cr, 0x1E1E22, 1.0);
    let _ = cr.fill();
    rounded_path(cr, 47.5, 61.0, 5.0, 12.0, 2.5);
    set_rgba(cr, 0x1E1E22, 1.0);
    let _ = cr.fill();
}

pub fn dark_mode(cr: &Context, _px: f64) {
    graphite(cr);
    circle_path(cr, 50.0, 50.0, 27.0);
    set_rgba(cr, 0x1C1C20, 1.0);
    let _ = cr.fill();
    let _ = cr.save();
    circle_path(cr, 50.0, 50.0, 27.0);
    cr.clip();
    cr.rectangle(0.0, 0.0, 50.0, 100.0);
    let _ = cr.set_source(vgrad(SILVER_TOP, 1.0, SILVER_BOTTOM, 1.0, 23.0, 77.0));
    let _ = cr.fill();
    let _ = cr.restore();
    circle_path(cr, 50.0, 50.0, 27.0);
    let _ = cr.set_source(vgrad(SILVER_TOP, 1.0, 0x8E8E98, 1.0, 23.0, 77.0));
    cr.set_line_width(4.0);
    let _ = cr.stroke();
}

pub fn monitor(cr: &Context, _px: f64) {
    graphite(cr);
    let [cx, cy] = [50.0, 58.0];
    let start = PI * 0.8;
    let end = PI * 2.2;
    let split = PI * 1.62;
    cr.new_path();
    cr.arc(cx, cy, 28.0, start, end);
    set_rgba(cr, 0xFFFFFF, 0.2);
    cr.set_line_width(7.0);
    cr.set_line_cap(LineCap::Round);
    let _ = cr.stroke();
    cr.new_path();
    cr.arc(cx, cy, 28.0, start, split);
    set_rgba(cr, EMERALD, 1.0);
    cr.set_line_width(7.0);
    cr.set_line_cap(LineCap::Round);
    let _ = cr.stroke();
    line(
        cr,
        cx,
        cy,
        cx + split.cos() * 22.0,
        cy + split.sin() * 22.0,
        0xFFFFFF,
        1.0,
        5.0,
    );
    circle_path(cr, cx, cy, 6.0);
    let _ = cr.set_source(vgrad(SILVER_TOP, 1.0, SILVER_BOTTOM, 1.0, 52.0, 64.0));
    let _ = cr.fill();
}

pub fn power(cr: &Context, _px: f64) {
    graphite(cr);
    cr.new_path();
    cr.arc(50.0, 53.0, 23.0, -PI / 2.0 + 0.62, 3.0 * PI / 2.0 - 0.62);
    let _ = cr.set_source(vgrad(SILVER_TOP, 1.0, SILVER_BOTTOM, 1.0, 27.0, 79.0));
    cr.set_line_width(7.5);
    cr.set_line_cap(LineCap::Round);
    let _ = cr.stroke();
    line(cr, 50.0, 22.0, 50.0, 50.0, SILVER_TOP, 1.0, 7.5);
}

pub fn calculator(cr: &Context, _px: f64) {
    tile(cr, 0x3A3A3F, 0x222226, 0.4, 0.08);
    let keys = [[19.0, 19.0], [53.0, 19.0], [19.0, 53.0], [53.0, 53.0]];
    for (idx, [x, y]) in keys.iter().enumerate() {
        rounded_path(cr, *x, *y + 1.5, 28.0, 28.0, 8.0);
        set_rgba(cr, 0x000000, 0.35);
        let _ = cr.fill();
        rounded_path(cr, *x, *y, 28.0, 28.0, 8.0);
        if idx == 3 {
            let _ = cr.set_source(vgrad(0xFF9466, 1.0, 0xF0563A, 1.0, *y, *y + 28.0));
        } else {
            let _ = cr.set_source(vgrad(0xEDEDF1, 1.0, 0xB8B8C1, 1.0, *y, *y + 28.0));
        }
        let _ = cr.fill();
    }
    line(cr, 27.0, 33.0, 39.0, 33.0, 0x2A2A2F, 1.0, 4.5);
    line(cr, 33.0, 27.0, 33.0, 39.0, 0x2A2A2F, 1.0, 4.5);
    line(cr, 61.0, 33.0, 73.0, 33.0, 0x2A2A2F, 1.0, 4.5);
    line(cr, 28.0, 62.0, 38.0, 72.0, 0x2A2A2F, 1.0, 4.5);
    line(cr, 38.0, 62.0, 28.0, 72.0, 0x2A2A2F, 1.0, 4.5);
    line(cr, 61.0, 63.0, 73.0, 63.0, 0xFFFFFF, 1.0, 4.5);
    line(cr, 61.0, 71.0, 73.0, 71.0, 0xFFFFFF, 1.0, 4.5);
}

pub(crate) fn lucide_svg_source(name: &str) -> Option<&'static str> {
    match name {
        "activity" => Some(include_str!("../assets/lucide/activity.svg")),
        "app-window" => Some(include_str!("../assets/lucide/app-window.svg")),
        "archive" => Some(include_str!("../assets/lucide/archive.svg")),
        "arrow-down-circle" => Some(include_str!("../assets/lucide/arrow-down-circle.svg")),
        "arrow-left-right" => Some(include_str!("../assets/lucide/arrow-left-right.svg")),
        "arrow-up-down" => Some(include_str!("../assets/lucide/arrow-up-down.svg")),
        "arrow-up-from-line" => Some(include_str!("../assets/lucide/arrow-up-from-line.svg")),
        "battery" => Some(include_str!("../assets/lucide/battery.svg")),
        "battery-charging" => Some(include_str!("../assets/lucide/battery-charging.svg")),
        "bluetooth" => Some(include_str!("../assets/lucide/bluetooth.svg")),
        "bookmark" => Some(include_str!("../assets/lucide/bookmark.svg")),
        "box" => Some(include_str!("../assets/lucide/box.svg")),
        "braces" => Some(include_str!("../assets/lucide/braces.svg")),
        "calendar" => Some(include_str!("../assets/lucide/calendar.svg")),
        "camera" => Some(include_str!("../assets/lucide/camera.svg")),
        "check-circle" => Some(include_str!("../assets/lucide/check-circle.svg")),
        "circle" => Some(include_str!("../assets/lucide/circle.svg")),
        "clock" => Some(include_str!("../assets/lucide/clock.svg")),
        "code" => Some(include_str!("../assets/lucide/code.svg")),
        "coffee" => Some(include_str!("../assets/lucide/coffee.svg")),
        "command" => Some(include_str!("../assets/lucide/command.svg")),
        "compass" => Some(include_str!("../assets/lucide/compass.svg")),
        "copy" => Some(include_str!("../assets/lucide/copy.svg")),
        "cpu" => Some(include_str!("../assets/lucide/cpu.svg")),
        "crop" => Some(include_str!("../assets/lucide/crop.svg")),
        "dice-5" => Some(include_str!("../assets/lucide/dice-5.svg")),
        "download" => Some(include_str!("../assets/lucide/download.svg")),
        "eye" => Some(include_str!("../assets/lucide/eye.svg")),
        "file-diff" => Some(include_str!("../assets/lucide/file-diff.svg")),
        "file-text" => Some(include_str!("../assets/lucide/file-text.svg")),
        "film" => Some(include_str!("../assets/lucide/film.svg")),
        "folder" => Some(include_str!("../assets/lucide/folder.svg")),
        "folder-git-2" => Some(include_str!("../assets/lucide/folder-git-2.svg")),
        "folder-plus" => Some(include_str!("../assets/lucide/folder-plus.svg")),
        "gauge" => Some(include_str!("../assets/lucide/gauge.svg")),
        "globe" => Some(include_str!("../assets/lucide/globe.svg")),
        "hard-drive" => Some(include_str!("../assets/lucide/hard-drive.svg")),
        "hash" => Some(include_str!("../assets/lucide/hash.svg")),
        "headphones" => Some(include_str!("../assets/lucide/headphones.svg")),
        "history" => Some(include_str!("../assets/lucide/history.svg")),
        "hourglass" => Some(include_str!("../assets/lucide/hourglass.svg")),
        "image" => Some(include_str!("../assets/lucide/image.svg")),
        "inbox" => Some(include_str!("../assets/lucide/inbox.svg")),
        "key" => Some(include_str!("../assets/lucide/key.svg")),
        "keyboard" => Some(include_str!("../assets/lucide/keyboard.svg")),
        "languages" => Some(include_str!("../assets/lucide/languages.svg")),
        "layers" => Some(include_str!("../assets/lucide/layers.svg")),
        "layout-grid" => Some(include_str!("../assets/lucide/layout-grid.svg")),
        "link" => Some(include_str!("../assets/lucide/link.svg")),
        "list-checks" => Some(include_str!("../assets/lucide/list-checks.svg")),
        "lock" => Some(include_str!("../assets/lucide/lock.svg")),
        "lock-open" => Some(include_str!("../assets/lucide/lock-open.svg")),
        "mail" => Some(include_str!("../assets/lucide/mail.svg")),
        "menu" => Some(include_str!("../assets/lucide/menu.svg")),
        "mic" => Some(include_str!("../assets/lucide/mic.svg")),
        "mic-off" => Some(include_str!("../assets/lucide/mic-off.svg")),
        "monitor" => Some(include_str!("../assets/lucide/monitor.svg")),
        "monitor-play" => Some(include_str!("../assets/lucide/monitor-play.svg")),
        "moon" => Some(include_str!("../assets/lucide/moon.svg")),
        "mouse" => Some(include_str!("../assets/lucide/mouse.svg")),
        "music" => Some(include_str!("../assets/lucide/music.svg")),
        "network" => Some(include_str!("../assets/lucide/network.svg")),
        "package" => Some(include_str!("../assets/lucide/package.svg")),
        "palette" => Some(include_str!("../assets/lucide/palette.svg")),
        "pencil" => Some(include_str!("../assets/lucide/pencil.svg")),
        "phone" => Some(include_str!("../assets/lucide/phone.svg")),
        "pin" => Some(include_str!("../assets/lucide/pin.svg")),
        "pipette" => Some(include_str!("../assets/lucide/pipette.svg")),
        "play" => Some(include_str!("../assets/lucide/play.svg")),
        "plug" => Some(include_str!("../assets/lucide/plug.svg")),
        "plus-circle" => Some(include_str!("../assets/lucide/plus-circle.svg")),
        "power" => Some(include_str!("../assets/lucide/power.svg")),
        "puzzle" => Some(include_str!("../assets/lucide/puzzle.svg")),
        "qr-code" => Some(include_str!("../assets/lucide/qr-code.svg")),
        "radio" => Some(include_str!("../assets/lucide/radio.svg")),
        "refresh-cw" => Some(include_str!("../assets/lucide/refresh-cw.svg")),
        "ruler" => Some(include_str!("../assets/lucide/ruler.svg")),
        "scan-text" => Some(include_str!("../assets/lucide/scan-text.svg")),
        "scissors" => Some(include_str!("../assets/lucide/scissors.svg")),
        "search" => Some(include_str!("../assets/lucide/search.svg")),
        "settings" => Some(include_str!("../assets/lucide/settings.svg")),
        "shield-check" => Some(include_str!("../assets/lucide/shield-check.svg")),
        "skip-back" => Some(include_str!("../assets/lucide/skip-back.svg")),
        "skip-forward" => Some(include_str!("../assets/lucide/skip-forward.svg")),
        "sliders-horizontal" => Some(include_str!("../assets/lucide/sliders-horizontal.svg")),
        "smartphone" => Some(include_str!("../assets/lucide/smartphone.svg")),
        "smile" => Some(include_str!("../assets/lucide/smile.svg")),
        "sparkles" => Some(include_str!("../assets/lucide/sparkles.svg")),
        "square-x" => Some(include_str!("../assets/lucide/square-x.svg")),
        "sun" => Some(include_str!("../assets/lucide/sun.svg")),
        "table" => Some(include_str!("../assets/lucide/table.svg")),
        "target" => Some(include_str!("../assets/lucide/target.svg")),
        "terminal" => Some(include_str!("../assets/lucide/terminal.svg")),
        "timer" => Some(include_str!("../assets/lucide/timer.svg")),
        "trash-2" => Some(include_str!("../assets/lucide/trash-2.svg")),
        "triangle-alert" => Some(include_str!("../assets/lucide/triangle-alert.svg")),
        "type" => Some(include_str!("../assets/lucide/type.svg")),
        "undo-2" => Some(include_str!("../assets/lucide/undo-2.svg")),
        "upload" => Some(include_str!("../assets/lucide/upload.svg")),
        "user" => Some(include_str!("../assets/lucide/user.svg")),
        "video" => Some(include_str!("../assets/lucide/video.svg")),
        "volume-1" => Some(include_str!("../assets/lucide/volume-1.svg")),
        "volume-2" => Some(include_str!("../assets/lucide/volume-2.svg")),
        "volume-x" => Some(include_str!("../assets/lucide/volume-x.svg")),
        "wifi" => Some(include_str!("../assets/lucide/wifi.svg")),
        "wrench" => Some(include_str!("../assets/lucide/wrench.svg")),
        _ => None,
    }
}

/// Renders a Lucide icon SVG with a solid stroke color (used on jewel-gradient tiles).
pub fn render_lucide_svg_solid(name: &str, color_rgb: u32, pixels: i32) -> Option<gdk::Texture> {
    let raw = lucide_svg_source(name)?;
    let svg_tag_end = raw
        .find("<svg")
        .and_then(|start| raw[start..].find('>').map(|o| start + o + 1))?;
    let mut out = String::with_capacity(raw.len() + 48);
    let prefix = raw[..svg_tag_end]
        .replace("width=\"24\"", &format!("width=\"{pixels}\""))
        .replace("height=\"24\"", &format!("height=\"{pixels}\""))
        .replace(
            "stroke=\"currentColor\"",
            &format!("stroke=\"#{color_rgb:06X}\""),
        )
        .replace("stroke-width=\"2\"", "stroke-width=\"2.2\"");
    out.push_str(&prefix);
    out.push_str(&raw[svg_tag_end..]);
    gdk::Texture::from_bytes(&glib::Bytes::from(out.as_bytes())).ok()
}

/// Renders a Lucide icon SVG with the brushed-silver vertical gradient stroke.
pub fn render_lucide_svg(name: &str, pixels: i32) -> Option<gdk::Texture> {
    let raw = lucide_svg_source(name)?;
    let svg_tag_end = raw
        .find("<svg")
        .and_then(|start| raw[start..].find('>').map(|o| start + o + 1))?;
    let mut out = String::with_capacity(raw.len() + 260);
    let prefix = raw[..svg_tag_end]
        .replace("width=\"24\"", &format!("width=\"{pixels}\""))
        .replace("height=\"24\"", &format!("height=\"{pixels}\""))
        .replace("stroke=\"currentColor\"", "stroke=\"url(#flash-silver)\"")
        .replace("stroke-width=\"2\"", "stroke-width=\"2.25\"");
    out.push_str(&prefix);
    out.push_str(
        "<defs><linearGradient id=\"flash-silver\" x1=\"0\" y1=\"0\" x2=\"0\" y2=\"1\">\
         <stop offset=\"0%\" stop-color=\"#F4F4F7\"/>\
         <stop offset=\"100%\" stop-color=\"#A9A9B2\"/>\
         </linearGradient></defs>",
    );
    out.push_str(&raw[svg_tag_end..]);
    gdk::Texture::from_bytes(&glib::Bytes::from(out.as_bytes())).ok()
}

/// Renders Flash's monochrome search-row glyph (`design/icon/svg/flash-glyph.svg`).
pub fn render_flash_mark(rgb: u32, alpha: f64, pixels: i32) -> Option<gdk::Texture> {
    let raw = include_str!("../../../design/icon/svg/flash-glyph.svg");
    let color = format!("#{rgb:06X}");
    let out = raw
        .replace(
            "width=\"1024\" height=\"1024\"",
            &format!("width=\"{pixels}\" height=\"{pixels}\""),
        )
        .replace(
            "fill=\"#000\"",
            &format!("fill=\"{color}\" fill-opacity=\"{alpha:.3}\""),
        );
    gdk::Texture::from_bytes(&glib::Bytes::from(out.as_bytes())).ok()
}
