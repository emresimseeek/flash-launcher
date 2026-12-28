//! Lightweight launcher overlays matching macOS `ClipRenameView.swift`, `ClipEditorView.swift`,
//! `QRCodeView.swift`, plus inline Save as Snippet / Save as Quicklink cards.

use flash_core::qr;
use gtk4::gdk;
use gtk4::glib;
use gtk4::pango;
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, Entry, EventControllerKey, GestureClick, Label, Orientation,
    Picture, PolicyType, ScrolledWindow, TextBuffer, TextView,
};

use crate::panel::with_app_state;
use crate::qr_media;

/// `StitchClipArgsMetrics.outerPad` (16 pt).
const OUTER_PAD: i32 = 16;
/// `StitchClipArgsMetrics.splitGap` (16 pt).
const SPLIT_GAP: i32 = 16;
/// `StitchClipArgsMetrics.qrCardWidth` (216 pt).
const QR_CARD_WIDTH: i32 = 216;
/// `StitchClipArgsMetrics.qrPlateSize` (144 pt).
const QR_PLATE_SIZE: i32 = 144;
/// `StitchClipArgsMetrics.qrPlatePad` (10 pt).
const QR_PLATE_PAD: i32 = 10;
/// `StitchClipArgsMetrics.standaloneCardWidth` (340 pt).
const STANDALONE_CARD_WIDTH: i32 = 340;

/// Which modal clip/save overlay is currently active inside the launcher panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipOverlayKind {
    None,
    Rename,
    Editor,
    SaveSnippet,
    SaveQuicklink,
}

#[derive(Debug, Clone)]
pub struct SaveDraft {
    pub is_quicklink: bool,
    pub target_or_text: String,
}

/// Manages all clip and save-record overlays attached to `list_overlay`.
pub struct ClipOverlays {
    pub rename_root: GtkBox,
    pub rename_entry: Entry,
    rename_clip_id: Option<String>,

    pub editor_root: GtkBox,
    pub editor_view: TextView,
    editor_buffer: TextBuffer,
    editor_stats: Label,
    editor_qr_type: Label,
    editor_qr_picture: Picture,
    editor_qr_caption: Label,

    pub save_root: GtkBox,
    save_eyebrow: Label,
    save_name_entry: Entry,
    save_second_label: Label,
    save_second_entry: Entry,
    save_preview_label: Label,
    save_draft: Option<SaveDraft>,

    pub active: ClipOverlayKind,
}

impl ClipOverlays {
    pub fn new() -> Self {
        let (rename_root, rename_entry) = build_rename_overlay();
        let (
            editor_root,
            editor_view,
            editor_buffer,
            editor_stats,
            editor_qr_type,
            editor_qr_picture,
            editor_qr_caption,
        ) = build_editor_overlay();
        let (
            save_root,
            save_eyebrow,
            save_name_entry,
            save_second_label,
            save_second_entry,
            save_preview_label,
        ) = build_save_overlay();

        Self {
            rename_root,
            rename_entry,
            rename_clip_id: None,
            editor_root,
            editor_view,
            editor_buffer,
            editor_stats,
            editor_qr_type,
            editor_qr_picture,
            editor_qr_caption,
            save_root,
            save_eyebrow,
            save_name_entry,
            save_second_label,
            save_second_entry,
            save_preview_label,
            save_draft: None,
            active: ClipOverlayKind::None,
        }
    }

    pub fn is_open(&self) -> bool {
        self.active != ClipOverlayKind::None
    }

    pub fn hide_all(&mut self) {
        self.active = ClipOverlayKind::None;
        self.rename_clip_id = None;
        self.save_draft = None;
        self.rename_root.set_visible(false);
        self.editor_root.set_visible(false);
        self.save_root.set_visible(false);
    }

    pub fn open_rename(&mut self, clip_id: String, current_title: &str) {
        self.hide_all();
        self.rename_clip_id = Some(clip_id);
        self.rename_entry.set_text(current_title);
        self.active = ClipOverlayKind::Rename;
        self.rename_root.set_visible(true);
        self.rename_entry.grab_focus();
        self.rename_entry.select_region(0, -1);
    }

    pub fn rename_payload(&self) -> Option<(String, String)> {
        let id = self.rename_clip_id.clone()?;
        let title = self.rename_entry.text().to_string();
        Some((id, title))
    }

    pub fn open_editor(&mut self, text: &str) {
        self.hide_all();
        self.editor_buffer.set_text(text);
        self.refresh_editor_stats_and_qr(text);
        self.active = ClipOverlayKind::Editor;
        self.editor_root.set_visible(true);
        self.editor_view.grab_focus();
    }

    pub fn edited_text(&self) -> String {
        let (start, end) = self.editor_buffer.bounds();
        self.editor_buffer.text(&start, &end, true).to_string()
    }

    pub fn refresh_editor_stats_and_qr(&self, text: &str) {
        let chars = text.chars().count();
        let lines = if text.is_empty() {
            0
        } else {
            text.split('\n').count()
        };
        let word = if lines == 1 { "line" } else { "lines" };
        self.editor_stats
            .set_label(&format!("{chars} chars \u{00b7} {lines} {word}"));

        let trimmed = text.trim();
        let is_url = trimmed.starts_with("https://") || trimmed.starts_with("http://");
        self.editor_qr_type
            .set_label(if is_url { "URL" } else { "TEXT" });

        if !trimmed.is_empty()
            && let Ok(code) = qr::encode(trimmed)
        {
            let tex = qr_media::render_qr_texture(&code, QR_PLATE_SIZE - QR_PLATE_PAD * 2);
            self.editor_qr_picture.set_paintable(Some(&tex));
            self.editor_qr_caption.set_label(if is_url {
                "Scan with camera to open link"
            } else {
                "Scan with camera"
            });
        } else {
            self.editor_qr_picture
                .set_paintable(None::<&gdk::Paintable>);
            self.editor_qr_caption.set_label(if trimmed.is_empty() {
                "Type text to preview QR"
            } else {
                "Content too long for QR"
            });
        }
    }

    pub fn open_save_snippet(&mut self, text: &str) {
        self.hide_all();
        self.save_eyebrow.set_label("SAVE AS SNIPPET");
        let suggested = text
            .lines()
            .next()
            .unwrap_or("Clip snippet")
            .trim()
            .chars()
            .take(40)
            .collect::<String>();
        self.save_name_entry.set_text(&suggested);
        self.save_second_label.set_label("Keyword (optional)");
        self.save_second_entry.set_text("");
        self.save_second_entry.set_placeholder_text(Some("!sig"));
        let preview = text.trim().chars().take(120).collect::<String>();
        self.save_preview_label.set_label(&preview);
        self.save_draft = Some(SaveDraft {
            is_quicklink: false,
            target_or_text: text.to_owned(),
        });
        self.active = ClipOverlayKind::SaveSnippet;
        self.save_root.set_visible(true);
        self.save_name_entry.grab_focus();
        self.save_name_entry.select_region(0, -1);
    }

    pub fn open_save_quicklink(&mut self, name: &str, target: &str) {
        self.hide_all();
        self.save_eyebrow.set_label("SAVE AS QUICKLINK");
        self.save_name_entry.set_text(name);
        self.save_second_label.set_label("URL or path");
        self.save_second_entry.set_text(target);
        self.save_second_entry
            .set_placeholder_text(Some("https://example.org/{query}"));
        self.save_preview_label
            .set_label("Use {query} to prompt for an argument when opening.");
        self.save_draft = Some(SaveDraft {
            is_quicklink: true,
            target_or_text: target.to_owned(),
        });
        self.active = ClipOverlayKind::SaveQuicklink;
        self.save_root.set_visible(true);
        self.save_name_entry.grab_focus();
        self.save_name_entry.select_region(0, -1);
    }

    pub fn save_payload(&self) -> Option<(SaveDraft, String, String)> {
        let draft = self.save_draft.clone()?;
        let name = self.save_name_entry.text().to_string();
        let second = self.save_second_entry.text().to_string();
        Some((draft, name, second))
    }

    pub fn handle_key(
        &self,
        keyval: gdk::Key,
        primary: bool,
        shift: bool,
    ) -> Option<OverlayAction> {
        match self.active {
            ClipOverlayKind::None => None,
            ClipOverlayKind::Rename => match keyval {
                gdk::Key::Escape => Some(OverlayAction::Close),
                gdk::Key::Return | gdk::Key::KP_Enter => Some(OverlayAction::CommitRename),
                _ => None,
            },
            ClipOverlayKind::Editor => {
                if keyval == gdk::Key::Escape {
                    Some(OverlayAction::Close)
                } else if primary && (keyval == gdk::Key::Return || keyval == gdk::Key::KP_Enter) {
                    if shift {
                        Some(OverlayAction::EditorCopy)
                    } else {
                        Some(OverlayAction::EditorPaste)
                    }
                } else {
                    None
                }
            }
            ClipOverlayKind::SaveSnippet | ClipOverlayKind::SaveQuicklink => match keyval {
                gdk::Key::Escape => Some(OverlayAction::Close),
                gdk::Key::Return | gdk::Key::KP_Enter => Some(OverlayAction::CommitSave),
                _ => None,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayAction {
    Close,
    CommitRename,
    EditorPaste,
    EditorCopy,
    CommitSave,
}

fn absorb_clicks(widget: &impl IsA<gtk4::Widget>) {
    let click = GestureClick::new();
    click.set_propagation_phase(gtk4::PropagationPhase::Bubble);
    click.connect_pressed(|g, _, _, _| {
        g.set_state(gtk4::EventSequenceState::Claimed);
    });
    widget.add_controller(click);
}

fn build_rename_overlay() -> (GtkBox, Entry) {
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
        .spacing(8)
        .width_request(STANDALONE_CARD_WIDTH)
        .halign(Align::Center)
        .valign(Align::Center)
        .vexpand(true)
        .css_classes(["flash-overlay-card"])
        .build();
    absorb_clicks(&card);

    let header = Label::builder()
        .label("RENAME CLIP")
        .xalign(0.0)
        .css_classes(["flash-overlay-eyebrow"])
        .build();
    let hint = Label::builder()
        .label("Leave empty to clear the custom title.")
        .xalign(0.0)
        .css_classes(["flash-overlay-hint"])
        .build();
    let entry = Entry::builder()
        .placeholder_text("Custom title")
        .hexpand(true)
        .css_classes(["flash-overlay-entry"])
        .build();

    let buttons = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(8)
        .halign(Align::End)
        .margin_top(4)
        .build();
    let cancel_btn = Button::builder()
        .label("Cancel")
        .can_focus(false)
        .css_classes(["flash-pill-btn"])
        .build();
    cancel_btn.connect_clicked(|_| with_app_state(|st| st.close_overlays()));
    let save_btn = Button::builder()
        .label("Save")
        .can_focus(false)
        .css_classes(["flash-pill-btn", "primary"])
        .build();
    save_btn.connect_clicked(|_| with_app_state(|st| st.commit_clip_rename()));
    buttons.append(&cancel_btn);
    buttons.append(&save_btn);

    card.append(&header);
    card.append(&hint);
    card.append(&entry);
    card.append(&buttons);
    root.append(&card);

    (root, entry)
}

fn build_editor_overlay() -> (GtkBox, TextView, TextBuffer, Label, Label, Picture, Label) {
    let root = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(SPLIT_GAP)
        .hexpand(true)
        .vexpand(true)
        .visible(false)
        .css_classes(["flash-overlay-backdrop"])
        .build();
    absorb_clicks(&root);

    let left = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(8)
        .hexpand(true)
        .vexpand(true)
        .margin_start(OUTER_PAD)
        .margin_top(OUTER_PAD)
        .margin_bottom(OUTER_PAD)
        .build();

    let top_row = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .hexpand(true)
        .build();
    let eyebrow = Label::builder()
        .label("PLAIN TEXT CONTENT")
        .xalign(0.0)
        .hexpand(true)
        .css_classes(["flash-overlay-eyebrow"])
        .build();
    let stats = Label::builder()
        .label("0 chars \u{00b7} 0 lines")
        .xalign(1.0)
        .css_classes(["flash-overlay-stats"])
        .build();
    top_row.append(&eyebrow);
    top_row.append(&stats);

    let card = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .hexpand(true)
        .vexpand(true)
        .overflow(gtk4::Overflow::Hidden)
        .css_classes(["flash-overlay-card-flush"])
        .build();

    let buffer = TextBuffer::new(None::<&gtk4::TextTagTable>);
    let text_view = TextView::builder()
        .buffer(&buffer)
        .wrap_mode(gtk4::WrapMode::WordChar)
        .hexpand(true)
        .vexpand(true)
        .css_classes(["flash-editor-textview", "mono"])
        .build();
    let scroll = ScrolledWindow::builder()
        .hscrollbar_policy(PolicyType::Never)
        .vscrollbar_policy(PolicyType::Automatic)
        .overlay_scrolling(true)
        .hexpand(true)
        .vexpand(true)
        .child(&text_view)
        .build();
    card.append(&scroll);

    buffer.connect_changed(|buf| {
        let (start, end) = buf.bounds();
        let text = buf.text(&start, &end, true).to_string();
        with_app_state(move |st| st.clip_overlays.refresh_editor_stats_and_qr(&text));
    });

    let bottom_row = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .hexpand(true)
        .build();
    let encoding = Label::builder()
        .label("UTF-8 \u{00b7} LF")
        .xalign(0.0)
        .hexpand(true)
        .css_classes(["flash-overlay-eyebrow"])
        .build();
    let hint = Label::builder()
        .label("\u{2318}\u{21b5} Paste \u{00b7} \u{21e7}\u{2318}\u{21b5} Copy \u{00b7} Esc Back")
        .xalign(1.0)
        .css_classes(["flash-overlay-hint"])
        .build();
    bottom_row.append(&encoding);
    bottom_row.append(&hint);

    left.append(&top_row);
    left.append(&card);
    left.append(&bottom_row);

    // Right column: live QR preview card.
    let qr_card = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(12)
        .width_request(QR_CARD_WIDTH)
        .vexpand(true)
        .margin_end(OUTER_PAD)
        .margin_top(OUTER_PAD)
        .margin_bottom(OUTER_PAD)
        .css_classes(["flash-overlay-card"])
        .build();
    let qr_top = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .hexpand(true)
        .build();
    let qr_header = Label::builder()
        .label("QR PREVIEW")
        .xalign(0.0)
        .hexpand(true)
        .css_classes(["flash-overlay-eyebrow"])
        .build();
    let qr_type = Label::builder()
        .label("TEXT")
        .xalign(1.0)
        .css_classes(["flash-overlay-badge"])
        .build();
    qr_top.append(&qr_header);
    qr_top.append(&qr_type);

    let plate = GtkBox::builder()
        .width_request(QR_PLATE_SIZE)
        .height_request(QR_PLATE_SIZE)
        .halign(Align::Center)
        .valign(Align::Center)
        .vexpand(true)
        .css_classes(["flash-qr-plate"])
        .build();
    let qr_picture = Picture::builder()
        .width_request(QR_PLATE_SIZE - QR_PLATE_PAD * 2)
        .height_request(QR_PLATE_SIZE - QR_PLATE_PAD * 2)
        .can_shrink(true)
        .content_fit(gtk4::ContentFit::Contain)
        .build();
    plate.append(&qr_picture);

    let qr_caption = Label::builder()
        .label("Scan with camera")
        .wrap(true)
        .justify(gtk4::Justification::Center)
        .halign(Align::Center)
        .css_classes(["flash-overlay-hint"])
        .build();

    qr_card.append(&qr_top);
    qr_card.append(&plate);
    qr_card.append(&qr_caption);

    root.append(&left);
    root.append(&qr_card);

    (
        root, text_view, buffer, stats, qr_type, qr_picture, qr_caption,
    )
}

fn build_save_overlay() -> (GtkBox, Label, Entry, Label, Entry, Label) {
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
        .spacing(8)
        .width_request(STANDALONE_CARD_WIDTH + 60)
        .halign(Align::Center)
        .valign(Align::Center)
        .vexpand(true)
        .css_classes(["flash-overlay-card"])
        .build();
    absorb_clicks(&card);

    let eyebrow = Label::builder()
        .label("SAVE")
        .xalign(0.0)
        .css_classes(["flash-overlay-eyebrow"])
        .build();
    let name_lbl = Label::builder()
        .label("Name")
        .xalign(0.0)
        .css_classes(["flash-overlay-hint"])
        .build();
    let name_entry = Entry::builder()
        .hexpand(true)
        .css_classes(["flash-overlay-entry"])
        .build();
    let second_lbl = Label::builder()
        .label("Keyword")
        .xalign(0.0)
        .css_classes(["flash-overlay-hint"])
        .build();
    let second_entry = Entry::builder()
        .hexpand(true)
        .css_classes(["flash-overlay-entry"])
        .build();
    let preview_lbl = Label::builder()
        .label("")
        .xalign(0.0)
        .ellipsize(pango::EllipsizeMode::End)
        .width_chars(1)
        .max_width_chars(44)
        .css_classes(["flash-overlay-hint", "mono"])
        .build();

    let buttons = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(8)
        .halign(Align::End)
        .margin_top(4)
        .build();
    let cancel_btn = Button::builder()
        .label("Cancel")
        .can_focus(false)
        .css_classes(["flash-pill-btn"])
        .build();
    cancel_btn.connect_clicked(|_| with_app_state(|st| st.close_overlays()));
    let save_btn = Button::builder()
        .label("Save")
        .can_focus(false)
        .css_classes(["flash-pill-btn", "primary"])
        .build();
    save_btn.connect_clicked(|_| with_app_state(|st| st.commit_save_record()));
    buttons.append(&cancel_btn);
    buttons.append(&save_btn);

    // Keep Tab switching cleanly between Name and second Entry without bubbling to launcher scope.
    let key_ctrl = EventControllerKey::new();
    key_ctrl.connect_key_pressed(|_, keyval, _, _| {
        if keyval == gdk::Key::Escape {
            with_app_state(|st| st.close_overlays());
            glib::Propagation::Stop
        } else {
            glib::Propagation::Proceed
        }
    });
    card.add_controller(key_ctrl);

    card.append(&eyebrow);
    card.append(&name_lbl);
    card.append(&name_entry);
    card.append(&second_lbl);
    card.append(&second_entry);
    card.append(&preview_lbl);
    card.append(&buttons);
    root.append(&card);

    (
        root,
        eyebrow,
        name_entry,
        second_lbl,
        second_entry,
        preview_lbl,
    )
}

// QR rendering, PNG encoding/decoding, saving, and clipboard helpers live in `crate::qr_media`.
