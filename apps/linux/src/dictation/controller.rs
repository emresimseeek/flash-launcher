//! Coordinates dictation trigger rules, `pw-record` capture, audio ducking, pill updates,
//! local whisper.cpp transcription, core formatting/history, and paste or Flash Note delivery.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use flash_core::Core;
use flash_core::notes::NoteSaveInput;
use gtk4::{Application, glib};

use crate::panel::{show_status_from_worker, spawn_worker, with_app_state};
use crate::paste::{self, FocusedWindow};
use crate::settings::toml_frag;

use super::audio::{AudioCapture, AudioDucker};
use super::models::{WhisperModelManager, load_input_device};
use super::pill::{DictationPill, PillPhase, PillState};
use super::trigger::{DictationTrigger, TriggerEffect};
use super::whisper::{WhisperServerManager, resolved_prompt, transcribe_local};
use super::{
    DictationDuckMode, DictationStyle, DictationTarget, DictationTriggerMode, WhisperModelSize,
    short_language_badge, whisper_language_code,
};

/// `DictationController.swift`: `static let noteTitle = "Dictations"`.
const NOTE_TITLE: &str = "Dictations";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Listening,
    Transcribing,
}

#[derive(Debug, Clone)]
struct FormatReply {
    text: String,
    style: String,
}

pub struct DictationController {
    core: Arc<Core>,
    pub models: WhisperModelManager,
    pub server: WhisperServerManager,
    phase: Phase,
    trigger: DictationTrigger,
    target: DictationTarget,
    paste_window: Option<FocusedWindow>,
    capture: Option<AudioCapture>,
    ducker: AudioDucker,
    pill: DictationPill,
    pill_state: PillState,
    started_at_ms: i64,
    active_language: String,
    active_prompt: Option<String>,
    active_model: WhisperModelSize,
    cancel_flag: Option<Arc<AtomicBool>>,
    generation: u64,
}

impl DictationController {
    pub fn new(core: Arc<Core>, models: WhisperModelManager, server: WhisperServerManager) -> Self {
        let pill = DictationPill::new(
            || {
                with_app_state(|st| st.dictation.controller.stop());
            },
            || {
                with_app_state(|st| st.dictation.controller.cancel());
            },
        );
        Self {
            core,
            models,
            server,
            phase: Phase::Idle,
            trigger: DictationTrigger::new(DictationTriggerMode::Toggle),
            target: DictationTarget::Cursor { app_id: None },
            paste_window: None,
            capture: None,
            ducker: AudioDucker::new(),
            pill,
            pill_state: PillState::default(),
            started_at_ms: 0,
            active_language: "auto".to_owned(),
            active_prompt: None,
            active_model: WhisperModelSize::Base,
            cancel_flag: None,
            generation: 0,
        }
    }

    pub fn is_active(&self) -> bool {
        self.phase != Phase::Idle
    }

    fn is_enabled(&self) -> bool {
        self.core
            .setting_get("dictation.enabled")
            .ok()
            .and_then(|r| toml_frag::decode_bool(&r))
            .unwrap_or(true)
    }

    pub fn trigger_mode(&self) -> DictationTriggerMode {
        self.core
            .setting_get("dictation.hotkey_mode")
            .ok()
            .and_then(|r| toml_frag::decode_string(&r))
            .map(|s| DictationTriggerMode::from_setting(&s))
            .unwrap_or(DictationTriggerMode::Toggle)
    }

    fn duck_mode(&self) -> DictationDuckMode {
        self.core
            .setting_get("dictation.duck_audio")
            .ok()
            .and_then(|r| toml_frag::decode_string(&r))
            .map(|s| DictationDuckMode::from_setting(&s))
            .unwrap_or(DictationDuckMode::Duck)
    }

    fn whisper_model(&self) -> WhisperModelSize {
        self.core
            .setting_get("dictation.whisper_model")
            .ok()
            .and_then(|r| toml_frag::decode_string(&r))
            .map(|s| WhisperModelSize::from_setting(&s))
            .unwrap_or(WhisperModelSize::Base)
    }

    fn language_setting(&self) -> String {
        self.core
            .setting_get("dictation_locale.language")
            .ok()
            .and_then(|r| toml_frag::decode_string(&r))
            .unwrap_or_else(|| "auto".to_owned())
    }

    fn custom_vocabulary(&self) -> Vec<String> {
        self.core
            .setting_get("dictation.vocabulary")
            .ok()
            .and_then(|r| toml_frag::decode_string_list(&r))
            .unwrap_or_default()
    }

    pub fn command_invoked(
        &mut self,
        app: &Application,
        to_note: bool,
        from_hotkey: bool,
        fallback_window: Option<FocusedWindow>,
    ) {
        if !self.is_enabled() {
            show_status_from_worker("Dictation is off: Settings > Dictation".to_owned());
            return;
        }
        self.trigger.mode = self.trigger_mode();
        let effect = if from_hotkey {
            self.trigger.press(now_ms())
        } else if self.is_active() {
            TriggerEffect::Stop
        } else {
            self.trigger.start_directly()
        };
        match effect {
            TriggerEffect::Start => {
                let target_win = if to_note {
                    None
                } else {
                    fallback_window.or_else(paste::capture_focused_window)
                };
                let target = if to_note {
                    DictationTarget::Note
                } else {
                    DictationTarget::Cursor {
                        app_id: target_win.as_ref().map(|w| w.class.clone()),
                    }
                };
                self.begin(app, target, target_win);
            }
            TriggerEffect::Stop => self.stop(),
            TriggerEffect::None => {
                if matches!(
                    self.trigger.phase(),
                    super::trigger::TriggerPhase::Armed { .. }
                ) {
                    show_status_from_worker("Press again to dictate.".to_owned());
                }
            }
        }
    }

    pub fn hotkey_released(&mut self) {
        if self.trigger.release() == TriggerEffect::Stop {
            self.stop();
        }
    }

    fn begin(
        &mut self,
        app: &Application,
        target: DictationTarget,
        target_win: Option<FocusedWindow>,
    ) {
        if self.phase != Phase::Idle {
            return;
        }
        let model = self.whisper_model();
        if let Some(err) = self.models.readiness_error(model) {
            self.trigger.reset();
            show_status_from_worker(err);
            return;
        }

        let language = self.language_setting();
        let app_id = target.app_id();
        let prompt = self.resolve_prompt(app_id, &language);
        let style = self.preview_style(app_id);

        let generation = self.generation.wrapping_add(1);
        self.generation = generation;
        let device = load_input_device(self.core.data_dir());

        let capture = match AudioCapture::start(
            device.as_deref(),
            move |level| {
                glib::MainContext::default().invoke(move || {
                    with_app_state(move |st| {
                        if st.dictation.controller.generation == generation {
                            st.dictation.controller.pill.push_level(level);
                        }
                    });
                });
            },
            move || {
                glib::MainContext::default().invoke(move || {
                    with_app_state(move |st| {
                        if st.dictation.controller.generation == generation
                            && st.dictation.controller.phase == Phase::Listening
                        {
                            st.dictation.controller.stop();
                        }
                    });
                });
            },
            move |msg| {
                glib::MainContext::default().invoke(move || {
                    with_app_state(move |st| {
                        if st.dictation.controller.generation == generation {
                            st.dictation.controller.fail(msg);
                        }
                    });
                });
            },
        ) {
            Ok(cap) => cap,
            Err(err) => {
                self.trigger.reset();
                show_status_from_worker(err);
                return;
            }
        };

        // Warm whisper-server in the background while the user speaks.
        self.server.warm_up(model);
        self.ducker.begin(self.duck_mode());

        self.phase = Phase::Listening;
        self.target = target.clone();
        self.paste_window = target_win;
        self.capture = Some(capture);
        self.started_at_ms = now_ms();
        self.active_language = language.clone();
        self.active_prompt = prompt;
        self.active_model = model;
        self.pill_state = PillState {
            phase: PillPhase::Listening,
            style,
            language_badge: short_language_badge(&language),
            target,
            partial: String::new(),
        };
        self.pill.present(app, &self.pill_state);
    }

    pub fn stop(&mut self) {
        if self.phase != Phase::Listening {
            return;
        }
        let Some(capture) = self.capture.take() else {
            self.finish_session();
            return;
        };
        self.trigger.reset();
        self.ducker.restore();
        self.phase = Phase::Transcribing;
        self.pill_state.phase = PillPhase::Transcribing;
        self.pill.update(&self.pill_state);

        let generation = self.generation;
        let model = self.active_model;
        let language = whisper_language_code(&self.active_language);
        let prompt = self.active_prompt.clone();
        let models = self.models.clone();
        let server = self.server.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel_flag = Some(Arc::clone(&cancel));

        spawn_worker("flash-dictation-stt", move || {
            let audio = capture.stop();
            let result = if audio.is_silent() {
                Ok((String::new(), audio.hit_limit))
            } else {
                transcribe_local(
                    &audio.pcm,
                    model,
                    &language,
                    prompt.as_deref(),
                    &models,
                    &server,
                    &cancel,
                )
                .map(|text| (text, audio.hit_limit))
            };
            glib::MainContext::default().invoke(move || {
                with_app_state(move |st| {
                    st.dictation.controller.on_transcribed(generation, result);
                });
            });
        });
    }

    pub fn cancel(&mut self) {
        if self.phase == Phase::Idle {
            return;
        }
        if let Some(flag) = self.cancel_flag.take() {
            flag.store(true, Ordering::Release);
        }
        if let Some(cap) = self.capture.take() {
            cap.cancel();
        }
        self.finish_session();
    }

    fn fail(&mut self, message: String) {
        if self.phase == Phase::Idle {
            return;
        }
        self.cancel();
        show_status_from_worker(message);
    }

    fn on_transcribed(&mut self, generation: u64, result: Result<(String, bool), String>) {
        if self.generation != generation || self.phase != Phase::Transcribing {
            return;
        }
        let target = self.target.clone();
        let target_win = self.paste_window.take();
        let language = self.active_language.clone();
        let duration_ms = (now_ms() - self.started_at_ms).max(0);
        self.finish_session();

        let (raw, hit_limit) = match result {
            Ok(pair) => pair,
            Err(err) => {
                show_status_from_worker(err);
                return;
            }
        };
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            show_status_from_worker(if hit_limit {
                "Recording limit reached; nothing was heard.".to_owned()
            } else {
                "Nothing was heard.".to_owned()
            });
            return;
        }

        let app_id = target.app_id();
        let formatted = self.format_text(trimmed, app_id, &language);
        self.record_history(&formatted.text, app_id, &formatted.style, duration_ms);

        match target {
            DictationTarget::Note => {
                self.save_to_note(&formatted.text);
            }
            DictationTarget::Cursor { .. } => {
                let text = formatted.text;
                with_app_state(move |st| {
                    st.copy_text_own(&text);
                    paste::schedule_paste(target_win, |msg| {
                        show_status_from_worker(msg);
                    });
                    if hit_limit {
                        st.set_status("Recording limit (5 min) reached; pasted transcript.");
                    }
                });
            }
        }
    }

    fn finish_session(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.cancel_flag = None;
        self.capture = None;
        self.paste_window = None;
        self.ducker.restore();
        self.trigger.reset();
        self.phase = Phase::Idle;
        self.pill.dismiss();
    }

    fn resolve_prompt(&self, app_id: &str, language: &str) -> Option<String> {
        let cmd = serde_json::json!({
            "op": "resolve_hints",
            "app_id": app_id,
            "language": language,
            "context_terms": [],
        })
        .to_string();
        if let Ok(json) = self.core.dictation_command_json(&cmd)
            && let Ok(val) = serde_json::from_str::<serde_json::Value>(&json)
            && let Some(prompt) = val.get("whisperPrompt").and_then(serde_json::Value::as_str)
            && !prompt.trim().is_empty()
        {
            return Some(prompt.to_owned());
        }
        resolved_prompt(&self.custom_vocabulary(), None)
    }

    fn preview_style(&self, app_id: &str) -> DictationStyle {
        let formatted = self.format_text("", app_id, "");
        DictationStyle::parse(&formatted.style)
    }

    fn format_text(&self, text: &str, app_id: &str, language: &str) -> FormatReply {
        let mut cmd = serde_json::json!({
            "op": "format_text",
            "text": text,
            "app_id": app_id,
        });
        if !language.trim().is_empty() {
            cmd["language"] = serde_json::Value::String(language.to_owned());
        }
        if let Ok(json) = self.core.dictation_command_json(&cmd.to_string())
            && let Ok(val) = serde_json::from_str::<serde_json::Value>(&json)
            && let Some(formatted) = val.get("text").and_then(serde_json::Value::as_str)
        {
            let style = val
                .get("style")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("raw");
            return FormatReply {
                text: formatted.to_owned(),
                style: style.to_owned(),
            };
        }
        FormatReply {
            text: text.to_owned(),
            style: "raw".to_owned(),
        }
    }

    fn record_history(&self, text: &str, app_id: &str, style: &str, duration_ms: i64) {
        let cmd = serde_json::json!({
            "op": "history_add",
            "text": text,
            "app_id": app_id,
            "style": style,
            "duration_ms": duration_ms,
        })
        .to_string();
        let _ = self.core.dictation_command_json(&cmd);
    }

    fn save_to_note(&self, text: &str) {
        let existing = self
            .core
            .notes_list()
            .ok()
            .and_then(|list| list.into_iter().find(|n| n.title == NOTE_TITLE));
        let (id, body, pinned) = match existing {
            Some(n) => {
                let next_body = if n.body.is_empty() {
                    text.to_owned()
                } else {
                    format!("{}\n\n{text}", n.body)
                };
                (n.id, next_body, n.pinned)
            }
            None => (String::new(), text.to_owned(), false),
        };
        let input = NoteSaveInput {
            id: &id,
            title: NOTE_TITLE,
            body: &body,
            pinned,
        };
        match self.core.notes_save(input) {
            Ok(_) => show_status_from_worker("Saved to Flash Notes.".to_owned()),
            Err(e) => show_status_from_worker(format!("The dictation could not be saved: {e}")),
        }
    }

    pub fn shutdown(&mut self) {
        self.cancel();
        self.models.cancel_all();
        self.server.shutdown();
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}
