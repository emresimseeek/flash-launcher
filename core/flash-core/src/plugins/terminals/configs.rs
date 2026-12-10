//! Readers for Warp launch configurations (macOS) and Windows Terminal `settings.json` (Windows).

use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use percent_encoding::{AsciiSet, CONTROLS, utf8_percent_encode};
use serde::Deserialize;

use super::jsonc;

/// Maximum Warp launch configurations listed.
pub const MAX_LAUNCH_CONFIGS: usize = 64;

/// Maximum bytes read from the head of each Warp YAML file to locate its top-level `name:`.
pub const LAUNCH_CONFIG_HEAD_BYTES: usize = 4 * 1024;

/// Maximum Windows Terminal profiles listed.
pub const MAX_TERMINAL_PROFILES: usize = 64;

/// Maximum bytes read from Windows Terminal's `settings.json`.
pub const MAX_SETTINGS_FILE_BYTES: u64 = 4 * 1024 * 1024;

/// Percent-encoding set for individual path segments in `warp://launch/<path>`.
const PATH_SEGMENT_SET: &AsciiSet = &CONTROLS
    .add(b' ')
    .add(b'"')
    .add(b'#')
    .add(b'%')
    .add(b'/')
    .add(b'<')
    .add(b'>')
    .add(b'?')
    .add(b'`')
    .add(b'{')
    .add(b'}');

/// One parsed Warp launch configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WarpConfig {
    /// File stem (for stable id `warp.config.<stem>`).
    pub stem: String,
    /// Display name from top-level `name:` or file stem fallback.
    pub name: String,
    /// Launch URL (`warp://launch/<percent-encoded-absolute-path>`).
    pub url: String,
}

/// One parsed visible Windows Terminal profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WtProfile {
    /// Stable id suffix: GUID without braces, or `name.<profile name>` when GUID is absent.
    pub stable_suffix: String,
    /// Profile display name (also passed to `wt -p`).
    pub name: String,
}

/// Formats `warp://launch/<path>` with each path segment percent-encoded.
#[must_use]
pub fn warp_launch_url(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let mut encoded = String::with_capacity(raw.len() + 16);
    encoded.push_str("warp://launch/");
    let trimmed = raw.strip_prefix('/').unwrap_or(&raw);
    if raw.starts_with('/') {
        encoded.push('/');
    }
    for (idx, seg) in trimmed.split('/').enumerate() {
        if idx > 0 {
            encoded.push('/');
        }
        encoded.push_str(&utf8_percent_encode(seg, PATH_SEGMENT_SET).to_string());
    }
    encoded
}

/// Reads up to [`MAX_LAUNCH_CONFIGS`] `.yaml`/`.yml` files from `dir`, sorted by file name.
#[must_use]
pub fn read_warp_configs(dir: &Path, is_closing: &AtomicBool) -> Vec<WarpConfig> {
    flash_index::qos::with_materialization_off(|| {
        let Ok(entries) = fs::read_dir(dir) else {
            return Vec::new();
        };
        let mut files: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            .map(|e| e.path())
            .filter(|p| {
                p.extension().and_then(|e| e.to_str()).is_some_and(|ext| {
                    ext.eq_ignore_ascii_case("yaml") || ext.eq_ignore_ascii_case("yml")
                })
            })
            .collect();
        files.sort();
        files.truncate(MAX_LAUNCH_CONFIGS);

        let mut out = Vec::with_capacity(files.len());
        let mut buf = vec![0u8; LAUNCH_CONFIG_HEAD_BYTES];
        for path in files {
            if is_closing.load(Ordering::Acquire) {
                break;
            }
            let Some(stem) = path
                .file_stem()
                .and_then(|s| s.to_str())
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let name = read_yaml_name(&path, &mut buf).unwrap_or_else(|| stem.to_owned());
            out.push(WarpConfig {
                stem: stem.to_owned(),
                name,
                url: warp_launch_url(&path),
            });
        }
        out
    })
}

fn read_yaml_name(path: &Path, buf: &mut [u8]) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let n = file.read(buf).ok()?;
    let head = String::from_utf8_lossy(&buf[..n]);
    for line in head.lines() {
        // Only top-level `name:` at column 0.
        if let Some(rest) = line.strip_prefix("name:") {
            let trimmed = rest.trim();
            if trimmed.is_empty() {
                continue;
            }
            let unquoted = strip_yaml_quotes(trimmed);
            if !unquoted.is_empty() {
                return Some(unquoted.to_owned());
            }
        }
    }
    None
}

fn strip_yaml_quotes(val: &str) -> &str {
    if val.len() >= 2
        && ((val.starts_with('"') && val.ends_with('"'))
            || (val.starts_with('\'') && val.ends_with('\'')))
    {
        &val[1..val.len() - 1]
    } else {
        val
    }
}

#[derive(Deserialize)]
struct WtSettingsFile {
    profiles: Option<WtProfilesField>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum WtProfilesField {
    Object { list: Vec<WtProfileEntry> },
    Array(Vec<WtProfileEntry>),
}

#[derive(Deserialize)]
struct WtProfileEntry {
    name: Option<String>,
    guid: Option<String>,
    hidden: Option<bool>,
}

/// Parses Windows Terminal `settings.json` text (JSONC) into up to [`MAX_TERMINAL_PROFILES`]
/// visible profiles in file order. Returns `Err(byte_offset)` on syntax failure.
pub fn parse_wt_settings(text: &str) -> Result<Vec<WtProfile>, usize> {
    let clean = jsonc::strip(text)?;
    let parsed: WtSettingsFile = serde_json::from_str(&clean).map_err(|e| {
        // Approximate byte offset from line/column without logging content.
        e.line().saturating_sub(1) * 80 + e.column()
    })?;
    let Some(WtProfilesField::Object { list } | WtProfilesField::Array(list)) = parsed.profiles
    else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for entry in list {
        if out.len() >= MAX_TERMINAL_PROFILES {
            break;
        }
        if entry.hidden == Some(true) {
            continue;
        }
        let Some(name) = entry
            .name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let stable_suffix = entry
            .guid
            .as_deref()
            .map(str::trim)
            .map(|g| g.trim_start_matches('{').trim_end_matches('}'))
            .filter(|g| !g.is_empty())
            .map_or_else(|| format!("name.{name}"), ToOwned::to_owned);
        out.push(WtProfile {
            stable_suffix,
            name: name.to_owned(),
        });
    }
    Ok(out)
}

/// Reads and parses the first existing Windows Terminal `settings.json` among `candidates`.
/// Returns `Ok(None)` when no candidate file exists, `Ok(Some(profiles))` on parse success, or
/// `Err(byte_offset)` on a broken file.
pub fn read_wt_profiles(candidates: &[PathBuf]) -> Result<Option<Vec<WtProfile>>, usize> {
    flash_index::qos::with_materialization_off(|| {
        let Some(path) = candidates.iter().find(|p| p.is_file()) else {
            return Ok(None);
        };
        let Ok(meta) = fs::metadata(path) else {
            return Ok(None);
        };
        if meta.len() > MAX_SETTINGS_FILE_BYTES {
            return Err(0);
        }
        let Ok(text) = fs::read_to_string(path) else {
            return Ok(None);
        };
        parse_wt_settings(&text).map(Some)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use flash_testkit::Scratch;

    #[test]
    fn warp_configs_list_by_name() {
        let dir = Scratch::new("terminals", "warp_configs");
        fs::write(dir.path().join("a.yaml"), "name: \"Backend Dev\"\ncwd: ~\n").unwrap();
        fs::write(dir.path().join("b.yml"), "name: 'Frontend'\n").unwrap();
        fs::write(dir.path().join("c.yaml"), "  name: indented\n").unwrap();
        fs::write(dir.path().join("ignore.txt"), "name: Nope\n").unwrap();

        let configs = read_warp_configs(dir.path(), &AtomicBool::new(false));
        assert_eq!(configs.len(), 3);
        assert_eq!(configs[0].name, "Backend Dev");
        assert_eq!(configs[0].stem, "a");
        assert_eq!(configs[1].name, "Frontend");
        assert_eq!(configs[2].name, "c");
    }

    #[test]
    fn the_warp_launch_url_is_percent_encoded() {
        let url = warp_launch_url(Path::new(
            "/Users/me/.warp/launch_configurations/my dev.yaml",
        ));
        assert_eq!(
            url,
            "warp://launch//Users/me/.warp/launch_configurations/my%20dev.yaml"
        );
    }

    #[test]
    fn wt_profiles_read_list_and_array_forms() {
        let obj = r#"{
            // comment
            "profiles": {
                "defaults": {},
                "list": [
                    {"guid": "{61c54bbd-c2c6-5271-96e7-009a87ff44bf}", "name": "PowerShell"},
                    {"guid": "{1111}", "name": "Hidden", "hidden": true},
                    {"name": "No Guid"},
                    {"guid": "{2222}"}
                ]
            }
        }"#;
        let profiles = parse_wt_settings(obj).unwrap();
        assert_eq!(profiles.len(), 2);
        assert_eq!(profiles[0].name, "PowerShell");
        assert_eq!(
            profiles[0].stable_suffix,
            "61c54bbd-c2c6-5271-96e7-009a87ff44bf"
        );
        assert_eq!(profiles[1].name, "No Guid");
        assert_eq!(profiles[1].stable_suffix, "name.No Guid");

        let arr = r#"{"profiles": [{"guid": "{aaaa}", "name": "Ubuntu"}]}"#;
        let profiles2 = parse_wt_settings(arr).unwrap();
        assert_eq!(profiles2.len(), 1);
        assert_eq!(profiles2[0].stable_suffix, "aaaa");
    }
}
