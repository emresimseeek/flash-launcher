//! File metadata `Show Info` view and larger built-in `Quick Look` preview overlay.

use std::fs;
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use gtk4::gdk;
use gtk4::gio;
use gtk4::glib;
use gtk4::pango;
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, GestureClick, Image, Label, Orientation, Picture, PolicyType,
    ScrolledWindow,
};

use crate::panel::with_app_state;

const OUTER_PAD: i32 = 16;
const INFO_CARD_WIDTH: i32 = 440;
const MAX_QUICKLOOK_TEXT_BYTES: usize = 64 * 1024;
const PREVIEW_ICON_SIZE: i32 = 72;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InfoOverlayKind {
    None,
    ShowInfo,
    QuickLook,
}

pub struct InfoOverlay {
    pub info_root: GtkBox,
    info_name: Label,
    info_kind_val: Label,
    info_mime_val: Label,
    info_size_val: Label,
    info_perms_val: Label,
    info_mod_val: Label,
    info_created_val: Label,
    info_target_row: GtkBox,
    info_target_val: Label,
    info_path_val: Label,

    pub ql_root: GtkBox,
    ql_name: Label,
    ql_meta: Label,
    ql_picture_wrap: ScrolledWindow,
    ql_picture: Picture,
    ql_text_scroll: ScrolledWindow,
    ql_text: Label,
    ql_icon: Image,
    ql_path: Option<String>,

    pub active: InfoOverlayKind,
}

impl InfoOverlay {
    pub fn new() -> Self {
        let (
            info_root,
            info_name,
            info_kind_val,
            info_mime_val,
            info_size_val,
            info_perms_val,
            info_mod_val,
            info_created_val,
            info_target_row,
            info_target_val,
            info_path_val,
        ) = build_info_overlay();
        let (
            ql_root,
            ql_name,
            ql_meta,
            ql_picture_wrap,
            ql_picture,
            ql_text_scroll,
            ql_text,
            ql_icon,
        ) = build_quicklook_overlay();
        Self {
            info_root,
            info_name,
            info_kind_val,
            info_mime_val,
            info_size_val,
            info_perms_val,
            info_mod_val,
            info_created_val,
            info_target_row,
            info_target_val,
            info_path_val,
            ql_root,
            ql_name,
            ql_meta,
            ql_picture_wrap,
            ql_picture,
            ql_text_scroll,
            ql_text,
            ql_icon,
            ql_path: None,
            active: InfoOverlayKind::None,
        }
    }

    pub fn is_open(&self) -> bool {
        self.active != InfoOverlayKind::None
    }

    pub fn hide_all(&mut self) {
        self.active = InfoOverlayKind::None;
        self.ql_path = None;
        self.info_root.set_visible(false);
        self.ql_root.set_visible(false);
        self.ql_picture.set_paintable(None::<&gdk::Paintable>);
    }

    pub fn open_info(&mut self, path_str: &str) {
        self.hide_all();
        let path = Path::new(path_str);
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path_str.to_owned());
        self.info_name.set_label(&name);
        let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
        let display_path = format_display_path(path_str, home.as_deref());
        self.info_path_val.set_label(&display_path);

        let symlink_meta = fs::symlink_metadata(path).ok();
        let meta = fs::metadata(path).ok();
        let is_symlink = symlink_meta
            .as_ref()
            .is_some_and(|m| m.file_type().is_symlink());
        let is_dir = meta.as_ref().is_some_and(fs::Metadata::is_dir);

        let kind_text = if is_symlink && is_dir {
            "Symbolic link to folder"
        } else if is_symlink {
            "Symbolic link"
        } else if is_dir {
            "Folder"
        } else {
            "File"
        };
        self.info_kind_val.set_label(kind_text);

        let mime = gio::File::for_path(path)
            .query_info(
                gio::FILE_ATTRIBUTE_STANDARD_CONTENT_TYPE,
                gio::FileQueryInfoFlags::NONE,
                gio::Cancellable::NONE,
            )
            .ok()
            .and_then(|info| info.content_type())
            .map(|s| s.to_string())
            .unwrap_or_else(|| {
                if is_dir {
                    "inode/directory".to_owned()
                } else {
                    "application/octet-stream".to_owned()
                }
            });
        self.info_mime_val.set_label(&mime);

        let size_text = if is_dir {
            match fs::read_dir(path) {
                Ok(entries) => {
                    let count = entries.take(10_000).count();
                    if count == 1 {
                        "1 item".to_owned()
                    } else if count >= 10_000 {
                        "10,000+ items".to_owned()
                    } else {
                        format!("{count} items")
                    }
                }
                Err(_) => "Folder".to_owned(),
            }
        } else {
            meta.as_ref()
                .map(|m| {
                    let bytes = m.len();
                    if bytes >= 1024 {
                        format!("{} ({bytes} bytes)", format_bytes(bytes))
                    } else {
                        format_bytes(bytes)
                    }
                })
                .unwrap_or_else(|| "Unknown".to_owned())
        };
        self.info_size_val.set_label(&size_text);

        let perms_text = meta
            .as_ref()
            .map(|m| {
                let mode = m.permissions().mode();
                format!("{} ({:04o})", format_mode(mode, is_dir), mode & 0o7777)
            })
            .unwrap_or_else(|| "Unknown".to_owned());
        self.info_perms_val.set_label(&perms_text);

        let mod_text = meta
            .as_ref()
            .and_then(|m| m.modified().ok())
            .map(format_system_time)
            .unwrap_or_else(|| "Unknown".to_owned());
        self.info_mod_val.set_label(&mod_text);

        let created_text = meta
            .as_ref()
            .and_then(|m| m.created().ok())
            .map(format_system_time)
            .unwrap_or_else(|| "Unavailable".to_owned());
        self.info_created_val.set_label(&created_text);

        if is_symlink && let Ok(target) = fs::read_link(path) {
            self.info_target_val.set_label(&target.to_string_lossy());
            self.info_target_row.set_visible(true);
        } else {
            self.info_target_row.set_visible(false);
        }

        self.active = InfoOverlayKind::ShowInfo;
        self.info_root.set_visible(true);
    }

    pub fn open_quicklook(&mut self, path_str: &str) {
        self.hide_all();
        let path = Path::new(path_str);
        if !path.exists() {
            return;
        }
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path_str.to_owned());
        self.ql_name.set_label(&name);
        self.ql_path = Some(path_str.to_owned());

        let meta = fs::metadata(path).ok();
        let is_dir = meta.as_ref().is_some_and(fs::Metadata::is_dir);
        let size = meta.as_ref().map_or(0, fs::Metadata::len);
        self.ql_meta.set_label(&if is_dir {
            "Folder".to_owned()
        } else {
            format_bytes(size)
        });

        self.ql_picture_wrap.set_visible(false);
        self.ql_text_scroll.set_visible(false);
        self.ql_icon.set_visible(false);

        if !is_dir && is_image_ext(path) {
            if let Ok(bytes) = fs::read(path)
                && let Ok(tex) = gdk::Texture::from_bytes(&glib::Bytes::from_owned(bytes))
            {
                self.ql_meta.set_label(&format!(
                    "{} \u{00d7} {} \u{00b7} {}",
                    tex.width(),
                    tex.height(),
                    format_bytes(size)
                ));
                self.ql_picture.set_paintable(Some(&tex));
                self.ql_picture_wrap.set_visible(true);
            } else {
                self.ql_icon.set_icon_name(Some("image-x-generic-symbolic"));
                self.ql_icon.set_visible(true);
            }
        } else if !is_dir && let Some(text) = read_utf8_prefix(path, MAX_QUICKLOOK_TEXT_BYTES) {
            self.ql_text.set_label(&text);
            self.ql_text_scroll.set_visible(true);
        } else {
            self.ql_icon.set_icon_name(Some(if is_dir {
                "folder-symbolic"
            } else {
                "text-x-generic-symbolic"
            }));
            self.ql_icon.set_visible(true);
        }

        self.active = InfoOverlayKind::QuickLook;
        self.ql_root.set_visible(true);
    }

    pub fn current_ql_path(&self) -> Option<String> {
        self.ql_path.clone()
    }
}

fn absorb_clicks(widget: &impl IsA<gtk4::Widget>) {
    let click = GestureClick::new();
    click.set_propagation_phase(gtk4::PropagationPhase::Bubble);
    click.connect_pressed(|g, _, _, _| {
        g.set_state(gtk4::EventSequenceState::Claimed);
    });
    widget.add_controller(click);
}

fn make_info_row(title: &str) -> (GtkBox, Label) {
    let row = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(12)
        .hexpand(true)
        .build();
    let k = Label::builder()
        .label(title)
        .xalign(0.0)
        .yalign(0.0)
        .css_classes(["flash-info-key"])
        .build();
    let v = Label::builder()
        .label("")
        .xalign(0.0)
        .yalign(0.0)
        .hexpand(true)
        .wrap(true)
        .wrap_mode(pango::WrapMode::WordChar)
        .selectable(true)
        .width_chars(1)
        .max_width_chars(40)
        .css_classes(["flash-info-val", "mono"])
        .build();
    row.append(&k);
    row.append(&v);
    (row, v)
}

#[allow(clippy::type_complexity)]
fn build_info_overlay() -> (
    GtkBox,
    Label,
    Label,
    Label,
    Label,
    Label,
    Label,
    Label,
    GtkBox,
    Label,
    Label,
) {
    let root = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .halign(Align::Fill)
        .valign(Align::Fill)
        .hexpand(true)
        .vexpand(true)
        .visible(false)
        .css_classes(["flash-overlay-scrim"])
        .build();
    let scrim_click = GestureClick::new();
    scrim_click.connect_pressed(|g, _, _, _| {
        g.set_state(gtk4::EventSequenceState::Claimed);
        with_app_state(|st| st.close_overlays());
    });
    root.add_controller(scrim_click);

    let card = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(6)
        .width_request(INFO_CARD_WIDTH)
        .halign(Align::Center)
        .valign(Align::Center)
        .vexpand(true)
        .css_classes(["flash-overlay-card"])
        .build();
    absorb_clicks(&card);

    let top = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .hexpand(true)
        .build();
    let eyebrow = Label::builder()
        .label("FILE INFO")
        .xalign(0.0)
        .hexpand(true)
        .css_classes(["flash-overlay-eyebrow"])
        .build();
    let esc_hint = Label::builder()
        .label("Esc Close")
        .xalign(1.0)
        .css_classes(["flash-overlay-hint"])
        .build();
    top.append(&eyebrow);
    top.append(&esc_hint);

    let name = Label::builder()
        .label("")
        .xalign(0.0)
        .ellipsize(pango::EllipsizeMode::Middle)
        .width_chars(1)
        .max_width_chars(38)
        .css_classes(["flash-overlay-title"])
        .build();

    let div = GtkBox::builder()
        .hexpand(true)
        .css_classes(["flash-info-divider"])
        .build();

    let (kind_row, kind_val) = make_info_row("Kind");
    let (mime_row, mime_val) = make_info_row("MIME Type");
    let (size_row, size_val) = make_info_row("Size");
    let (perms_row, perms_val) = make_info_row("Permissions");
    let (mod_row, mod_val) = make_info_row("Modified");
    let (created_row, created_val) = make_info_row("Created");
    let (target_row, target_val) = make_info_row("Target");
    target_row.set_visible(false);
    let (path_row, path_val) = make_info_row("Location");

    card.append(&top);
    card.append(&name);
    card.append(&div);
    card.append(&kind_row);
    card.append(&mime_row);
    card.append(&size_row);
    card.append(&perms_row);
    card.append(&mod_row);
    card.append(&created_row);
    card.append(&target_row);
    card.append(&path_row);
    root.append(&card);

    (
        root,
        name,
        kind_val,
        mime_val,
        size_val,
        perms_val,
        mod_val,
        created_val,
        target_row,
        target_val,
        path_val,
    )
}

#[allow(clippy::type_complexity)]
fn build_quicklook_overlay() -> (
    GtkBox,
    Label,
    Label,
    ScrolledWindow,
    Picture,
    ScrolledWindow,
    Label,
    Image,
) {
    let root = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .hexpand(true)
        .vexpand(true)
        .visible(false)
        .css_classes(["flash-overlay-backdrop"])
        .build();
    absorb_clicks(&root);

    let card = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .hexpand(true)
        .vexpand(true)
        .margin_start(OUTER_PAD)
        .margin_end(OUTER_PAD)
        .margin_top(OUTER_PAD)
        .margin_bottom(OUTER_PAD)
        .overflow(gtk4::Overflow::Hidden)
        .css_classes(["flash-overlay-card-flush"])
        .build();

    let header = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(8)
        .hexpand(true)
        .css_classes(["flash-quicklook-header"])
        .build();
    let name = Label::builder()
        .label("")
        .xalign(0.0)
        .hexpand(true)
        .ellipsize(pango::EllipsizeMode::Middle)
        .width_chars(1)
        .max_width_chars(48)
        .css_classes(["flash-overlay-title"])
        .build();
    let meta = Label::builder()
        .label("")
        .xalign(1.0)
        .css_classes(["flash-overlay-stats"])
        .build();
    let open_btn = Button::builder()
        .label("Open")
        .can_focus(false)
        .css_classes(["flash-pill-btn"])
        .build();
    open_btn.connect_clicked(|_| with_app_state(|st| st.open_quicklook_target()));
    let close_btn = Button::builder()
        .label("Close")
        .can_focus(false)
        .css_classes(["flash-pill-btn"])
        .build();
    close_btn.connect_clicked(|_| with_app_state(|st| st.close_overlays()));
    header.append(&name);
    header.append(&meta);
    header.append(&open_btn);
    header.append(&close_btn);

    let picture = Picture::builder()
        .can_shrink(true)
        .content_fit(gtk4::ContentFit::Contain)
        .hexpand(true)
        .vexpand(true)
        .build();
    let picture_wrap = ScrolledWindow::builder()
        .hscrollbar_policy(PolicyType::Never)
        .vscrollbar_policy(PolicyType::Never)
        .propagate_natural_height(false)
        .propagate_natural_width(false)
        .hexpand(true)
        .vexpand(true)
        .visible(false)
        .child(&picture)
        .build();

    let text = Label::builder()
        .label("")
        .xalign(0.0)
        .yalign(0.0)
        .wrap(true)
        .wrap_mode(pango::WrapMode::WordChar)
        .selectable(true)
        .css_classes(["flash-quicklook-text", "mono"])
        .build();
    let text_scroll = ScrolledWindow::builder()
        .hscrollbar_policy(PolicyType::Never)
        .vscrollbar_policy(PolicyType::Automatic)
        .overlay_scrolling(true)
        .hexpand(true)
        .vexpand(true)
        .visible(false)
        .child(&text)
        .build();

    let icon = Image::builder()
        .pixel_size(PREVIEW_ICON_SIZE)
        .halign(Align::Center)
        .valign(Align::Center)
        .hexpand(true)
        .vexpand(true)
        .visible(false)
        .build();

    card.append(&header);
    card.append(&picture_wrap);
    card.append(&text_scroll);
    card.append(&icon);
    root.append(&card);

    (
        root,
        name,
        meta,
        picture_wrap,
        picture,
        text_scroll,
        text,
        icon,
    )
}

fn is_image_ext(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "webp" | "gif" | "svg" | "bmp"
            )
        })
}

fn read_utf8_prefix(path: &Path, limit: usize) -> Option<String> {
    let mut file = fs::File::open(path).ok()?;
    let mut buf = vec![0u8; limit];
    let n = file.read(&mut buf).ok()?;
    buf.truncate(n);
    if buf.contains(&0) {
        return None;
    }
    String::from_utf8(buf).ok()
}

fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.1} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else if bytes == 1 {
        "1 byte".to_owned()
    } else {
        format!("{bytes} bytes")
    }
}

fn format_mode(mode: u32, is_dir: bool) -> String {
    let mut s = String::with_capacity(10);
    s.push(if is_dir { 'd' } else { '-' });
    for shift in [6, 3, 0] {
        let bits = (mode >> shift) & 0o7;
        s.push(if bits & 4 != 0 { 'r' } else { '-' });
        s.push(if bits & 2 != 0 { 'w' } else { '-' });
        s.push(if bits & 1 != 0 { 'x' } else { '-' });
    }
    s
}

fn format_system_time(time: SystemTime) -> String {
    let Ok(dur) = time.duration_since(UNIX_EPOCH) else {
        return "Before 1970".to_owned();
    };
    let secs = dur.as_secs() as i64;
    if let Ok(dt) = glib::DateTime::from_unix_local(secs)
        && let Ok(s) = dt.format("%Y-%m-%d %H:%M")
    {
        return s.to_string();
    }
    format!("{secs}s")
}

/// Shortens paths inside `home` to `~/...` while respecting directory boundaries.
pub fn format_display_path(path_str: &str, home: Option<&Path>) -> String {
    let Some(home) = home else {
        return path_str.to_owned();
    };
    let home_str = home.to_string_lossy();
    let trimmed = home_str.trim_end_matches('/');
    if trimmed.is_empty() {
        return path_str.to_owned();
    }
    if path_str == trimmed {
        "~".to_owned()
    } else if let Some(rest) = path_str.strip_prefix(trimmed)
        && rest.starts_with('/')
    {
        format!("~{rest}")
    } else {
        path_str.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_paths_under_home_with_tilde() {
        let home = Path::new("/home/ada");
        assert_eq!(format_display_path("/home/ada", Some(home)), "~");
        assert_eq!(
            format_display_path("/home/ada/docs/notes.md", Some(home)),
            "~/docs/notes.md"
        );
        assert_eq!(
            format_display_path("/home/ada2/notes.md", Some(home)),
            "/home/ada2/notes.md"
        );
        assert_eq!(format_display_path("/tmp/a", Some(home)), "/tmp/a");
    }
}
