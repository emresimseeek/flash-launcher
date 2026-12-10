//! Parsers for Homebrew CLI outputs (`brew formulae`, `brew casks`, `brew info --json=v2 --installed`,
//! `brew outdated --json=v2`). Unknown JSON fields are ignored per Homebrew's schema contract.

use serde::Deserialize;

/// Maximum UTF-8 byte length accepted for a Homebrew formula or cask name.
pub const MAX_PACKAGE_NAME_BYTES: usize = 256;

/// Validates one Homebrew formula/cask name: non-empty, <= 256 bytes, not starting with `-`,
/// and restricted to `[A-Za-z0-9@+._/-]` so no shell metacharacter or flag injection is possible.
#[must_use]
pub fn is_valid_package_name(name: &str) -> bool {
    if name.is_empty() || name.len() > MAX_PACKAGE_NAME_BYTES || name.starts_with('-') {
        return false;
    }
    name.bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'@' | b'+' | b'.' | b'_' | b'/' | b'-'))
}

/// Parses newline-delimited `brew formulae` or `brew casks` output, returning valid names and the
/// count of skipped non-empty invalid lines.
#[must_use]
pub fn parse_name_list(bytes: &[u8]) -> (Vec<String>, usize) {
    let text = String::from_utf8_lossy(bytes);
    let mut names = Vec::new();
    let mut skipped = 0usize;
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if is_valid_package_name(line) {
            names.push(line.to_owned());
        } else {
            skipped += 1;
        }
    }
    (names, skipped)
}

/// One installed formula or cask parsed from `brew info --json=v2 --installed`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledFact {
    /// True for a cask, false for a formula.
    pub is_cask: bool,
    /// Short name (formula `name` or cask `token`).
    pub name: String,
    /// Full tap-qualified name when present, else `name`.
    pub full_name: String,
    /// One-line description, or empty if absent.
    pub desc: String,
    /// Installed version string.
    pub version: String,
    /// Whether Homebrew marks it outdated.
    pub outdated: bool,
    /// Whether Homebrew marks it pinned.
    pub pinned: bool,
}

/// One outdated formula or cask parsed from `brew outdated --json=v2`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutdatedFact {
    /// True for a cask, false for a formula.
    pub is_cask: bool,
    /// Package name / token.
    pub name: String,
    /// Installed version string.
    pub installed_version: String,
    /// Available current version string.
    pub current_version: String,
    /// Whether pinned.
    pub pinned: bool,
}

#[derive(Deserialize)]
struct InfoV2 {
    #[serde(default)]
    formulae: Vec<InfoFormula>,
    #[serde(default)]
    casks: Vec<InfoCask>,
}

#[derive(Deserialize)]
struct InfoFormula {
    name: String,
    #[serde(default)]
    full_name: Option<String>,
    #[serde(default)]
    desc: Option<String>,
    #[serde(default)]
    installed: Vec<InstalledVersion>,
    #[serde(default)]
    outdated: bool,
    #[serde(default)]
    pinned: bool,
}

#[derive(Deserialize)]
struct InstalledVersion {
    version: String,
}

#[derive(Deserialize)]
struct InfoCask {
    token: String,
    #[serde(default)]
    full_token: Option<String>,
    #[serde(default)]
    desc: Option<String>,
    #[serde(default)]
    installed: Option<String>,
    #[serde(default)]
    outdated: bool,
}

/// Parses `brew info --json=v2 --installed` output.
#[must_use]
pub fn parse_installed_json(bytes: &[u8]) -> Option<Vec<InstalledFact>> {
    let parsed: InfoV2 = serde_json::from_slice(bytes).ok()?;
    let mut out = Vec::with_capacity(parsed.formulae.len() + parsed.casks.len());
    for f in parsed.formulae {
        if !is_valid_package_name(&f.name) {
            continue;
        }
        let version = f.installed.last().map_or_default(|v| v.version.clone());
        let full_name = f
            .full_name
            .filter(|s| is_valid_package_name(s))
            .unwrap_or_else(|| f.name.clone());
        out.push(InstalledFact {
            is_cask: false,
            name: f.name,
            full_name,
            desc: f.desc.unwrap_or_default(),
            version,
            outdated: f.outdated,
            pinned: f.pinned,
        });
    }
    for c in parsed.casks {
        if !is_valid_package_name(&c.token) {
            continue;
        }
        let full_name = c
            .full_token
            .filter(|s| is_valid_package_name(s))
            .unwrap_or_else(|| c.token.clone());
        out.push(InstalledFact {
            is_cask: true,
            name: c.token,
            full_name,
            desc: c.desc.unwrap_or_default(),
            version: c.installed.unwrap_or_default(),
            outdated: c.outdated,
            pinned: false,
        });
    }
    Some(out)
}

#[derive(Deserialize)]
struct OutdatedV2 {
    #[serde(default)]
    formulae: Vec<OutdatedEntry>,
    #[serde(default)]
    casks: Vec<OutdatedEntry>,
}

#[derive(Deserialize)]
struct OutdatedEntry {
    name: String,
    #[serde(default)]
    installed_versions: Vec<String>,
    #[serde(default)]
    current_version: String,
    #[serde(default)]
    pinned: bool,
}

/// Parses `brew outdated --json=v2` output.
#[must_use]
pub fn parse_outdated_json(bytes: &[u8]) -> Option<Vec<OutdatedFact>> {
    let parsed: OutdatedV2 = serde_json::from_slice(bytes).ok()?;
    let mut out = Vec::with_capacity(parsed.formulae.len() + parsed.casks.len());
    for f in parsed.formulae {
        if !is_valid_package_name(&f.name) {
            continue;
        }
        out.push(OutdatedFact {
            is_cask: false,
            name: f.name,
            installed_version: f.installed_versions.last().cloned().unwrap_or_default(),
            current_version: f.current_version,
            pinned: f.pinned,
        });
    }
    for c in parsed.casks {
        if !is_valid_package_name(&c.name) {
            continue;
        }
        out.push(OutdatedFact {
            is_cask: true,
            name: c.name,
            installed_version: c.installed_versions.last().cloned().unwrap_or_default(),
            current_version: c.current_version,
            pinned: c.pinned,
        });
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_lists_skip_bad_lines_and_count_them() {
        let input = b"alpha-tool\n\n--bad-flag\nfoo bar\ntap/pkg@2.1\nbeta_cask+1\n;rm -rf\n";
        let (names, skipped) = parse_name_list(input);
        assert_eq!(names, ["alpha-tool", "tap/pkg@2.1", "beta_cask+1"]);
        assert_eq!(skipped, 3);
    }

    #[test]
    fn installed_json_reads_only_its_fields() {
        let json = br#"{
            "formulae": [{
                "name": "alpha-tool",
                "full_name": "alpha-tool",
                "desc": "A synthetic tool",
                "installed": [{"version": "1.2.0", "extra": 123}],
                "outdated": true,
                "pinned": false,
                "unknown_field": {"nested": true}
            }],
            "casks": [{
                "token": "beta-cask",
                "full_token": "beta-cask",
                "name": ["Beta Cask"],
                "desc": "A synthetic cask",
                "installed": "2.0.0",
                "outdated": false,
                "auto_updates": true
            }]
        }"#;
        let facts = parse_installed_json(json).unwrap();
        assert_eq!(facts.len(), 2);
        assert!(!facts[0].is_cask);
        assert_eq!(facts[0].name, "alpha-tool");
        assert_eq!(facts[0].version, "1.2.0");
        assert!(facts[0].outdated);
        assert!(facts[1].is_cask);
        assert_eq!(facts[1].name, "beta-cask");
        assert_eq!(facts[1].version, "2.0.0");
    }

    #[test]
    fn outdated_json_marks_rows() {
        let json = br#"{
            "formulae": [{
                "name": "alpha-tool",
                "installed_versions": ["1.2.0"],
                "current_version": "1.3.0",
                "pinned": false
            }],
            "casks": []
        }"#;
        let out = parse_outdated_json(json).unwrap();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].name, "alpha-tool");
        assert_eq!(out[0].installed_version, "1.2.0");
        assert_eq!(out[0].current_version, "1.3.0");
    }
}
