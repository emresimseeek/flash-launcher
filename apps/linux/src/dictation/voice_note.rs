//! Local Voice Note HUD window (`VoiceNoteOverlay.swift` / `VoiceNoteModel.swift`).
//!
//! Strictly local capture through `pw-record` + `whisper.cpp`, capped at 50 notes and 8,000 chars.
//! Audio capture and in-flight transcription stop unconditionally on close or shutdown.

use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::panel::{spawn_worker, with_app_state};
use crate::settings::toml_frag;
use crate::tools::helpers::{copy_to_clipboard, load_json, save_json};
use flash_core::Core;
use gtk4::gdk;
use gtk4::glib;
use gtk4::pango;
use gtk4::prelude::*;
use gtk4::{
    Align, Application, Box as GtkBox, Button, EventControllerKey, Label, Orientation, PolicyType,
    ScrolledWindow, TextView, Window,
};

use super::WhisperModelSize;
use super::audio::AudioCapture;
use super::models::{WhisperModelManager, load_input_device};
use super::whisper::{WhisperServerManager, transcribe_local};
use super::whisper_language_code;

/// `VoiceNoteMetrics.swift`: strict local storage and export caps.
pub const MAX_NOTES: usize = 50;
pub const MAX_NOTE_CHARS: usize = 8_000;
pub const MAX_COLLISION_ATTEMPTS: usize = 999;
pub const STORE_FILE_NAME: &str = "voice-notes.json";
pub const EXPORT_FILE_PREFIX: &str = "flash-voice-note-";
pub const EXPORT_FILE_EXTENSION: &str = "md";

/// `VoiceNoteMetrics.swift`: overlay panel geometry.
pub const PANEL_WIDTH: i32 = 580;
pub const PANEL_HEIGHT: i32 = 524;
const SECTION_GAP: i32 = 10;
const ITEM_GAP: i32 = 8;
const SMALL_GAP: i32 = 4;
const TRANSCRIPT_HEIGHT: i32 = 136;
const NOTE_ROW_HEIGHT: i32 = 46;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceNoteState {
    Idle,
    Listening,
    Transcribing,
    Unavailable,
    Error,
}

impl VoiceNoteState {
    pub const fn badge_title(self) -> &'static str {
        match self {
            Self::Idle => "Ready",
            Self::Listening => "LISTENING",
            Self::Transcribing => "WORKING",
            Self::Unavailable => "Offline N/A",
            Self::Error => "Error",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VoiceNoteItem {
    pub id: String,
    pub text: String,
    pub created_at_ms: i64,
}

/// Pure state machine matching `VoiceNoteModel.swift`.
pub struct VoiceNoteModel {
    pub state: VoiceNoteState,
    pub committed_text: String,
    pub notes: Vec<VoiceNoteItem>,
    pub status_message: Option<String>,
    next_id: u64,
}

impl VoiceNoteModel {
    pub fn new(mut notes: Vec<VoiceNoteItem>) -> Self {
        notes.truncate(MAX_NOTES);
        Self {
            state: VoiceNoteState::Idle,
            committed_text: String::new(),
            notes,
            status_message: None,
            next_id: 1,
        }
    }

    pub fn normalize_text(raw: &str) -> Option<String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        Some(clamp_chars(trimmed, MAX_NOTE_CHARS))
    }

    pub fn append_segment(&mut self, raw: &str) {
        if let Some(cleaned) = Self::normalize_text(raw) {
            if self.committed_text.is_empty() {
                self.committed_text = cleaned;
            } else {
                let combined = format!("{} {cleaned}", self.committed_text);
                self.committed_text = clamp_chars(&combined, MAX_NOTE_CHARS);
            }
        }
    }

    pub fn clear_transcript(&mut self) {
        self.committed_text.clear();
        self.status_message = Some("Transcript cleared.".to_owned());
    }

    pub fn save_current_note(&mut self, now_ms: i64) -> Option<VoiceNoteItem> {
        let text = Self::normalize_text(&self.committed_text)?;
        let id = format!("vn-{now_ms}-{}", self.next_id);
        self.next_id = self.next_id.wrapping_add(1);
        let item = VoiceNoteItem {
            id,
            text,
            created_at_ms: now_ms,
        };
        self.notes.insert(0, item.clone());
        self.notes.truncate(MAX_NOTES);
        self.committed_text.clear();
        self.status_message = Some(format!(
            "Saved voice note ({}/{MAX_NOTES}).",
            self.notes.len()
        ));
        Some(item)
    }

    pub fn delete_note(&mut self, id: &str) -> bool {
        let before = self.notes.len();
        self.notes.retain(|n| n.id != id);
        if self.notes.len() < before {
            self.status_message = Some(format!(
                "Deleted voice note ({} remaining).",
                self.notes.len()
            ));
            true
        } else {
            false
        }
    }

    pub fn clear_all_notes(&mut self) -> usize {
        let removed = self.notes.len();
        self.notes.clear();
        if removed > 0 {
            self.status_message = Some(format!("Cleared {removed} voice notes."));
        }
        removed
    }

    pub fn can_copy_or_save(&self) -> bool {
        !self.committed_text.trim().is_empty()
    }

    pub fn can_export(&self) -> bool {
        self.can_copy_or_save() || !self.notes.is_empty()
    }

    pub fn format_markdown_export(&self, stamp: &str) -> Option<String> {
        let current = Self::normalize_text(&self.committed_text);
        if current.is_none() && self.notes.is_empty() {
            return None;
        }
        let mut lines = vec![
            "# Flash Voice Notes".to_owned(),
            String::new(),
            format!("Exported: {stamp}"),
            String::new(),
        ];
        if let Some(draft) = current {
            lines.push("## Current Draft".to_owned());
            lines.push(String::new());
            lines.push(draft);
            lines.push(String::new());
        }
        if !self.notes.is_empty() {
            lines.push(format!("## Saved Notes ({})", self.notes.len()));
            lines.push(String::new());
            for note in &self.notes {
                lines.push(format!(
                    "### {}",
                    format_timestamp_short(note.created_at_ms)
                ));
                lines.push(String::new());
                lines.push(note.text.clone());
                lines.push(String::new());
            }
        }
        Some(lines.join("\n"))
    }
}

fn clamp_chars(raw: &str, max_chars: usize) -> String {
    if raw.chars().count() <= max_chars {
        raw.to_owned()
    } else {
        raw.chars().take(max_chars).collect()
    }
}

/// Generates a collision-free Markdown export path (`flash-voice-note-YYYYMMDD-HHmmss.md`).
pub fn unique_export_path(dir: &Path, compact_stamp: &str) -> PathBuf {
    let base = format!("{EXPORT_FILE_PREFIX}{compact_stamp}");
    let first = dir.join(format!("{base}.{EXPORT_FILE_EXTENSION}"));
    if !first.exists() {
        return first;
    }
    for n in 2..=MAX_COLLISION_ATTEMPTS {
        let candidate = dir.join(format!("{base}-{n}.{EXPORT_FILE_EXTENSION}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    dir.join(format!(
        "{base}-{}.{EXPORT_FILE_EXTENSION}",
        std::process::id()
    ))
}

fn load_notes(data_dir: &Path) -> Vec<VoiceNoteItem> {
    let Some(val) = load_json(data_dir, STORE_FILE_NAME) else {
        return Vec::new();
    };
    let Some(arr) = val.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|v| {
            Some(VoiceNoteItem {
                id: v.get("id")?.as_str()?.to_owned(),
                text: v.get("text")?.as_str()?.to_owned(),
                created_at_ms: v.get("created_at_ms")?.as_i64()?,
            })
        })
        .collect()
}

fn save_notes(data_dir: &Path, notes: &[VoiceNoteItem]) {
    let arr: Vec<serde_json::Value> = notes
        .iter()
        .map(|n| {
            serde_json::json!({
                "id": n.id,
                "text": n.text,
                "created_at_ms": n.created_at_ms,
            })
        })
        .collect();
    let _ = save_json(data_dir, STORE_FILE_NAME, &serde_json::Value::Array(arr));
}

fn documents_dir(fallback: &Path) -> PathBuf {
    std::env::var_os("XDG_DOCUMENTS_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Documents")))
        .unwrap_or_else(|| fallback.to_path_buf())
}

struct VoiceNoteInner {
    core: Arc<Core>,
    models: WhisperModelManager,
    server: WhisperServerManager,
    data_dir: PathBuf,
    model: VoiceNoteModel,
    capture: Option<AudioCapture>,
    cancel_flag: Option<Arc<AtomicBool>>,
    generation: u64,
    closed: bool,
    // Widgets
    state_pill: Label,
    listen_btn: Button,
    copy_btn: Button,
    save_btn: Button,
    export_btn: Button,
    clear_btn: Button,
    clear_all_btn: Button,
    transcript_view: TextView,
    notes_header: Label,
    notes_box: GtkBox,
    empty_label: Label,
    footer_label: Label,
}

/// Floating Local Voice Note window owned by `DictationState`.
pub struct VoiceNoteWindow {
    window: Window,
    inner: Rc<RefCell<VoiceNoteInner>>,
}

impl VoiceNoteWindow {
    pub fn open(
        app: &Application,
        core: Arc<Core>,
        models: WhisperModelManager,
        server: WhisperServerManager,
    ) -> Rc<Self> {
        let data_dir = core.data_dir().to_path_buf();
        let initial_notes = load_notes(&data_dir);

        let window = Window::builder()
            .application(app)
            .title("Local Voice Note")
            .decorated(false)
            .resizable(false)
            .default_width(PANEL_WIDTH)
            .default_height(PANEL_HEIGHT)
            .css_classes(["flash-voicenote-window"])
            .build();

        let panel = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(SECTION_GAP)
            .width_request(PANEL_WIDTH)
            .height_request(PANEL_HEIGHT)
            .css_classes(["flash-voicenote-panel"])
            .build();

        // Header
        let header = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(ITEM_GAP)
            .valign(Align::Center)
            .build();
        let title_lbl = Label::builder()
            .label("Local Voice Note")
            .xalign(0.0)
            .hexpand(true)
            .css_classes(["flash-voicenote-header"])
            .build();
        let state_pill = Label::builder()
            .label("Ready")
            .css_classes(["flash-voicenote-pill"])
            .build();
        let close_btn = Button::builder()
            .label("\u{00D7}")
            .tooltip_text("Stop and close")
            .css_classes(["flash-voicenote-btn"])
            .build();
        header.append(&title_lbl);
        header.append(&state_pill);
        header.append(&close_btn);
        panel.append(&header);

        // Primary CTA
        let listen_btn = Button::builder()
            .label("Start Dictation (Space)")
            .hexpand(true)
            .css_classes(["flash-voicenote-cta"])
            .build();
        panel.append(&listen_btn);

        // Action toolbar
        let toolbar = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(ITEM_GAP)
            .homogeneous(true)
            .build();
        let copy_btn = Button::builder()
            .label("Copy Text")
            .css_classes(["flash-voicenote-btn"])
            .build();
        let save_btn = Button::builder()
            .label("Save Note")
            .css_classes(["flash-voicenote-btn"])
            .build();
        let export_btn = Button::builder()
            .label("Export .md")
            .css_classes(["flash-voicenote-btn"])
            .build();
        let clear_btn = Button::builder()
            .label("Clear")
            .css_classes(["flash-voicenote-btn"])
            .build();
        toolbar.append(&copy_btn);
        toolbar.append(&save_btn);
        toolbar.append(&export_btn);
        toolbar.append(&clear_btn);
        panel.append(&toolbar);

        // Transcript
        let transcript_view = TextView::builder()
            .editable(false)
            .cursor_visible(false)
            .wrap_mode(gtk4::WrapMode::WordChar)
            .hexpand(true)
            .vexpand(true)
            .build();
        let transcript_scroll = ScrolledWindow::builder()
            .hscrollbar_policy(PolicyType::Never)
            .vscrollbar_policy(PolicyType::Automatic)
            .min_content_height(TRANSCRIPT_HEIGHT)
            .css_classes(["flash-voicenote-transcript"])
            .child(&transcript_view)
            .build();
        panel.append(&transcript_scroll);

        // Saved notes header
        let notes_hdr_row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(ITEM_GAP)
            .valign(Align::Center)
            .build();
        let notes_header = Label::builder()
            .label("Saved Voice Notes (0/50)")
            .xalign(0.0)
            .hexpand(true)
            .css_classes(["flash-voicenote-section"])
            .build();
        let clear_all_btn = Button::builder()
            .label("Clear All")
            .css_classes(["flash-voicenote-btn"])
            .build();
        notes_hdr_row.append(&notes_header);
        notes_hdr_row.append(&clear_all_btn);
        panel.append(&notes_hdr_row);

        // Saved notes list
        let notes_box = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(SMALL_GAP)
            .hexpand(true)
            .build();
        let empty_label = Label::builder()
            .label("No saved voice notes yet")
            .halign(Align::Center)
            .valign(Align::Center)
            .css_classes(["flash-voicenote-footer"])
            .build();
        let notes_scroll = ScrolledWindow::builder()
            .hscrollbar_policy(PolicyType::Never)
            .vscrollbar_policy(PolicyType::Automatic)
            .vexpand(true)
            .child(&notes_box)
            .build();
        panel.append(&notes_scroll);
        panel.append(&empty_label);

        let footer_label = Label::builder()
            .label("100% Local whisper.cpp \u{00B7} Space Start/Stop \u{00B7} Esc Stop & Close")
            .xalign(0.0)
            .ellipsize(pango::EllipsizeMode::End)
            .css_classes(["flash-voicenote-footer"])
            .build();
        panel.append(&footer_label);
        window.set_child(Some(&panel));

        let inner = Rc::new(RefCell::new(VoiceNoteInner {
            core,
            models,
            server,
            data_dir,
            model: VoiceNoteModel::new(initial_notes),
            capture: None,
            cancel_flag: None,
            generation: 0,
            closed: false,
            state_pill,
            listen_btn: listen_btn.clone(),
            copy_btn: copy_btn.clone(),
            save_btn: save_btn.clone(),
            export_btn: export_btn.clone(),
            clear_btn: clear_btn.clone(),
            clear_all_btn: clear_all_btn.clone(),
            transcript_view,
            notes_header,
            notes_box,
            empty_label,
            footer_label,
        }));

        let holder = Rc::new(Self {
            window: window.clone(),
            inner: Rc::clone(&inner),
        });

        let weak_holder = Rc::downgrade(&holder);
        close_btn.connect_clicked(move |_| {
            if let Some(h) = weak_holder.upgrade() {
                h.close();
            }
        });
        {
            let i = Rc::clone(&inner);
            listen_btn.connect_clicked(move |_| toggle_listening(&i));
        }
        {
            let i = Rc::clone(&inner);
            copy_btn.connect_clicked(move |_| {
                let mut st = i.borrow_mut();
                if st.model.can_copy_or_save() {
                    copy_to_clipboard(&st.model.committed_text);
                    st.model.status_message = Some("Copied transcript.".to_owned());
                    render(&mut st, &i);
                }
            });
        }
        {
            let i = Rc::clone(&inner);
            save_btn.connect_clicked(move |_| {
                let mut st = i.borrow_mut();
                if st.model.save_current_note(now_ms()).is_some() {
                    save_notes(&st.data_dir, &st.model.notes);
                    render(&mut st, &i);
                }
            });
        }
        {
            let i = Rc::clone(&inner);
            export_btn.connect_clicked(move |_| {
                let mut st = i.borrow_mut();
                let (stamp, compact) = format_export_stamps();
                if let Some(md) = st.model.format_markdown_export(&stamp) {
                    let dir = documents_dir(&st.data_dir);
                    let _ = fs::create_dir_all(&dir);
                    let path = unique_export_path(&dir, &compact);
                    if fs::write(&path, md.as_bytes()).is_ok() {
                        st.model.status_message =
                            Some("Exported voice notes to Markdown.".to_owned());
                    } else {
                        st.model.status_message = Some("Could not export voice notes.".to_owned());
                    }
                    render(&mut st, &i);
                }
            });
        }
        {
            let i = Rc::clone(&inner);
            clear_btn.connect_clicked(move |_| {
                let mut st = i.borrow_mut();
                st.model.clear_transcript();
                render(&mut st, &i);
            });
        }
        {
            let i = Rc::clone(&inner);
            clear_all_btn.connect_clicked(move |_| {
                let mut st = i.borrow_mut();
                if st.model.clear_all_notes() > 0 {
                    save_notes(&st.data_dir, &st.model.notes);
                    render(&mut st, &i);
                }
            });
        }

        let key_ctrl = EventControllerKey::new();
        let weak_key = Rc::downgrade(&holder);
        let inner_key = Rc::clone(&inner);
        key_ctrl.connect_key_pressed(move |_, keyval, _, _| match keyval {
            gdk::Key::Escape => {
                if let Some(h) = weak_key.upgrade() {
                    h.close();
                }
                glib::Propagation::Stop
            }
            gdk::Key::space => {
                toggle_listening(&inner_key);
                glib::Propagation::Stop
            }
            _ => glib::Propagation::Proceed,
        });
        window.add_controller(key_ctrl);

        let inner_close = Rc::clone(&inner);
        window.connect_close_request(move |_| {
            stop_audio_only(&inner_close);
            inner_close.borrow_mut().closed = true;
            glib::Propagation::Proceed
        });

        {
            let mut st = inner.borrow_mut();
            render(&mut st, &inner);
        }
        window.present();
        holder
    }

    pub fn close(&self) {
        stop_audio_only(&self.inner);
        let already = {
            let mut st = self.inner.borrow_mut();
            if st.closed {
                true
            } else {
                st.closed = true;
                false
            }
        };
        if !already {
            self.window.close();
        }
    }
}

fn stop_audio_only(inner: &Rc<RefCell<VoiceNoteInner>>) {
    let mut st = inner.borrow_mut();
    st.generation = st.generation.wrapping_add(1);
    if let Some(flag) = st.cancel_flag.take() {
        flag.store(true, Ordering::Release);
    }
    if let Some(cap) = st.capture.take() {
        cap.cancel();
    }
    if matches!(
        st.model.state,
        VoiceNoteState::Listening | VoiceNoteState::Transcribing
    ) {
        st.model.state = VoiceNoteState::Idle;
    }
}

fn toggle_listening(inner: &Rc<RefCell<VoiceNoteInner>>) {
    let current = inner.borrow().model.state;
    match current {
        VoiceNoteState::Listening => stop_and_transcribe(inner),
        VoiceNoteState::Transcribing => {}
        _ => start_listening(inner),
    }
}

fn start_listening(inner: &Rc<RefCell<VoiceNoteInner>>) {
    let (model_size, server, data_dir, generation) = {
        let mut st = inner.borrow_mut();
        let model_size = st
            .core
            .setting_get("dictation.whisper_model")
            .ok()
            .and_then(|r| toml_frag::decode_string(&r))
            .map(|s| WhisperModelSize::from_setting(&s))
            .unwrap_or(WhisperModelSize::Base);
        if let Some(err) = st.models.readiness_error(model_size) {
            st.model.state = VoiceNoteState::Unavailable;
            st.model.status_message = Some(err);
            render(&mut st, inner);
            return;
        }
        st.generation = st.generation.wrapping_add(1);
        (
            model_size,
            st.server.clone(),
            st.data_dir.clone(),
            st.generation,
        )
    };
    let device = load_input_device(&data_dir);

    let capture = match AudioCapture::start(
        device.as_deref(),
        |_| {},
        move || {
            glib::MainContext::default().invoke(move || {
                with_app_state(move |st| {
                    if let Some(vn) = st.dictation.voice_note.clone()
                        && vn.inner.borrow().generation == generation
                    {
                        stop_and_transcribe(&vn.inner);
                    }
                });
            });
        },
        move |msg| {
            glib::MainContext::default().invoke(move || {
                with_app_state(move |st| {
                    if let Some(vn) = st.dictation.voice_note.clone() {
                        let mut inner_st = vn.inner.borrow_mut();
                        if inner_st.generation == generation && !inner_st.closed {
                            inner_st.capture = None;
                            inner_st.model.state = VoiceNoteState::Error;
                            inner_st.model.status_message = Some(msg);
                            render(&mut inner_st, &vn.inner);
                        }
                    }
                });
            });
        },
    ) {
        Ok(cap) => cap,
        Err(err) => {
            let mut st = inner.borrow_mut();
            st.model.state = VoiceNoteState::Unavailable;
            st.model.status_message = Some(err);
            render(&mut st, inner);
            return;
        }
    };

    server.warm_up(model_size);
    let mut st = inner.borrow_mut();
    st.capture = Some(capture);
    st.model.state = VoiceNoteState::Listening;
    st.model.status_message = Some("Listening locally\u{2026} Press Space to stop.".to_owned());
    render(&mut st, inner);
}

fn stop_and_transcribe(inner: &Rc<RefCell<VoiceNoteInner>>) {
    let (capture, model_size, language, models, server, generation, cancel) = {
        let mut st = inner.borrow_mut();
        let Some(cap) = st.capture.take() else {
            return;
        };
        let model_size = st
            .core
            .setting_get("dictation.whisper_model")
            .ok()
            .and_then(|r| toml_frag::decode_string(&r))
            .map(|s| WhisperModelSize::from_setting(&s))
            .unwrap_or(WhisperModelSize::Base);
        let lang = st
            .core
            .setting_get("dictation_locale.language")
            .ok()
            .and_then(|r| toml_frag::decode_string(&r))
            .unwrap_or_else(|| "auto".to_owned());
        let cancel = Arc::new(AtomicBool::new(false));
        st.cancel_flag = Some(Arc::clone(&cancel));
        st.model.state = VoiceNoteState::Transcribing;
        st.model.status_message = Some("Transcribing locally\u{2026}".to_owned());
        render(&mut st, inner);
        (
            cap,
            model_size,
            whisper_language_code(&lang),
            st.models.clone(),
            st.server.clone(),
            st.generation,
            cancel,
        )
    };

    spawn_worker("flash-voicenote-stt", move || {
        let audio = capture.stop();
        let res = if audio.is_silent() {
            Ok(String::new())
        } else {
            transcribe_local(
                &audio.pcm, model_size, &language, None, &models, &server, &cancel,
            )
        };
        glib::MainContext::default().invoke(move || {
            with_app_state(move |st| {
                let Some(vn) = st.dictation.voice_note.clone() else {
                    return;
                };
                let mut inner_st = vn.inner.borrow_mut();
                if inner_st.generation != generation || inner_st.closed {
                    return;
                }
                inner_st.cancel_flag = None;
                match res {
                    Ok(text) if text.trim().is_empty() => {
                        inner_st.model.state = VoiceNoteState::Idle;
                        inner_st.model.status_message = Some("Nothing was heard.".to_owned());
                    }
                    Ok(text) => {
                        inner_st.model.append_segment(&text);
                        inner_st.model.state = VoiceNoteState::Idle;
                        inner_st.model.status_message = Some("Dictation stopped.".to_owned());
                    }
                    Err(err) => {
                        inner_st.model.state = VoiceNoteState::Error;
                        inner_st.model.status_message = Some(err);
                    }
                }
                render(&mut inner_st, &vn.inner);
            });
        });
    });
}

fn render(st: &mut VoiceNoteInner, inner_rc: &Rc<RefCell<VoiceNoteInner>>) {
    st.state_pill.set_text(st.model.state.badge_title());
    st.state_pill.remove_css_class("listening");
    st.state_pill.remove_css_class("warning");
    st.listen_btn.remove_css_class("listening");
    match st.model.state {
        VoiceNoteState::Listening => {
            st.state_pill.add_css_class("listening");
            st.listen_btn.add_css_class("listening");
            st.listen_btn.set_label("Stop Dictation (Space)");
            st.listen_btn.set_sensitive(true);
        }
        VoiceNoteState::Transcribing => {
            st.listen_btn.set_label("Transcribing\u{2026}");
            st.listen_btn.set_sensitive(false);
        }
        VoiceNoteState::Unavailable | VoiceNoteState::Error => {
            st.state_pill.add_css_class("warning");
            st.listen_btn.set_label("Start Dictation (Space)");
            st.listen_btn.set_sensitive(true);
        }
        VoiceNoteState::Idle => {
            st.listen_btn.set_label("Start Dictation (Space)");
            st.listen_btn.set_sensitive(true);
        }
    }

    let can_save = st.model.can_copy_or_save();
    st.copy_btn.set_sensitive(can_save);
    st.save_btn.set_sensitive(can_save);
    st.clear_btn.set_sensitive(can_save);
    st.export_btn.set_sensitive(st.model.can_export());

    let buf = st.transcript_view.buffer();
    if st.model.committed_text.is_empty() {
        buf.set_text(if st.model.state == VoiceNoteState::Listening {
            "Listening locally\u{2026}"
        } else {
            "Press Space or Start Dictation to speak locally\u{2026}"
        });
    } else {
        buf.set_text(&st.model.committed_text);
    }

    st.notes_header.set_text(&format!(
        "Saved Voice Notes ({}/{MAX_NOTES})",
        st.model.notes.len()
    ));
    st.clear_all_btn.set_sensitive(!st.model.notes.is_empty());
    st.empty_label.set_visible(st.model.notes.is_empty());

    while let Some(child) = st.notes_box.first_child() {
        st.notes_box.remove(&child);
    }
    for note in &st.model.notes {
        let row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(ITEM_GAP)
            .height_request(NOTE_ROW_HEIGHT)
            .css_classes(["flash-voicenote-row"])
            .build();
        let text_col = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(2)
            .hexpand(true)
            .valign(Align::Center)
            .build();
        let text_lbl = Label::builder()
            .label(&note.text)
            .xalign(0.0)
            .ellipsize(pango::EllipsizeMode::End)
            .css_classes(["flash-voicenote-note-text"])
            .build();
        let time_lbl = Label::builder()
            .label(format_timestamp_short(note.created_at_ms))
            .xalign(0.0)
            .css_classes(["flash-voicenote-note-time"])
            .build();
        text_col.append(&text_lbl);
        text_col.append(&time_lbl);

        let copy_note_btn = Button::builder()
            .label("Copy")
            .valign(Align::Center)
            .css_classes(["flash-voicenote-btn"])
            .build();
        let note_text = note.text.clone();
        let i_copy = Rc::clone(inner_rc);
        copy_note_btn.connect_clicked(move |_| {
            copy_to_clipboard(&note_text);
            let mut st = i_copy.borrow_mut();
            st.model.status_message = Some("Copied saved voice note.".to_owned());
            st.footer_label.set_text("Copied saved voice note.");
        });

        let del_btn = Button::builder()
            .label("Delete")
            .valign(Align::Center)
            .css_classes(["flash-voicenote-btn"])
            .build();
        let note_id = note.id.clone();
        let i_del = Rc::clone(inner_rc);
        del_btn.connect_clicked(move |_| {
            let mut st = i_del.borrow_mut();
            if st.model.delete_note(&note_id) {
                save_notes(&st.data_dir, &st.model.notes);
                render(&mut st, &i_del);
            }
        });

        row.append(&text_col);
        row.append(&copy_note_btn);
        row.append(&del_btn);
        st.notes_box.append(&row);
    }

    let footer = st
        .model
        .status_message
        .as_deref()
        .filter(|s| !s.is_empty())
        .unwrap_or("100% Local whisper.cpp \u{00B7} Space Start/Stop \u{00B7} Esc Stop & Close");
    st.footer_label.set_text(footer);
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn format_timestamp_short(ms: i64) -> String {
    let secs = (ms / 1000).max(0);
    let day_secs = secs % 86_400;
    let h = day_secs / 3600;
    let m = (day_secs % 3600) / 60;
    format!("{h:02}:{m:02} UTC")
}

fn format_export_stamps() -> (String, String) {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = secs / 86_400;
    let day_secs = secs % 86_400;
    let (y, mo, d) = civil_from_days(days as i64);
    let h = day_secs / 3600;
    let mi = (day_secs % 3600) / 60;
    let s = day_secs % 60;
    (
        format!("{y:04}-{mo:02}-{d:02}T{h:02}:{mi:02}:{s:02}Z"),
        format!("{y:04}{mo:02}{d:02}-{h:02}{mi:02}{s:02}"),
    )
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (y + i64::from(m <= 2), m as u32, d as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_note_cap_and_markdown_export() {
        let mut model = VoiceNoteModel::new(Vec::new());
        for i in 0..60 {
            model.committed_text = format!("Note {i}");
            assert!(model.save_current_note(1000 + i).is_some());
        }
        assert_eq!(model.notes.len(), MAX_NOTES);
        assert_eq!(model.notes[0].text, "Note 59");

        model.committed_text = "Draft text".to_owned();
        let md = model
            .format_markdown_export("2026-12-28T10:00:00Z")
            .unwrap();
        assert!(md.contains("# Flash Voice Notes"));
        assert!(md.contains("## Current Draft"));
        assert!(md.contains("Draft text"));
        assert!(md.contains("## Saved Notes (50)"));
    }

    #[test]
    fn unique_export_path_avoids_collisions() {
        let dir = std::env::temp_dir().join(format!("flash-vn-exp-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let p1 = unique_export_path(&dir, "20261228-100000");
        assert!(p1.ends_with("flash-voice-note-20261228-100000.md"));
        fs::write(&p1, b"x").unwrap();
        let p2 = unique_export_path(&dir, "20261228-100000");
        assert!(p2.ends_with("flash-voice-note-20261228-100000-2.md"));
        let _ = fs::remove_dir_all(&dir);
    }
}
