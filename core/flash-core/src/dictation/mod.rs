//! Offline System-Wide Dictation core service: custom vocabulary canonicalization,
//! Tier 1 phonetic/N-best correction, Tier 2 AI cleanup prompt/validation/runner,
//! app-aware auto-styling, and on-device Dictation History persistence.
//!
//! Spoken text, context hints, prompts, and model replies are never written to logs.

pub mod cleanup;
pub mod phonetics;
pub mod styling;
pub mod vocabulary;

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use flash_store::{DictationHistoryRow, MAX_DICTATION_HISTORY, WriteOp};
use serde::{Deserialize, Serialize};

use crate::clock::CoreClock;
use crate::error::Error;
use crate::notice::Notice;
use crate::search::Shared;
use crate::settings::{SettingsSnapshot, Table, Value};
use crate::sync::lock;
use crate::writer::WriterHandle;

use self::cleanup::{
    AI_CLEANUP_TOTAL_TIMEOUT, DictationAiTarget, build_cleanup_prompts, build_whisper_prompt,
    effective_terms, run_ai_cleanup_blocking, validate_cleanup_output,
};
use self::phonetics::{apply_phonetics_and_replacements, recover_from_alternatives};
use self::styling::{DictationStyle, apply_style, resolve_style};
use self::vocabulary::{DEFAULT_VOCABULARY, apply_vocabulary_with_locale, is_turkish_locale};

static NEXT_HISTORY_SEQ: AtomicU64 = AtomicU64::new(1);
const APPLE_CONTEXTUAL_LIMIT: usize = 100;

/// Live `[dictation_smart]` settings snapshot.
#[derive(Debug, Clone)]
pub struct DictationSmartSettings {
    /// Apply built-in technical vocabulary, TR/EN phonetic fixes, and N-best recovery.
    pub phonetic_correction: bool,
    /// Harvest transient in-memory app/context hints to bias recognition.
    pub auto_context: bool,
    /// Post-transcription AI cleanup mode (`"auto"`, `"off"`, `"on_device"`, `"flash_ai"`).
    pub ai_cleanup: String,
    /// Automatically download the Base model (`ggml-base.bin`, 142 MB) in hybrid mode.
    pub auto_download_turbo: bool,
    /// Custom `heard -> replacement` phrase corrections.
    pub replacements: BTreeMap<String, String>,
}

impl Default for DictationSmartSettings {
    fn default() -> Self {
        Self {
            phonetic_correction: true,
            auto_context: true,
            ai_cleanup: "auto".to_owned(),
            auto_download_turbo: true,
            replacements: BTreeMap::new(),
        }
    }
}

impl DictationSmartSettings {
    /// Extracts typed `[dictation_smart]` settings from a TOML table.
    #[must_use]
    pub fn from_table(table: &Table) -> Self {
        let mut out = Self::default();
        if let Some(v) = table.get("phonetic_correction").and_then(Value::as_bool) {
            out.phonetic_correction = v;
        }
        if let Some(v) = table.get("auto_context").and_then(Value::as_bool) {
            out.auto_context = v;
        }
        if let Some(v) = table.get("ai_cleanup").and_then(Value::as_str) {
            v.clone_into(&mut out.ai_cleanup);
        }
        if let Some(v) = table.get("auto_download_turbo").and_then(Value::as_bool) {
            out.auto_download_turbo = v;
        }
        if let Some(Value::Table(map)) = table.get("replacements") {
            for (k, v) in map {
                if let Some(target) = v.as_str() {
                    let kt = k.trim();
                    let vt = target.trim();
                    if !kt.is_empty() && !vt.is_empty() {
                        out.replacements.insert(kt.to_owned(), vt.to_owned());
                    }
                }
            }
        }
        out
    }
}

/// Live `[dictation]`, `[dictation_locale]`, and `[dictation_smart]` settings snapshot.
#[derive(Debug, Clone)]
pub struct DictationSettings {
    /// Whether Dictate commands are enabled.
    pub enabled: bool,
    /// Transcription engine (`"apple_speech"`, `"apple_on_device"`, `"whisper_local"`, `"hybrid_whisper"`).
    pub engine: String,
    /// Local whisper model size (`"tiny"`, `"base"`, `"small"`).
    pub whisper_model: String,
    /// Hotkey trigger mode (`"toggle"`, `"hold"`, `"double_tap"`).
    pub hotkey_mode: String,
    /// Audio ducking mode (`"off"`, `"duck"`, `"mute"`).
    pub duck_audio: String,
    /// Persist completed dictations locally in SQLite.
    pub keep_history: bool,
    /// Apply app-aware auto-styling rules.
    pub auto_styling: bool,
    /// Custom technical vocabulary terms.
    pub vocabulary: Vec<String>,
    /// Per-app auto-styling overrides (`app_id -> style`).
    pub app_styles: BTreeMap<String, String>,
    /// Preferred dictation language (`"auto"` or BCP-47 tag).
    pub language: String,
    /// Zero-touch smart dictation options.
    pub smart: DictationSmartSettings,
}

impl Default for DictationSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            engine: "apple_speech".to_owned(),
            whisper_model: "base".to_owned(),
            hotkey_mode: "toggle".to_owned(),
            duck_audio: "duck".to_owned(),
            keep_history: true,
            auto_styling: true,
            vocabulary: Vec::new(),
            app_styles: BTreeMap::new(),
            language: "auto".to_owned(),
            smart: DictationSmartSettings::default(),
        }
    }
}

impl DictationSettings {
    /// Extracts typed `[dictation]`, `[dictation_locale]`, and `[dictation_smart]` settings.
    #[must_use]
    pub fn from_snapshot(snap: &SettingsSnapshot) -> Self {
        let mut out = snap.section("dictation").map_or_default(Self::from_table);
        if let Some(locale) = snap.section("dictation_locale")
            && let Some(lang) = locale.get("language").and_then(Value::as_str)
        {
            lang.clone_into(&mut out.language);
        }
        if let Some(smart) = snap.section("dictation_smart") {
            out.smart = DictationSmartSettings::from_table(smart);
        }
        out
    }

    /// Extracts typed `[dictation]` settings from a `[dictation]` table.
    #[must_use]
    pub fn from_table(table: &Table) -> Self {
        let mut out = Self::default();
        if let Some(v) = table.get("enabled").and_then(Value::as_bool) {
            out.enabled = v;
        }
        if let Some(v) = table.get("engine").and_then(Value::as_str) {
            v.clone_into(&mut out.engine);
        }
        if let Some(v) = table.get("whisper_model").and_then(Value::as_str) {
            // Legacy Turbo (547 MB) config values fall back to Base (142 MB) without failing load.
            if v.eq_ignore_ascii_case("turbo") {
                "base".clone_into(&mut out.whisper_model);
            } else {
                v.clone_into(&mut out.whisper_model);
            }
        }
        if let Some(v) = table.get("hotkey_mode").and_then(Value::as_str) {
            v.clone_into(&mut out.hotkey_mode);
        }
        if let Some(v) = table.get("duck_audio").and_then(Value::as_str) {
            v.clone_into(&mut out.duck_audio);
        }
        if let Some(v) = table.get("keep_history").and_then(Value::as_bool) {
            out.keep_history = v;
        }
        if let Some(v) = table.get("auto_styling").and_then(Value::as_bool) {
            out.auto_styling = v;
        }
        if let Some(Value::Array(items)) = table.get("vocabulary") {
            out.vocabulary = items
                .iter()
                .filter_map(|v| v.as_str().map(str::trim))
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect();
        }
        if let Some(Value::Table(map)) = table.get("app_styles") {
            for (k, v) in map {
                if let Some(style) = v.as_str() {
                    out.app_styles.insert(k.clone(), style.to_owned());
                }
            }
        }
        out
    }
}

/// JSON representation of one Dictation History item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DictationHistoryItem {
    /// Stable entry id.
    pub id: String,
    /// Formatted spoken text.
    pub text: String,
    /// Target application identifier.
    pub app_id: String,
    /// Applied style (`"formal"`, `"casual"`, `"code"`, `"raw"`).
    pub style: String,
    /// Recording duration in milliseconds.
    pub duration_ms: i64,
    /// Creation timestamp in Unix milliseconds.
    pub created_at_ms: i64,
}

impl From<DictationHistoryRow> for DictationHistoryItem {
    fn from(r: DictationHistoryRow) -> Self {
        Self {
            id: r.id,
            text: r.text,
            app_id: r.app_id,
            style: r.style,
            duration_ms: r.duration_ms,
            created_at_ms: r.created_at,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum DictationCommand {
    FormatText {
        text: String,
        #[serde(default)]
        app_id: String,
        #[serde(default)]
        style_override: Option<String>,
        #[serde(default)]
        language: String,
        #[serde(default)]
        context_terms: Vec<String>,
        #[serde(default)]
        alternatives: Vec<Vec<String>>,
    },
    ResolveHints {
        #[serde(default)]
        #[expect(
            dead_code,
            reason = "accepted for wire parity with client format calls"
        )]
        app_id: String,
        #[serde(default)]
        language: String,
        #[serde(default)]
        context_terms: Vec<String>,
    },
    AiCleanupPrompt {
        text: String,
        #[serde(default)]
        app_id: String,
        #[serde(default)]
        language: String,
        #[serde(default)]
        style: Option<String>,
        #[serde(default)]
        context_terms: Vec<String>,
    },
    AiCleanupValidate {
        original: String,
        candidate: String,
        #[serde(default)]
        app_id: String,
        #[serde(default)]
        language: String,
        #[serde(default)]
        context_terms: Vec<String>,
    },
    AiCleanupRun {
        text: String,
        #[serde(default)]
        app_id: String,
        #[serde(default)]
        language: String,
        #[serde(default)]
        style: Option<String>,
        #[serde(default)]
        context_terms: Vec<String>,
        #[serde(default)]
        local_only: bool,
    },
    SmartStatus,
    HistoryAdd {
        text: String,
        #[serde(default)]
        app_id: String,
        #[serde(default)]
        style: String,
        #[serde(default)]
        duration_ms: i64,
    },
    HistoryList {
        #[serde(default)]
        limit: Option<usize>,
    },
    HistoryDelete {
        id: String,
    },
    HistoryClear,
    DefaultVocabulary,
}

struct DictationInner {
    settings: DictationSettings,
    history: Vec<DictationHistoryItem>,
    writer: Option<WriterHandle>,
    shared: Option<Arc<Shared>>,
}

/// Core-owned Dictation service shared across macOS and Windows.
pub struct DictationService {
    clock: Arc<CoreClock>,
    inner: Mutex<DictationInner>,
}

impl DictationService {
    /// Creates an unattached Dictation service with default settings.
    #[must_use]
    pub fn new(clock: Arc<CoreClock>) -> Self {
        Self {
            clock,
            inner: Mutex::new(DictationInner {
                settings: DictationSettings::default(),
                history: Vec::new(),
                writer: None,
                shared: None,
            }),
        }
    }

    /// Attaches persisted history, settings, writer, and search notifier.
    pub(crate) fn attach(
        &self,
        history: Vec<DictationHistoryRow>,
        settings: DictationSettings,
        writer: WriterHandle,
        shared: Arc<Shared>,
    ) {
        let mut inner = lock(&self.inner);
        inner.settings = settings;
        inner.history = history
            .into_iter()
            .map(DictationHistoryItem::from)
            .collect();
        inner.writer = Some(writer);
        inner.shared = Some(shared);
    }

    /// Updates cached `[dictation]` settings when config changes.
    pub(crate) fn update_settings(&self, table: &Table) {
        let mut inner = lock(&self.inner);
        let prev_lang = inner.settings.language.clone();
        let prev_smart = inner.settings.smart.clone();
        let mut next = DictationSettings::from_table(table);
        next.language = prev_lang;
        next.smart = prev_smart;
        inner.settings = next;
    }

    /// Refreshes `[dictation]`, `[dictation_locale]`, and `[dictation_smart]` from a full snapshot.
    pub(crate) fn sync_snapshot(&self, snap: &SettingsSnapshot) {
        let mut inner = lock(&self.inner);
        inner.settings = DictationSettings::from_snapshot(snap);
    }

    /// Executes one JSON-encoded Dictation command without external AI resolution.
    pub fn handle_command_json(&self, raw: &str) -> Result<String, Error> {
        self.handle_command_json_with_ai(raw, &|_| None)
    }

    /// Executes one JSON-encoded Dictation command using `ai_resolver` for optional Tier 2 AI runs.
    #[expect(
        clippy::too_many_lines,
        reason = "single JSON command dispatcher across dictation operations"
    )]
    pub(crate) fn handle_command_json_with_ai(
        &self,
        raw: &str,
        ai_resolver: &dyn Fn(bool) -> Option<DictationAiTarget>,
    ) -> Result<String, Error> {
        let cmd: DictationCommand =
            serde_json::from_str(raw).map_err(|_| Error::InvalidArgument {
                what: "dictation command json",
            })?;
        match cmd {
            DictationCommand::FormatText {
                text,
                app_id,
                style_override,
                language,
                context_terms,
                alternatives,
            } => {
                let settings = lock(&self.inner).settings.clone();
                let style = style_override
                    .as_deref()
                    .and_then(DictationStyle::parse)
                    .unwrap_or_else(|| {
                        resolve_style(&app_id, settings.auto_styling, &settings.app_styles)
                    });
                let lang = pick_language(&language, &settings.language);
                let formatted =
                    format_pipeline(&text, style, lang, &settings, &context_terms, &alternatives);
                to_json(&serde_json::json!({
                    "text": formatted,
                    "style": style.as_str(),
                }))
            }
            DictationCommand::ResolveHints {
                app_id: _,
                language,
                context_terms,
            } => {
                let settings = lock(&self.inner).settings.clone();
                let lang = pick_language(&language, &settings.language);
                let ctx = if settings.smart.auto_context {
                    context_terms.as_slice()
                } else {
                    &[]
                };
                let terms = effective_terms(&settings.vocabulary, ctx, lang, 256);
                let contextual_strings: Vec<String> =
                    terms.iter().take(APPLE_CONTEXTUAL_LIMIT).cloned().collect();
                let whisper_prompt = build_whisper_prompt(lang, &terms);
                to_json(&serde_json::json!({
                    "contextualStrings": contextual_strings,
                    "whisperPrompt": whisper_prompt,
                    "effectiveTerms": terms,
                }))
            }
            DictationCommand::AiCleanupPrompt {
                text,
                app_id,
                language,
                style,
                context_terms,
            } => {
                let settings = lock(&self.inner).settings.clone();
                let resolved_style = style
                    .as_deref()
                    .and_then(DictationStyle::parse)
                    .unwrap_or_else(|| {
                        resolve_style(&app_id, settings.auto_styling, &settings.app_styles)
                    });
                let lang = pick_language(&language, &settings.language);
                let ctx = if settings.smart.auto_context {
                    context_terms.as_slice()
                } else {
                    &[]
                };
                let (system_prompt, user_prompt) =
                    build_cleanup_prompts(&text, resolved_style, lang, &settings.vocabulary, ctx);
                to_json(&serde_json::json!({
                    "systemPrompt": system_prompt,
                    "userPrompt": user_prompt,
                }))
            }
            DictationCommand::AiCleanupValidate {
                original,
                candidate,
                app_id,
                language,
                context_terms,
            } => {
                let settings = lock(&self.inner).settings.clone();
                let style = resolve_style(&app_id, settings.auto_styling, &settings.app_styles);
                let lang = pick_language(&language, &settings.language);
                if let Some(accepted) = validate_cleanup_output(&original, &candidate) {
                    let styled =
                        format_pipeline(&accepted, style, lang, &settings, &context_terms, &[]);
                    to_json(&serde_json::json!({
                        "accepted": true,
                        "text": styled,
                        "style": style.as_str(),
                    }))
                } else {
                    let fallback =
                        format_pipeline(&original, style, lang, &settings, &context_terms, &[]);
                    to_json(&serde_json::json!({
                        "accepted": false,
                        "text": fallback,
                        "style": style.as_str(),
                    }))
                }
            }
            DictationCommand::AiCleanupRun {
                text,
                app_id,
                language,
                style,
                context_terms,
                local_only,
            } => {
                let settings = lock(&self.inner).settings.clone();
                let resolved_style = style
                    .as_deref()
                    .and_then(DictationStyle::parse)
                    .unwrap_or_else(|| {
                        resolve_style(&app_id, settings.auto_styling, &settings.app_styles)
                    });
                let lang = pick_language(&language, &settings.language);
                let ctx = if settings.smart.auto_context {
                    context_terms.as_slice()
                } else {
                    &[]
                };
                if let Some(target) = ai_resolver(local_only) {
                    let (sys, usr) = build_cleanup_prompts(
                        &text,
                        resolved_style,
                        lang,
                        &settings.vocabulary,
                        ctx,
                    );
                    if let Some(raw_reply) =
                        run_ai_cleanup_blocking(&target, &sys, &usr, AI_CLEANUP_TOTAL_TIMEOUT)
                        && let Some(clean) = validate_cleanup_output(&text, &raw_reply)
                    {
                        let styled =
                            format_pipeline(&clean, resolved_style, lang, &settings, ctx, &[]);
                        return to_json(&serde_json::json!({
                            "usedAi": true,
                            "provider": target.provider.id(),
                            "text": styled,
                            "style": resolved_style.as_str(),
                        }));
                    }
                }
                let fallback = apply_style(&text, resolved_style);
                to_json(&serde_json::json!({
                    "usedAi": false,
                    "provider": "",
                    "text": fallback,
                    "style": resolved_style.as_str(),
                }))
            }
            DictationCommand::SmartStatus => {
                let settings = lock(&self.inner).settings.clone();
                let local_ai = ai_resolver(true).is_some();
                let flash_ai = ai_resolver(false).is_some();
                to_json(&serde_json::json!({
                    "phoneticCorrection": settings.smart.phonetic_correction,
                    "autoContext": settings.smart.auto_context,
                    "aiCleanup": settings.smart.ai_cleanup,
                    "autoDownloadTurbo": settings.smart.auto_download_turbo,
                    "replacementCount": settings.smart.replacements.len(),
                    "localAiAvailable": local_ai,
                    "flashAiAvailable": flash_ai,
                }))
            }
            DictationCommand::HistoryAdd {
                text,
                app_id,
                style,
                duration_ms,
            } => {
                let trimmed = text.trim();
                if trimmed.is_empty() {
                    return to_json(&serde_json::json!({ "saved": false }));
                }
                let now = self.clock.now_ms();
                let mut inner = lock(&self.inner);
                if !inner.settings.keep_history {
                    return to_json(&serde_json::json!({ "saved": false }));
                }
                let seq = NEXT_HISTORY_SEQ.fetch_add(1, Ordering::Relaxed);
                let id = format!("dict-{now}-{seq}");
                let style_name = DictationStyle::parse(&style)
                    .unwrap_or(DictationStyle::Raw)
                    .as_str()
                    .to_owned();
                let item = DictationHistoryItem {
                    id: id.clone(),
                    text: trimmed.to_owned(),
                    app_id: app_id.trim().to_owned(),
                    style: style_name.clone(),
                    duration_ms: duration_ms.max(0),
                    created_at_ms: now,
                };
                inner.history.insert(0, item.clone());
                let max_cap = usize::try_from(MAX_DICTATION_HISTORY).unwrap_or(500);
                if inner.history.len() > max_cap {
                    inner.history.truncate(max_cap);
                }
                if let Some(writer) = &inner.writer {
                    writer.send(WriteOp::DictationHistoryPut(DictationHistoryRow {
                        id,
                        text: item.text.clone(),
                        app_id: item.app_id.clone(),
                        style: style_name,
                        duration_ms: item.duration_ms,
                        created_at: now,
                    }));
                }
                notify_changed(&inner);
                to_json(&serde_json::json!({
                    "saved": true,
                    "item": item,
                }))
            }
            DictationCommand::HistoryList { limit } => {
                let inner = lock(&self.inner);
                let cap = limit.unwrap_or(100).clamp(1, 500);
                let slice: Vec<&DictationHistoryItem> = inner.history.iter().take(cap).collect();
                to_json(&slice)
            }
            DictationCommand::HistoryDelete { id } => {
                let target = id.trim();
                let mut inner = lock(&self.inner);
                let before = inner.history.len();
                inner.history.retain(|item| item.id != target);
                if inner.history.len() == before {
                    return Err(Error::NotFound {
                        what: "dictation history item",
                    });
                }
                if let Some(writer) = &inner.writer {
                    writer.send(WriteOp::DictationHistoryDelete {
                        id: target.to_owned(),
                    });
                }
                notify_changed(&inner);
                to_json(&serde_json::json!({ "deleted": target }))
            }
            DictationCommand::HistoryClear => {
                let mut inner = lock(&self.inner);
                let cleared = inner.history.len();
                inner.history.clear();
                if let Some(writer) = &inner.writer {
                    writer.send(WriteOp::DictationHistoryClear);
                }
                notify_changed(&inner);
                to_json(&serde_json::json!({ "cleared": cleared }))
            }
            DictationCommand::DefaultVocabulary => to_json(&DEFAULT_VOCABULARY),
        }
    }
}

fn pick_language<'a>(override_lang: &'a str, settings_lang: &'a str) -> &'a str {
    let trimmed = override_lang.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("auto") {
        settings_lang.trim()
    } else {
        trimmed
    }
}

fn format_pipeline(
    text: &str,
    style: DictationStyle,
    language: &str,
    settings: &DictationSettings,
    context_terms: &[String],
    alternatives: &[Vec<String>],
) -> String {
    let effective_ctx = if settings.smart.auto_context {
        context_terms
    } else {
        &[]
    };
    let step_text = if settings.smart.phonetic_correction {
        let known = effective_terms(&settings.vocabulary, effective_ctx, language, 512);
        let recovered =
            recover_from_alternatives(text, alternatives, &known, is_turkish_locale(language));
        apply_phonetics_and_replacements(
            &recovered,
            style,
            language,
            effective_ctx,
            &settings.smart.replacements,
        )
    } else {
        text.to_owned()
    };
    let vocab_applied = apply_vocabulary_with_locale(&step_text, &settings.vocabulary, language);
    apply_style(&vocab_applied, style)
}

fn notify_changed(inner: &DictationInner) {
    if let Some(shared) = &inner.shared {
        shared.post(Notice::DictationChanged);
    }
}

fn to_json<T: Serialize>(value: &T) -> Result<String, Error> {
    serde_json::to_string(value).map_err(|_| Error::InvalidArgument {
        what: "dictation json response",
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_turbo_whisper_model_setting_normalizes_to_base() {
        let (snap, warnings) = crate::settings::parse(
            "[dictation]\nwhisper_model = \"turbo\"\n",
            &[&crate::settings::DICTATION_SCHEMA],
        )
        .expect("legacy config must still load");
        assert_eq!(warnings.len(), 0);
        let settings = DictationSettings::from_snapshot(&snap);
        assert_eq!(settings.whisper_model, "base");
        assert_eq!(DictationSettings::default().whisper_model, "base");
    }

    #[test]
    fn format_text_and_history_round_trip() {
        let clock = Arc::new(CoreClock::fixed(5_000_000));
        let svc = DictationService::new(clock);

        let formal: serde_json::Value = serde_json::from_str(
            &svc.handle_command_json(
                r#"{"op":"format_text","text":"please check sqlite and graphql","app_id":"com.apple.mail"}"#,
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(formal["style"], "formal");
        assert_eq!(formal["text"], "Please check SQLite and GraphQL.");

        let casual: serde_json::Value = serde_json::from_str(
            &svc.handle_command_json(
                r#"{"op":"format_text","text":"shipping macos build now.","app_id":"com.tinyspeck.slackmacgap"}"#,
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(casual["style"], "casual");
        assert_eq!(casual["text"], "shipping macOS build now");

        let smart: serde_json::Value = serde_json::from_str(
            &svc.handle_command_json(
                r#"{"op":"format_text","text":"lazer bir tarafında enciniks keşi temizlenmiyor","app_id":"com.microsoft.vscode","language":"tr-TR"}"#,
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(
            smart["text"],
            "Layer 1 tarafında Nginx cache'i temizlenmiyor"
        );

        let hints: serde_json::Value = serde_json::from_str(
            &svc.handle_command_json(
                r#"{"op":"resolve_hints","app_id":"com.microsoft.vscode","language":"tr-TR","context_terms":["Valkey"]}"#,
            )
            .unwrap(),
        )
        .unwrap();
        assert!(hints["contextualStrings"].as_array().unwrap().len() <= APPLE_CONTEXTUAL_LIMIT);
        assert!(
            hints["whisperPrompt"]
                .as_str()
                .unwrap()
                .starts_with("Türkçe ve İngilizce yazılım terimleri: Valkey")
        );

        let validated: serde_json::Value = serde_json::from_str(
            &svc.handle_command_json(
                r#"{"op":"ai_cleanup_validate","original":"lazer bir enciniks keş","candidate":"Here is: Layer 1 Nginx cache","app_id":"com.microsoft.vscode","language":"tr-TR"}"#,
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(validated["accepted"], false);
        assert_eq!(validated["text"], "Layer 1 Nginx cache");

        let added: serde_json::Value = serde_json::from_str(
            &svc.handle_command_json(
                r#"{"op":"history_add","text":"Please check SQLite.","app_id":"com.apple.mail","style":"formal","duration_ms":2100}"#,
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(added["saved"], true);
        let id = added["item"]["id"].as_str().unwrap().to_owned();

        let list: Vec<DictationHistoryItem> =
            serde_json::from_str(&svc.handle_command_json(r#"{"op":"history_list"}"#).unwrap())
                .unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, id);

        svc.handle_command_json(&format!(r#"{{"op":"history_delete","id":"{id}"}}"#))
            .unwrap();
        let empty: Vec<DictationHistoryItem> =
            serde_json::from_str(&svc.handle_command_json(r#"{"op":"history_list"}"#).unwrap())
                .unwrap();
        assert_eq!(empty.len(), 0);
    }
}
