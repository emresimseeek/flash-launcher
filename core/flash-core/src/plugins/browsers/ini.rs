//! Minimal INI reader for Firefox-family `profiles.ini` files.
//!
//! Recognizes `[Section]` headers, `key=value` pairs, and `;` or `#` comment lines.

/// One `[ProfileN]` entry parsed from `profiles.ini`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FirefoxIniProfile {
    /// Display name from `Name=`, if present.
    pub name: Option<String>,
    /// Profile path from `Path=`.
    pub path: String,
    /// True when `IsRelative=1` (the default if omitted).
    pub is_relative: bool,
}

/// Parses all `[Profile*]` sections that declare a non-empty `Path` from `profiles.ini` text.
#[must_use]
pub fn parse_firefox_profiles_ini(text: &str) -> Vec<FirefoxIniProfile> {
    let mut profiles = Vec::new();
    let mut in_profile = false;
    let mut name: Option<String> = None;
    let mut path: Option<String> = None;
    let mut is_relative = true;

    let flush = |profiles: &mut Vec<FirefoxIniProfile>,
                 in_profile: bool,
                 name: &mut Option<String>,
                 path: &mut Option<String>,
                 is_relative: &mut bool| {
        if in_profile && let Some(p) = path.take().filter(|s| !s.is_empty()) {
            profiles.push(FirefoxIniProfile {
                name: name.take().filter(|s| !s.is_empty()),
                path: p,
                is_relative: *is_relative,
            });
        } else {
            *name = None;
            *path = None;
        }
        *is_relative = true;
    };

    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line.strip_prefix('[')
            && let Some(section) = rest.strip_suffix(']')
        {
            flush(
                &mut profiles,
                in_profile,
                &mut name,
                &mut path,
                &mut is_relative,
            );
            in_profile = section.trim().starts_with("Profile");
            continue;
        }
        if !in_profile {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        match k.trim() {
            "Name" => name = Some(v.trim().to_owned()),
            "Path" => path = Some(v.trim().to_owned()),
            "IsRelative" => is_relative = v.trim() != "0",
            _ => {}
        }
    }
    flush(
        &mut profiles,
        in_profile,
        &mut name,
        &mut path,
        &mut is_relative,
    );
    profiles
}
