//! Offline System-Wide Dictation core service: custom vocabulary canonicalization,
//! app-aware auto-styling, and on-device Dictation History persistence.
//!
//! Spoken text is never written to logs.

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

use self::styling::{DictationStyle, apply_style, resolve_style};
use self::vocabulary::{DEFAULT_VOCABULARY, apply_vocabulary};

static NEXT_HISTORY_SEQ: AtomicU64 = AtomicU64::new(1);

/// Live `[dictation]` settings snapshot.
#[derive(Debug, Clone)]
pub struct DictationSettings {
    /// Whether Dictate commands are enabled.
    pub enabled: bool,
    /// Transcription engine (`"apple_speech"` or `"whisper_local"`).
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
        }
    }
}

impl DictationSettings {
    /// Extracts typed `[dictation]` settings from a settings snapshot.
    #[must_use]
    pub fn from_snapshot(snap: &SettingsSnapshot) -> Self {
        snap.section("dictation").map_or_default(Self::from_table)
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
            v.clone_into(&mut out.whisper_model);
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
    },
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

    /// Attaches persisted history, `[dictation]` settings, writer, and search notifier.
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
        inner.settings = DictationSettings::from_table(table);
    }

    /// Executes one JSON-encoded Dictation command and returns a JSON response.
    #[expect(
        clippy::too_many_lines,
        reason = "single JSON command dispatcher across dictation operations"
    )]
    pub fn handle_command_json(&self, raw: &str) -> Result<String, Error> {
        let cmd: DictationCommand =
            serde_json::from_str(raw).map_err(|_| Error::InvalidArgument {
                what: "dictation command json",
            })?;
        match cmd {
            DictationCommand::FormatText {
                text,
                app_id,
                style_override,
            } => {
                let inner = lock(&self.inner);
                let style = style_override
                    .as_deref()
                    .and_then(DictationStyle::parse)
                    .unwrap_or_else(|| {
                        resolve_style(
                            &app_id,
                            inner.settings.auto_styling,
                            &inner.settings.app_styles,
                        )
                    });
                let vocab_applied = apply_vocabulary(&text, &inner.settings.vocabulary);
                let formatted = apply_style(&vocab_applied, style);
                to_json(&serde_json::json!({
                    "text": formatted,
                    "style": style.as_str(),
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
