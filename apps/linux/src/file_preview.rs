//! Split-pane preview card for the Files scope, reusing the clipboard preview card styling.

use std::fs;
use std::io::Read;
use std::path::Path;
use std::time::UNIX_EPOCH;

use gtk4::gdk;
use gtk4::gio;
use gtk4::pango;
use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Image, Label, Orientation, Picture, PolicyType, ScrolledWindow};

use crate::tokens;

const MAX_TEXT_PREVIEW_BYTES: usize = 16 * 1024;
const PREVIEW_ICON_SIZE: i32 = 64;

/// Widgets for the Files scope right-hand inspector pane.
pub struct FilePreviewPane {
    pub divider: GtkBox,
    pub root: GtkBox,
    picture_wrap: ScrolledWindow,
    picture: Picture,
    icon: Image,
    text_scroll: ScrolledWindow,
    text_label: Label,
    info_divider: GtkBox,
    info_header: Label,
    name_label: Label,
    kind_row: (GtkBox, Label),
    size_row: (GtkBox, Label),
    path_row: (GtkBox, Label),
    mod_row: (GtkBox, Label),
}

impl FilePreviewPane {
    pub fn new() -> Self {
        let divider = GtkBox::builder()
            .width_request(tokens::launcher::DIVIDER_WIDTH as i32)
            .vexpand(true)
            .visible(false)
            .css_classes(["flash-clip-divider"])
            .build();

        let root = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .hexpand(true)
            .vexpand(true)
            .visible(false)
            .css_classes(["flash-clip-pane"])
            .build();

        let card = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .hexpand(true)
            .vexpand(true)
            .overflow(gtk4::Overflow::Hidden)
            .css_classes(["flash-clip-card"])
            .build();

        let icon = Image::builder()
            .pixel_size(PREVIEW_ICON_SIZE)
            .halign(Align::Center)
            .valign(Align::Center)
            .hexpand(true)
            .vexpand(true)
            .visible(false)
            .build();
        card.append(&icon);

        let picture = Picture::builder()
            .can_shrink(true)
            .content_fit(gtk4::ContentFit::Contain)
            .hexpand(true)
            .vexpand(true)
            .css_classes(["flash-clip-image"])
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
        card.append(&picture_wrap);

        let text_label = Label::builder()
            .label("")
            .xalign(0.0)
            .yalign(0.0)
            .wrap(true)
            .wrap_mode(pango::WrapMode::WordChar)
            .selectable(true)
            .css_classes(["flash-clip-text", "mono"])
            .build();
        let text_scroll = ScrolledWindow::builder()
            .hscrollbar_policy(PolicyType::Never)
            .vscrollbar_policy(PolicyType::Automatic)
            .overlay_scrolling(true)
            .hexpand(true)
            .vexpand(true)
            .visible(false)
            .css_classes(["flash-list-scroll"])
            .child(&text_label)
            .build();
        card.append(&text_scroll);

        let name_label = Label::builder()
            .label("")
            .xalign(0.0)
            .ellipsize(pango::EllipsizeMode::Middle)
            .width_chars(1)
            .max_width_chars(32)
            .css_classes(["flash-file-preview-name"])
            .build();
        let info_divider = GtkBox::builder()
            .hexpand(true)
            .height_request(tokens::launcher::DIVIDER_WIDTH as i32)
            .css_classes(["flash-clip-info-divider"])
            .build();
        let info_header = Label::builder()
            .label("INFORMATION")
            .xalign(0.0)
            .css_classes(["flash-clip-info-header"])
            .build();

        let kind_row = make_row("Kind");
        let size_row = make_row("Size");
        let mod_row = make_row("Modified");
        let path_row = make_row("Where");

        card.append(&info_divider);
        card.append(&name_label);
        card.append(&info_header);
        card.append(&kind_row.0);
        card.append(&size_row.0);
        card.append(&mod_row.0);
        card.append(&path_row.0);

        root.append(&card);

        Self {
            divider,
            root,
            picture_wrap,
            picture,
            icon,
            text_scroll,
            text_label,
            info_divider,
            info_header,
            name_label,
            kind_row,
            size_row,
            path_row,
            mod_row,
        }
    }

    pub fn set_visible(&self, visible: bool) {
        self.divider.set_visible(visible);
        self.root.set_visible(visible);
    }

    pub fn clear(&self) {
        self.icon.set_visible(false);
        self.picture_wrap.set_visible(false);
        self.picture.set_paintable(None::<&gdk::Paintable>);
        self.text_scroll.set_visible(false);
        self.text_label.set_label("");
        self.info_divider.set_visible(false);
        self.info_header.set_visible(false);
        self.name_label.set_label("");
        self.kind_row.0.set_visible(false);
        self.size_row.0.set_visible(false);
        self.mod_row.0.set_visible(false);
        self.path_row.0.set_visible(false);
    }

    pub fn show_path(&self, path_str: &str) {
        let path = Path::new(path_str);
        if path_str.is_empty() || !path.exists() {
            self.clear();
            return;
        }
        self.info_divider.set_visible(true);
        self.info_header.set_visible(true);
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path_str.to_owned());
        self.name_label.set_label(&name);

        let meta = fs::metadata(path).ok();
        let is_dir = meta.as_ref().is_some_and(fs::Metadata::is_dir);
        let size_str = if is_dir {
            "Folder".to_owned()
        } else {
            meta.as_ref()
                .map(|m| format_bytes(m.len()))
                .unwrap_or_default()
        };
        let mod_str = meta
            .as_ref()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| format_relative_age(d.as_secs()))
            .unwrap_or_default();

        let gfile = gio::File::for_path(path);
        let info = gfile
            .query_info(
                "standard::content-type,standard::icon",
                gio::FileQueryInfoFlags::NONE,
                gio::Cancellable::NONE,
            )
            .ok();
        let mime = info
            .as_ref()
            .and_then(|i| i.content_type())
            .map(|s| s.to_string())
            .unwrap_or_else(|| {
                if is_dir {
                    "inode/directory".to_owned()
                } else {
                    "application/octet-stream".to_owned()
                }
            });

        let home = std::env::var("HOME").unwrap_or_default();
        let parent = path
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        let where_str = if !home.is_empty()
            && let Some(rest) = parent.strip_prefix(&home)
        {
            format!("~{rest}")
        } else {
            parent
        };

        set_row(&self.kind_row, &mime);
        set_row(&self.size_row, &size_str);
        set_row(&self.mod_row, &mod_str);
        set_row(&self.path_row, &where_str);

        self.icon.set_visible(false);
        self.picture_wrap.set_visible(false);
        self.picture.set_paintable(None::<&gdk::Paintable>);
        self.text_scroll.set_visible(false);

        if is_image_mime(&mime) {
            self.picture.set_filename(Some(path));
            self.picture_wrap.set_visible(true);
        } else if !is_dir && let Some(snippet) = read_text_preview(path, &mime) {
            self.text_label.set_label(&snippet);
            self.text_scroll.set_visible(true);
        } else if let Some(gicon) = info.and_then(|i| i.icon()) {
            self.icon.set_from_gicon(&gicon);
            self.icon.set_visible(true);
        } else {
            self.icon.set_icon_name(Some(if is_dir {
                "folder-symbolic"
            } else {
                "text-x-generic-symbolic"
            }));
            self.icon.set_visible(true);
        }
    }
}

fn make_row(key: &str) -> (GtkBox, Label) {
    let row = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .css_classes(["flash-clip-info-row"])
        .build();
    let k = Label::builder()
        .label(key)
        .xalign(0.0)
        .width_request(96) // `ClipboardPreviewMetrics.infoLabelWidth`
        .css_classes(["flash-clip-info-key"])
        .build();
    let v = Label::builder()
        .label("")
        .xalign(1.0)
        .hexpand(true)
        .width_chars(1)
        .max_width_chars(30)
        .ellipsize(pango::EllipsizeMode::Middle)
        .css_classes(["flash-clip-info-val"])
        .build();
    row.append(&k);
    row.append(&v);
    (row, v)
}

fn set_row(row: &(GtkBox, Label), value: &str) {
    row.0.set_visible(!value.is_empty());
    row.1.set_label(value);
}

fn is_image_mime(mime: &str) -> bool {
    mime.starts_with("image/")
}

fn read_text_preview(path: &Path, mime: &str) -> Option<String> {
    let is_text = mime.starts_with("text/")
        || matches!(
            mime,
            "application/json"
                | "application/xml"
                | "application/toml"
                | "application/javascript"
                | "application/x-shellscript"
                | "application/x-rust"
        );
    if !is_text {
        return None;
    }
    let mut f = fs::File::open(path).ok()?;
    let mut buf = vec![0u8; MAX_TEXT_PREVIEW_BYTES];
    let n = f.read(&mut buf).ok()?;
    buf.truncate(n);
    let text = String::from_utf8(buf).ok()?;
    (!text.is_empty()).then_some(text)
}

pub fn format_bytes(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = 1024 * KB;
    const GB: u64 = 1024 * MB;
    if bytes >= GB {
        format!("{:.1} GB", bytes as f64 / GB as f64)
    } else if bytes >= MB {
        format!("{:.1} MB", bytes as f64 / MB as f64)
    } else if bytes >= KB {
        format!("{:.1} KB", bytes as f64 / KB as f64)
    } else {
        format!("{bytes} B")
    }
}

fn format_relative_age(modified_secs: u64) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(modified_secs);
    let diff = now.saturating_sub(modified_secs);
    if diff < 60 {
        "Just now".to_owned()
    } else if diff < 3600 {
        format!("{}m ago", diff / 60)
    } else if diff < 86_400 {
        format!("{}h ago", diff / 3600)
    } else {
        format!("{}d ago", diff / 86_400)
    }
}
