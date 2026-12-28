//! Local offline Dictation and Voice Note for Linux (PipeWire + whisper.cpp).
//!
//! Mirrors `apps/mac/Flash/Sources/FlashKit/{Dictation,VoiceNote}` and the Dictation Settings
//! page using `flash-core`'s `DictationService` for vocabulary, phonetics, styling, and history.
//! Spoken text, prompts, audio, and file paths are never written to logs.

pub mod audio;
pub mod controller;
pub mod models;
pub mod pill;
pub mod settings;
mod settings_lists;
pub mod sha1;
pub mod trigger;
pub mod voice_note;
pub mod whisper;

use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use flash_core::Core;

use crate::actions::ActionOutcome;
use crate::panel::PanelApp;
use crate::settings::{SettingsFocus, SettingsPage, SettingsTarget};

pub use self::pill::build_dictation_css;

/// Whisper GGML model sizes matching `WhisperModelSize` in `DictationTypes.swift`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WhisperModelSize {
    Tiny,
    Base,
    Small,
}

impl WhisperModelSize {
    pub const ALL: &[Self] = &[Self::Tiny, Self::Base, Self::Small];

    pub fn from_setting(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "tiny" => Self::Tiny,
            "small" => Self::Small,
            // Legacy "turbo" falls back to Base (142 MB), matching core and macOS.
            _ => Self::Base,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Tiny => "tiny",
            Self::Base => "base",
            Self::Small => "small",
        }
    }

    pub const fn file_name(self) -> &'static str {
        match self {
            Self::Tiny => "ggml-tiny.en.bin",
            Self::Base => "ggml-base.bin",
            Self::Small => "ggml-small.bin",
        }
    }

    pub const fn sha1(self) -> &'static str {
        match self {
            Self::Tiny => "c78c86eb1a8faa21b369bcd33207cc90d64ae9df",
            Self::Base => "465707469ff3a37a2b9b8d8f89f2f99de7299dac",
            Self::Small => "55356645c2b361a969dfd0ef2c5a50d530afd8d5",
        }
    }

    pub const fn download_url(self) -> &'static str {
        match self {
            Self::Tiny => {
                "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-tiny.en.bin"
            }
            Self::Base => "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.bin",
            Self::Small => {
                "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small.bin"
            }
        }
    }

    pub const fn title(self) -> &'static str {
        match self {
            Self::Tiny => "Tiny (English, 75 MB)",
            Self::Base => "Base (Multilingual, 142 MB)",
            Self::Small => "Small (Multilingual, 466 MB)",
        }
    }
}

/// `[dictation] hotkey_mode` values matching `DictationTriggerMode` in `DictationTypes.swift`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DictationTriggerMode {
    Toggle,
    Hold,
    DoubleTap,
}

impl DictationTriggerMode {
    pub fn from_setting(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "hold" => Self::Hold,
            "double_tap" => Self::DoubleTap,
            _ => Self::Toggle,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Toggle => "toggle",
            Self::Hold => "hold",
            Self::DoubleTap => "double_tap",
        }
    }
}

/// `[dictation] duck_audio` values matching `DictationDuckMode` in `DictationTypes.swift`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DictationDuckMode {
    Off,
    Duck,
    Mute,
}

impl DictationDuckMode {
    pub fn from_setting(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "off" => Self::Off,
            "mute" => Self::Mute,
            _ => Self::Duck,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Duck => "duck",
            Self::Mute => "mute",
        }
    }
}

/// Text style profile matching `DictationStyle` in `DictationTypes.swift`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DictationStyle {
    Formal,
    Casual,
    Code,
    Raw,
}

impl DictationStyle {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "formal" => Self::Formal,
            "casual" => Self::Casual,
            "code" => Self::Code,
            _ => Self::Raw,
        }
    }

    pub const fn title(self) -> &'static str {
        match self {
            Self::Formal => "Formal",
            Self::Casual => "Casual",
            Self::Code => "Code",
            Self::Raw => "Raw",
        }
    }
}

/// Destination of a completed dictation (`DictationTarget` in `DictationTypes.swift`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DictationTarget {
    Cursor { app_id: Option<String> },
    Note,
}

impl DictationTarget {
    pub fn app_id(&self) -> &str {
        match self {
            Self::Cursor { app_id: Some(id) } => id.as_str(),
            _ => "",
        }
    }
}

/// Curated BCP-47 tags matching `DictationLocaleCapabilities.curatedTags`.
pub const CURATED_LOCALES: &[(&str, &str)] = &[
    ("en-US", "English (US)"),
    ("en-GB", "English (UK)"),
    ("tr-TR", "Turkish (T\u{00FC}rk\u{00E7}e)"),
    ("de-DE", "German (Deutsch)"),
    ("fr-FR", "French (Fran\u{00E7}ais)"),
    ("es-ES", "Spanish (Espa\u{00F1}ol)"),
    ("it-IT", "Italian (Italiano)"),
    ("pt-BR", "Portuguese (Brasil)"),
    ("nl-NL", "Dutch (Nederlands)"),
    ("pl-PL", "Polish (Polski)"),
    ("ja-JP", "Japanese (\u{65E5}\u{672C}\u{8A9E})"),
    ("ko-KR", "Korean (\u{D55C}\u{AD6D}\u{C5B4})"),
    ("zh-CN", "Chinese (Simplified)"),
    (
        "ar-SA",
        "Arabic (\u{0627}\u{0644}\u{0639}\u{0631}\u{0628}\u{064A}\u{0629})",
    ),
];

/// Maps `[dictation_locale] language` to a whisper.cpp `-l` ISO-639-1 code (`"auto"`, `"tr"`, `"en"`).
pub fn whisper_language_code(setting: &str) -> String {
    let trimmed = setting.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("auto") {
        return "auto".to_owned();
    }
    trimmed
        .split(['-', '_'])
        .next()
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase)
        .unwrap_or_else(|| "auto".to_owned())
}

/// Short uppercase pill badge (`EN`, `TR`, `DE`, ...) matching `DictationLocaleCapabilities.shortLanguageBadge`.
pub fn short_language_badge(setting: &str) -> String {
    let trimmed = setting.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("auto") {
        let lang = std::env::var("LC_ALL")
            .ok()
            .filter(|s| !s.is_empty())
            .or_else(|| std::env::var("LANG").ok().filter(|s| !s.is_empty()))
            .unwrap_or_else(|| "en".to_owned());
        return lang
            .split(['-', '_', '.'])
            .next()
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("C"))
            .map(str::to_ascii_uppercase)
            .unwrap_or_else(|| "EN".to_owned());
    }
    trimmed
        .split(['-', '_'])
        .next()
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_uppercase)
        .unwrap_or_else(|| "EN".to_owned())
}

/// Per-`PanelApp` holder for dictation controller, model manager, warm server, and voice note HUD.
pub struct DictationState {
    pub controller: controller::DictationController,
    pub voice_note: Option<Rc<voice_note::VoiceNoteWindow>>,
}

impl DictationState {
    pub fn new(core: Arc<Core>, data_dir: &Path) -> Self {
        let models = models::WhisperModelManager::new(data_dir);
        let server = whisper::WhisperServerManager::new(models.clone());
        Self {
            controller: controller::DictationController::new(core, models, server),
            voice_note: None,
        }
    }

    pub fn shutdown(&mut self) {
        if let Some(vn) = self.voice_note.take() {
            vn.close();
        }
        self.controller.shutdown();
    }
}

/// Maps `dictation.*` and `tool.voice_note` `FlashCommand` slugs to `ActionOutcome`.
pub fn outcome_for_command(cmd: &str) -> Option<ActionOutcome> {
    match cmd {
        "dictate" => Some(ActionOutcome::Dictate),
        "dictate_to_note" => Some(ActionOutcome::DictateToNote),
        "dictation_history" => Some(ActionOutcome::DictationHistory),
        "dictation_vocabulary" => Some(ActionOutcome::DictationVocabulary),
        "voice_note" => Some(ActionOutcome::VoiceNote),
        _ => None,
    }
}

impl PanelApp {
    /// Handles dictation & voice note outcomes, returning `None` when consumed.
    pub(crate) fn handle_dictation_outcome(
        &mut self,
        outcome: ActionOutcome,
        from_hotkey: bool,
    ) -> Option<ActionOutcome> {
        match outcome {
            ActionOutcome::Dictate | ActionOutcome::DictateToNote => {
                let to_note = matches!(outcome, ActionOutcome::DictateToNote);
                let prev_window = if self.is_visible {
                    let w = self.last_focused_window.clone();
                    self.hide();
                    w
                } else {
                    None
                };
                let app = self.app.clone();
                self.dictation
                    .controller
                    .command_invoked(&app, to_note, from_hotkey, prev_window);
                None
            }
            ActionOutcome::DictationHistory | ActionOutcome::DictationVocabulary => {
                self.hide();
                let (app, core) = (self.app.clone(), Arc::clone(&self.core));
                gtk4::glib::idle_add_local_once(move || {
                    crate::settings::open_with_panel_at(
                        &app,
                        &core,
                        SettingsTarget {
                            page: SettingsPage::Dictation,
                            item: None,
                            focus: SettingsFocus::None,
                        },
                    );
                });
                None
            }
            ActionOutcome::VoiceNote => {
                self.hide();
                if let Some(old) = self.dictation.voice_note.take() {
                    old.close();
                }
                let app = self.app.clone();
                let vn = voice_note::VoiceNoteWindow::open(
                    &app,
                    Arc::clone(&self.core),
                    self.dictation.controller.models.clone(),
                    self.dictation.controller.server.clone(),
                );
                self.dictation.voice_note = Some(vn);
                None
            }
            other => Some(other),
        }
    }

    pub(crate) fn on_dictation_settings_changed(&mut self, section: &str) {
        if section == "dictation" {
            self.hotkeys.sync();
            let model = self
                .core
                .setting_get("dictation.whisper_model")
                .ok()
                .and_then(|r| crate::settings::toml_frag::decode_string(&r))
                .map(|s| WhisperModelSize::from_setting(&s))
                .unwrap_or(WhisperModelSize::Base);
            self.dictation.controller.server.model_changed(model);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_legacy_turbo_and_language_codes() {
        assert_eq!(
            WhisperModelSize::from_setting("turbo"),
            WhisperModelSize::Base
        );
        assert_eq!(
            WhisperModelSize::from_setting("small"),
            WhisperModelSize::Small
        );
        assert_eq!(whisper_language_code("tr-TR"), "tr");
        assert_eq!(whisper_language_code("en_US"), "en");
        assert_eq!(whisper_language_code("auto"), "auto");
        assert_eq!(short_language_badge("tr-TR"), "TR");
        assert_eq!(short_language_badge("en-US"), "EN");
    }
}
