//! Atomic filesystem store for custom `.flashtheme` files under `<data_dir>/themes/`.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::Error;

use super::contrast::evaluate_contrast;
use super::schema::{
    MAX_CUSTOM_THEMES, MAX_THEME_FILE_BYTES, ThemeDocument, ThemeSummary, validate_theme_id,
};

const THEMES_SUBDIR: &str = "themes";
const THEME_EXT: &str = "flashtheme";

/// Canonical JSON and suggested filename returned by `theme_export`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemeExportResult {
    /// Theme slug.
    pub id: String,
    /// Suggested filename (`<id>.flashtheme`).
    pub file_name: String,
    /// Pretty-printed canonical `.flashtheme` JSON.
    pub json: String,
}

/// Manages `<data_dir>/themes/<id>.flashtheme` files with strict symlink/traversal/cap guards.
#[derive(Debug, Clone)]
pub struct ThemeStore {
    dir: PathBuf,
}

impl ThemeStore {
    /// Creates a store rooted at `<data_dir>/themes/`.
    #[must_use]
    pub fn new(data_dir: &Path) -> Self {
        Self {
            dir: data_dir.join(THEMES_SUBDIR),
        }
    }

    /// Directory path `<data_dir>/themes/`.
    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Lists all valid custom `.flashtheme` files sorted by display name then id.
    pub fn list(&self) -> Result<Vec<ThemeSummary>, Error> {
        if !self.dir.exists() {
            return Ok(Vec::new());
        }
        ensure_not_symlink(&self.dir, "themes directory")?;
        let read = fs::read_dir(&self.dir).map_err(|source| Error::Io {
            context: "listing themes directory",
            source,
        })?;
        let mut out = Vec::new();
        for entry in read.flatten() {
            let path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_symlink() || !meta.is_file() {
                continue;
            }
            if meta.len() > u64::try_from(MAX_THEME_FILE_BYTES).unwrap_or(u64::MAX) {
                continue;
            }
            if path.extension().and_then(|e| e.to_str()) != Some(THEME_EXT) {
                continue;
            }
            let Ok(bytes) = fs::read(&path) else {
                continue;
            };
            let Ok(doc) = serde_json::from_slice::<ThemeDocument>(&bytes) else {
                continue;
            };
            let Ok(doc) = doc.validate_and_normalize() else {
                continue;
            };
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if stem != doc.id {
                continue;
            }
            if let Ok(summary) = summarize(doc) {
                out.push(summary);
            }
        }
        out.sort_by(|a, b| {
            a.name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
                .then_with(|| a.id.cmp(&b.id))
        });
        Ok(out)
    }

    /// Reads and validates one custom theme by slug.
    pub fn get(&self, id: &str) -> Result<ThemeSummary, Error> {
        validate_theme_id(id)?;
        let path = self.path_for(id)?;
        if !path.exists() {
            return Err(Error::NotFound { what: "theme" });
        }
        ensure_not_symlink(&path, "theme file")?;
        let meta = fs::symlink_metadata(&path).map_err(|source| Error::Io {
            context: "reading theme metadata",
            source,
        })?;
        if meta.len() > u64::try_from(MAX_THEME_FILE_BYTES).unwrap_or(u64::MAX) {
            return Err(Error::InvalidArgument {
                what: "theme file exceeds 64 KiB cap",
            });
        }
        let bytes = fs::read(&path).map_err(|source| Error::Io {
            context: "reading theme file",
            source,
        })?;
        let doc: ThemeDocument =
            serde_json::from_slice(&bytes).map_err(|_| Error::InvalidArgument {
                what: "invalid .flashtheme json",
            })?;
        let doc = doc.validate_and_normalize()?;
        if doc.id != id {
            return Err(Error::InvalidArgument {
                what: "theme id does not match filename",
            });
        }
        summarize(doc)
    }

    /// Validates and atomically writes a custom `.flashtheme` file (`.tmp` -> rename).
    pub fn save(&self, doc: &ThemeDocument) -> Result<ThemeSummary, Error> {
        let normalized = doc.validate_and_normalize()?;
        let json = serialize_canonical(&normalized)?;
        if json.len() > MAX_THEME_FILE_BYTES {
            return Err(Error::InvalidArgument {
                what: "theme file exceeds 64 KiB cap",
            });
        }
        self.ensure_dir()?;
        let path = self.path_for(&normalized.id)?;
        let exists = path.exists();
        if exists {
            ensure_not_symlink(&path, "theme file")?;
        } else {
            let count = self.list()?.len();
            if count >= MAX_CUSTOM_THEMES {
                return Err(Error::InvalidArgument {
                    what: "custom theme limit (64) reached",
                });
            }
        }
        let tmp = self.dir.join(format!(".{}.{THEME_EXT}.tmp", normalized.id));
        if tmp.exists() {
            ensure_not_symlink(&tmp, "theme temp file")?;
        }
        fs::write(&tmp, json.as_bytes()).map_err(|source| Error::Io {
            context: "writing theme temp file",
            source,
        })?;
        fs::rename(&tmp, &path).map_err(|source| Error::Io {
            context: "replacing theme file",
            source,
        })?;
        summarize(normalized)
    }

    /// Deletes a stored custom theme by slug.
    pub fn delete(&self, id: &str) -> Result<(), Error> {
        validate_theme_id(id)?;
        let path = self.path_for(id)?;
        if !path.exists() {
            return Err(Error::NotFound { what: "theme" });
        }
        ensure_not_symlink(&path, "theme file")?;
        fs::remove_file(&path).map_err(|source| Error::Io {
            context: "deleting theme file",
            source,
        })
    }

    /// Exports a stored custom theme as canonical `.flashtheme` JSON with suggested filename.
    pub fn export(&self, id: &str) -> Result<ThemeExportResult, Error> {
        let summary = self.get(id)?;
        let json = serialize_canonical(&summary.document)?;
        Ok(ThemeExportResult {
            id: summary.id.clone(),
            file_name: format!("{}.{THEME_EXT}", summary.id),
            json,
        })
    }

    /// Strictly validates and imports raw `.flashtheme` JSON bytes.
    pub fn import_json(&self, raw: &str) -> Result<ThemeSummary, Error> {
        if raw.is_empty() || raw.len() > MAX_THEME_FILE_BYTES {
            return Err(Error::InvalidArgument {
                what: "theme import size must be 1..=65536 bytes",
            });
        }
        let doc: ThemeDocument = serde_json::from_str(raw).map_err(|_| Error::InvalidArgument {
            what: "invalid .flashtheme json",
        })?;
        self.save(&doc)
    }

    /// Loads all raw valid `ThemeDocument`s keyed by `id` (used by encrypted backup and BYO sync).
    pub fn load_all_documents(&self) -> Result<Vec<ThemeDocument>, Error> {
        Ok(self.list()?.into_iter().map(|s| s.document).collect())
    }

    fn ensure_dir(&self) -> Result<(), Error> {
        if self.dir.exists() {
            ensure_not_symlink(&self.dir, "themes directory")?;
            return Ok(());
        }
        fs::create_dir_all(&self.dir).map_err(|source| Error::Io {
            context: "creating themes directory",
            source,
        })
    }

    fn path_for(&self, id: &str) -> Result<PathBuf, Error> {
        validate_theme_id(id)?;
        if id.contains('/') || id.contains('\\') || id.contains("..") {
            return Err(Error::InvalidArgument {
                what: "invalid theme id path",
            });
        }
        Ok(self.dir.join(format!("{id}.{THEME_EXT}")))
    }
}

fn summarize(document: ThemeDocument) -> Result<ThemeSummary, Error> {
    let resolved = document.resolve()?;
    let contrast = evaluate_contrast(&resolved);
    Ok(ThemeSummary {
        id: document.id.clone(),
        name: document.name.clone(),
        author: document.author.clone(),
        appearance: document.appearance.clone(),
        passes_aa: contrast.passes_aa,
        resolved,
        document,
    })
}

fn serialize_canonical(doc: &ThemeDocument) -> Result<String, Error> {
    let mut json = serde_json::to_string_pretty(doc).map_err(|e| Error::Internal {
        message: format!("serializing theme: {e}"),
    })?;
    json.push('\n');
    Ok(json)
}

fn ensure_not_symlink(path: &Path, what: &'static str) -> Result<(), Error> {
    let meta = fs::symlink_metadata(path).map_err(|source| Error::Io {
        context: "checking symlink metadata",
        source,
    })?;
    if meta.file_type().is_symlink() {
        return Err(Error::InvalidArgument { what });
    }
    Ok(())
}
