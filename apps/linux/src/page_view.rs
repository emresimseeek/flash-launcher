//! General reusable document/page renderer for `flash_pages::model::Document`.
//! Matches `apps/mac/Flash/Sources/FlashKit/Pages/DocumentPane.swift` (`StitchPagesMetrics`):
//! single title inside the document body, optional 38% right metadata sidebar with uppercase labels.

use std::rc::Rc;

use flash_pages::model::{
    DOC_STYLE_CELL, DOC_STYLE_CODE, DOC_STYLE_EMPHASIS, DOC_STYLE_HEADER_CELL,
    DOC_STYLE_META_LABEL, DOC_STYLE_ORDERED, DOC_STYLE_STRIKE, DOC_STYLE_STRONG,
    DOC_STYLE_TASK_DONE, DOC_STYLE_TASK_OPEN, DOC_STYLE_UNDERLINE, DocBlock, DocRun, Document,
};
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, Grid, Label, Orientation, PolicyType, ScrolledWindow, Separator,
};

use crate::tokens;

/// `StitchPagesMetrics.detailMetaGap` (12 pt).
const META_GAP: i32 = 12;
/// `StitchPagesMetrics.detailMetaInnerGap` (4 pt).
const META_INNER_GAP: i32 = 4;

#[derive(Clone)]
pub struct PageCallbacks {
    pub on_copy_all: Rc<dyn Fn(String)>,
    pub on_close: Rc<dyn Fn()>,
}

/// Scrollable rich document surface rendered from `flash_pages::model::Document`.
pub struct PageView {
    pub root: GtkBox,
    content_box: GtkBox,
    meta_divider: GtkBox,
    meta_scroll: ScrolledWindow,
    meta_box: GtkBox,
    copy_btn: Button,
    plain_text: String,
    pub is_open: bool,
    callbacks: PageCallbacks,
}

impl PageView {
    pub fn new(callbacks: PageCallbacks) -> Self {
        let root = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(0)
            .hexpand(true)
            .vexpand(true)
            .visible(false)
            .css_classes(["flash-page-root"])
            .build();

        // Compact navigation bar with Back and Copy Text only — the document title renders once
        // inside the body (`DocBlock::Title`), matching macOS `DocumentPane.swift`.
        let header = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(tokens::space::S as i32)
            .valign(Align::Center)
            .css_classes(["flash-page-topbar"])
            .build();
        let back_btn = Button::builder()
            .label("Back")
            .can_focus(false)
            .css_classes(["flash-pill-btn"])
            .build();
        let spacer = GtkBox::builder().hexpand(true).build();
        let copy_btn = Button::builder()
            .label("Copy Text")
            .can_focus(false)
            .css_classes(["flash-pill-btn"])
            .build();
        header.append(&back_btn);
        header.append(&spacer);
        header.append(&copy_btn);

        let top_div = GtkBox::builder()
            .hexpand(true)
            .height_request(tokens::launcher::DIVIDER_WIDTH as i32)
            .css_classes(["flash-page-topbar-divider"])
            .build();

        let split = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .hexpand(true)
            .vexpand(true)
            .build();

        let content_box = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(tokens::page::BLOCK_GAP as i32)
            .hexpand(true)
            .css_classes(["flash-page-body-content"])
            .build();

        let body_scroll = ScrolledWindow::builder()
            .hscrollbar_policy(PolicyType::Never)
            .vscrollbar_policy(PolicyType::Automatic)
            .overlay_scrolling(true)
            .hexpand(true)
            .vexpand(true)
            .child(&content_box)
            .build();

        let meta_divider = GtkBox::builder()
            .width_request(tokens::launcher::DIVIDER_WIDTH as i32)
            .vexpand(true)
            .visible(false)
            .css_classes(["flash-page-meta-divider"])
            .build();

        let meta_box = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(META_GAP)
            .hexpand(false)
            .css_classes(["flash-page-meta-content"])
            .build();

        // `StitchPagesMetrics.detailBodyFraction = 0.62` => 38% metadata sidebar on 750 pt panel.
        let meta_w = ((tokens::launcher::WIDTH * (1.0 - 0.62)) - tokens::launcher::DIVIDER_WIDTH)
            .round() as i32;
        let meta_scroll = ScrolledWindow::builder()
            .hscrollbar_policy(PolicyType::Never)
            .vscrollbar_policy(PolicyType::Automatic)
            .overlay_scrolling(true)
            .width_request(meta_w)
            .hexpand(false)
            .vexpand(true)
            .visible(false)
            .css_classes(["flash-page-meta-sidebar"])
            .child(&meta_box)
            .build();

        split.append(&body_scroll);
        split.append(&meta_divider);
        split.append(&meta_scroll);

        root.append(&header);
        root.append(&top_div);
        root.append(&split);

        let cb_close = callbacks.on_close.clone();
        back_btn.connect_clicked(move |_| {
            let cb = cb_close.clone();
            glib::idle_add_local_once(move || cb());
        });

        Self {
            root,
            content_box,
            meta_divider,
            meta_scroll,
            meta_box,
            copy_btn,
            plain_text: String::new(),
            is_open: false,
            callbacks,
        }
    }

    pub fn show_document(&mut self, doc: &Document) {
        while let Some(child) = self.content_box.first_child() {
            self.content_box.remove(&child);
        }
        while let Some(child) = self.meta_box.first_child() {
            self.meta_box.remove(&child);
        }
        let (plain, meta_pairs) = render_document_blocks(&self.content_box, doc);

        // Populate 38% Stitch metadata sidebar (`DocumentPane.swift`).
        let has_meta = !meta_pairs.is_empty();
        for (idx, (key, val)) in meta_pairs.into_iter().enumerate() {
            if idx > 0 {
                self.meta_box.append(
                    &GtkBox::builder()
                        .hexpand(true)
                        .height_request(tokens::launcher::DIVIDER_WIDTH as i32)
                        .css_classes(["flash-page-meta-rule"])
                        .build(),
                );
            }
            let block = GtkBox::builder()
                .orientation(Orientation::Vertical)
                .spacing(META_INNER_GAP)
                .build();
            block.append(
                &Label::builder()
                    .label(key.to_uppercase())
                    .xalign(0.0)
                    .css_classes(["flash-page-meta-key"])
                    .build(),
            );
            let lower = val.to_ascii_lowercase();
            let positive = lower.contains("passed") || lower.contains("ready") || lower == "open";
            block.append(
                &Label::builder()
                    .label(val)
                    .xalign(0.0)
                    .wrap(true)
                    .selectable(true)
                    .css_classes(if positive {
                        vec!["flash-page-meta-val", "positive"]
                    } else {
                        vec!["flash-page-meta-val"]
                    })
                    .build(),
            );
            self.meta_box.append(&block);
        }
        self.meta_divider.set_visible(has_meta);
        self.meta_scroll.set_visible(has_meta);
        if has_meta {
            let set_meta_width = |meta: &ScrolledWindow, width_px: i32| {
                let meta_w = ((f64::from(width_px) * (1.0 - 0.62))
                    - tokens::launcher::DIVIDER_WIDTH)
                    .round() as i32;
                meta.set_width_request(meta_w);
            };
            let panel_w = self.root.width();
            if panel_w > 0 {
                set_meta_width(&self.meta_scroll, panel_w);
            } else {
                set_meta_width(&self.meta_scroll, tokens::launcher::WIDTH as i32);
                let meta_ref = self.meta_scroll.clone();
                self.root.add_tick_callback(move |w, _| {
                    let allocated = w.width();
                    if allocated > 0 {
                        set_meta_width(&meta_ref, allocated);
                        glib::ControlFlow::Break
                    } else {
                        glib::ControlFlow::Continue
                    }
                });
            }
        }

        self.plain_text = plain.clone();
        self.copy_btn.set_sensitive(!plain.is_empty());

        let cb_copy = self.callbacks.on_copy_all.clone();
        let new_copy = Button::builder()
            .label("Copy Text")
            .can_focus(false)
            .sensitive(!plain.is_empty())
            .css_classes(["flash-pill-btn"])
            .build();
        new_copy.connect_clicked(move |_| {
            let text = plain.clone();
            let cb = cb_copy.clone();
            glib::idle_add_local_once(move || cb(text));
        });
        if let Some(parent) = self
            .copy_btn
            .parent()
            .and_then(|p| p.downcast::<GtkBox>().ok())
        {
            parent.remove(&self.copy_btn);
            parent.append(&new_copy);
            self.copy_btn = new_copy;
        }

        self.root.set_visible(true);
        self.is_open = true;
    }

    pub fn close(&mut self) {
        self.is_open = false;
        self.root.set_visible(false);
        while let Some(child) = self.content_box.first_child() {
            self.content_box.remove(&child);
        }
        while let Some(child) = self.meta_box.first_child() {
            self.meta_box.remove(&child);
        }
        self.meta_divider.set_visible(false);
        self.meta_scroll.set_visible(false);
        self.plain_text.clear();
    }
}

/// Renders compiled Markdown/document blocks into `container`, returning the joined plain text
/// and any `(label, value)` metadata pairs.
pub(crate) fn render_document_blocks(
    container: &GtkBox,
    doc: &Document,
) -> (String, Vec<(String, String)>) {
    let mut plain = String::new();
    let mut meta_pairs: Vec<(String, String)> = Vec::new();

    // Group consecutive runs sharing the same `block_no`.
    let mut i = 0usize;
    let mut pending_table: Vec<Vec<(String, bool)>> = Vec::new();
    while i < doc.runs.len() {
        let block_no = doc.runs[i].block_no;
        let block = doc.runs[i].block;
        let level = doc.runs[i].level;
        let number = doc.runs[i].number;
        let start = i;
        while i < doc.runs.len() && doc.runs[i].block_no == block_no {
            i += 1;
        }
        let runs = &doc.runs[start..i];

        if block == DocBlock::TableRow {
            let mut cells = Vec::new();
            for run in runs {
                let is_header = run.style & DOC_STYLE_HEADER_CELL != 0;
                if (run.style & DOC_STYLE_CELL != 0) || is_header || cells.is_empty() {
                    cells.push((run.text.clone(), is_header));
                } else if let Some(last) = cells.last_mut() {
                    last.0.push_str(&run.text);
                }
            }
            pending_table.push(cells);
            continue;
        }
        if !pending_table.is_empty() {
            container.append(&build_table(&pending_table));
            pending_table.clear();
        }

        let text_joined: String = runs.iter().map(|r| r.text.as_str()).collect();
        if !plain.is_empty() {
            plain.push('\n');
        }
        plain.push_str(&text_joined);

        match block {
            DocBlock::Title => {
                container.append(&styled_label(runs, &["flash-page-title"]));
            }
            DocBlock::Heading => {
                let class = match level {
                    1 => "flash-page-h1",
                    2 => "flash-page-h2",
                    _ => "flash-page-h3",
                };
                container.append(&styled_label(runs, &[class]));
            }
            DocBlock::Meta => {
                let label_text: String = runs
                    .iter()
                    .filter(|r| r.style & DOC_STYLE_META_LABEL != 0)
                    .map(|r| r.text.as_str())
                    .collect();
                let val_text: String = runs
                    .iter()
                    .filter(|r| r.style & DOC_STYLE_META_LABEL == 0)
                    .map(|r| r.text.as_str())
                    .collect();
                meta_pairs.push((label_text, val_text));
            }
            DocBlock::Paragraph => {
                container.append(&styled_label(runs, &["flash-page-body"]));
            }
            DocBlock::Quote => {
                let q = GtkBox::builder()
                    .orientation(Orientation::Vertical)
                    .margin_start(
                        (level.saturating_sub(1) as i32) * tokens::page::LIST_INDENT as i32,
                    )
                    .css_classes(["flash-page-quote"])
                    .build();
                q.append(&styled_label(runs, &["flash-page-body"]));
                container.append(&q);
            }
            DocBlock::ListItem => {
                let row = GtkBox::builder()
                    .orientation(Orientation::Horizontal)
                    .spacing(tokens::space::S as i32)
                    .margin_start(
                        (level.saturating_sub(1) as i32) * tokens::page::LIST_INDENT as i32,
                    )
                    .build();
                let style0 = runs.first().map_or(0, |r| r.style);
                let marker = if style0 & DOC_STYLE_TASK_DONE != 0 {
                    "\u{2611}".to_owned()
                } else if style0 & DOC_STYLE_TASK_OPEN != 0 {
                    "\u{2610}".to_owned()
                } else if style0 & DOC_STYLE_ORDERED != 0 {
                    format!("{number}.")
                } else {
                    "\u{2022}".to_owned()
                };
                row.append(
                    &Label::builder()
                        .label(marker)
                        .valign(Align::Start)
                        .css_classes(["flash-page-body"])
                        .build(),
                );
                row.append(&styled_label(runs, &["flash-page-body"]));
                container.append(&row);
            }
            DocBlock::Code => {
                let lbl = Label::builder()
                    .label(text_joined)
                    .xalign(0.0)
                    .wrap(true)
                    .selectable(true)
                    .css_classes(["flash-page-code"])
                    .build();
                container.append(&lbl);
            }
            DocBlock::Rule => {
                container.append(&Separator::new(Orientation::Horizontal));
            }
            DocBlock::Image | DocBlock::Attachment => {
                let lbl = Label::builder()
                    .label(format!("[{text_joined}]"))
                    .xalign(0.0)
                    .css_classes(["flash-page-meta-key"])
                    .build();
                container.append(&lbl);
            }
            DocBlock::TableRow => {}
        }
    }
    if !pending_table.is_empty() {
        container.append(&build_table(&pending_table));
    }
    (plain, meta_pairs)
}

fn styled_label(runs: &[DocRun], classes: &[&str]) -> Label {
    let mut markup = String::new();
    for run in runs {
        let mut chunk = glib::markup_escape_text(&run.text).to_string();
        if run.style & DOC_STYLE_CODE != 0 {
            chunk = format!("<tt>{chunk}</tt>");
        }
        if run.style & DOC_STYLE_STRONG != 0 {
            chunk = format!("<b>{chunk}</b>");
        }
        if run.style & DOC_STYLE_EMPHASIS != 0 {
            chunk = format!("<i>{chunk}</i>");
        }
        if run.style & DOC_STYLE_UNDERLINE != 0 {
            chunk = format!("<u>{chunk}</u>");
        }
        if run.style & DOC_STYLE_STRIKE != 0 {
            chunk = format!("<s>{chunk}</s>");
        }
        markup.push_str(&chunk);
    }
    Label::builder()
        .use_markup(true)
        .label(markup)
        .xalign(0.0)
        .wrap(true)
        .hexpand(true)
        .selectable(true)
        .css_classes(classes.to_vec())
        .build()
}

fn build_table(rows: &[Vec<(String, bool)>]) -> Grid {
    let grid = Grid::builder()
        .column_spacing(tokens::space::S as i32)
        .row_spacing(0)
        .hexpand(true)
        .build();
    for (r_idx, cells) in rows.iter().enumerate() {
        for (c_idx, (text, is_header)) in cells.iter().enumerate() {
            let classes = if *is_header {
                vec!["flash-page-table-cell", "flash-page-table-header"]
            } else {
                vec!["flash-page-table-cell"]
            };
            let lbl = Label::builder()
                .label(text)
                .xalign(0.0)
                .hexpand(true)
                .css_classes(classes)
                .build();
            grid.attach(&lbl, c_idx as i32, r_idx as i32, 1, 1);
        }
    }
    grid
}
