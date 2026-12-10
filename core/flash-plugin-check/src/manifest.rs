//! Reading and checking `plugin.json` from disk: size cap, JSON syntax and shape errors, field
//! rules with source positions, path resolution inside the folder, and unknown top-level fields.

use std::collections::HashSet;
use std::io::Read;
use std::path::Path;

use flash_plugin_protocol::limits::{MANIFEST_BYTES, MAX_SETTINGS, SETTING_PLACEHOLDER_BYTES};
use flash_plugin_protocol::manifest::{Manifest, Refusal, SettingKind};
use flash_plugin_protocol::message::Os;
use serde_json::error::Category;

use crate::json_pos::{ManifestPositions, Pos};
use crate::rules::Finding;

const MANIFEST_FILE: &str = "plugin.json";

const KNOWN_TOP_KEYS: &[&str] = &[
    "id",
    "name",
    "version",
    "description",
    "author",
    "api",
    "platforms",
    "keyword",
    "icon",
    "runtime",
    "main",
    "exec",
    "permissions",
    "settings",
    "menuBar",
    "oauth",
    "instant",
    "window",
    "commands",
];

/// Why a `plugin.json` could not be used by the host or install.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManifestProblem {
    /// There is no `plugin.json`.
    Missing,
    /// Over 64 KiB, not JSON, or breaks a field or path rule; names the field, never a path.
    Invalid(String),
    /// Its `api` is newer than this Flash; holds the requested api.
    NeedsNewerFlash(String),
}

/// Reads and checks `<folder>/plugin.json`, returning the manifest or a single refusal.
pub fn read_manifest(folder: &Path) -> Result<Manifest, ManifestProblem> {
    let text = read_manifest_bytes(folder)?;
    let manifest = parse_manifest_bytes(&text)?;
    manifest.check().map_err(|refusal| match refusal {
        Refusal::Invalid { field, reason } => {
            ManifestProblem::Invalid(format!("{field}: {reason}"))
        }
        Refusal::NeedsNewerFlash(api) => ManifestProblem::NeedsNewerFlash(api),
    })?;
    check_manifest_paths(folder, &manifest).map_err(|(_, msg)| ManifestProblem::Invalid(msg))?;
    Ok(manifest)
}

/// Reads and checks `<folder>/plugin.json` and `plugin.wasm` for a box package.
pub fn read_box_manifest(folder: &Path) -> Result<Manifest, ManifestProblem> {
    let text = read_manifest_bytes(folder)?;
    let manifest = parse_manifest_bytes(&text)?;
    manifest.check_box().map_err(|refusal| match refusal {
        Refusal::Invalid { field, reason } => {
            ManifestProblem::Invalid(format!("{field}: {reason}"))
        }
        Refusal::NeedsNewerFlash(api) => ManifestProblem::NeedsNewerFlash(api),
    })?;
    check_manifest_paths(folder, &manifest).map_err(|(_, msg)| ManifestProblem::Invalid(msg))?;
    let mut box_findings = crate::box_check::check_box_permissions(&manifest, true);
    box_findings.extend(crate::box_check::check_box_wasm(folder));
    if let Some(first) = box_findings.first() {
        return Err(ManifestProblem::Invalid(format!(
            "{}: {}",
            first.rule, first.message
        )));
    }
    Ok(manifest)
}

/// Checks `<folder>/plugin.json` for a box package and produces positioned [`Finding`]s.
#[must_use]
pub fn check_box_manifest(folder: &Path) -> (Option<Manifest>, Vec<Finding>) {
    check_box_manifest_for_os(folder, false, Some(Os::current()))
}

/// Checks `<folder>/plugin.json` for a box package against an explicit optional target OS.
#[must_use]
pub fn check_box_manifest_for_os(
    folder: &Path,
    include_warnings: bool,
    target_os: Option<Os>,
) -> (Option<Manifest>, Vec<Finding>) {
    let text = match read_manifest_bytes(folder) {
        Ok(text) => text,
        Err(problem) => return (None, vec![manifest_problem_finding(problem)]),
    };
    let manifest = match serde_json::from_slice::<Manifest>(&text) {
        Ok(m) => m,
        Err(err) => return (None, vec![manifest_parse_finding(&err)]),
    };
    let mut findings = Vec::new();
    let mut positions: Option<ManifestPositions> = None;
    if manifest.runtime.is_some() || manifest.main.is_some() || manifest.exec.is_some() {
        let pos = positions_for(&mut positions, &text).top_or_start("runtime");
        findings.push(Finding::error(
            "box/entry",
            MANIFEST_FILE,
            pos.line,
            pos.col,
            "a box package must not set runtime, main or exec",
        ));
    }
    check_manifest_v1_2_rules(
        &manifest,
        include_warnings,
        target_os,
        positions_for(&mut positions, &text),
        &mut findings,
    );
    if findings
        .iter()
        .all(|f| f.severity != crate::rules::Severity::Error)
        && let Err(refusal) = manifest.check_common()
    {
        let pos_map = positions_for(&mut positions, &text);
        findings.push(refusal_finding(&manifest, refusal, pos_map));
    }
    if let Err((field, msg)) = check_manifest_paths(folder, &manifest) {
        let pos = positions_for(&mut positions, &text).top_or_start(field);
        findings.push(Finding::error(
            "manifest/path",
            MANIFEST_FILE,
            pos.line,
            pos.col,
            msg,
        ));
    }
    findings.extend(crate::box_check::check_box_permissions(&manifest, true));
    (Some(manifest), findings)
}

fn manifest_problem_finding(problem: ManifestProblem) -> Finding {
    match problem {
        ManifestProblem::Missing => Finding::error(
            "manifest/json",
            MANIFEST_FILE,
            0,
            0,
            "plugin.json is missing",
        ),
        ManifestProblem::Invalid(msg) => {
            let rule = if msg.contains("64 KiB") {
                "manifest/size"
            } else {
                "manifest/json"
            };
            Finding::error(rule, MANIFEST_FILE, 0, 0, msg)
        }
        ManifestProblem::NeedsNewerFlash(api) => Finding::error(
            "manifest/api",
            MANIFEST_FILE,
            1,
            1,
            format!("api {api} needs a newer Flash"),
        ),
    }
}

fn manifest_parse_finding(err: &serde_json::Error) -> Finding {
    let line = err.line().max(1);
    let col = err.column().max(1);
    let rule = if matches!(err.classify(), Category::Data) {
        "manifest/field"
    } else {
        "manifest/json"
    };
    Finding::error(
        rule,
        MANIFEST_FILE,
        line,
        col,
        "plugin.json is not a valid manifest",
    )
}

fn refusal_finding(manifest: &Manifest, refusal: Refusal, pos_map: &ManifestPositions) -> Finding {
    match refusal {
        Refusal::Invalid { field, reason } => {
            let pos = invalid_field_pos(manifest, field, pos_map);
            Finding::error(
                "manifest/field",
                MANIFEST_FILE,
                pos.line,
                pos.col,
                format!("{field}: {reason}"),
            )
        }
        Refusal::NeedsNewerFlash(api) => {
            let pos = pos_map.top_or_start("api");
            Finding::error(
                "manifest/api",
                MANIFEST_FILE,
                pos.line,
                pos.col,
                format!("api {api} needs a newer Flash"),
            )
        }
    }
}

/// Checks `<folder>/plugin.json` and produces positioned [`Finding`]s.
///
/// Returns `Ok(None)` when `plugin.json` does not exist. When `include_warnings` is true, unknown
/// top-level keys are reported as `manifest/unknown-field` warnings.
#[must_use]
pub fn check_manifest(folder: &Path, include_warnings: bool) -> (Option<Manifest>, Vec<Finding>) {
    let target_os = if include_warnings {
        None
    } else {
        Some(Os::current())
    };
    check_manifest_for_os(folder, include_warnings, target_os)
}

/// Checks `<folder>/plugin.json` against an explicit optional target OS.
#[must_use]
pub fn check_manifest_for_os(
    folder: &Path,
    include_warnings: bool,
    target_os: Option<Os>,
) -> (Option<Manifest>, Vec<Finding>) {
    let text = match read_manifest_bytes(folder) {
        Ok(text) => text,
        Err(ManifestProblem::Missing) => return (None, Vec::new()),
        Err(ManifestProblem::Invalid(msg)) => {
            let rule = if msg.contains("64 KiB") {
                "manifest/size"
            } else {
                "manifest/json"
            };
            return (None, vec![Finding::error(rule, MANIFEST_FILE, 0, 0, msg)]);
        }
        Err(ManifestProblem::NeedsNewerFlash(api)) => {
            return (
                None,
                vec![Finding::error(
                    "manifest/api",
                    MANIFEST_FILE,
                    1,
                    1,
                    format!("api {api} needs a newer Flash"),
                )],
            );
        }
    };

    let manifest: Manifest = match serde_json::from_slice(&text) {
        Ok(m) => m,
        Err(err) => {
            let line = err.line().max(1);
            let col = err.column().max(1);
            let finding = match err.classify() {
                Category::Data => Finding::error(
                    "manifest/field",
                    MANIFEST_FILE,
                    line,
                    col,
                    "a field is missing or has the wrong type",
                ),
                Category::Syntax | Category::Eof | Category::Io => Finding::error(
                    "manifest/json",
                    MANIFEST_FILE,
                    line,
                    col,
                    "plugin.json is not a valid manifest",
                ),
            };
            return (None, vec![finding]);
        }
    };

    let mut findings = Vec::new();
    let mut positions: Option<ManifestPositions> = None;

    if include_warnings {
        for (key, pos) in &positions_for(&mut positions, &text).top_order {
            if !KNOWN_TOP_KEYS.contains(&key.as_str()) {
                findings.push(Finding::warning(
                    "manifest/unknown-field",
                    MANIFEST_FILE,
                    pos.line,
                    pos.col,
                    format!("unknown field \"{key}\""),
                ));
            }
        }
    }

    let pos_map = positions_for(&mut positions, &text);
    let had_specific_error = check_manifest_v1_2_rules(
        &manifest,
        include_warnings,
        target_os,
        pos_map,
        &mut findings,
    );

    if !had_specific_error && let Err(refusal) = manifest.check() {
        let pos_map = positions_for(&mut positions, &text);
        findings.push(refusal_finding(&manifest, refusal, pos_map));
        return (Some(manifest), findings);
    }
    if had_specific_error {
        return (Some(manifest), findings);
    }

    if let Err((field, msg)) = check_manifest_paths(folder, &manifest) {
        let pos = positions_for(&mut positions, &text).top_or_start(field);
        findings.push(Finding::error(
            "manifest/path",
            MANIFEST_FILE,
            pos.line,
            pos.col,
            msg,
        ));
    }
    if include_warnings {
        check_menu_icon_header(
            folder,
            &manifest,
            positions_for(&mut positions, &text),
            &mut findings,
        );
    }

    (Some(manifest), findings)
}

fn check_api_feature_rules(
    manifest: &Manifest,
    pos_map: &ManifestPositions,
    findings: &mut Vec<Finding>,
) {
    if let Err(Refusal::Invalid { reason, .. }) = manifest.check_local_network_permission() {
        let pos = pos_map.top_or_start("permissions");
        findings.push(Finding::error(
            "manifest/local-network",
            MANIFEST_FILE,
            pos.line,
            pos.col,
            reason,
        ));
    }
    if let Err(Refusal::Invalid { reason, .. }) = manifest.check_system_permissions() {
        let pos = pos_map.top_or_start("permissions");
        findings.push(Finding::error(
            "manifest/system-permissions",
            MANIFEST_FILE,
            pos.line,
            pos.col,
            reason,
        ));
    }
    if let Err(Refusal::Invalid { reason, .. }) = manifest.check_data_permissions() {
        let pos = pos_map.top_or_start("permissions");
        findings.push(Finding::error(
            "manifest/data-permissions",
            MANIFEST_FILE,
            pos.line,
            pos.col,
            reason,
        ));
    }
    if let Err(Refusal::Invalid { reason, .. }) = manifest.check_commands() {
        let pos = pos_map.top_or_start("commands");
        findings.push(Finding::error(
            "manifest/commands",
            MANIFEST_FILE,
            pos.line,
            pos.col,
            reason,
        ));
    }
}

fn check_manifest_v1_2_rules(
    manifest: &Manifest,
    include_warnings: bool,
    target_os: Option<Os>,
    pos_map: &ManifestPositions,
    findings: &mut Vec<Finding>,
) -> bool {
    let before_errors = findings
        .iter()
        .filter(|f| f.severity == crate::rules::Severity::Error)
        .count();

    check_api_feature_rules(manifest, pos_map, findings);
    if let Some(perms) = &manifest.permissions {
        let mut seen = HashSet::new();
        for source in &perms.input {
            if !seen.insert(*source) {
                let pos = pos_map.top_or_start("permissions");
                findings.push(Finding::error(
                    "manifest/input-value",
                    MANIFEST_FILE,
                    pos.line,
                    pos.col,
                    "permissions.input has a repeated value",
                ));
                break;
            }
        }
    }

    check_platforms_rules(manifest, include_warnings, target_os, pos_map, findings);
    check_setting_v1_2_rules(manifest, include_warnings, pos_map, findings);
    crate::oauth_check::check_oauth_rules(manifest, include_warnings, pos_map, findings);

    let after_errors = findings
        .iter()
        .filter(|f| f.severity == crate::rules::Severity::Error)
        .count();
    after_errors > before_errors
}

fn check_platforms_rules(
    manifest: &Manifest,
    include_warnings: bool,
    target_os: Option<Os>,
    pos_map: &ManifestPositions,
    findings: &mut Vec<Finding>,
) {
    if let Err(Refusal::Invalid { reason, .. }) = manifest.check_platforms() {
        let pos = pos_map.top_or_start("platforms");
        findings.push(Finding::error(
            "manifest/platforms",
            MANIFEST_FILE,
            pos.line,
            pos.col,
            format!("platforms: {reason}"),
        ));
        return;
    }
    if let Some(missing_os) = manifest.platforms_exec_missing() {
        let pos = pos_map.top_or_start("platforms");
        findings.push(Finding::error(
            "manifest/platforms-exec",
            MANIFEST_FILE,
            pos.line,
            pos.col,
            format!(
                "platforms lists \"{}\" but exec has no entry for it",
                missing_os.as_str()
            ),
        ));
    }
    if include_warnings && let Some(unused_os) = manifest.platforms_exec_unused() {
        let pos = pos_map.top_or_start("exec");
        findings.push(Finding::warning(
            "manifest/platforms-unused",
            MANIFEST_FILE,
            pos.line,
            pos.col,
            format!(
                "exec names \"{}\" which platforms leaves out",
                unused_os.as_str()
            ),
        ));
    }
    if let Some(os) = target_os
        && !manifest.supports_os(os)
    {
        let pos = pos_map.top_or_start("platforms");
        findings.push(Finding::error(
            "manifest/other-os",
            MANIFEST_FILE,
            pos.line,
            pos.col,
            os.other_os_message(),
        ));
    }
}

fn check_setting_v1_2_rules(
    manifest: &Manifest,
    include_warnings: bool,
    pos_map: &ManifestPositions,
    findings: &mut Vec<Finding>,
) {
    if manifest.settings.len() > MAX_SETTINGS {
        let pos = pos_map.top_or_start("settings");
        findings.push(Finding::error(
            "manifest/settings-count",
            MANIFEST_FILE,
            pos.line,
            pos.col,
            format!("at most {MAX_SETTINGS} settings per plugin"),
        ));
    }

    for (idx, setting) in manifest.settings.iter().enumerate() {
        let pos = pos_map.setting_or_start(idx);
        if setting.kind == SettingKind::Secret && setting.default.is_some() {
            findings.push(Finding::error(
                "manifest/secret-default",
                MANIFEST_FILE,
                pos.line,
                pos.col,
                "secret settings cannot have a default",
            ));
        }
        if include_warnings && setting.required && setting.default.is_some() {
            findings.push(Finding::warning(
                "manifest/required-default",
                MANIFEST_FILE,
                pos.line,
                pos.col,
                "required setting has a default, so required has no effect",
            ));
        }
        if let Some(ph) = &setting.placeholder {
            let allowed = matches!(
                setting.kind,
                SettingKind::Text | SettingKind::Secret | SettingKind::Number
            );
            if !allowed || ph.len() > SETTING_PLACEHOLDER_BYTES || ph.chars().any(char::is_control)
            {
                findings.push(Finding::error(
                    "manifest/placeholder",
                    MANIFEST_FILE,
                    pos.line,
                    pos.col,
                    "placeholder is text, secret or number only, at most 64 bytes without control characters",
                ));
            }
        }
    }
}

fn positions_for<'a>(
    slot: &'a mut Option<ManifestPositions>,
    text: &[u8],
) -> &'a ManifestPositions {
    slot.get_or_insert_with(|| {
        let s = String::from_utf8_lossy(text);
        ManifestPositions::scan(&s)
    })
}

fn read_manifest_bytes(folder: &Path) -> Result<Vec<u8>, ManifestProblem> {
    let file = match std::fs::File::open(folder.join(MANIFEST_FILE)) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(ManifestProblem::Missing),
        Err(_) => {
            return Err(ManifestProblem::Invalid(
                "plugin.json cannot be read".to_owned(),
            ));
        }
    };
    let mut text = Vec::new();
    let cap = u64::try_from(MANIFEST_BYTES).unwrap_or(u64::MAX) + 1;
    if file.take(cap).read_to_end(&mut text).is_err() || text.len() > MANIFEST_BYTES {
        return Err(ManifestProblem::Invalid(
            "plugin.json is over 64 KiB".to_owned(),
        ));
    }
    Ok(text)
}

fn parse_manifest_bytes(text: &[u8]) -> Result<Manifest, ManifestProblem> {
    serde_json::from_slice(text).map_err(|err| match err.classify() {
        Category::Data => {
            ManifestProblem::Invalid("a field is missing or has the wrong type".to_owned())
        }
        Category::Syntax | Category::Eof | Category::Io => {
            ManifestProblem::Invalid("plugin.json is not a valid manifest".to_owned())
        }
    })
}

fn invalid_field_pos(manifest: &Manifest, field: &str, positions: &ManifestPositions) -> Pos {
    if field == "settings"
        && let Some(idx) = first_bad_setting_index(manifest)
    {
        return positions.setting_or_start(idx);
    }
    positions.top_or_start(field)
}

fn first_bad_setting_index(manifest: &Manifest) -> Option<usize> {
    let mut keys = HashSet::new();
    for (idx, setting) in manifest.settings.iter().enumerate() {
        if setting.key.is_empty() || setting.key.len() > 64 || !keys.insert(setting.key.as_str()) {
            return Some(idx);
        }
        if setting.title.is_empty() || setting.title.len() > 256 {
            return Some(idx);
        }
        let choices_ok = match (&setting.kind, &setting.choices) {
            (SettingKind::Choice, Some(choices)) => !choices.is_empty(),
            (SettingKind::Choice, None) => false,
            (_, choices) => choices.is_none(),
        };
        if !choices_ok {
            return Some(idx);
        }
        let default_ok = match (&setting.kind, &setting.default) {
            (_, None) => true,
            (SettingKind::Text | SettingKind::Secret, Some(v)) => v.is_string(),
            (SettingKind::Number, Some(v)) => v.is_number(),
            (SettingKind::Toggle, Some(v)) => v.is_boolean(),
            (SettingKind::Choice, Some(v)) => v.as_str().is_some_and(|s| {
                setting
                    .choices
                    .as_ref()
                    .is_some_and(|c| c.iter().any(|x| x == s))
            }),
        };
        if !default_ok {
            return Some(idx);
        }
    }
    None
}

fn check_manifest_paths(folder: &Path, manifest: &Manifest) -> Result<(), (&'static str, String)> {
    let mut paths: Vec<(&'static str, &str)> = Vec::new();
    if let Some(icon) = &manifest.icon {
        paths.push(("icon", icon));
    }
    if let Some(menu_icon) = manifest.menu_bar.as_ref().and_then(|m| m.icon.as_deref()) {
        paths.push(("menuBar", menu_icon));
    }
    if let Some(main) = &manifest.main {
        paths.push(("main", main));
    }
    if let Some(exec) = &manifest.exec {
        for path in [&exec.macos, &exec.windows].into_iter().flatten() {
            paths.push(("exec", path));
        }
    }
    let root = std::fs::canonicalize(folder)
        .map_err(|_| ("", "the folder cannot be resolved".to_owned()))?;
    for (field, path) in paths {
        let this_os = field != "exec" || is_this_os_exec(manifest, path);
        match std::fs::canonicalize(root.join(path.replace('\\', "/"))) {
            Ok(resolved) if resolved.starts_with(&root) => {}
            Ok(_) => {
                return Err((field, format!("{field}: resolves outside the folder")));
            }
            Err(_) if !this_os => {}
            Err(_) => return Err((field, format!("{field}: not found"))),
        }
    }
    Ok(())
}

fn is_this_os_exec(manifest: &Manifest, path: &str) -> bool {
    let exec = manifest.exec.as_ref();
    let ours = if cfg!(windows) {
        exec.and_then(|e| e.windows.as_deref())
    } else {
        exec.and_then(|e| e.macos.as_deref())
    };
    ours == Some(path)
}

/// Checks a `menuBar.icon` PNG header: template images should be greyscale with alpha (color type 4).
fn check_menu_icon_header(
    folder: &Path,
    manifest: &Manifest,
    pos_map: &ManifestPositions,
    findings: &mut Vec<Finding>,
) {
    const PNG_SIG: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    const PNG_COLOR_GREYSCALE_ALPHA: u8 = 4;

    let Some(rel) = manifest.menu_bar.as_ref().and_then(|m| m.icon.as_deref()) else {
        return;
    };
    let Ok(mut file) = std::fs::File::open(folder.join(rel.replace('\\', "/"))) else {
        return;
    };
    let mut header = [0u8; 26];
    if file.read_exact(&mut header).is_err() {
        return;
    }
    if header[..8] != PNG_SIG || &header[12..16] != b"IHDR" {
        return;
    }
    if header[25] != PNG_COLOR_GREYSCALE_ALPHA {
        let pos = pos_map.top_or_start("menuBar");
        findings.push(Finding::warning(
            "manifest/menu-icon",
            MANIFEST_FILE,
            pos.line,
            pos.col,
            "menuBar.icon PNG is not greyscale with alpha (template icons should be black and clear only)",
        ));
    }
}
