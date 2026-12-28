//! Split-pane Clipboard History preview inspector and kind/tag filter matching
//! `ClipboardPreviewPane.swift`, `ClipTagFilter.swift`, and `PanelContentView+Clipboard.swift`.

use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::Arc;
use std::thread;

use flash_core::Core;
use flash_core::abi::{CLIP_KINDS_FILES, CLIP_KINDS_IMAGE, CLIP_KINDS_TEXT};
use flash_core::plugins::clipboard::{Clip, ClipKind};
use gtk4::gdk;
use gtk4::glib;
use gtk4::pango;
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, DropDown, Image, Label, Orientation, Picture, PolicyType, ScrolledWindow,
    StringList,
};

use crate::icons::IconCache;
use crate::panel::APP_STATE;
use crate::tokens;

/// `ClipboardPreviewMetrics.swift`: `static let maxPreviewCharacters = 16_384`.
const MAX_PREVIEW_CHARS: usize = 16_384;
/// `ClipboardPreviewMetrics.swift`: `static let maxCacheEntries = 32`.
const MAX_CACHE_ENTRIES: usize = 32;
/// `ClipboardPreviewMetrics.swift`: `static let listWidth: CGFloat = 270`.
pub const CLIPBOARD_LIST_WIDTH: i32 = 270;

/// Kind filter options in the clipboard search-row pop-up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipKindFilter {
    AllTypes,
    Text,
    Images,
    Files,
}

impl ClipKindFilter {
    pub const ALL: [Self; 4] = [Self::AllTypes, Self::Text, Self::Images, Self::Files];

    pub fn label(self) -> &'static str {
        match self {
            Self::AllTypes => "All Types",
            Self::Text => "Text",
            Self::Images => "Images",
            Self::Files => "Files",
        }
    }

    pub fn bitmask(self) -> u32 {
        match self {
            Self::AllTypes => 0,
            Self::Text => CLIP_KINDS_TEXT,
            Self::Images => CLIP_KINDS_IMAGE,
            Self::Files => CLIP_KINDS_FILES,
        }
    }
}

#[derive(Debug, Clone)]
pub enum PreviewBody {
    Text { text: String, monospace: bool },
    Color { rgba: [u8; 4], description: String },
    Image { path: String },
    Files(String),
    Empty,
}

#[derive(Debug, Clone)]
pub struct PreviewData {
    pub body: PreviewBody,
    pub app_name: String,
    pub content_type: String,
    pub detail_stats: String,
    pub copied_ago: String,
    pub link_host: String,
}

impl PreviewData {
    pub fn empty() -> Self {
        Self {
            body: PreviewBody::Empty,
            app_name: String::new(),
            content_type: String::new(),
            detail_stats: String::new(),
            copied_ago: String::new(),
            link_host: String::new(),
        }
    }

    pub fn placeholder(title: &str, subtitle: &str) -> Self {
        Self {
            body: if title.is_empty() {
                PreviewBody::Empty
            } else {
                PreviewBody::Text {
                    text: title.to_owned(),
                    monospace: false,
                }
            },
            app_name: if subtitle.is_empty() {
                "Clipboard".to_owned()
            } else {
                subtitle.to_owned()
            },
            content_type: "Clipboard".to_owned(),
            detail_stats: String::new(),
            copied_ago: String::new(),
            link_host: String::new(),
        }
    }

    pub fn from_clip(clip: &Clip, copied_ago: &str, image_dims: Option<(i32, i32)>) -> Self {
        let app_name = if clip.source_app.is_empty() {
            "Clipboard".to_owned()
        } else {
            clip.source_app.clone()
        };
        match clip.kind {
            ClipKind::Text => {
                let trimmed = clip.text.trim();
                if let Some(rgba) = parse_hex_color(trimmed) {
                    let upper = trimmed.to_ascii_uppercase();
                    let desc = format!("{upper}\nrgb({}, {}, {})", rgba[0], rgba[1], rgba[2]);
                    let stats = format!(
                        "{upper} \u{00B7} rgb({}, {}, {})",
                        rgba[0], rgba[1], rgba[2]
                    );
                    return Self {
                        body: PreviewBody::Color {
                            rgba,
                            description: desc,
                        },
                        app_name,
                        content_type: "Color".to_owned(),
                        detail_stats: stats,
                        copied_ago: copied_ago.to_owned(),
                        link_host: String::new(),
                    };
                }
                let display = truncate_preview(&clip.text);
                let char_count = clip.text.chars().count();
                let line_count = clip.text.split('\n').count().max(1);
                let chars_word = if char_count == 1 {
                    "1 char".to_owned()
                } else {
                    format!("{char_count} chars")
                };
                let lines_word = if line_count == 1 {
                    "1 line".to_owned()
                } else {
                    format!("{line_count} lines")
                };
                let is_link = looks_like_url(trimmed);
                let is_code = !is_link && looks_like_code(trimmed);
                let link_host = if is_link {
                    extract_url_host(trimmed)
                } else {
                    String::new()
                };
                let content_type = if is_link {
                    "Link"
                } else if is_code {
                    "Code"
                } else {
                    "Plain Text"
                };
                Self {
                    body: PreviewBody::Text {
                        text: display,
                        monospace: is_code || is_link,
                    },
                    app_name,
                    content_type: content_type.to_owned(),
                    detail_stats: format!("{chars_word} \u{00B7} {lines_word}"),
                    copied_ago: copied_ago.to_owned(),
                    link_host,
                }
            }
            ClipKind::Image => {
                if let Some(ref path) = clip.image_path {
                    let (w, h) = image_dims.unwrap_or((0, 0));
                    let stats = if w > 0 && h > 0 {
                        format!("{w} \u{00D7} {h} px")
                    } else {
                        "Image".to_owned()
                    };
                    return Self {
                        body: PreviewBody::Image {
                            path: path.to_string_lossy().into_owned(),
                        },
                        app_name,
                        content_type: "Image".to_owned(),
                        detail_stats: stats,
                        copied_ago: copied_ago.to_owned(),
                        link_host: String::new(),
                    };
                }
                Self {
                    body: PreviewBody::Text {
                        text: "Image preview unavailable".to_owned(),
                        monospace: false,
                    },
                    app_name,
                    content_type: "Image".to_owned(),
                    detail_stats: "Unavailable".to_owned(),
                    copied_ago: copied_ago.to_owned(),
                    link_host: String::new(),
                }
            }
            ClipKind::Files => {
                let home = std::env::var("HOME").unwrap_or_default();
                let paths: Vec<String> = clip
                    .text
                    .lines()
                    .filter(|l| !l.is_empty())
                    .map(|p| shorten_home(p, &home))
                    .collect();
                let count = paths.len();
                let stats = if count == 1 {
                    "1 file".to_owned()
                } else {
                    format!("{count} files")
                };
                Self {
                    body: PreviewBody::Files(truncate_preview(&paths.join("\n"))),
                    app_name,
                    content_type: "Files".to_owned(),
                    detail_stats: stats,
                    copied_ago: copied_ago.to_owned(),
                    link_host: String::new(),
                }
            }
        }
    }
}

/// Right-hand split-pane inspector widgets plus async cache for Clipboard History.
pub struct ClipboardPreviewPane {
    pub divider: GtkBox,
    pub root: GtkBox,
    link_pill: GtkBox,
    link_host: Label,
    swatch_wrap: ScrolledWindow,
    swatch_pic: Picture,
    picture_wrap: ScrolledWindow,
    picture: Picture,
    text_scroll: ScrolledWindow,
    text_label: Label,
    info_divider: GtkBox,
    info_header: Label,
    app_row: (GtkBox, Label),
    type_row: (GtkBox, Label),
    meta_row: (GtkBox, Label),
    copied_row: (GtkBox, Label),
    pub filter_dropdown: DropDown,
    filter_tags: Vec<String>,
    pub suppress_filter: bool,
    generation: u64,
    cache: HashMap<String, PreviewData>,
    cache_order: VecDeque<String>,
}

impl ClipboardPreviewPane {
    pub fn new(_icons: &IconCache) -> Self {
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

        let link_pill = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .halign(Align::Start)
            .valign(Align::Center)
            .visible(false)
            .css_classes(["flash-clip-link-pill"])
            .build();
        let globe = Image::builder()
            .icon_name("network-workgroup-symbolic")
            .pixel_size(tokens::clipboard::INFO_ICON_SIZE as i32)
            .valign(Align::Center)
            .css_classes(["flash-clip-link-icon"])
            .build();
        let link_host = Label::builder()
            .label("")
            .ellipsize(pango::EllipsizeMode::End)
            .valign(Align::Center)
            .css_classes(["flash-clip-link-host"])
            .build();
        link_pill.append(&globe);
        link_pill.append(&link_host);
        card.append(&link_pill);

        let swatch_pic = Picture::builder()
            .can_shrink(true)
            .content_fit(gtk4::ContentFit::Fill)
            .hexpand(true)
            .vexpand(true)
            .build();
        // Constraining the 1x1 swatch Picture inside a non-scrolling ScrolledWindow breaks GTK's
        // height-for-width aspect feedback loop so color clips cannot resize the preview or panel.
        let swatch_wrap = ScrolledWindow::builder()
            .hscrollbar_policy(PolicyType::Never)
            .vscrollbar_policy(PolicyType::Never)
            .propagate_natural_height(false)
            .propagate_natural_width(false)
            .hexpand(true)
            .vexpand(false)
            .height_request(tokens::clipboard::SWATCH_HEIGHT as i32)
            .visible(false)
            .css_classes(["flash-clip-swatch"])
            .child(&swatch_pic)
            .build();
        card.append(&swatch_wrap);

        let picture = Picture::builder()
            .can_shrink(true)
            .content_fit(gtk4::ContentFit::Contain)
            .hexpand(true)
            .vexpand(true)
            .css_classes(["flash-clip-image"])
            .build();
        // Constraining Picture inside a non-scrolling ScrolledWindow breaks GTK's natural-height
        // feedback loop so tall images shrink inside the card and clear the floating footer capsule.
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
            .css_classes(["flash-clip-text"])
            .build();
        let text_scroll = ScrolledWindow::builder()
            .hscrollbar_policy(PolicyType::Never)
            .vscrollbar_policy(PolicyType::Automatic)
            .propagate_natural_height(false)
            .propagate_natural_width(false)
            .overlay_scrolling(true)
            .hexpand(true)
            .vexpand(true)
            .css_classes(["flash-list-scroll"])
            .child(&text_label)
            .build();
        card.append(&text_scroll);

        let info_divider = GtkBox::builder()
            .hexpand(true)
            .height_request(tokens::launcher::DIVIDER_WIDTH as i32)
            .css_classes(["flash-clip-info-divider"])
            .build();
        card.append(&info_divider);

        let info_header = Label::builder()
            .label("INFORMATION")
            .xalign(0.0)
            .css_classes(["flash-clip-info-header"])
            .build();
        card.append(&info_header);

        let app_row = make_info_row("Application");
        let type_row = make_info_row("Content Type");
        let meta_row = make_info_row("Details");
        let copied_row = make_info_row("Copied");
        card.append(&app_row.0);
        card.append(&type_row.0);
        card.append(&meta_row.0);
        card.append(&copied_row.0);

        root.append(&card);

        let model = StringList::new(&ClipKindFilter::ALL.map(ClipKindFilter::label));
        let filter_dropdown = DropDown::builder()
            .model(&model)
            .selected(0)
            .can_focus(false)
            .valign(Align::Center)
            .visible(false)
            .css_classes(["flash-clip-filter"])
            .build();

        filter_dropdown.connect_selected_notify(|_| {
            APP_STATE.with(|slot| {
                if let Some(rc) = slot.borrow().clone()
                    && let Ok(mut st) = rc.try_borrow_mut()
                {
                    if st.clip_preview.suppress_filter {
                        return;
                    }
                    st.submit_search();
                }
            });
        });

        Self {
            divider,
            root,
            link_pill,
            link_host,
            swatch_wrap,
            swatch_pic,
            picture_wrap,
            picture,
            text_scroll,
            text_label,
            info_divider,
            info_header,
            app_row,
            type_row,
            meta_row,
            copied_row,
            filter_dropdown,
            filter_tags: Vec::new(),
            suppress_filter: false,
            generation: 0,
            cache: HashMap::new(),
            cache_order: VecDeque::new(),
        }
    }

    pub fn set_visible(&self, visible: bool) {
        self.set_preview_visible(visible);
        self.filter_dropdown.set_visible(visible);
    }

    pub fn set_preview_visible(&self, visible: bool) {
        self.divider.set_visible(visible);
        self.root.set_visible(visible);
    }

    pub fn set_tags(&mut self, tags: Vec<String>) {
        let prev_tag = self.selected_tag().map(str::to_owned);
        let prev_idx = self.filter_dropdown.selected() as usize;
        self.filter_tags = tags;

        let mut labels: Vec<String> = ClipKindFilter::ALL
            .iter()
            .map(|k| k.label().to_owned())
            .collect();
        for t in &self.filter_tags {
            labels.push(format!("#{t}"));
        }
        let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
        self.suppress_filter = true;
        self.filter_dropdown
            .set_model(Some(&StringList::new(&refs)));
        if let Some(ref tag) = prev_tag
            && let Some(pos) = self.filter_tags.iter().position(|t| t == tag)
        {
            self.filter_dropdown
                .set_selected((ClipKindFilter::ALL.len() + pos) as u32);
        } else if prev_idx < ClipKindFilter::ALL.len() {
            self.filter_dropdown.set_selected(prev_idx as u32);
        } else {
            self.filter_dropdown.set_selected(0);
        }
        self.suppress_filter = false;
    }

    pub fn is_filtered(&self) -> bool {
        self.filter_dropdown.selected() != 0
    }

    pub fn reset_filter(&mut self) {
        self.suppress_filter = true;
        self.filter_dropdown.set_selected(0);
        self.suppress_filter = false;
    }

    pub fn cycle_filter(&mut self, delta: isize) -> bool {
        let total = ClipKindFilter::ALL.len() + self.filter_tags.len();
        if total == 0 {
            return false;
        }
        let current = self.filter_dropdown.selected() as isize;
        let next = (current + delta).rem_euclid(total as isize) as u32;
        self.filter_dropdown.set_selected(next);
        true
    }

    pub fn selected_clip_kinds(&self) -> u32 {
        let idx = self.filter_dropdown.selected() as usize;
        ClipKindFilter::ALL.get(idx).map_or(0, |k| k.bitmask())
    }

    pub fn selected_tag(&self) -> Option<&str> {
        let idx = self.filter_dropdown.selected() as usize;
        idx.checked_sub(ClipKindFilter::ALL.len())
            .and_then(|t| self.filter_tags.get(t).map(String::as_str))
    }

    pub fn clear_cache(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.cache.clear();
        self.cache_order.clear();
        self.show(&PreviewData::empty());
    }

    pub fn next_generation(&mut self) -> u64 {
        self.generation = self.generation.wrapping_add(1);
        self.generation
    }

    pub fn is_current(&self, token: u64) -> bool {
        self.generation == token
    }

    pub fn cached(&self, id: &str) -> Option<&PreviewData> {
        self.cache.get(id)
    }

    pub fn store(&mut self, id: String, data: PreviewData) {
        self.cache_order.retain(|k| k != &id);
        self.cache_order.push_back(id.clone());
        self.cache.insert(id, data);
        while self.cache_order.len() > MAX_CACHE_ENTRIES {
            if let Some(evicted) = self.cache_order.pop_front() {
                self.cache.remove(&evicted);
            }
        }
    }

    pub fn show(&self, data: &PreviewData) {
        let is_empty = matches!(data.body, PreviewBody::Empty);
        let has_link = !data.link_host.is_empty();
        self.link_pill.set_visible(has_link);
        self.link_host.set_label(&data.link_host);

        self.info_divider.set_visible(!is_empty);
        self.info_header.set_visible(!is_empty);
        set_info_row(
            &self.app_row,
            !is_empty && !data.app_name.is_empty(),
            &data.app_name,
        );
        set_info_row(
            &self.type_row,
            !is_empty && !data.content_type.is_empty(),
            &data.content_type,
        );
        set_info_row(
            &self.meta_row,
            !is_empty && !data.detail_stats.is_empty(),
            &data.detail_stats,
        );
        set_info_row(
            &self.copied_row,
            !is_empty && !data.copied_ago.is_empty(),
            &data.copied_ago,
        );

        match &data.body {
            PreviewBody::Text { text, monospace } => {
                self.swatch_wrap.set_visible(false);
                self.picture_wrap.set_visible(false);
                self.picture.set_paintable(None::<&gdk::Paintable>);
                self.text_scroll.set_visible(true);
                self.text_label.set_label(text);
                if *monospace {
                    self.text_label.add_css_class("mono");
                } else {
                    self.text_label.remove_css_class("mono");
                }
            }
            PreviewBody::Files(text) => {
                self.swatch_wrap.set_visible(false);
                self.picture_wrap.set_visible(false);
                self.picture.set_paintable(None::<&gdk::Paintable>);
                self.text_scroll.set_visible(true);
                self.text_label.set_label(text);
                self.text_label.add_css_class("mono");
            }
            PreviewBody::Color { rgba, description } => {
                self.picture_wrap.set_visible(false);
                self.picture.set_paintable(None::<&gdk::Paintable>);
                let tex = solid_color_texture(*rgba);
                self.swatch_pic.set_paintable(Some(&tex));
                self.swatch_wrap.set_visible(true);
                self.text_scroll.set_visible(true);
                self.text_label.set_label(description);
                self.text_label.add_css_class("mono");
            }
            PreviewBody::Image { path } => {
                self.swatch_wrap.set_visible(false);
                self.text_scroll.set_visible(false);
                self.text_label.set_label("");
                self.picture.set_filename(Some(Path::new(path)));
                self.picture_wrap.set_visible(true);
            }
            PreviewBody::Empty => {
                self.swatch_wrap.set_visible(false);
                self.picture_wrap.set_visible(false);
                self.picture.set_paintable(None::<&gdk::Paintable>);
                self.text_scroll.set_visible(false);
                self.text_label.set_label("");
            }
        }
    }

    pub fn load_async(core: Arc<Core>, id: String, token: u64, copied_ago: String) {
        if let Err(err) = thread::Builder::new()
            .name("flash-clip-preview".to_owned())
            .spawn(move || {
                let Ok(clip) = core.clip_get(&id) else {
                    return;
                };
                let dims = clip.image_path.as_deref().and_then(read_png_dimensions);
                let data = PreviewData::from_clip(&clip, &copied_ago, dims);
                glib::MainContext::default().invoke(move || {
                    crate::panel::with_app_state(move |st| {
                        if st.scope != crate::input::ActiveScope::Clipboard
                            || !st.clip_preview.is_current(token)
                        {
                            return;
                        }
                        st.clip_preview.show(&data);
                        st.clip_preview.store(id, data);
                    });
                });
            })
        {
            eprintln!("flash-linux: failed to start clipboard preview thread: {err}");
        }
    }
}

fn make_info_row(key: &str) -> (GtkBox, Label) {
    let row = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .css_classes(["flash-clip-info-row"])
        .build();
    let key_lbl = Label::builder()
        .label(key)
        .xalign(0.0)
        .width_request(96) // `ClipboardPreviewMetrics.infoLabelWidth`
        .css_classes(["flash-clip-info-key"])
        .build();
    let val_lbl = Label::builder()
        .label("")
        .xalign(1.0)
        .hexpand(true)
        .width_chars(1)
        .max_width_chars(30)
        .ellipsize(pango::EllipsizeMode::End)
        .css_classes(["flash-clip-info-val"])
        .build();
    row.append(&key_lbl);
    row.append(&val_lbl);
    (row, val_lbl)
}

fn set_info_row(row: &(GtkBox, Label), visible: bool, value: &str) {
    row.0.set_visible(visible);
    row.1.set_label(value);
}

fn solid_color_texture(rgba: [u8; 4]) -> gdk::MemoryTexture {
    let bytes = glib::Bytes::from_owned(rgba.to_vec());
    gdk::MemoryTexture::new(1, 1, gdk::MemoryFormat::R8g8b8a8, &bytes, 4)
}

pub fn tags_from_app_tags(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    if let Ok(map) = serde_json::from_str::<HashMap<String, String>>(raw.trim()) {
        let mut keys: Vec<_> = map.keys().collect();
        keys.sort();
        for k in keys {
            for part in map[k].split(',') {
                let tag = part.trim();
                if !tag.is_empty() && seen.insert(tag.to_lowercase()) {
                    out.push(tag.to_owned());
                }
            }
        }
    }
    if seen.insert("json".to_owned()) {
        out.push("json".to_owned());
    }
    out.sort_by_key(|a| a.to_lowercase());
    out
}

pub fn extract_copied_age(subtitle: &str) -> String {
    let trimmed = subtitle.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    for sep in [" \u{2022} ", " \u{00B7} "] {
        if let Some((_, age)) = trimmed.rsplit_once(sep) {
            return age.trim().to_owned();
        }
    }
    trimmed.to_owned()
}

fn truncate_preview(raw: &str) -> String {
    let mut chars = raw.chars();
    let kept: String = chars.by_ref().take(MAX_PREVIEW_CHARS).collect();
    if chars.next().is_some() {
        format!("{kept}\n\n\u{2026}")
    } else {
        kept
    }
}

fn shorten_home(path: &str, home: &str) -> String {
    if !home.is_empty()
        && let Some(rest) = path.strip_prefix(home)
    {
        return format!("~{rest}");
    }
    path.to_owned()
}

fn looks_like_url(trimmed: &str) -> bool {
    !trimmed.is_empty()
        && !trimmed.chars().any(char::is_whitespace)
        && (trimmed.starts_with("https://") || trimmed.starts_with("http://"))
}

fn extract_url_host(url: &str) -> String {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url);
    rest.split(['/', '?', '#']).next().unwrap_or("").to_owned()
}

fn looks_like_code(trimmed: &str) -> bool {
    trimmed.starts_with('{')
        || trimmed.starts_with('[')
        || trimmed.starts_with('<')
        || trimmed.starts_with("import ")
        || trimmed.starts_with("func ")
        || trimmed.starts_with("fn ")
        || trimmed.starts_with("pub fn ")
        || trimmed.starts_with("let ")
        || trimmed.starts_with("struct ")
        || trimmed.starts_with("impl ")
        || trimmed.starts_with("const ")
        || trimmed.starts_with("def ")
        || trimmed.starts_with("SELECT ")
        || trimmed.starts_with("git ")
        || trimmed.starts_with("curl ")
        || trimmed.starts_with("cargo ")
        || trimmed.contains("=>")
        || trimmed.contains("();")
        || trimmed.contains("</")
}

fn parse_hex_color(trimmed: &str) -> Option<[u8; 4]> {
    let hex = trimmed.strip_prefix('#')?;
    match hex.len() {
        6 => Some([
            u8::from_str_radix(&hex[0..2], 16).ok()?,
            u8::from_str_radix(&hex[2..4], 16).ok()?,
            u8::from_str_radix(&hex[4..6], 16).ok()?,
            0xFF,
        ]),
        8 => Some([
            u8::from_str_radix(&hex[0..2], 16).ok()?,
            u8::from_str_radix(&hex[2..4], 16).ok()?,
            u8::from_str_radix(&hex[4..6], 16).ok()?,
            u8::from_str_radix(&hex[6..8], 16).ok()?,
        ]),
        _ => None,
    }
}

fn read_png_dimensions(path: &Path) -> Option<(i32, i32)> {
    use std::io::Read;
    let mut f = std::fs::File::open(path).ok()?;
    let mut hdr = [0u8; 24];
    f.read_exact(&mut hdr).ok()?;
    if &hdr[..8] != b"\x89PNG\r\n\x1a\n" || &hdr[12..16] != b"IHDR" {
        return None;
    }
    let w = u32::from_be_bytes([hdr[16], hdr[17], hdr[18], hdr[19]]) as i32;
    let h = u32::from_be_bytes([hdr[20], hdr[21], hdr[22], hdr[23]]) as i32;
    (w > 0 && h > 0).then_some((w, h))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hex_colors_and_tags_from_settings() {
        assert_eq!(parse_hex_color("#ff6363"), Some([0xff, 0x63, 0x63, 0xff]));
        assert_eq!(parse_hex_color("#11223380"), Some([0x11, 0x22, 0x33, 0x80]));
        assert_eq!(parse_hex_color("not-a-color"), None);
        assert_eq!(
            tags_from_app_tags(r#"{"app.a":"code, work","app.b":"Code"}"#),
            vec!["code", "json", "work"]
        );
    }
}
