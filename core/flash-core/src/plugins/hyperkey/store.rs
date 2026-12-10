//! Persistent JSON store for Hyper Key chord mappings (`<data_dir>/hyperkey.json`).

use std::path::Path;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use crate::action::Action;
use crate::error::Error;
use crate::plugins::json_store::JsonStoreFile;

fn validate_doc_url(raw: &str) -> Result<String, Error> {
    let trimmed = raw.trim();
    let rest = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .ok_or(Error::InvalidArgument { what: "webdoc_url" })?;
    if rest.is_empty()
        || trimmed.chars().any(|c| c.is_whitespace() || c.is_control())
        || trimmed.len() > 2048
    {
        return Err(Error::InvalidArgument { what: "webdoc_url" });
    }
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    if host.is_empty() || host.starts_with('.') || host.ends_with('.') {
        return Err(Error::InvalidArgument { what: "webdoc_url" });
    }
    Ok(trimmed.to_owned())
}
use crate::search::Shared;
use crate::sync::lock;

/// Maximum number of saved Hyper+Key bindings (A-Z + 0-9).
pub const MAX_HYPER_BINDINGS: usize = 36;

const STORE_FILE_NAME: &str = "hyperkey.json";
const STORE_VERSION: u32 = 1;

/// What kind of target a Hyper+Key chord invokes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HyperTargetKind {
    /// Launch or focus an application by launch id or executable path.
    App,
    /// Open an `http://` or `https://` URL.
    Url,
    /// Open a named Flash scope (e.g., `clipboard`, `files`, `floating_web_docs`).
    Command,
    /// Paste a short text snippet into the frontmost app.
    Snippet,
}

impl HyperTargetKind {
    /// Parses a target kind token from CLI/inline bind syntax.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "app" => Some(Self::App),
            "url" | "web" => Some(Self::Url),
            "command" | "cmd" | "scope" => Some(Self::Command),
            "snippet" | "text" => Some(Self::Snippet),
            _ => None,
        }
    }

    /// Canonical wire token for serialized row payloads.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::App => "app",
            Self::Url => "url",
            Self::Command => "command",
            Self::Snippet => "snippet",
        }
    }

    /// Short display label for row accessories.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::App => "App",
            Self::Url => "URL",
            Self::Command => "Command",
            Self::Snippet => "Snippet",
        }
    }
}

/// One persisted `Hyper+<KEY> -> Target` mapping.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HyperBinding {
    /// Normalized single uppercase ASCII alphanumeric key (`A`-`Z`, `0`-`9`).
    pub key: String,
    /// Human-readable label shown in the launcher list.
    pub label: String,
    /// Target action kind.
    pub kind: HyperTargetKind,
    /// Target payload (app launch value, URL, scope name, or snippet text).
    pub target: String,
}

impl HyperBinding {
    /// Converts this binding into its launcher [`Action`].
    #[must_use]
    pub fn to_action(&self) -> Action {
        match self.kind {
            HyperTargetKind::App => Action::OpenApp(self.target.clone()),
            HyperTargetKind::Url => Action::OpenUrl(self.target.clone()),
            HyperTargetKind::Command => Action::ShowList(self.target.clone()),
            HyperTargetKind::Snippet => Action::PasteText(self.target.clone()),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct HyperKeyFile {
    version: u32,
    enabled: bool,
    bindings: Vec<HyperBinding>,
}

impl Default for HyperKeyFile {
    fn default() -> Self {
        Self {
            version: STORE_VERSION,
            enabled: false,
            bindings: Vec::new(),
        }
    }
}

/// Validates and normalizes a Hyper Key trigger key to a single uppercase ASCII alphanumeric
/// character (`A`-`Z` or `0`-`9`).
pub fn normalize_hyper_key(raw: &str) -> Result<String, Error> {
    let trimmed = raw.trim();
    let mut chars = trimmed.chars();
    let Some(ch) = chars.next() else {
        return Err(Error::InvalidArgument { what: "hyper_key" });
    };
    if chars.next().is_some() || !ch.is_ascii_alphanumeric() {
        return Err(Error::InvalidArgument { what: "hyper_key" });
    }
    Ok(ch.to_ascii_uppercase().to_string())
}

fn validate_target(kind: HyperTargetKind, raw: &str) -> Result<String, Error> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 2048 || trimmed.chars().any(|c| c == '\0') {
        return Err(Error::InvalidArgument {
            what: "hyper_target",
        });
    }
    match kind {
        HyperTargetKind::Url => validate_doc_url(trimmed),
        HyperTargetKind::App | HyperTargetKind::Command | HyperTargetKind::Snippet => {
            Ok(trimmed.to_owned())
        }
    }
}

/// Shared persistent state for Hyper Key mappings.
pub struct HyperKeyState {
    file: JsonStoreFile,
    search: Arc<Shared>,
    inner: Mutex<HyperKeyFile>,
}

impl std::fmt::Debug for HyperKeyState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let inner = lock(&self.inner);
        f.debug_struct("HyperKeyState")
            .field("path", &self.file.path())
            .field("enabled", &inner.enabled)
            .field("len", &inner.bindings.len())
            .finish_non_exhaustive()
    }
}

impl HyperKeyState {
    /// Creates or loads `<data_dir>/hyperkey.json`.
    #[must_use]
    pub(crate) fn new(data_dir: &Path, search: Arc<Shared>) -> Self {
        let file = JsonStoreFile::new(data_dir.join(STORE_FILE_NAME), "hyperkey");
        let loaded = load_store(&file);
        Self {
            file,
            search,
            inner: Mutex::new(loaded),
        }
    }

    /// Whether Caps Lock -> Hyper Key remapping is opted in.
    #[must_use]
    pub fn is_enabled(&self) -> bool {
        lock(&self.inner).enabled
    }

    /// Sets the opt-in enabled state and persists it.
    pub fn set_enabled(&self, enabled: bool) -> Result<bool, Error> {
        let snapshot = {
            let mut inner = lock(&self.inner);
            inner.enabled = enabled;
            inner.clone()
        };
        save_store(&self.file, &snapshot)?;
        self.search.mark_stale();
        Ok(enabled)
    }

    /// Flips the opt-in enabled state and persists it.
    pub fn toggle_enabled(&self) -> Result<bool, Error> {
        let (snapshot, next) = {
            let mut inner = lock(&self.inner);
            inner.enabled = !inner.enabled;
            let next = inner.enabled;
            (inner.clone(), next)
        };
        save_store(&self.file, &snapshot)?;
        self.search.mark_stale();
        Ok(next)
    }

    /// Returns all persisted bindings sorted alphabetically by key.
    #[must_use]
    pub fn list(&self) -> Vec<HyperBinding> {
        let mut out = lock(&self.inner).bindings.clone();
        out.sort_by(|a, b| a.key.cmp(&b.key));
        out
    }

    /// Looks up one binding by key (case-insensitive).
    #[must_use]
    pub fn get(&self, raw_key: &str) -> Option<HyperBinding> {
        let key = normalize_hyper_key(raw_key).ok()?;
        lock(&self.inner)
            .bindings
            .iter()
            .find(|b| b.key == key)
            .cloned()
    }

    /// Inserts or updates a `Hyper+<KEY>` binding and persists it.
    pub fn upsert(
        &self,
        raw_key: &str,
        kind: HyperTargetKind,
        raw_target: &str,
        label: Option<&str>,
    ) -> Result<HyperBinding, Error> {
        let key = normalize_hyper_key(raw_key)?;
        let target = validate_target(kind, raw_target)?;
        let clean_label = label
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map_or_else(|| target.clone(), str::to_owned);
        let binding = HyperBinding {
            key: key.clone(),
            label: clean_label,
            kind,
            target,
        };
        let snapshot = {
            let mut inner = lock(&self.inner);
            if let Some(existing) = inner.bindings.iter_mut().find(|b| b.key == key) {
                *existing = binding.clone();
            } else {
                if inner.bindings.len() >= MAX_HYPER_BINDINGS {
                    return Err(Error::InvalidArgument {
                        what: "hyperkey_limit",
                    });
                }
                inner.bindings.push(binding.clone());
            }
            inner.clone()
        };
        save_store(&self.file, &snapshot)?;
        self.search.mark_stale();
        Ok(binding)
    }

    /// Removes the binding for `raw_key`.
    pub fn remove(&self, raw_key: &str) -> Result<(), Error> {
        let key = normalize_hyper_key(raw_key)?;
        let snapshot = {
            let mut inner = lock(&self.inner);
            let before = inner.bindings.len();
            inner.bindings.retain(|b| b.key != key);
            if inner.bindings.len() == before {
                return Err(Error::NotFound {
                    what: "hyper_binding",
                });
            }
            inner.clone()
        };
        save_store(&self.file, &snapshot)?;
        self.search.mark_stale();
        Ok(())
    }

    /// Resolves a chord key to its action when Hyper Key is enabled.
    #[must_use]
    pub fn resolve_action(&self, raw_key: &str) -> Option<Action> {
        let key = normalize_hyper_key(raw_key).ok()?;
        let inner = lock(&self.inner);
        if !inner.enabled {
            return None;
        }
        inner
            .bindings
            .iter()
            .find(|b| b.key == key)
            .map(HyperBinding::to_action)
    }
}

fn load_store(file: &JsonStoreFile) -> HyperKeyFile {
    let Some(mut parsed) = file.load::<HyperKeyFile>() else {
        return HyperKeyFile::default();
    };
    let mut clean = Vec::with_capacity(parsed.bindings.len());
    for mut b in parsed.bindings.drain(..) {
        let Ok(norm_key) = normalize_hyper_key(&b.key) else {
            continue;
        };
        let Ok(norm_target) = validate_target(b.kind, &b.target) else {
            continue;
        };
        b.key = norm_key;
        b.target = norm_target;
        if b.label.trim().is_empty() {
            b.label.clone_from(&b.target);
        }
        if !clean
            .iter()
            .any(|existing: &HyperBinding| existing.key == b.key)
        {
            clean.push(b);
        }
        if clean.len() >= MAX_HYPER_BINDINGS {
            break;
        }
    }
    parsed.bindings = clean;
    parsed.version = STORE_VERSION;
    parsed
}

fn save_store(file: &JsonStoreFile, contents: &HyperKeyFile) -> Result<(), Error> {
    let json = serde_json::to_vec_pretty(contents).map_err(|e| Error::Internal {
        message: format!("serializing hyperkey store: {e}"),
    })?;
    file.replace(&json).map_err(|source| Error::Io {
        context: "replacing hyperkey store",
        source,
    })
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::{HyperKeyState, HyperTargetKind};
    use crate::search::Shared;

    const VALID: &str = r#"{"version":1,"enabled":true,"bindings":[{"key":"G","label":"GitHub","kind":"url","target":"https://github.com"}]}"#;

    #[test]
    fn a_missing_hyperkey_file_starts_empty() {
        let dir = flash_testkit::Scratch::new("hyperkey-store", "missing");
        let state = HyperKeyState::new(dir.path(), Shared::new());
        assert_eq!(state.list().len(), 0);
        assert!(!state.is_enabled());
        assert!(!dir.path().join("hyperkey.json").exists());
    }

    #[test]
    fn a_valid_hyperkey_file_loads() {
        let dir = flash_testkit::Scratch::new("hyperkey-store", "valid");
        fs::write(dir.path().join("hyperkey.json"), VALID).unwrap();
        let state = HyperKeyState::new(dir.path(), Shared::new());
        assert!(state.is_enabled());
        let bindings = state.list();
        assert_eq!(bindings.len(), 1);
        assert_eq!(bindings[0].key, "G");
        assert_eq!(bindings[0].target, "https://github.com");
    }

    #[test]
    fn a_damaged_hyperkey_file_is_kept_aside_and_survives_the_next_save() {
        let dir = flash_testkit::Scratch::new("hyperkey-store", "damaged");
        let damaged = &VALID[..VALID.len() - 4];
        fs::write(dir.path().join("hyperkey.json"), damaged).unwrap();
        let state = HyperKeyState::new(dir.path(), Shared::new());
        assert_eq!(state.list().len(), 0);
        state
            .upsert("T", HyperTargetKind::Snippet, "thanks", None)
            .unwrap();
        assert_eq!(
            fs::read_to_string(dir.path().join("hyperkey.json.corrupt")).unwrap(),
            damaged
        );
        let saved = fs::read_to_string(dir.path().join("hyperkey.json")).unwrap();
        assert!(saved.contains("\"thanks\""), "{saved}");
        assert!(!saved.contains("github.com"));
    }
}
