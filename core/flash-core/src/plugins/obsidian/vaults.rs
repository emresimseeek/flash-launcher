//! Obsidian vault discovery (`obsidian.json`) and capped note walking via `flash_index::walk`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use flash_index::{Blocked, DIR, WalkCounters, WalkRules, walk};
use serde::Deserialize;

use crate::plugins::projects::limits::{MAX_NOTES, MAX_VAULT_WALK_ENTRIES, MAX_VAULTS};
use crate::plugins::projects::normalize::display_parent;
use crate::plugins::projects::readers::read_bounded_utf8;

/// One vault entry parsed from `obsidian.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultInfo {
    /// Vault id (map key in `obsidian.json`).
    pub id: String,
    /// Display name (the vault folder's final path component).
    pub name: String,
    /// Absolute path to the vault root folder.
    pub path: String,
    /// Last opened timestamp (`ts` in milliseconds).
    pub ts: i64,
    /// True when the vault sits at or below a blocked path and must not be walked.
    pub is_blocked: bool,
    /// Formatted subtitle (`Obsidian · ~/...`).
    pub subtitle: String,
}

/// One markdown note discovered inside a non-blocked vault.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteEntry {
    /// Stable id within the `obsidian` plugin: `note/<vault_id>/<relative path with />`.
    pub stable_id: String,
    /// Title (file name without `.md`).
    pub title: String,
    /// Subtitle (`<vault>` or `<vault> · <folder>`).
    pub subtitle: String,
    /// Absolute path on disk (used as `icon_key` for type icons, `COPY_PATH`, `QUICK_LOOK`,
    /// `REVEAL_FILE`).
    pub abs_path: String,
    /// Vault name (alt search key).
    pub vault_name: String,
}

/// Result of loading Obsidian vaults and walking non-blocked vaults for notes.
#[derive(Debug, Default)]
pub struct LoadedObsidian {
    /// Vaults sorted newest-first by `ts`, capped at `MAX_VAULTS`.
    pub vaults: Vec<VaultInfo>,
    /// Notes sorted by vault order then relative path, capped at `MAX_NOTES`.
    pub notes: Vec<NoteEntry>,
    /// True when the filesystem walk hit `MAX_VAULT_WALK_ENTRIES` or notes hit `MAX_NOTES`.
    pub truncated: bool,
}

#[derive(Deserialize)]
struct ObsidianJson {
    #[serde(default)]
    vaults: HashMap<String, ObsidianVaultJson>,
}

#[derive(Deserialize)]
struct ObsidianVaultJson {
    path: Option<String>,
    #[serde(default)]
    ts: i64,
}

/// Parses `obsidian.json` into sorted [`VaultInfo`] records, marking blocked vaults.
#[must_use]
pub fn parse_obsidian_json(json_text: &str, home: &Path, blocked: &Blocked) -> Vec<VaultInfo> {
    let Ok(parsed) = serde_json::from_str::<ObsidianJson>(json_text) else {
        return Vec::new();
    };
    let mut vaults = Vec::new();
    for (id, entry) in parsed.vaults {
        if id.is_empty() || id.contains('/') || id.chars().any(char::is_control) {
            continue;
        }
        let Some(path) = entry
            .path
            .filter(|p| !p.is_empty() && !p.chars().any(char::is_control))
        else {
            continue;
        };
        if !Path::new(&path).is_absolute() {
            continue;
        }
        let name = Path::new(&path)
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(&id)
            .to_owned();
        let is_blocked = !blocked.is_empty() && blocked.covers(&path);
        let parent = display_parent(&path, home);
        let subtitle = format!("Obsidian · {parent}");
        vaults.push(VaultInfo {
            id,
            name,
            path,
            ts: entry.ts,
            is_blocked,
            subtitle,
        });
    }
    vaults.sort_by(|a, b| b.ts.cmp(&a.ts).then_with(|| a.id.cmp(&b.id)));
    vaults.truncate(MAX_VAULTS);
    vaults
}

/// Reads `obsidian.json` and walks every non-blocked vault using `flash_index::walk`.
pub fn load_obsidian(
    home: &Path,
    app_support: &Path,
    blocked: &Blocked,
    cancel: &AtomicBool,
    max_walk_entries: u32,
) -> LoadedObsidian {
    flash_index::qos::with_materialization_off(|| {
        let config_path = app_support.join("obsidian").join("obsidian.json");
        let Ok(json_text) = read_bounded_utf8(&config_path, blocked) else {
            return LoadedObsidian::default();
        };
        let vaults = parse_obsidian_json(&json_text, home, blocked);
        if vaults.is_empty() || cancel.load(Ordering::Acquire) {
            return LoadedObsidian {
                vaults,
                notes: Vec::new(),
                truncated: false,
            };
        }

        let walk_vaults: Vec<&VaultInfo> = vaults.iter().filter(|v| !v.is_blocked).collect();
        if walk_vaults.is_empty() {
            return LoadedObsidian {
                vaults,
                notes: Vec::new(),
                truncated: false,
            };
        }

        let roots: Vec<String> = walk_vaults.iter().map(|v| v.path.clone()).collect();
        let rules = WalkRules {
            skips_hidden: true,
            blocked: blocked.clone(),
            max_entries: Some(max_walk_entries),
            ..WalkRules::default()
        };
        let counters = WalkCounters::default();
        let Ok(builder) = walk(&roots, &rules, 1, cancel, &counters) else {
            return LoadedObsidian {
                vaults,
                notes: Vec::new(),
                truncated: false,
            };
        };

        let (notes, notes_truncated) = collect_notes_from_builder(&builder, &walk_vaults);
        let truncated = counters.truncated.load(Ordering::Relaxed) || notes_truncated;

        LoadedObsidian {
            vaults,
            notes,
            truncated,
        }
    })
}

fn collect_notes_from_builder(
    builder: &flash_index::Builder,
    walk_vaults: &[&VaultInfo],
) -> (Vec<NoteEntry>, bool) {
    let root_count = builder.roots();
    let total = builder.len();
    let mut rel_dirs: Vec<String> = vec![String::new(); total];
    let mut root_of: Vec<usize> = vec![0; total];
    for (i, slot) in root_of
        .iter_mut()
        .enumerate()
        .take((root_count as usize).min(total))
    {
        *slot = i;
    }

    let mut per_vault: Vec<Vec<NoteEntry>> = vec![Vec::new(); walk_vaults.len()];

    for id in root_count..u32::try_from(total).unwrap_or(u32::MAX) {
        let Some((parent, name, flags)) = builder.entry(id) else {
            continue;
        };
        let parent_idx = parent as usize;
        if parent_idx >= total {
            continue;
        }
        let vault_idx = root_of[parent_idx];
        root_of[id as usize] = vault_idx;
        let parent_rel = &rel_dirs[parent_idx];
        let rel = if parent_rel.is_empty() {
            name.to_owned()
        } else {
            format!("{parent_rel}/{name}")
        };
        if flags & DIR != 0 {
            rel_dirs[id as usize] = rel;
            continue;
        }
        if !Path::new(name)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
        {
            continue;
        }
        let vault = walk_vaults[vault_idx];
        let title = name[..name.len() - 3].to_owned();
        if title.is_empty() {
            continue;
        }
        let subtitle = if parent_rel.is_empty() {
            vault.name.clone()
        } else {
            format!("{} · {parent_rel}", vault.name)
        };
        let mut abs = PathBuf::from(&vault.path);
        for part in rel.split('/') {
            abs.push(part);
        }
        let abs_path = abs.to_string_lossy().into_owned();
        let stable_id = format!("note/{}/{rel}", vault.id);
        per_vault[vault_idx].push(NoteEntry {
            stable_id,
            title,
            subtitle,
            abs_path,
            vault_name: vault.name.clone(),
        });
    }

    let mut truncated = false;
    let mut notes = Vec::new();
    for mut list in per_vault {
        list.sort_by(|a, b| a.stable_id.cmp(&b.stable_id));
        let room = MAX_NOTES.saturating_sub(notes.len());
        if list.len() > room {
            truncated = true;
            list.truncate(room);
        }
        notes.extend(list);
    }
    (notes, truncated)
}

/// Default loader using `MAX_VAULT_WALK_ENTRIES`.
pub fn load_obsidian_default(
    home: &Path,
    app_support: &Path,
    blocked: &Blocked,
    cancel: &AtomicBool,
) -> LoadedObsidian {
    load_obsidian(home, app_support, blocked, cancel, MAX_VAULT_WALK_ENTRIES)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::atomic::AtomicBool;

    use flash_index::Blocked;

    use super::{load_obsidian, parse_obsidian_json};

    #[test]
    fn vaults_come_from_obsidian_json_by_ts() {
        let dir = flash_testkit::Scratch::new("flash-core", "obs_vaults_ts");
        let p1 = dir.path().join("Older");
        let p2 = dir.path().join("Newer");
        let json = serde_json::json!({
            "vaults": {
                "old": { "path": p1.to_str().unwrap(), "ts": 100 },
                "new": { "path": p2.to_str().unwrap(), "ts": 500 }
            }
        })
        .to_string();
        let vaults = parse_obsidian_json(&json, dir.path(), &Blocked::default());
        assert_eq!(vaults.len(), 2);
        assert_eq!(vaults[0].id, "new");
        assert_eq!(vaults[0].name, "Newer");
        assert_eq!(vaults[1].id, "old");
    }

    #[test]
    fn notes_skip_dot_folders() {
        let dir = flash_testkit::Scratch::new("flash-core", "obs_skip_dot");
        let app_support = dir.path().join("Library/Application Support");
        let vault = dir.path().join("Personal");
        fs::create_dir_all(vault.join(".obsidian")).unwrap();
        fs::create_dir_all(vault.join(".trash")).unwrap();
        fs::create_dir_all(vault.join("Notes")).unwrap();
        fs::write(vault.join(".obsidian/config.md"), "hidden").unwrap();
        fs::write(vault.join(".trash/deleted.md"), "hidden").unwrap();
        fs::write(vault.join("Notes/Meeting.md"), "visible").unwrap();
        fs::write(vault.join("Notes/image.png"), "not md").unwrap();

        fs::create_dir_all(app_support.join("obsidian")).unwrap();
        let json = serde_json::json!({
            "vaults": {
                "v1": { "path": vault.to_str().unwrap(), "ts": 1000 }
            }
        })
        .to_string();
        fs::write(app_support.join("obsidian/obsidian.json"), json).unwrap();

        let loaded = load_obsidian(
            dir.path(),
            &app_support,
            &Blocked::default(),
            &AtomicBool::new(false),
            1000,
        );
        assert_eq!(loaded.vaults.len(), 1);
        assert_eq!(loaded.notes.len(), 1);
        assert_eq!(loaded.notes[0].title, "Meeting");
        assert_eq!(loaded.notes[0].stable_id, "note/v1/Notes/Meeting.md");
    }

    #[test]
    fn a_huge_vault_stops_at_the_walk_cap() {
        let dir = flash_testkit::Scratch::new("flash-core", "obs_walk_cap");
        let app_support = dir.path().join("Library/Application Support");
        let vault = dir.path().join("Huge");
        fs::create_dir_all(&vault).unwrap();
        for i in 0..15 {
            fs::write(vault.join(format!("n_{i:02}.md")), "x").unwrap();
        }
        fs::create_dir_all(app_support.join("obsidian")).unwrap();
        let json = serde_json::json!({
            "vaults": {
                "v1": { "path": vault.to_str().unwrap(), "ts": 1000 }
            }
        })
        .to_string();
        fs::write(app_support.join("obsidian/obsidian.json"), json).unwrap();

        let loaded = load_obsidian(
            dir.path(),
            &app_support,
            &Blocked::default(),
            &AtomicBool::new(false),
            5,
        );
        assert!(loaded.truncated);
        assert_eq!(loaded.notes.len(), 5);
    }
}
