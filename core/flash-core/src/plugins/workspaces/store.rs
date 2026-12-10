//! Persistent JSON store for workspace scenes (`<data_dir>/workspaces.json`).

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::plugins::json_store::JsonStoreFile;
use crate::search::Shared;
use crate::sync::lock;

/// Maximum number of saved workspaces per data directory.
pub const MAX_WORKSPACES: usize = 64;
/// Maximum byte length of a workspace name.
pub const MAX_NAME_BYTES: usize = 64;
/// Maximum items per list (apps, urls, folders) inside one workspace.
pub const MAX_ENTRIES_PER_LIST: usize = 16;

/// One persistent workspace scene definition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceScene {
    /// Stable lowercase slug identifier (unique within the store).
    pub id: String,
    /// Human-readable workspace name.
    pub name: String,
    /// Applications to launch (name, bundle id, or executable path).
    #[serde(default)]
    pub apps: Vec<String>,
    /// Web URLs (`http://` or `https://`) to open.
    #[serde(default)]
    pub urls: Vec<String>,
    /// Local folders to open.
    #[serde(default)]
    pub folders: Vec<String>,
    /// Optional saved window layout name or id to apply.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_layout: Option<String>,
    /// Whether activating this workspace requests keep-awake.
    #[serde(default)]
    pub keep_awake: bool,
    /// Unix timestamp (seconds) of the last create or update.
    #[serde(default)]
    pub updated_at: u64,
}

impl WorkspaceScene {
    /// Builds a concise subtitle describing the scene's steps.
    #[must_use]
    pub fn summary(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if !self.apps.is_empty() {
            parts.push(count_label(self.apps.len(), "app", "apps"));
        }
        if !self.urls.is_empty() {
            parts.push(count_label(self.urls.len(), "URL", "URLs"));
        }
        if !self.folders.is_empty() {
            parts.push(count_label(self.folders.len(), "folder", "folders"));
        }
        if let Some(layout) = &self.window_layout
            && !layout.is_empty()
        {
            parts.push(format!("layout: {layout}"));
        }
        if self.keep_awake {
            parts.push("keep awake".to_owned());
        }
        if parts.is_empty() {
            "Empty workspace".to_owned()
        } else {
            parts.join(" · ")
        }
    }

    /// Total number of launchable items (apps + URLs + folders + layout + keep-awake).
    #[must_use]
    pub fn step_count(&self) -> usize {
        self.apps.len()
            + self.urls.len()
            + self.folders.len()
            + usize::from(self.window_layout.as_deref().is_some_and(|l| !l.is_empty()))
            + usize::from(self.keep_awake)
    }

    /// Searchable haystack combining name, apps, urls, folders, and layout.
    #[must_use]
    pub fn search_text(&self) -> String {
        let mut out = self.name.clone();
        for item in self
            .apps
            .iter()
            .chain(self.urls.iter())
            .chain(self.folders.iter())
        {
            out.push(' ');
            out.push_str(item);
        }
        if let Some(layout) = &self.window_layout {
            out.push(' ');
            out.push_str(layout);
        }
        if self.keep_awake {
            out.push_str(" awake");
        }
        out
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct StoreFile {
    version: u32,
    #[serde(default)]
    workspaces: Vec<WorkspaceScene>,
}

/// Thread-safe persistent store of [`WorkspaceScene`] records.
pub struct WorkspaceStore {
    file: JsonStoreFile,
    scenes: Mutex<Vec<WorkspaceScene>>,
    search: Option<Arc<Shared>>,
}

impl std::fmt::Debug for WorkspaceStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorkspaceStore")
            .field("path", &self.file.path())
            .finish_non_exhaustive()
    }
}

impl WorkspaceStore {
    /// Opens or initializes `<data_dir>/workspaces.json`.
    #[must_use]
    pub(crate) fn open(data_dir: &Path, search: Option<Arc<Shared>>) -> Self {
        let file = JsonStoreFile::new(data_dir.join("workspaces.json"), "workspaces");
        let loaded = load_file(&file);
        Self {
            file,
            scenes: Mutex::new(loaded),
            search,
        }
    }

    /// Returns a snapshot of all saved workspaces sorted by name.
    #[must_use]
    pub fn snapshot(&self) -> Vec<WorkspaceScene> {
        let guard = lock(&self.scenes);
        let mut out = guard.clone();
        out.sort_by(|a, b| {
            a.name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
                .then_with(|| a.id.cmp(&b.id))
        });
        out
    }

    /// Looks up one workspace by its stable `id`.
    #[must_use]
    pub fn get(&self, id: &str) -> Option<WorkspaceScene> {
        let guard = lock(&self.scenes);
        guard.iter().find(|w| w.id == id).cloned()
    }

    /// Creates and persists a new workspace scene.
    pub fn create(
        &self,
        name: &str,
        apps: Vec<String>,
        urls: Vec<String>,
        folders: Vec<String>,
        window_layout: Option<String>,
        keep_awake: bool,
    ) -> Result<WorkspaceScene, String> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err("workspace name cannot be empty".to_owned());
        }
        if trimmed.len() > MAX_NAME_BYTES {
            return Err("workspace name is at most 64 bytes".to_owned());
        }

        let mut guard = lock(&self.scenes);
        if guard.len() >= MAX_WORKSPACES {
            return Err(format!("at most {MAX_WORKSPACES} workspaces allowed"));
        }

        let base_slug = slugify(trimmed);
        let id = unique_slug(&base_slug, &guard);
        let scene = WorkspaceScene {
            id,
            name: trimmed.to_owned(),
            apps: sanitize_list(apps),
            urls: sanitize_list(urls),
            folders: sanitize_list(folders),
            window_layout: window_layout
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty()),
            keep_awake,
            updated_at: now_unix(),
        };
        guard.push(scene.clone());
        save_file(&self.file, &guard)?;
        drop(guard);
        self.invalidate_views();
        Ok(scene)
    }

    /// Duplicates an existing workspace by `id`.
    pub fn duplicate(&self, id: &str) -> Result<WorkspaceScene, String> {
        let mut guard = lock(&self.scenes);
        if guard.len() >= MAX_WORKSPACES {
            return Err(format!("at most {MAX_WORKSPACES} workspaces allowed"));
        }
        let source = guard
            .iter()
            .find(|w| w.id == id)
            .cloned()
            .ok_or_else(|| "workspace not found".to_owned())?;
        let copy_name = next_copy_name(&source.name, &guard);
        let new_id = unique_slug(&slugify(&copy_name), &guard);
        let mut cloned = source;
        cloned.id = new_id;
        cloned.name = copy_name;
        cloned.updated_at = now_unix();
        guard.push(cloned.clone());
        save_file(&self.file, &guard)?;
        drop(guard);
        self.invalidate_views();
        Ok(cloned)
    }

    /// Deletes a workspace by `id` and returns the removed scene.
    pub fn delete(&self, id: &str) -> Result<WorkspaceScene, String> {
        let mut guard = lock(&self.scenes);
        let Some(pos) = guard.iter().position(|w| w.id == id) else {
            return Err("workspace not found".to_owned());
        };
        let removed = guard.remove(pos);
        save_file(&self.file, &guard)?;
        drop(guard);
        self.invalidate_views();
        Ok(removed)
    }

    /// Serializes one workspace as pretty-printed JSON for export / clipboard copy.
    pub fn export_json(&self, id: &str) -> Result<String, String> {
        let scene = self
            .get(id)
            .ok_or_else(|| "workspace not found".to_owned())?;
        serde_json::to_string_pretty(&scene).map_err(|e| format!("export failed: {e}"))
    }

    fn invalidate_views(&self) {
        if let Some(shared) = &self.search {
            shared.mark_stale();
        }
    }
}

/// Parsed fields from a quick-create query like:
/// `new Deep Work | https://github.com | C:\Dev | app:Code | layout:Coding | awake`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateSpec {
    /// Workspace name.
    pub name: String,
    /// App targets.
    pub apps: Vec<String>,
    /// URL targets.
    pub urls: Vec<String>,
    /// Folder targets.
    pub folders: Vec<String>,
    /// Optional window layout name.
    pub window_layout: Option<String>,
    /// Keep-awake preference.
    pub keep_awake: bool,
}

/// Parses an inline create query (`new <name> [| <entry>...]`, `create <name>...`, or plain `<name>`).
#[must_use]
pub fn parse_create_shorthand(raw: &str) -> Option<CreateSpec> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let body = strip_create_prefix(trimmed);
    if body.is_empty() {
        return None;
    }
    let mut parts = body.split('|').map(str::trim).filter(|s| !s.is_empty());
    let name = parts.next()?.to_owned();
    let mut apps = Vec::new();
    let mut urls = Vec::new();
    let mut folders = Vec::new();
    let mut window_layout = None;
    let mut keep_awake = false;

    for token in parts {
        let lower = token.to_ascii_lowercase();
        if lower == "awake" || lower == "keep_awake" || lower == "keep-awake" {
            keep_awake = true;
        } else if let Some(rest) = strip_prefix_ci(token, "layout:") {
            let trimmed_layout = rest.trim();
            if !trimmed_layout.is_empty() {
                window_layout = Some(trimmed_layout.to_owned());
            }
        } else if let Some(rest) = strip_prefix_ci(token, "app:") {
            if !rest.trim().is_empty() {
                apps.push(rest.trim().to_owned());
            }
        } else if let Some(rest) = strip_prefix_ci(token, "folder:") {
            if !rest.trim().is_empty() {
                folders.push(rest.trim().to_owned());
            }
        } else if let Some(rest) = strip_prefix_ci(token, "url:") {
            if !rest.trim().is_empty() {
                urls.push(rest.trim().to_owned());
            }
        } else if lower.starts_with("http://") || lower.starts_with("https://") {
            urls.push(token.to_owned());
        } else if looks_like_folder_path(token) {
            folders.push(token.to_owned());
        } else {
            apps.push(token.to_owned());
        }
    }

    Some(CreateSpec {
        name,
        apps,
        urls,
        folders,
        window_layout,
        keep_awake,
    })
}

fn strip_create_prefix(s: &str) -> &str {
    for prefix in ["new ", "create ", "add "] {
        if let Some(rest) = strip_prefix_ci(s, prefix) {
            return rest.trim();
        }
    }
    s
}

fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    // `split_at_checked` refuses a cut inside a multi-byte character instead of panicking.
    let (head, rest) = s.split_at_checked(prefix.len())?;
    head.eq_ignore_ascii_case(prefix).then_some(rest)
}

fn looks_like_folder_path(s: &str) -> bool {
    let bytes = s.as_bytes();
    s.starts_with('/')
        || s.starts_with("~/")
        || s.starts_with("\\\\")
        || (bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && (bytes[2] == b'\\' || bytes[2] == b'/'))
}

fn sanitize_list(items: Vec<String>) -> Vec<String> {
    items
        .into_iter()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .take(MAX_ENTRIES_PER_LIST)
        .collect()
}

fn slugify(name: &str) -> String {
    let mut slug = String::with_capacity(name.len());
    let mut prev_dash = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !slug.is_empty() {
            slug.push('-');
            prev_dash = true;
        }
    }
    let trimmed = slug.trim_matches('-');
    if trimmed.is_empty() {
        "workspace".to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn unique_slug(base: &str, existing: &[WorkspaceScene]) -> String {
    if !existing.iter().any(|w| w.id == base) {
        return base.to_owned();
    }
    for n in 2..=999 {
        let candidate = format!("{base}-{n}");
        if !existing.iter().any(|w| w.id == candidate) {
            return candidate;
        }
    }
    format!("{base}-{}", now_unix())
}

fn next_copy_name(base: &str, existing: &[WorkspaceScene]) -> String {
    let candidate = format!("{base} Copy");
    if !existing
        .iter()
        .any(|w| w.name.eq_ignore_ascii_case(&candidate))
    {
        return truncate_name(&candidate);
    }
    for n in 2..=99 {
        let numbered = format!("{base} Copy {n}");
        if !existing
            .iter()
            .any(|w| w.name.eq_ignore_ascii_case(&numbered))
        {
            return truncate_name(&numbered);
        }
    }
    truncate_name(&candidate)
}

fn truncate_name(s: &str) -> String {
    if s.len() <= MAX_NAME_BYTES {
        return s.to_owned();
    }
    let mut end = MAX_NAME_BYTES;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].to_owned()
}

fn count_label(n: usize, singular: &str, plural: &str) -> String {
    if n == 1 {
        format!("1 {singular}")
    } else {
        format!("{n} {plural}")
    }
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn load_file(file: &JsonStoreFile) -> Vec<WorkspaceScene> {
    file.load::<StoreFile>().map_or_else(Vec::new, |parsed| {
        parsed.workspaces.into_iter().take(MAX_WORKSPACES).collect()
    })
}

fn save_file(file: &JsonStoreFile, scenes: &[WorkspaceScene]) -> Result<(), String> {
    let payload = StoreFile {
        version: 1,
        workspaces: scenes.to_vec(),
    };
    let bytes =
        serde_json::to_vec_pretty(&payload).map_err(|e| format!("serialize failed: {e}"))?;
    file.replace(&bytes)
        .map_err(|e| format!("saving workspaces failed: {e}"))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::{WorkspaceStore, parse_create_shorthand};

    const VALID: &str =
        r#"{"version":1,"workspaces":[{"id":"deep-work","name":"Deep Work","apps":["Code"]}]}"#;

    #[test]
    fn a_missing_workspaces_file_starts_empty() {
        let dir = flash_testkit::Scratch::new("workspaces-store", "missing");
        assert_eq!(WorkspaceStore::open(dir.path(), None).snapshot().len(), 0);
        assert!(!dir.path().join("workspaces.json").exists());
    }

    #[test]
    fn a_valid_workspaces_file_loads() {
        let dir = flash_testkit::Scratch::new("workspaces-store", "valid");
        fs::write(dir.path().join("workspaces.json"), VALID).unwrap();
        let scenes = WorkspaceStore::open(dir.path(), None).snapshot();
        assert_eq!(scenes.len(), 1);
        assert_eq!(scenes[0].id, "deep-work");
        assert_eq!(scenes[0].apps, ["Code"]);
    }

    #[test]
    fn a_damaged_workspaces_file_is_kept_aside_and_survives_the_next_save() {
        let dir = flash_testkit::Scratch::new("workspaces-store", "damaged");
        let damaged = &VALID[..VALID.len() - 2];
        fs::write(dir.path().join("workspaces.json"), damaged).unwrap();
        let store = WorkspaceStore::open(dir.path(), None);
        assert_eq!(store.snapshot().len(), 0);
        store
            .create("Focus", Vec::new(), Vec::new(), Vec::new(), None, false)
            .unwrap();
        assert_eq!(
            fs::read_to_string(dir.path().join("workspaces.json.corrupt")).unwrap(),
            damaged
        );
        let saved = fs::read_to_string(dir.path().join("workspaces.json")).unwrap();
        assert!(saved.contains("\"Focus\""), "{saved}");
        assert!(!saved.contains("Deep Work"));
    }

    #[test]
    fn turkish_entries_never_split_a_character() {
        // "Çalışma" puts byte 7 inside "ı", where "layout:" and "folder:" end; "aığ" puts
        // byte 4 inside "ğ", where "new " and "app:" end.
        assert!(!"Çalışma".is_char_boundary(7));
        assert!(!"aığ".is_char_boundary(4));
        let spec = parse_create_shorthand("new Odak | Çalışma | aığ").unwrap();
        assert_eq!(spec.name, "Odak");
        assert_eq!(spec.apps, ["Çalışma", "aığ"]);
        let plain = parse_create_shorthand("aığ").unwrap();
        assert_eq!(plain.name, "aığ");
        assert_eq!(plain.apps.len(), 0);
    }
}
