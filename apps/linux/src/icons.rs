//! Flash's layered vector command icons ported from
//! `apps/mac/Flash/Sources/FlashKit/Design/FlashCommandIconArt.swift` and `FlashCommandIcons.swift`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::f64::consts::PI;

use gtk4::cairo::{
    self, Context, Format, ImageSurface, LineCap, LineJoin, LinearGradient, RadialGradient,
};
use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;

use crate::block::{ResultRow, kind, parse_color_swatch_key};
use crate::icons_machined;
use crate::icons_palette::{self, IconTone};
use crate::tokens;

pub const GRID: f64 = 100.0;
pub const TILE_RADIUS: f64 = 22.5;
pub const MIN_LINE_UNITS: f64 = 4.0;
/// Same squircle share of the icon canvas as macOS (`FlashCommandIconCache.artworkShare`).
pub const ARTWORK_SHARE: f64 = 0.9;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CommandIcon {
    Clipboard,
    Snippets,
    Store,
    Calendar,
    Files,
    Windows,
    Emoji,
    Settings,
    Lock,
    DarkMode,
    Monitor,
    Power,
    Calculator,
    Timers,
    Quicklinks,
    Notes,
    WhatsNew,
    Machined(&'static str),
    Tinted(IconTone, &'static str),
}

impl CommandIcon {
    pub fn for_row(row: &ResultRow) -> Option<Self> {
        let key = row.icon_key.to_ascii_lowercase();
        Self::for_icon_key(&key, row.kind).or_else(|| Self::for_kind(row.kind))
    }

    fn for_icon_key(key: &str, row_kind: u16) -> Option<Self> {
        if key.is_empty() {
            return None;
        }
        match key {
            "flash.settings" => return Some(Self::Settings),
            "flash.whats_new" => return Some(Self::WhatsNew),
            "system.lock" => return Some(Self::Lock),
            "system.toggle_dark_mode" | "tool.auto_theme" => return Some(Self::DarkMode),
            "system.monitor" | "tool.menubar_monitor" => return Some(Self::Monitor),
            "system.shut_down" | "system.restart" | "system.sleep" | "system.log_out" => {
                return Some(Self::Power);
            }
            "files.search" | "files.browse" | "files.recent" | "files.downloads" => {
                return Some(Self::Files);
            }
            "navigation.switch_windows"
            | "tool.visual_switcher"
            | "tool.snap_zones"
            | "workspaces.open" => return Some(Self::Windows),
            "tool.floating_timer" => return Some(Self::Timers),
            "plugins.store" | "store.open" => return Some(Self::Store),
            _ => {}
        }
        if key.starts_with("storeicon:") {
            let (tone, lucide) = icons_palette::store_item_icon(key, "", "", false);
            return Some(Self::Tinted(tone, lucide));
        }
        if key.starts_with("system.") {
            let lucide = icons_palette::lucide_for_key(key).unwrap_or("settings");
            return Some(Self::Machined(lucide));
        }
        if key.starts_with("audio.") {
            let lucide = icons_palette::lucide_for_key(key).unwrap_or("volume-2");
            return Some(Self::Tinted(IconTone::Rose, lucide));
        }
        if key.starts_with("bluetooth.") {
            let lucide = icons_palette::lucide_for_key(key).unwrap_or("bluetooth");
            return Some(Self::Tinted(IconTone::Sky, lucide));
        }
        if key.starts_with("wifi.") {
            let lucide = icons_palette::lucide_for_key(key).unwrap_or("wifi");
            return Some(Self::Tinted(IconTone::Sky, lucide));
        }
        if key.starts_with("monitor.") {
            let lucide = icons_palette::lucide_for_key(key).unwrap_or("activity");
            return Some(Self::Tinted(IconTone::Emerald, lucide));
        }
        const FAMILIES: &[(&str, CommandIcon)] = &[
            ("clipboard.", CommandIcon::Clipboard),
            ("snippets.", CommandIcon::Snippets),
            ("store.", CommandIcon::Store),
            ("calendar.", CommandIcon::Calendar),
            ("window.", CommandIcon::Windows),
            ("emoji.", CommandIcon::Emoji),
            ("timers.", CommandIcon::Timers),
            ("quicklinks.", CommandIcon::Quicklinks),
            ("notes.", CommandIcon::Notes),
            ("tasks.", CommandIcon::Notes),
            ("app_notes.", CommandIcon::Notes),
            ("calculator.", CommandIcon::Calculator),
        ];
        // Exact command icon keys take precedence over broad family artwork for distinct tools.
        if let Some(exact) = icons_palette::exact_command_lucide(key) {
            if matches!(
                key,
                "clipboard.history"
                    | "snippets.search"
                    | "calendar.schedule"
                    | "emoji.search"
                    | "timers.show"
                    | "quicklinks.search"
                    | "notes.open"
                    | "calculator.history"
            ) {
                for &(prefix, icon) in FAMILIES {
                    if key.starts_with(prefix) {
                        return Some(icon);
                    }
                }
            }
            let tone = icons_palette::tone_for_row(key, row_kind);
            return Some(if tone == IconTone::Graphite {
                Self::Machined(exact)
            } else {
                Self::Tinted(tone, exact)
            });
        }
        for &(prefix, icon) in FAMILIES {
            if key.starts_with(prefix) {
                return Some(icon);
            }
        }
        if let Some(lucide) = icons_palette::lucide_for_key(key) {
            let tone = icons_palette::tone_for_row(key, row_kind);
            return Some(if tone == IconTone::Graphite {
                Self::Machined(lucide)
            } else {
                Self::Tinted(tone, lucide)
            });
        }
        None
    }

    fn for_kind(k: u16) -> Option<Self> {
        match k {
            kind::CLIP => Some(Self::Clipboard),
            kind::FILE | kind::DIR => Some(Self::Files),
            kind::SNIPPET => Some(Self::Snippets),
            kind::QUICKLINK => Some(Self::Quicklinks),
            kind::CALC => Some(Self::Calculator),
            kind::TIMER => Some(Self::Timers),
            kind::EMOJI => Some(Self::Emoji),
            kind::CALENDAR_EVENT => Some(Self::Calendar),
            kind::WINDOW => Some(Self::Windows),
            kind::SYSTEM_STAT => Some(Self::Monitor),
            kind::PROCESS => Some(Self::Tinted(IconTone::Slate, "cpu")),
            kind::AUDIO_DEVICE => Some(Self::Tinted(IconTone::Rose, "volume-2")),
            kind::TRACK => Some(Self::Tinted(IconTone::Rose, "music")),
            kind::BLUETOOTH_DEVICE => Some(Self::Tinted(IconTone::Sky, "bluetooth")),
            kind::WIFI_NETWORK => Some(Self::Tinted(IconTone::Sky, "wifi")),
            kind::FLASH_NOTE | kind::FLASH_TASK => Some(Self::Notes),
            kind::PLUGIN | kind::PLUGIN_ITEM => Some(Self::Store),
            _ => None,
        }
    }
}

/// Cached rendered command textures & Flash marks.
pub struct IconCache {
    textures: RefCell<HashMap<(CommandIcon, i32), gdk::Texture>>,
    machined_base: RefCell<HashMap<i32, gdk::Texture>>,
    tone_tiles: RefCell<HashMap<(IconTone, i32), gdk::Texture>>,
    swatches: RefCell<HashMap<([u8; 4], i32), gdk::Texture>>,
    lucide_textures: RefCell<HashMap<(&'static str, i32), gdk::Texture>>,
    lucide_white: RefCell<HashMap<(&'static str, i32), gdk::Texture>>,
    search_mark: RefCell<Option<(bool, i32, gdk::Texture)>>,
    theme_textures: RefCell<HashMap<(String, i32), Option<gdk::Texture>>>,
    store_textures: RefCell<HashMap<String, Option<gdk::Texture>>>,
    plugin_paths: RefCell<HashMap<String, String>>,
}

impl Default for IconCache {
    fn default() -> Self {
        Self {
            textures: RefCell::new(HashMap::new()),
            machined_base: RefCell::new(HashMap::new()),
            tone_tiles: RefCell::new(HashMap::new()),
            swatches: RefCell::new(HashMap::new()),
            lucide_textures: RefCell::new(HashMap::new()),
            lucide_white: RefCell::new(HashMap::new()),
            search_mark: RefCell::new(None),
            theme_textures: RefCell::new(HashMap::new()),
            store_textures: RefCell::new(HashMap::new()),
            plugin_paths: RefCell::new(HashMap::new()),
        }
    }
}

impl IconCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns a layered command icon texture (`px` logical, rendered at 2x).
    pub fn command_texture(&self, icon: CommandIcon, logical_px: i32) -> Option<gdk::Texture> {
        if let Some(tex) = self.textures.borrow().get(&(icon, logical_px)) {
            return Some(tex.clone());
        }
        let side = (logical_px * 2).max(16);
        let art = ((f64::from(side)) * ARTWORK_SHARE).round() as i32;
        let tex = render_icon_texture(icon, side, art)?;
        self.textures
            .borrow_mut()
            .insert((icon, logical_px), tex.clone());
        Some(tex)
    }

    /// Returns the brushed-graphite machined base tile (without symbol overlay).
    pub fn machined_base_texture(&self, logical_px: i32) -> Option<gdk::Texture> {
        if let Some(tex) = self.machined_base.borrow().get(&logical_px) {
            return Some(tex.clone());
        }
        let side = (logical_px * 2).max(16);
        let art = ((f64::from(side)) * ARTWORK_SHARE).round() as i32;
        let tex = render_surface_texture(side, art, |cr, _| {
            icons_machined::graphite(cr);
        })?;
        self.machined_base
            .borrow_mut()
            .insert(logical_px, tex.clone());
        Some(tex)
    }

    /// Returns a brushed-silver Lucide SVG texture for machined icon overlays.
    pub fn lucide_texture(&self, name: &'static str, logical_px: i32) -> Option<gdk::Texture> {
        if let Some(tex) = self.lucide_textures.borrow().get(&(name, logical_px)) {
            return Some(tex.clone());
        }
        let tex = icons_machined::render_lucide_svg(name, logical_px * 2)?;
        self.lucide_textures
            .borrow_mut()
            .insert((name, logical_px), tex.clone());
        Some(tex)
    }

    /// Returns a crisp white Lucide SVG texture for jewel-gradient squircle overlays.
    pub fn lucide_white_texture(
        &self,
        name: &'static str,
        logical_px: i32,
    ) -> Option<gdk::Texture> {
        if let Some(tex) = self.lucide_white.borrow().get(&(name, logical_px)) {
            return Some(tex.clone());
        }
        let white = tokens::color::chrome::HIGHLIGHT.rgb(true);
        let tex = icons_machined::render_lucide_svg_solid(name, white, logical_px * 2)?;
        self.lucide_white
            .borrow_mut()
            .insert((name, logical_px), tex.clone());
        Some(tex)
    }

    /// Returns a cached glossy jewel-gradient squircle tile texture.
    pub fn tone_tile_texture(&self, tone: IconTone, logical_px: i32) -> Option<gdk::Texture> {
        if let Some(tex) = self.tone_tiles.borrow().get(&(tone, logical_px)) {
            return Some(tex.clone());
        }
        let side = (logical_px * 2).max(16);
        let art = ((f64::from(side)) * ARTWORK_SHARE).round() as i32;
        let tex = render_surface_texture(side, art, |cr, _| {
            tone.draw_tile(cr);
        })?;
        self.tone_tiles
            .borrow_mut()
            .insert((tone, logical_px), tex.clone());
        Some(tex)
    }

    /// Loads and caches a local PNG/SVG referenced by `storeicon:path:<file>`.
    pub fn store_path_texture(&self, icon_key: &str) -> Option<gdk::Texture> {
        self.file_texture(icon_key.strip_prefix("storeicon:path:")?)
    }

    /// Takes the icon files of the installed plugins. An update can replace a file under the same
    /// path, so what was loaded from these paths is dropped.
    pub fn set_plugin_paths(&self, paths: HashMap<String, String>) {
        let mut textures = self.store_textures.borrow_mut();
        for path in paths.values() {
            textures.remove(path);
        }
        *self.plugin_paths.borrow_mut() = paths;
    }

    /// The own icon of an installed plugin; `None` leaves the row with its symbol.
    pub fn plugin_texture(&self, plugin_id: &str) -> Option<gdk::Texture> {
        self.file_texture(self.plugin_paths.borrow().get(plugin_id)?)
    }

    fn file_texture(&self, path: &str) -> Option<gdk::Texture> {
        if path.is_empty() {
            return None;
        }
        if let Some(cached) = self.store_textures.borrow().get(path) {
            return cached.clone();
        }
        let p = std::path::Path::new(path);
        let loaded = if p.is_file() {
            gdk::Texture::from_filename(p).ok()
        } else {
            None
        };
        self.store_textures
            .borrow_mut()
            .insert(path.to_owned(), loaded.clone());
        loaded
    }

    /// Returns the monochrome Flash search-row mark rendered from `design/icon/svg/flash-glyph.svg`.
    pub fn search_mark_texture(&self, dark: bool, logical_px: i32) -> Option<gdk::Texture> {
        if let Some((d, p, ref tex)) = *self.search_mark.borrow()
            && d == dark
            && p == logical_px
        {
            return Some(tex.clone());
        }
        let side = (logical_px * 2).max(16);
        let (rgb, alpha) = if dark {
            (
                tokens::color::chrome::HIGHLIGHT.rgb(true),
                crate::theme::MARK_ALPHA,
            )
        } else {
            (
                tokens::color::chrome::SHADOW.rgb(true),
                crate::theme::LIGHT_MARK_ALPHA,
            )
        };
        let tex = icons_machined::render_flash_mark(rgb, alpha, side)?;
        *self.search_mark.borrow_mut() = Some((dark, logical_px, tex.clone()));
        Some(tex)
    }

    /// Returns an app icon from the GTK icon theme or file path (`xdg:<icon>`).
    pub fn app_icon_texture(
        &self,
        display: &gdk::Display,
        icon_name: &str,
        logical_px: i32,
    ) -> Option<gdk::Texture> {
        if icon_name.is_empty() {
            return None;
        }
        let key = (icon_name.to_owned(), logical_px);
        if let Some(cached) = self.theme_textures.borrow().get(&key) {
            return cached.clone();
        }
        let resolved = load_xdg_icon(display, icon_name, logical_px);
        self.theme_textures
            .borrow_mut()
            .insert(key, resolved.clone());
        resolved
    }

    /// Returns a rounded swatch texture for `color:rrggbbaa` rows.
    pub fn color_swatch_texture(&self, icon_key: &str, logical_px: i32) -> Option<gdk::Texture> {
        let rgba = parse_color_swatch_key(icon_key)?;
        let key = (rgba, logical_px);
        if let Some(tex) = self.swatches.borrow().get(&key) {
            return Some(tex.clone());
        }
        let tex = render_swatch(rgba, logical_px * 2)?;
        self.swatches.borrow_mut().insert(key, tex.clone());
        Some(tex)
    }
}

fn load_xdg_icon(display: &gdk::Display, icon_name: &str, logical_px: i32) -> Option<gdk::Texture> {
    let path = std::path::Path::new(icon_name);
    if path.is_absolute() && path.is_file() {
        return gdk::Texture::from_filename(path).ok();
    }
    let theme = gtk4::IconTheme::for_display(display);
    if theme.has_icon(icon_name) {
        let paintable = theme.lookup_icon(
            icon_name,
            &[],
            logical_px,
            2,
            gtk4::TextDirection::Ltr,
            gtk4::IconLookupFlags::empty(),
        );
        if let Some(file) = paintable.file()
            && let Some(p) = file.path()
        {
            return gdk::Texture::from_filename(p).ok();
        }
    }
    // Fallback for names with accidental extension.
    if let Some(stem) = path.file_stem().and_then(|s| s.to_str())
        && stem != icon_name
        && theme.has_icon(stem)
    {
        let paintable = theme.lookup_icon(
            stem,
            &[],
            logical_px,
            2,
            gtk4::TextDirection::Ltr,
            gtk4::IconLookupFlags::empty(),
        );
        if let Some(file) = paintable.file()
            && let Some(p) = file.path()
        {
            return gdk::Texture::from_filename(p).ok();
        }
    }
    None
}

fn render_icon_texture(icon: CommandIcon, side: i32, art: i32) -> Option<gdk::Texture> {
    render_surface_texture(side, art, |cr, px| match icon {
        CommandIcon::Clipboard => clipboard(cr, px),
        CommandIcon::Snippets => snippets(cr, px),
        CommandIcon::Store => store(cr, px),
        CommandIcon::Calendar => calendar(cr, px),
        CommandIcon::Files => files(cr, px),
        CommandIcon::Windows => windows(cr, px),
        CommandIcon::Emoji => emoji(cr, px),
        CommandIcon::Quicklinks => quicklinks(cr, px),
        CommandIcon::Notes => notes(cr, px),
        CommandIcon::WhatsNew => whats_new(cr, px),
        CommandIcon::Timers => timers(cr, px),
        CommandIcon::Settings => icons_machined::settings(cr, px),
        CommandIcon::Lock => icons_machined::lock(cr, px),
        CommandIcon::DarkMode => icons_machined::dark_mode(cr, px),
        CommandIcon::Monitor => icons_machined::monitor(cr, px),
        CommandIcon::Power => icons_machined::power(cr, px),
        CommandIcon::Calculator => icons_machined::calculator(cr, px),
        CommandIcon::Machined(_) => icons_machined::graphite(cr),
        CommandIcon::Tinted(tone, _) => tone.draw_tile(cr),
    })
}

fn render_surface_texture(
    side: i32,
    art: i32,
    draw: impl FnOnce(&Context, f64),
) -> Option<gdk::Texture> {
    let mut surface = ImageSurface::create(Format::ARgb32, side, side).ok()?;
    {
        let cr = Context::new(&surface).ok()?;
        let offset = ((side - art) / 2) as f64;
        cr.translate(offset, offset);
        let scale = art as f64 / GRID;
        cr.scale(scale, scale);
        draw(&cr, art as f64);
    }
    surface.flush();
    surface_to_texture(&mut surface, side, side)
}

pub fn surface_to_texture(
    surface: &mut ImageSurface,
    width: i32,
    height: i32,
) -> Option<gdk::Texture> {
    let stride = surface.stride() as usize;
    let data = surface.data().ok()?;
    let bytes = glib::Bytes::from(&*data);
    Some(
        gdk::MemoryTexture::new(
            width,
            height,
            gdk::MemoryFormat::B8g8r8a8Premultiplied,
            &bytes,
            stride,
        )
        .upcast(),
    )
}

fn render_swatch(rgba: [u8; 4], side: i32) -> Option<gdk::Texture> {
    let mut surface = ImageSurface::create(Format::ARgb32, side, side).ok()?;
    {
        let cr = Context::new(&surface).ok()?;
        let scale = side as f64 / tokens::launcher::ROW_ICON_SIZE;
        let border = tokens::launcher::DIVIDER_WIDTH * scale;
        let radius = tokens::radius::KEYCAP * scale;
        let cell = tokens::space::XS * scale;
        let s = side as f64;
        rounded_path(
            &cr,
            border / 2.0,
            border / 2.0,
            s - border,
            s - border,
            radius,
        );
        let _ = cr.save();
        cr.clip();
        if rgba[3] < 255 {
            let (bg_r, bg_g, bg_b) = rgb_tuple(tokens::color::bg::WINDOW.rgb(true));
            cr.set_source_rgb(bg_r, bg_g, bg_b);
            let _ = cr.paint();
            let (c_r, c_g, c_b) = rgb_tuple(tokens::color::fill::CONTROL.rgb(true));
            cr.set_source_rgb(c_r, c_g, c_b);
            let cols = (s / cell).ceil() as i32;
            for r in 0..cols {
                for c in 0..cols {
                    if (r + c) % 2 == 0 {
                        cr.rectangle(c as f64 * cell, r as f64 * cell, cell, cell);
                        let _ = cr.fill();
                    }
                }
            }
        }
        cr.set_source_rgba(
            rgba[0] as f64 / 255.0,
            rgba[1] as f64 / 255.0,
            rgba[2] as f64 / 255.0,
            rgba[3] as f64 / 255.0,
        );
        let _ = cr.paint();
        let _ = cr.restore();

        let (st_r, st_g, st_b) = rgb_tuple(tokens::color::stroke::CONTROL.rgb(true));
        cr.set_source_rgb(st_r, st_g, st_b);
        cr.set_line_width(border);
        rounded_path(
            &cr,
            border / 2.0,
            border / 2.0,
            s - border,
            s - border,
            radius,
        );
        let _ = cr.stroke();
    }
    surface.flush();
    surface_to_texture(&mut surface, side, side)
}

// MARK: Cairo primitives on the 100x100 y-down grid

pub fn rgb_tuple(hex: u32) -> (f64, f64, f64) {
    (
        ((hex >> 16) & 0xFF) as f64 / 255.0,
        ((hex >> 8) & 0xFF) as f64 / 255.0,
        (hex & 0xFF) as f64 / 255.0,
    )
}

pub fn set_rgba(cr: &Context, hex: u32, alpha: f64) {
    let (r, g, b) = rgb_tuple(hex);
    cr.set_source_rgba(r, g, b, alpha);
}

pub fn vgrad(top: u32, top_a: f64, bottom: u32, bottom_a: f64, y0: f64, y1: f64) -> LinearGradient {
    let g = LinearGradient::new(0.0, y0, 0.0, y1);
    let (tr, tg, tb) = rgb_tuple(top);
    let (br, bg, bb) = rgb_tuple(bottom);
    g.add_color_stop_rgba(0.0, tr, tg, tb, top_a);
    g.add_color_stop_rgba(1.0, br, bg, bb, bottom_a);
    g
}

pub fn rounded_path(cr: &Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    cr.new_path();
    cr.arc(x + w - r, y + r, r, -PI / 2.0, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, PI / 2.0);
    cr.arc(x + r, y + h - r, r, PI / 2.0, PI);
    cr.arc(x + r, y + r, r, PI, 3.0 * PI / 2.0);
    cr.close_path();
}

pub fn circle_path(cr: &Context, cx: f64, cy: f64, r: f64) {
    cr.new_path();
    cr.arc(cx, cy, r, 0.0, 2.0 * PI);
    cr.close_path();
}

pub fn fill_tile_grad(cr: &Context, top: u32, bottom: u32) {
    rounded_path(cr, 0.0, 0.0, GRID, GRID, TILE_RADIUS);
    let _ = cr.set_source(vgrad(top, 1.0, bottom, 1.0, 0.0, GRID));
    let _ = cr.fill();
}

#[allow(clippy::too_many_arguments)]
pub fn stroke_rounded_grad(
    cr: &Context,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    r: f64,
    top_a: f64,
    bot_a: f64,
    width: f64,
) {
    rounded_path(cr, x, y, w, h, r);
    let _ = cr.set_source(vgrad(0xFFFFFF, top_a, 0xFFFFFF, bot_a, y, y + h));
    cr.set_line_width(width);
    cr.set_line_cap(LineCap::Round);
    cr.set_line_join(LineJoin::Round);
    let _ = cr.stroke();
}

#[allow(clippy::too_many_arguments)]
pub fn line(cr: &Context, x1: f64, y1: f64, x2: f64, y2: f64, hex: u32, alpha: f64, width: f64) {
    cr.new_path();
    cr.move_to(x1, y1);
    cr.line_to(x2, y2);
    set_rgba(cr, hex, alpha);
    cr.set_line_width(width.max(MIN_LINE_UNITS * 0.6));
    cr.set_line_cap(LineCap::Round);
    cr.set_line_join(LineJoin::Round);
    let _ = cr.stroke();
}

pub fn tile(cr: &Context, top: u32, bottom: u32, rim: f64, gloss: f64) {
    fill_tile_grad(cr, top, bottom);
    rounded_path(cr, 0.0, 0.0, GRID, GRID, TILE_RADIUS);
    let _ = cr.set_source(vgrad(0xFFFFFF, gloss, 0xFFFFFF, 0.0, 0.0, 55.0));
    let _ = cr.fill();
    stroke_rounded_grad(
        cr,
        1.0,
        1.0,
        GRID - 2.0,
        GRID - 2.0,
        TILE_RADIUS - 1.0,
        rim,
        rim * 0.15,
        2.0,
    );
}

pub fn card_drop_shadow(cr: &Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    rounded_path(cr, x, y + 2.5, w, h, r);
    set_rgba(cr, 0x000000, 0.22);
    let _ = cr.fill();
}

#[allow(clippy::too_many_arguments)]
pub fn card(cr: &Context, x: f64, y: f64, w: f64, h: f64, r: f64, top: u32, bottom: u32) {
    card_drop_shadow(cr, x, y, w, h, r);
    rounded_path(cr, x, y, w, h, r);
    let _ = cr.set_source(vgrad(top, 1.0, bottom, 1.0, y, y + h));
    let _ = cr.fill();
}

fn sparkle_path(cr: &Context, cx: f64, cy: f64, r: f64) {
    let pinch = r * 0.16;
    cr.new_path();
    cr.move_to(cx, cy - r);
    cr.curve_to(cx + pinch, cy - pinch, cx + pinch, cy - pinch, cx + r, cy);
    cr.curve_to(cx + pinch, cy + pinch, cx + pinch, cy + pinch, cx, cy + r);
    cr.curve_to(cx - pinch, cy + pinch, cx - pinch, cy + pinch, cx - r, cy);
    cr.curve_to(cx - pinch, cy - pinch, cx - pinch, cy - pinch, cx, cy - r);
    cr.close_path();
}

// MARK: Colourful scenes

fn clipboard(cr: &Context, _px: f64) {
    tile(cr, 0xFBC04F, 0xEC8420, 0.32, 0.14);
    card(cr, 24.0, 20.0, 52.0, 66.0, 7.0, 0xFFFFFF, 0xF1F1F4);
    // Clip head
    rounded_path(cr, 36.0, 14.0, 28.0, 15.0, 5.5);
    set_rgba(cr, 0x000000, 0.25);
    let _ = cr.fill();
    rounded_path(cr, 36.0, 12.0, 28.0, 15.0, 5.5);
    let _ = cr.set_source(vgrad(0x5A3F1C, 1.0, 0x3A2810, 1.0, 12.0, 27.0));
    let _ = cr.fill();
    rounded_path(cr, 42.0, 16.0, 16.0, 4.0, 2.0);
    set_rgba(cr, 0xFFFFFF, 0.35);
    let _ = cr.fill();
    line(cr, 33.0, 42.0, 67.0, 42.0, 0xD9CDBC, 1.0, 5.0);
    line(cr, 33.0, 54.0, 67.0, 54.0, 0xD9CDBC, 1.0, 5.0);
    line(cr, 33.0, 66.0, 54.0, 66.0, 0xD9CDBC, 1.0, 5.0);
}

fn snippets(cr: &Context, _px: f64) {
    tile(cr, 0x52AAFF, 0x1F6DE3, 0.32, 0.14);
    card(cr, 21.0, 18.0, 58.0, 64.0, 8.0, 0xFFFFFF, 0xF1F1F4);
    rounded_path(cr, 29.0, 28.0, 32.0, 12.0, 6.0);
    let _ = cr.set_source(vgrad(0x8FD0FF, 1.0, 0x5BB4FF, 1.0, 28.0, 40.0));
    let _ = cr.fill();
    line(cr, 31.0, 52.0, 69.0, 52.0, 0xD3DCE7, 1.0, 5.0);
    line(cr, 31.0, 63.0, 69.0, 63.0, 0xD3DCE7, 1.0, 5.0);
    line(cr, 31.0, 74.0, 52.0, 74.0, 0xD3DCE7, 1.0, 5.0);
}

fn store(cr: &Context, _px: f64) {
    tile(cr, 0xFF8370, 0xE0434C, 0.32, 0.14);
    cr.new_path();
    cr.arc(50.0, 36.0, 12.0, PI, 2.0 * PI);
    set_rgba(cr, 0xFFFFFF, 1.0);
    cr.set_line_width(6.0);
    cr.set_line_cap(LineCap::Round);
    let _ = cr.stroke();
    card(cr, 22.0, 34.0, 56.0, 46.0, 8.0, 0xFFFFFF, 0xF1F1F4);
    rounded_path(cr, 32.0, 46.0, 36.0, 5.0, 2.5);
    set_rgba(cr, 0xF6D3CF, 1.0);
    let _ = cr.fill();
    circle_path(cr, 72.0, 75.0, 15.0);
    set_rgba(cr, 0x000000, 0.25);
    let _ = cr.fill();
    circle_path(cr, 72.0, 73.0, 15.0);
    set_rgba(cr, 0xFFFFFF, 1.0);
    let _ = cr.fill();
    circle_path(cr, 72.0, 73.0, 12.0);
    let _ = cr.set_source(vgrad(0x4C94FF, 1.0, 0x1F6BEF, 1.0, 61.0, 85.0));
    let _ = cr.fill();
    cr.new_path();
    cr.move_to(66.0, 73.5);
    cr.line_to(70.5, 78.0);
    cr.line_to(78.0, 68.5);
    set_rgba(cr, 0xFFFFFF, 1.0);
    cr.set_line_width(4.5);
    cr.set_line_cap(LineCap::Round);
    cr.set_line_join(LineJoin::Round);
    let _ = cr.stroke();
}

fn calendar(cr: &Context, _px: f64) {
    fill_tile_grad(cr, 0xFFFFFF, 0xE9E9EE);
    let _ = cr.save();
    rounded_path(cr, 0.0, 0.0, GRID, GRID, TILE_RADIUS);
    cr.clip();
    cr.rectangle(0.0, 0.0, GRID, 31.0);
    let _ = cr.set_source(vgrad(0xFF6A5E, 1.0, 0xE8433A, 1.0, 0.0, 31.0));
    let _ = cr.fill();
    cr.rectangle(0.0, 30.0, GRID, 1.5);
    set_rgba(cr, 0x000000, 0.12);
    let _ = cr.fill();
    let _ = cr.restore();
    circle_path(cr, 30.0, 15.5, 3.4);
    set_rgba(cr, 0xFFFFFF, 0.9);
    let _ = cr.fill();
    circle_path(cr, 70.0, 15.5, 3.4);
    set_rgba(cr, 0xFFFFFF, 0.9);
    let _ = cr.fill();
    cr.select_font_face("Inter", cairo::FontSlant::Normal, cairo::FontWeight::Bold);
    cr.set_font_size(46.0);
    set_rgba(cr, 0x1D1D1F, 1.0);
    if let Ok(ext) = cr.text_extents("11") {
        cr.move_to(
            50.0 - ext.x_bearing() - ext.width() / 2.0,
            65.0 - ext.y_bearing() - ext.height() / 2.0,
        );
        let _ = cr.show_text("11");
    }
    stroke_rounded_grad(cr, 1.0, 1.0, 98.0, 98.0, TILE_RADIUS - 1.0, 0.10, 0.18, 2.0);
}

fn files(cr: &Context, _px: f64) {
    tile(cr, 0x2A5687, 0x12274A, 0.36, 0.14);
    cr.new_path();
    cr.move_to(18.0, 32.0);
    cr.line_to(18.0, 28.0);
    cr.curve_to(18.0, 23.0, 18.0, 23.0, 23.0, 23.0);
    cr.line_to(38.0, 23.0);
    cr.line_to(44.0, 29.0);
    cr.line_to(77.0, 29.0);
    cr.curve_to(82.0, 29.0, 82.0, 29.0, 82.0, 34.0);
    cr.line_to(82.0, 60.0);
    cr.line_to(18.0, 60.0);
    cr.close_path();
    let _ = cr.set_source(vgrad(0x5DB5F7, 1.0, 0x2F86D8, 1.0, 23.0, 60.0));
    let _ = cr.fill();
    card_drop_shadow(cr, 16.0, 36.0, 68.0, 42.0, 6.0);
    rounded_path(cr, 16.0, 36.0, 68.0, 42.0, 6.0);
    let _ = cr.set_source(vgrad(0x86D2FF, 1.0, 0x3E9CEB, 1.0, 36.0, 78.0));
    let _ = cr.fill();
    rounded_path(cr, 16.0, 36.0, 68.0, 2.5, 1.2);
    set_rgba(cr, 0xFFFFFF, 0.45);
    let _ = cr.fill();
    // Magnifier
    circle_path(cr, 58.0, 58.0, 8.75);
    set_rgba(cr, 0xFFFFFF, 0.22);
    let _ = cr.fill();
    circle_path(cr, 58.0, 58.0, 11.5);
    set_rgba(cr, 0xFFFFFF, 1.0);
    cr.set_line_width(5.5);
    let _ = cr.stroke();
    line(cr, 66.5, 66.5, 77.0, 77.0, 0xFFFFFF, 1.0, 7.0);
}

fn windows(cr: &Context, _px: f64) {
    tile(cr, 0x8C7BFA, 0x4E3ED3, 0.32, 0.14);
    card_drop_shadow(cr, 14.0, 20.0, 72.0, 60.0, 9.0);
    rounded_path(cr, 14.0, 20.0, 72.0, 60.0, 9.0);
    let _ = cr.set_source(vgrad(0xFFFFFF, 0.28, 0xFFFFFF, 0.16, 20.0, 80.0));
    let _ = cr.fill();
    rounded_path(cr, 14.0, 20.0, 72.0, 60.0, 9.0);
    set_rgba(cr, 0xFFFFFF, 0.55);
    cr.set_line_width(2.0);
    let _ = cr.stroke();
    circle_path(cr, 22.0, 27.5, 2.6);
    set_rgba(cr, 0xFF6B61, 1.0);
    let _ = cr.fill();
    circle_path(cr, 29.5, 27.5, 2.6);
    set_rgba(cr, 0xFFC23D, 1.0);
    let _ = cr.fill();
    circle_path(cr, 37.0, 27.5, 2.6);
    set_rgba(cr, 0x3CCB5A, 1.0);
    let _ = cr.fill();
    rounded_path(cr, 19.0, 34.0, 30.0, 41.0, 4.5);
    let _ = cr.set_source(vgrad(0xFFFFFF, 1.0, 0xEDEBFF, 1.0, 34.0, 75.0));
    let _ = cr.fill();
    rounded_path(cr, 52.0, 34.0, 29.0, 41.0, 4.5);
    let _ = cr.set_source(vgrad(0xFFFFFF, 0.62, 0xFFFFFF, 0.45, 34.0, 75.0));
    let _ = cr.fill();
    rounded_path(cr, 23.0, 40.0, 18.0, 4.0, 2.0);
    set_rgba(cr, 0xC9C2FF, 1.0);
    let _ = cr.fill();
    rounded_path(cr, 23.0, 48.0, 22.0, 4.0, 2.0);
    set_rgba(cr, 0xDCD7FF, 1.0);
    let _ = cr.fill();
}

fn emoji(cr: &Context, _px: f64) {
    tile(cr, 0xFFCF45, 0xF39C1E, 0.32, 0.14);
    circle_path(cr, 50.0, 53.0, 31.0);
    set_rgba(cr, 0x000000, 0.2);
    let _ = cr.fill();
    circle_path(cr, 50.0, 51.0, 31.0);
    let _ = cr.set_source(vgrad(0xFFF09A, 1.0, 0xFFC83A, 1.0, 20.0, 82.0));
    let _ = cr.fill();
    // Eyes
    let _ = cr.save();
    cr.translate(40.0, 43.0);
    cr.scale(4.0, 6.0);
    circle_path(cr, 0.0, 0.0, 1.0);
    let _ = cr.restore();
    set_rgba(cr, 0x5B3A08, 1.0);
    let _ = cr.fill();
    let _ = cr.save();
    cr.translate(60.0, 43.0);
    cr.scale(4.0, 6.0);
    circle_path(cr, 0.0, 0.0, 1.0);
    let _ = cr.restore();
    set_rgba(cr, 0x5B3A08, 1.0);
    let _ = cr.fill();
    // Smile
    cr.new_path();
    cr.arc(50.0, 52.0, 17.0, PI * 0.18, PI * 0.82);
    set_rgba(cr, 0x5B3A08, 1.0);
    cr.set_line_width(5.5);
    cr.set_line_cap(LineCap::Round);
    let _ = cr.stroke();
    // Cheeks
    for cx in [31.0, 69.0] {
        let _ = cr.save();
        cr.translate(cx, 58.0);
        cr.scale(5.0, 3.0);
        circle_path(cr, 0.0, 0.0, 1.0);
        let _ = cr.restore();
        set_rgba(cr, 0xFF8A5B, 0.35);
        let _ = cr.fill();
    }
}

fn quicklinks(cr: &Context, _px: f64) {
    tile(cr, 0x4AD2F4, 0x1A8BCB, 0.32, 0.14);
    let _ = cr.save();
    rounded_path(cr, 0.0, 0.0, GRID, GRID, TILE_RADIUS);
    cr.clip();
    let glow = RadialGradient::new(28.0, 24.0, 0.0, 28.0, 24.0, 46.0);
    glow.add_color_stop_rgba(0.0, 1.0, 1.0, 1.0, 0.38);
    glow.add_color_stop_rgba(1.0, 1.0, 1.0, 1.0, 0.0);
    let _ = cr.set_source(glow);
    let _ = cr.paint();
    let _ = cr.restore();
    for [lx, ly] in [[39.0, 61.0], [61.0, 39.0]] {
        let _ = cr.save();
        cr.translate(lx, ly);
        cr.rotate(-PI / 4.0);
        rounded_path(cr, -17.0, -10.0, 34.0, 20.0, 10.0);
        set_rgba(cr, 0xFFFFFF, 1.0);
        cr.set_line_width(7.0);
        let _ = cr.stroke();
        let _ = cr.restore();
    }
}

fn notes(cr: &Context, _px: f64) {
    tile(cr, 0xF8D27A, 0xE6A43A, 0.32, 0.14);
    card(cr, 23.0, 15.0, 54.0, 70.0, 7.0, 0xFFFDF6, 0xF7F1E2);
    let _ = cr.save();
    rounded_path(cr, 23.0, 15.0, 54.0, 70.0, 7.0);
    cr.clip();
    cr.rectangle(23.0, 15.0, 54.0, 16.0);
    let _ = cr.set_source(vgrad(0xFFDC4A, 1.0, 0xF9C623, 1.0, 15.0, 31.0));
    let _ = cr.fill();
    let _ = cr.restore();
    line(cr, 31.0, 44.0, 69.0, 44.0, 0xE2D6BD, 1.0, 4.5);
    line(cr, 31.0, 55.0, 69.0, 55.0, 0xE2D6BD, 1.0, 4.5);
    line(cr, 31.0, 66.0, 69.0, 66.0, 0xE2D6BD, 1.0, 4.5);
    line(cr, 31.0, 77.0, 52.0, 77.0, 0xE2D6BD, 1.0, 4.5);
}

fn whats_new(cr: &Context, _px: f64) {
    tile(cr, 0xFF6C8C, 0xC92C7E, 0.32, 0.14);
    for [cx, cy, r] in [[43.0, 57.0, 27.0], [71.0, 29.0, 13.0], [74.0, 70.0, 8.0]] {
        sparkle_path(cr, cx, cy, r);
        let _ = cr.set_source(vgrad(0xFFFFFF, 1.0, 0xFFE3EE, 1.0, cy - r, cy + r));
        let _ = cr.fill();
    }
}

fn timers(cr: &Context, _px: f64) {
    tile(cr, 0xF55E7D, 0xC2234A, 0.32, 0.14);
    rounded_path(cr, 44.0, 12.0, 12.0, 9.0, 2.5);
    let _ = cr.set_source(vgrad(0xFFFFFF, 1.0, 0xF0D3DA, 1.0, 12.0, 21.0));
    let _ = cr.fill();
    circle_path(cr, 50.0, 57.0, 29.0);
    set_rgba(cr, 0x000000, 0.25);
    let _ = cr.fill();
    circle_path(cr, 50.0, 55.0, 29.0);
    let _ = cr.set_source(vgrad(0xFFFFFF, 1.0, 0xEDEDF1, 1.0, 26.0, 84.0));
    let _ = cr.fill();
    line(cr, 50.0, 31.0, 50.0, 35.0, 0x3A3A40, 0.55, 3.5);
    line(cr, 74.0, 55.0, 70.0, 55.0, 0x3A3A40, 0.55, 3.5);
    line(cr, 50.0, 79.0, 50.0, 75.0, 0x3A3A40, 0.55, 3.5);
    line(cr, 26.0, 55.0, 30.0, 55.0, 0x3A3A40, 0.55, 3.5);
    line(cr, 50.0, 55.0, 63.0, 41.0, 0xF2453D, 1.0, 5.0);
    line(cr, 50.0, 55.0, 50.0, 40.0, 0x2C2C30, 1.0, 4.0);
    circle_path(cr, 50.0, 55.0, 4.5);
    set_rgba(cr, 0xF2453D, 1.0);
    let _ = cr.fill();
}
