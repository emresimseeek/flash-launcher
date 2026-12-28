//! Plugin review dialog builder and diffing against prior approval records.

use std::collections::HashSet;
use std::fs;
use std::path::Path;

use flash_plugin_check::{
    CheckOutcome, FolderKind, ScriptFolderReport, Tier, check_for_os, script_display_name,
};
use flash_plugin_protocol::manifest::{
    DataPermission, Manifest, Runtime, Setting, SettingKind, SystemPermission,
};
use flash_plugin_protocol::message::Os;

use crate::abi::{
    REVIEW_FLAG_ADDED, REVIEW_FLAG_CHANGED, REVIEW_FLAG_REMOVED, REVIEW_FLAG_WARNING, ReviewPart,
};
use crate::error::Error;
use crate::lists_plugin::PluginReviewItem;

use super::approval::{APPROVAL_FORMAT, ApprovalRecord, ApprovedScript, GitSource};
use super::hash::FolderHasher;
use super::permission_text::{data_permission_summary, system_permission_summary};

/// Detected folder kind for unified review and approve.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetectedFolderKind {
    /// Local plugin (`runtime`/`main` or `exec`).
    Local,
    /// WebAssembly box package (`plugin.json` without `runtime`/`main`/`exec`, plus `plugin.wasm`).
    Box,
    /// Script commands folder (no `plugin.json`).
    Scripts,
}

impl DetectedFolderKind {
    /// Stored `"kind"` string in `approved.json`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Box => "box",
            Self::Scripts => "scripts",
        }
    }
}

/// Which dialog words to use for title and confirm button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReviewMode {
    /// First-time installation.
    Install,
    /// Re-approving a changed installed plugin.
    ApproveChanges,
    /// Updating an installed git plugin.
    Update,
}

/// Complete outcome of reviewing a plugin or script folder.
#[derive(Debug, Clone)]
pub struct ReviewOutcome {
    /// Detected kind.
    pub kind: DetectedFolderKind,
    /// Plugin id (`author/name`) or script folder id (`scripts/<slug>`).
    pub id: String,
    /// Full `blake3:<64 hex>` hash computed now.
    pub hash: String,
    /// Structured parts in display order.
    pub parts: Vec<PluginReviewItem>,
    /// Approval record ready to be written if the user approves this exact hash.
    pub approval_record: ApprovalRecord,
}

/// Detects whether `folder` is a local plugin, a box package, or a script folder.
pub fn detect_folder_kind(folder: &Path) -> Result<DetectedFolderKind, Error> {
    if !folder.is_dir() {
        return Err(Error::NotFound {
            what: "plugin folder",
        });
    }
    let manifest_path = folder.join("plugin.json");
    if !manifest_path.exists() {
        return Ok(DetectedFolderKind::Scripts);
    }
    let bytes = fs::read(&manifest_path).map_err(|source| Error::Io {
        context: "reading plugin.json",
        source,
    })?;
    if let Ok(manifest) = serde_json::from_slice::<Manifest>(&bytes)
        && manifest.runtime.is_none()
        && manifest.main.is_none()
        && manifest.exec.is_none()
        && folder.join("plugin.wasm").exists()
    {
        return Ok(DetectedFolderKind::Box);
    }
    Ok(DetectedFolderKind::Local)
}

/// Reviews `folder` for `os`, optionally diffing against `prior`, without mutating config or state.
pub fn review_folder(
    folder: &Path,
    os: Os,
    prior: Option<&ApprovalRecord>,
    git_source: Option<&GitSource>,
    mode: ReviewMode,
) -> Result<ReviewOutcome, Error> {
    let kind = detect_folder_kind(folder)?;
    let tier = match kind {
        DetectedFolderKind::Box => Tier::Box,
        DetectedFolderKind::Local | DetectedFolderKind::Scripts => Tier::Install,
    };
    let outcome = check_for_os(folder, tier, Some(os)).map_err(|err| {
        if err.kind() == std::io::ErrorKind::NotFound {
            Error::NotFound {
                what: "plugin folder",
            }
        } else {
            Error::Io {
                context: "checking plugin folder",
                source: err,
            }
        }
    })?;
    if outcome.kind == FolderKind::Empty {
        return Err(Error::NotFound {
            what: "plugin or script folder",
        });
    }
    if let Some(first_err) = outcome.first_error_message() {
        return Err(Error::PluginRefused {
            reason: first_err.to_owned(),
        });
    }
    let hash = FolderHasher::default()
        .pin(folder)
        .map_err(|e| Error::PluginRefused {
            reason: e.words().to_owned(),
        })?;
    let (file_count, total_bytes) = folder_size_summary(&outcome);
    let raw_manifest = if kind == DetectedFolderKind::Scripts {
        String::new()
    } else {
        fs::read_to_string(folder.join("plugin.json")).unwrap_or_default()
    };
    let approved_scripts = outcome.scripts.as_ref().map_or_default(scripts_to_approved);

    let parts = build_review_parts(
        folder,
        kind,
        &outcome,
        &hash,
        file_count,
        total_bytes,
        os,
        prior,
        git_source,
        mode,
    );
    let approval_record = ApprovalRecord {
        format: APPROVAL_FORMAT,
        hash: hash.clone(),
        kind: kind.as_str().to_owned(),
        manifest: raw_manifest,
        scripts: approved_scripts,
        source: git_source.cloned(),
    };
    Ok(ReviewOutcome {
        kind,
        id: outcome.id,
        hash,
        parts,
        approval_record,
    })
}

fn folder_size_summary(outcome: &CheckOutcome) -> (usize, u64) {
    match &outcome.listing {
        Some(list) => {
            let bytes = list.iter().map(|e| e.size).sum();
            (list.len(), bytes)
        }
        None => (0, 0),
    }
}

fn format_size(files: usize, bytes: u64) -> String {
    let file_word = if files == 1 { "file" } else { "files" };
    let size_text = if bytes >= 1024 * 1024 {
        format!("{} MB", (bytes + 512 * 1024) / (1024 * 1024))
    } else if bytes >= 1024 {
        format!("{} KB", (bytes + 512) / 1024)
    } else {
        format!("{bytes} B")
    };
    format!("{files} {file_word}, {size_text}")
}

fn clean_text(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).collect()
}

fn scripts_to_approved(report: &ScriptFolderReport) -> Vec<ApprovedScript> {
    report
        .commands
        .iter()
        .map(|cmd| ApprovedScript {
            file: cmd.file.clone(),
            title: cmd.header.title.clone(),
            keyword: cmd.header.keyword.clone().unwrap_or_default(),
            argument: cmd.header.argument.clone().unwrap_or_default(),
        })
        .collect()
}

#[expect(
    clippy::too_many_arguments,
    reason = "internal builder gathering all review fields into ordered parts"
)]
fn build_review_parts(
    folder: &Path,
    kind: DetectedFolderKind,
    outcome: &CheckOutcome,
    hash: &str,
    file_count: usize,
    total_bytes: u64,
    os: Os,
    prior: Option<&ApprovalRecord>,
    git_source: Option<&GitSource>,
    mode: ReviewMode,
) -> Vec<PluginReviewItem> {
    let mut parts = Vec::new();
    let display_name = match &outcome.manifest {
        Some(m) => clean_text(&m.name),
        None => clean_text(&script_display_name(folder)),
    };
    let (title, confirm) = match mode {
        ReviewMode::Install => (
            format!("Install \u{201c}{display_name}\u{201d}?"),
            "Install",
        ),
        ReviewMode::ApproveChanges => (
            format!("Approve changes to \u{201c}{display_name}\u{201d}?"),
            "Approve Changes",
        ),
        ReviewMode::Update => (format!("Update \u{201c}{display_name}\u{201d}?"), "Update"),
    };
    push_part(&mut parts, ReviewPart::Title, 0, "", title);
    push_part(&mut parts, ReviewPart::Id, 0, "Identifier", &outcome.id);

    let prior_manifest = prior
        .filter(|p| !p.manifest.is_empty())
        .and_then(|p| serde_json::from_str::<Manifest>(&p.manifest).ok());

    if let Some(manifest) = &outcome.manifest {
        push_manifest_header_parts(&mut parts, manifest, prior_manifest.as_ref());
    }

    let kind_text = kind_label(kind, outcome.manifest.as_ref());
    let kind_changed = prior.is_some_and(|p| p.kind != kind.as_str());
    let kind_flags = if kind_changed { REVIEW_FLAG_CHANGED } else { 0 };
    push_part(
        &mut parts,
        ReviewPart::Kind,
        kind_flags,
        "Kind",
        if kind_changed {
            format!("{kind_text} (changed)")
        } else {
            kind_text.to_owned()
        },
    );

    let source_text = match git_source {
        Some(src) => {
            let short = src.commit.get(..7).unwrap_or(&src.commit);
            format!("{} at {short}", src.url)
        }
        None => folder.to_string_lossy().into_owned(),
    };
    push_part(&mut parts, ReviewPart::Source, 0, "From", source_text);
    push_part(
        &mut parts,
        ReviewPart::Size,
        0,
        "Contents",
        format_size(file_count, total_bytes),
    );
    push_part(
        &mut parts,
        ReviewPart::RunsAs,
        0,
        "What it can do",
        runs_as_summary(kind, outcome.manifest.as_ref(), os),
    );

    if let Some(manifest) = &outcome.manifest {
        push_manifest_rights_parts(&mut parts, kind, manifest, prior_manifest.as_ref());
    }
    if let Some(report) = &outcome.scripts {
        let current_scripts = scripts_to_approved(report);
        let prior_scripts = prior.map(|p| p.scripts.as_slice());
        push_script_parts(&mut parts, &current_scripts, prior_scripts);
        for broken in &report.broken {
            push_part(
                &mut parts,
                ReviewPart::Note,
                REVIEW_FLAG_WARNING,
                "Note",
                format!("Skipped {}: {}", broken.file, broken.reason),
            );
        }
    }

    for finding in &outcome.findings {
        if finding.severity == flash_plugin_check::Severity::Warning {
            push_part(
                &mut parts,
                ReviewPart::Note,
                REVIEW_FLAG_WARNING,
                "Note",
                &finding.message,
            );
        }
    }
    if mode != ReviewMode::Install && prior.is_none() {
        push_part(
            &mut parts,
            ReviewPart::Note,
            0,
            "Note",
            "No earlier approval on record",
        );
    }

    push_part(&mut parts, ReviewPart::Hash, 0, "Fingerprint", hash);
    push_part(&mut parts, ReviewPart::Confirm, 0, "", confirm);
    parts
}

fn push_manifest_header_parts(
    parts: &mut Vec<PluginReviewItem>,
    manifest: &Manifest,
    prior: Option<&Manifest>,
) {
    push_part(
        parts,
        ReviewPart::Version,
        0,
        "Version",
        clean_text(&manifest.version),
    );
    if !manifest.author.is_empty() {
        push_part(
            parts,
            ReviewPart::Author,
            0,
            "Author",
            clean_text(&manifest.author),
        );
    }
    if !manifest.description.is_empty() {
        push_part(
            parts,
            ReviewPart::Description,
            0,
            "Description",
            clean_text(&manifest.description),
        );
    }
    if let Some(kw) = &manifest.keyword {
        let changed = prior.is_some_and(|p| p.keyword.as_deref() != Some(kw.as_str()));
        let text = if changed {
            format!("{} (changed)", clean_text(kw))
        } else {
            clean_text(kw)
        };
        push_part(
            parts,
            ReviewPart::Keyword,
            if changed { REVIEW_FLAG_CHANGED } else { 0 },
            "Keyword",
            text,
        );
    }
}

fn runs_as_summary(kind: DetectedFolderKind, manifest: Option<&Manifest>, os: Os) -> String {
    let has_input = manifest
        .and_then(|m| m.permissions.as_ref())
        .is_some_and(|p| !p.input.is_empty());
    let mut runs_as = runs_as_text(kind, os).to_owned();
    if kind == DetectedFolderKind::Local && has_input {
        runs_as.push_str(" Flash enforces the input permission.");
    }
    runs_as
}

fn push_menu_and_input_parts(
    parts: &mut Vec<PluginReviewItem>,
    manifest: &Manifest,
    prior: Option<&Manifest>,
) {
    let cur_menu = manifest.menu_bar.is_some();
    let prev_menu = prior.is_some_and(|m| m.menu_bar.is_some());
    if cur_menu {
        let added = prior.is_some() && !prev_menu;
        push_part(
            parts,
            ReviewPart::MenuBar,
            if added { REVIEW_FLAG_ADDED } else { 0 },
            "Menu bar",
            if added {
                "Can show an item in the menu bar, off until you turn it on (added)"
            } else {
                "Can show an item in the menu bar, off until you turn it on"
            },
        );
    } else if prev_menu {
        push_part(
            parts,
            ReviewPart::MenuBar,
            REVIEW_FLAG_REMOVED,
            "Menu bar",
            "Menu-bar item (removed)",
        );
    }

    let cur_input = manifest
        .permissions
        .as_ref()
        .is_some_and(|p| !p.input.is_empty());
    let prev_input = prior
        .and_then(|m| m.permissions.as_ref())
        .is_some_and(|p| !p.input.is_empty());
    if cur_input {
        let added = prior.is_some() && !prev_input;
        push_part(
            parts,
            ReviewPart::Input,
            if added { REVIEW_FLAG_ADDED } else { 0 },
            "Reads",
            if added {
                "The text you select, or your newest copied text, when you open it (added)"
            } else {
                "The text you select, or your newest copied text, when you open it"
            },
        );
    } else if prev_input {
        push_part(
            parts,
            ReviewPart::Input,
            REVIEW_FLAG_REMOVED,
            "Reads",
            "Selected text and clipboard input (removed)",
        );
    }

    if let Some(sign_in) = super::oauth::review_sign_in_part(manifest, prior) {
        parts.push(sign_in);
    }

    let cur_measure = manifest.permissions.as_ref().is_some_and(|p| p.measure);
    let prev_measure = prior
        .and_then(|m| m.permissions.as_ref())
        .is_some_and(|p| p.measure);
    if cur_measure {
        let added = prior.is_some() && !prev_measure;
        push_part(
            parts,
            ReviewPart::Measure,
            if added { REVIEW_FLAG_ADDED } else { 0 },
            "Measures",
            if added {
                "Your internet speed, using data on your plan (added)"
            } else {
                "Your internet speed, using data on your plan"
            },
        );
    } else if prev_measure {
        push_part(
            parts,
            ReviewPart::Measure,
            REVIEW_FLAG_REMOVED,
            "Measures",
            "Your internet speed, using data on your plan (removed)",
        );
    }
}

fn push_manifest_rights_parts(
    parts: &mut Vec<PluginReviewItem>,
    kind: DetectedFolderKind,
    manifest: &Manifest,
    prior: Option<&Manifest>,
) {
    let cur_net: Vec<&str> = manifest
        .permissions
        .as_ref()
        .map_or_else(Vec::new, |p| p.network.iter().map(String::as_str).collect());
    let prev_net: Option<Vec<&str>> = prior.map(|m| {
        m.permissions
            .as_ref()
            .map_or_else(Vec::new, |p| p.network.iter().map(String::as_str).collect())
    });
    push_diffed_list(
        parts,
        ReviewPart::Network,
        "Network",
        &cur_net,
        prev_net.as_deref(),
    );

    push_local_network_parts(parts, manifest, prior);
    push_system_permission_parts(parts, kind, manifest, prior);
    push_data_permission_parts(parts, manifest, prior);

    if kind == DetectedFolderKind::Local {
        let cur_files: Vec<&str> = manifest
            .permissions
            .as_ref()
            .map_or_else(Vec::new, |p| p.files.iter().map(String::as_str).collect());
        let prev_files: Option<Vec<&str>> = prior.map(|m| {
            m.permissions
                .as_ref()
                .map_or_else(Vec::new, |p| p.files.iter().map(String::as_str).collect())
        });
        push_diffed_list(
            parts,
            ReviewPart::Folder,
            "Folders",
            &cur_files,
            prev_files.as_deref(),
        );
    }

    push_menu_and_input_parts(parts, manifest, prior);

    push_diffed_settings(
        parts,
        &manifest.settings,
        prior.map(|m| m.settings.as_slice()),
    );

    let plat_text = platforms_label(manifest.platforms.as_deref());
    let plat_changed = prior.is_some_and(|p| p.platforms != manifest.platforms);
    push_part(
        parts,
        ReviewPart::Platforms,
        if plat_changed { REVIEW_FLAG_CHANGED } else { 0 },
        "Made for",
        if plat_changed {
            format!("{plat_text} (changed)")
        } else {
            plat_text.to_owned()
        },
    );
}

fn push_local_network_parts(
    parts: &mut Vec<PluginReviewItem>,
    manifest: &Manifest,
    prior: Option<&Manifest>,
) {
    let cur_lb: Vec<&str> = manifest
        .permissions
        .as_ref()
        .and_then(|p| p.local_network.as_ref())
        .map_or_else(Vec::new, |ln| {
            ln.loopback.iter().map(String::as_str).collect()
        });
    let prev_lb: Option<Vec<&str>> = prior.map(|m| {
        m.permissions
            .as_ref()
            .and_then(|p| p.local_network.as_ref())
            .map_or_else(Vec::new, |ln| {
                ln.loopback.iter().map(String::as_str).collect()
            })
    });
    push_diffed_list_with_flags(
        parts,
        ReviewPart::Network,
        REVIEW_FLAG_WARNING,
        "Local network (this device)",
        &cur_lb,
        prev_lb.as_deref(),
    );

    let cur_lan: Vec<&str> = manifest
        .permissions
        .as_ref()
        .and_then(|p| p.local_network.as_ref())
        .map_or_else(Vec::new, |ln| ln.lan.iter().map(String::as_str).collect());
    let prev_lan: Option<Vec<&str>> = prior.map(|m| {
        m.permissions
            .as_ref()
            .and_then(|p| p.local_network.as_ref())
            .map_or_else(Vec::new, |ln| ln.lan.iter().map(String::as_str).collect())
    });
    push_diffed_list_with_flags(
        parts,
        ReviewPart::Network,
        REVIEW_FLAG_WARNING,
        "Local network (LAN)",
        &cur_lan,
        prev_lan.as_deref(),
    );
}

fn push_system_permission_parts(
    parts: &mut Vec<PluginReviewItem>,
    kind: DetectedFolderKind,
    manifest: &Manifest,
    prior: Option<&Manifest>,
) {
    let cur: Vec<SystemPermission> = manifest
        .permissions
        .as_ref()
        .map_or_else(Vec::new, |p| p.system.clone());
    let prev: Option<Vec<SystemPermission>> = prior.map(|m| {
        m.permissions
            .as_ref()
            .map_or_else(Vec::new, |p| p.system.clone())
    });
    let prev_set: Option<HashSet<SystemPermission>> =
        prev.as_ref().map(|v| v.iter().copied().collect());
    for perm in &cur {
        let added = prev_set.as_ref().is_some_and(|set| !set.contains(perm));
        let desc = system_permission_summary(*perm, kind);
        let text = if added {
            format!("{desc} (added)")
        } else {
            desc.to_owned()
        };
        let base = if perm.is_warning() {
            REVIEW_FLAG_WARNING
        } else {
            0
        };
        push_part(
            parts,
            ReviewPart::Note,
            base | if added { REVIEW_FLAG_ADDED } else { 0 },
            "System",
            text,
        );
    }
    if let Some(prev_list) = prev {
        let cur_set: HashSet<SystemPermission> = cur.iter().copied().collect();
        for perm in prev_list {
            if !cur_set.contains(&perm) {
                push_part(
                    parts,
                    ReviewPart::Note,
                    REVIEW_FLAG_REMOVED,
                    "System",
                    format!("{} (removed)", system_permission_summary(perm, kind)),
                );
            }
        }
    }
}

fn push_data_permission_parts(
    parts: &mut Vec<PluginReviewItem>,
    manifest: &Manifest,
    prior: Option<&Manifest>,
) {
    let cur: Vec<DataPermission> = manifest
        .permissions
        .as_ref()
        .map_or_else(Vec::new, |p| p.data.clone());
    let prev: Option<Vec<DataPermission>> = prior.map(|m| {
        m.permissions
            .as_ref()
            .map_or_else(Vec::new, |p| p.data.clone())
    });
    let prev_set: Option<HashSet<DataPermission>> =
        prev.as_ref().map(|v| v.iter().copied().collect());
    for perm in &cur {
        let added = prev_set.as_ref().is_some_and(|set| !set.contains(perm));
        let desc = data_permission_summary(*perm);
        let text = if added {
            format!("{desc} (added)")
        } else {
            desc.to_owned()
        };
        let base = if perm.is_warning() {
            REVIEW_FLAG_WARNING
        } else {
            0
        };
        push_part(
            parts,
            ReviewPart::Note,
            base | if added { REVIEW_FLAG_ADDED } else { 0 },
            "Data",
            text,
        );
    }
    if let Some(prev_list) = prev {
        let cur_set: HashSet<DataPermission> = cur.iter().copied().collect();
        for perm in prev_list {
            if !cur_set.contains(&perm) {
                push_part(
                    parts,
                    ReviewPart::Note,
                    REVIEW_FLAG_REMOVED,
                    "Data",
                    format!("{} (removed)", data_permission_summary(perm)),
                );
            }
        }
    }
}

fn push_diffed_list(
    parts: &mut Vec<PluginReviewItem>,
    part: ReviewPart,
    label: &str,
    current: &[&str],
    prior: Option<&[&str]>,
) {
    push_diffed_list_with_flags(parts, part, 0, label, current, prior);
}

fn push_diffed_list_with_flags(
    parts: &mut Vec<PluginReviewItem>,
    part: ReviewPart,
    base_flags: u32,
    label: &str,
    current: &[&str],
    prior: Option<&[&str]>,
) {
    let prior_set: Option<HashSet<&str>> = prior.map(|p| p.iter().copied().collect());
    for item in current {
        let added = prior_set.as_ref().is_some_and(|set| !set.contains(item));
        let text = if added {
            format!("{} (added)", clean_text(item))
        } else {
            clean_text(item)
        };
        push_part(
            parts,
            part,
            base_flags | if added { REVIEW_FLAG_ADDED } else { 0 },
            label,
            text,
        );
    }
    if let Some(prev) = prior {
        let cur_set: HashSet<&str> = current.iter().copied().collect();
        for item in prev {
            if !cur_set.contains(item) {
                push_part(
                    parts,
                    part,
                    REVIEW_FLAG_REMOVED,
                    label,
                    format!("{} (removed)", clean_text(item)),
                );
            }
        }
    }
}

fn format_setting_summary(s: &Setting) -> String {
    let mut tags = Vec::new();
    if s.kind == SettingKind::Secret {
        tags.push("secret");
    }
    if s.required {
        tags.push("required");
    }
    let title = clean_text(&s.title);
    if tags.is_empty() {
        title
    } else {
        format!("{title} ({})", tags.join(", "))
    }
}

fn push_diffed_settings(
    parts: &mut Vec<PluginReviewItem>,
    current: &[Setting],
    prior: Option<&[Setting]>,
) {
    for s in current {
        let summary = format_setting_summary(s);
        let (flags, suffix) = match prior {
            None => (0, ""),
            Some(prev) => match prev.iter().find(|p| p.key == s.key) {
                None => (REVIEW_FLAG_ADDED, " (added)"),
                Some(p) if p.kind != s.kind || p.required != s.required => {
                    (REVIEW_FLAG_CHANGED, " (changed)")
                }
                Some(_) => (0, ""),
            },
        };
        push_part(
            parts,
            ReviewPart::Setting,
            flags,
            "Asks for",
            format!("{summary}{suffix}"),
        );
    }
    if let Some(prev) = prior {
        for p in prev {
            if !current.iter().any(|s| s.key == p.key) {
                push_part(
                    parts,
                    ReviewPart::Setting,
                    REVIEW_FLAG_REMOVED,
                    "Asks for",
                    format!("{} (removed)", format_setting_summary(p)),
                );
            }
        }
    }
}

fn format_script_summary(s: &ApprovedScript) -> String {
    let mut text = format!("{} ({})", clean_text(&s.title), clean_text(&s.file));
    if !s.keyword.is_empty() {
        text.push_str(", ");
        text.push_str(&clean_text(&s.keyword));
    }
    if !s.argument.is_empty() {
        text.push_str(", takes an argument");
    }
    text
}

fn push_script_parts(
    parts: &mut Vec<PluginReviewItem>,
    current: &[ApprovedScript],
    prior: Option<&[ApprovedScript]>,
) {
    for s in current {
        let summary = format_script_summary(s);
        let (flags, suffix) = match prior {
            None => (0, ""),
            Some(prev) => match prev.iter().find(|p| p.file == s.file) {
                None => (REVIEW_FLAG_ADDED, " (added)"),
                Some(p) if p.keyword != s.keyword || p.argument != s.argument => {
                    (REVIEW_FLAG_CHANGED, " (changed)")
                }
                Some(_) => (0, ""),
            },
        };
        push_part(
            parts,
            ReviewPart::Script,
            flags,
            "Commands",
            format!("{summary}{suffix}"),
        );
    }
    if let Some(prev) = prior {
        for p in prev {
            if !current.iter().any(|s| s.file == p.file) {
                push_part(
                    parts,
                    ReviewPart::Script,
                    REVIEW_FLAG_REMOVED,
                    "Commands",
                    format!("{} (removed)", format_script_summary(p)),
                );
            }
        }
    }
}

fn kind_label(kind: DetectedFolderKind, manifest: Option<&Manifest>) -> &'static str {
    match kind {
        DetectedFolderKind::Scripts => "Script commands",
        DetectedFolderKind::Box => "Sandboxed plugin",
        DetectedFolderKind::Local => match manifest.and_then(|m| m.runtime) {
            Some(Runtime::Node) => "Local plugin (Node.js)",
            None => "Local plugin (program)",
        },
    }
}

fn runs_as_text(kind: DetectedFolderKind, os: Os) -> &'static str {
    match (kind, os) {
        (DetectedFolderKind::Local, Os::Macos) if cfg!(target_os = "linux") => {
            "Runs as a program on this computer with your user's rights. Flash cannot limit what it reads, writes or sends. The lists below are what its author declares; Flash does not enforce them."
        }
        (DetectedFolderKind::Local, Os::Macos) => {
            "Runs as a program on this Mac with your user's rights. Flash cannot limit what it reads, writes or sends. The lists below are what its author declares; Flash does not enforce them."
        }
        (DetectedFolderKind::Local, Os::Windows) => {
            "Runs as a program on this PC with your user's rights. Flash cannot limit what it reads, writes or sends. The lists below are what its author declares; Flash does not enforce them."
        }
        (DetectedFolderKind::Scripts, Os::Macos) if cfg!(target_os = "linux") => {
            "Each script runs as a program on this computer with your user's rights."
        }
        (DetectedFolderKind::Scripts, Os::Macos) => {
            "Each script runs as a program on this Mac with your user's rights."
        }
        (DetectedFolderKind::Scripts, Os::Windows) => {
            "Each script runs as a program on this PC with your user's rights."
        }
        (DetectedFolderKind::Box, _) => {
            "Runs in Flash's sandbox. It can reach only the hosts below, its own folder and its own settings."
        }
    }
}

fn platforms_label(platforms: Option<&[String]>) -> &'static str {
    let Some(list) = platforms else {
        return "All platforms";
    };
    let has_mac = list.iter().any(|p| p == "macos");
    let has_win = list.iter().any(|p| p == "windows");
    let has_linux = list.iter().any(|p| p == "linux");
    match (has_mac, has_win, has_linux) {
        (true, true, true) => "macOS, Windows, and Linux",
        (true, true, false) => "macOS and Windows",
        (true, false, true) => "macOS and Linux",
        (false, true, true) => "Windows and Linux",
        (true, false, false) => "macOS only",
        (false, true, false) => "Windows only",
        (false, false, true) => "Linux only",
        (false, false, false) => "None",
    }
}

fn push_part(
    parts: &mut Vec<PluginReviewItem>,
    part: ReviewPart,
    flags: u32,
    label: &str,
    text: impl Into<String>,
) {
    parts.push(PluginReviewItem {
        part,
        flags,
        label: label.to_owned(),
        text: text.into(),
    });
}
