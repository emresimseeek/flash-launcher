//! The checks over the resolved tokens: one XAML key per path, every listed pair over its
//! contrast minimum, and the Windows high-contrast mapping.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use super::render::naming::xaml_key;
use super::{CHECKS, Contrast, Tokens, Val, err};
use crate::TaskError;

/// Two paths that differ only in their dots (`row.height`, `rowHeight`) share one XAML key.
pub(crate) fn check_xaml_keys(tokens: &Tokens) -> Result<(), TaskError> {
    // The keys exactly as xaml() writes them: colour roles get a Color and a Brush key.
    let mut keys: Vec<(String, &str)> = Vec::new();
    for path in tokens.themes["dark"].keys() {
        keys.push((format!("Flash{}Color", xaml_key(path)), path));
        keys.push((format!("Flash{}Brush", xaml_key(path)), path));
    }
    for path in tokens.app_paths("windows") {
        keys.push((format!("Flash{}", xaml_key(path)), path));
    }
    let mut seen: BTreeMap<String, &str> = BTreeMap::new();
    for (key, path) in keys {
        if let Some(previous) = seen.insert(key.clone(), path) {
            return Err(err(format!(
                "{previous} and {path} both become the XAML key {key}; rename one"
            )));
        }
    }
    Ok(())
}

pub(crate) fn parse_checks(
    root: &Value,
) -> Result<(Vec<Contrast>, BTreeMap<String, String>), TaskError> {
    let bad = |what: &str| err(format!("{CHECKS}: {what}"));
    let pairs = root
        .pointer("/contrast/pairs")
        .and_then(Value::as_array)
        .ok_or_else(|| bad("contrast.pairs must be a list"))?;
    let mut contrast = Vec::new();
    for pair in pairs {
        let shape = "each pair is [text, background, minimum], [glyph, background, minimum, \"glyph\"], [fill, background, minimum, \"fill\"], [text, background, minimum, \"dark\"], or [text, background, minimum, \"light\"]";
        let parts = pair
            .as_array()
            .filter(|p| p.len() == 3 || p.len() == 4)
            .ok_or_else(|| bad(shape))?;
        let (Some(fg), Some(bg), Some(min)) =
            (parts[0].as_str(), parts[1].as_str(), parts[2].as_f64())
        else {
            return Err(bad(shape));
        };
        let (is_glyph, is_fill, only_theme) = match parts.get(3) {
            None => (false, false, None),
            Some(Value::String(g)) if g == "glyph" => (true, false, None),
            Some(Value::String(g)) if g == "fill" => (false, true, None),
            Some(Value::String(t)) if t == "dark" || t == "light" => {
                (false, false, Some(t.clone()))
            }
            Some(_) => return Err(bad(shape)),
        };
        contrast.push(Contrast {
            fg: fg.to_owned(),
            bg: bg.to_owned(),
            min,
            is_glyph,
            is_fill,
            only_theme,
        });
    }
    let map = root
        .pointer("/windowsHighContrast/map")
        .and_then(Value::as_object)
        .ok_or_else(|| bad("windowsHighContrast.map must be an object"))?;
    let mut high_contrast = BTreeMap::new();
    for (role, system) in map {
        let system = system
            .as_str()
            .filter(|s| SYSTEM_COLORS.contains(s))
            .ok_or_else(|| {
                bad(&format!(
                    "{role} must map to one of the contrast-theme colours {SYSTEM_COLORS:?}"
                ))
            })?;
        high_contrast.insert(role.clone(), system.to_owned());
    }
    Ok((contrast, high_contrast))
}

/// The eight system colours of Windows contrast themes (Microsoft Learn, "Contrast themes").
const SYSTEM_COLORS: [&str; 8] = [
    "SystemColorWindowColor",
    "SystemColorWindowTextColor",
    "SystemColorHotlightColor",
    "SystemColorGrayTextColor",
    "SystemColorHighlightTextColor",
    "SystemColorHighlightColor",
    "SystemColorButtonTextColor",
    "SystemColorButtonFaceColor",
];

/// Foreground/background pairs those colours are made for; any other mix can be unreadable in a
/// user's contrast theme.
const SYSTEM_PAIRS: [(&str, &str); 5] = [
    ("SystemColorWindowTextColor", "SystemColorWindowColor"),
    ("SystemColorHotlightColor", "SystemColorWindowColor"),
    ("SystemColorGrayTextColor", "SystemColorWindowColor"),
    ("SystemColorHighlightTextColor", "SystemColorHighlightColor"),
    ("SystemColorButtonTextColor", "SystemColorButtonFaceColor"),
];

/// WCAG 2 relative luminance of an sRGB colour.
pub fn luminance(rgb: u32) -> f64 {
    let channel = |shift: u32| {
        let c = f64::from((rgb >> shift) & 0xFF) / 255.0;
        if c <= 0.040_45 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
}

pub fn contrast_ratio(a: u32, b: u32) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// The ratio of one checked pair in one theme.
pub fn pair_ratio(tokens: &Tokens, theme: &str, pair: &Contrast) -> Result<f64, TaskError> {
    let colours = &tokens.themes[theme];
    let colour = |role: &str| match colours.get(role) {
        Some(Val::Color(c)) => Ok(*c),
        _ => Err(err(format!("{CHECKS}: {role} is not a colour role"))),
    };
    Ok(contrast_ratio(colour(&pair.fg)?, colour(&pair.bg)?))
}

/// How far a ratio may fall short of its minimum and still pass: floating-point rounding of the
/// luminance sums, so a pair set exactly at its floor (4.5 measured as 4.499999999) is not refused.
const CONTRAST_SLACK: f64 = 1e-9;

pub(crate) fn check_contrast(tokens: &Tokens) -> Result<(), TaskError> {
    let mut failures = Vec::new();
    for theme in tokens.themes.keys() {
        for pair in &tokens.contrast {
            if pair.only_theme.as_deref().is_some_and(|t| t != theme) {
                continue;
            }
            let ratio = pair_ratio(tokens, theme, pair)?;
            if ratio + CONTRAST_SLACK < pair.min {
                failures.push(format!(
                    "{theme}: {} on {} is {ratio:.2}, needs {}",
                    pair.fg, pair.bg, pair.min
                ));
            }
        }
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(err(format!(
            "contrast too low:\n  {}",
            failures.join("\n  ")
        )))
    }
}

pub(crate) fn check_high_contrast(tokens: &Tokens) -> Result<(), TaskError> {
    let roles: BTreeSet<&String> = tokens
        .themes
        .values()
        .next()
        .map_or_else(BTreeSet::new, |t| t.keys().collect());
    let mapped: BTreeSet<&String> = tokens.high_contrast.keys().collect();
    let missing: Vec<&&String> = roles.difference(&mapped).collect();
    let extra: Vec<&&String> = mapped.difference(&roles).collect();
    if !missing.is_empty() || !extra.is_empty() {
        return Err(err(format!(
            "{CHECKS}: windowsHighContrast.map must name every colour role once; missing {missing:?}, unknown {extra:?}"
        )));
    }
    let mut mixed = Vec::new();
    for pair in tokens.contrast.iter().filter(|p| !p.is_fill) {
        let fg = tokens.high_contrast[&pair.fg].as_str();
        let bg = tokens.high_contrast[&pair.bg].as_str();
        let is_glyph_on_window =
            pair.is_glyph && (fg, bg) == ("SystemColorHighlightColor", "SystemColorWindowColor");
        if !SYSTEM_PAIRS.contains(&(fg, bg)) && !is_glyph_on_window {
            mixed.push(format!("{} on {} becomes {fg} on {bg}", pair.fg, pair.bg));
        }
    }
    if mixed.is_empty() {
        Ok(())
    } else {
        Err(err(format!(
            "{CHECKS}: in high contrast these pairs mix system colours that do not belong together:\n  {}",
            mixed.join("\n  ")
        )))
    }
}
