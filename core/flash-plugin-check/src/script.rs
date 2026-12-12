//! Script command header parsing, folder checking, runnability checks, and folder slug identity.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::Path;

use crate::rules::Finding;
use crate::script_args::{
    DEFAULT_INLINE_REFRESH_SECS, ScriptArgument, extract_comment_directive, is_compat_ignored_key,
    parse_argument_spec, parse_refresh_time,
};

/// Maximum leading bytes scanned for `@flash.<key>` header lines.
pub const SCRIPT_HEADER_BYTES: usize = 8 * 1024;

/// Maximum script commands accepted in one script folder.
pub const MAX_SCRIPTS: usize = 64;

/// Maximum byte length of a script command's title.
pub const SCRIPT_TITLE_BYTES: usize = 64;

/// Maximum byte length of a script command's description.
pub const SCRIPT_DESCRIPTION_BYTES: usize = 256;

/// Maximum byte length of a script command's argument placeholder.
pub const SCRIPT_ARGUMENT_BYTES: usize = 64;

/// Maximum byte length of a script command's file name.
pub const SCRIPT_NAME_BYTES: usize = 128;

/// Maximum byte length of a script folder's slug.
pub const SCRIPT_SLUG_BYTES: usize = 32;

/// Maximum byte length of a script folder's display name.
pub const SCRIPT_DISPLAY_NAME_BYTES: usize = 64;

/// One header key entry for documentation generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScriptKeyDef {
    /// Case-sensitive header key name after `@flash.`.
    pub key: &'static str,
    /// Whether the key is required.
    pub required: bool,
    /// Value rule description.
    pub value: &'static str,
}

/// The script header key table, shared with the docs generator.
pub const SCRIPT_KEYS: &[ScriptKeyDef] = &[
    ScriptKeyDef {
        key: "schemaVersion",
        required: true,
        value: "`1`",
    },
    ScriptKeyDef {
        key: "title",
        required: true,
        value: "1-64 bytes, no control characters",
    },
    ScriptKeyDef {
        key: "mode",
        required: true,
        value: "`compact`, `silent`, `fullOutput`, or `inline`",
    },
    ScriptKeyDef {
        key: "keyword",
        required: false,
        value: "1-16 letters, digits or `-`",
    },
    ScriptKeyDef {
        key: "description",
        required: false,
        value: "at most 256 bytes, no control characters",
    },
    ScriptKeyDef {
        key: "argument",
        required: false,
        value: "1-64 bytes placeholder or JSON object; alias for `argument1`",
    },
    ScriptKeyDef {
        key: "argument1",
        required: false,
        value: "first positional argument placeholder or JSON object (`$1`)",
    },
    ScriptKeyDef {
        key: "argument2",
        required: false,
        value: "second positional argument placeholder or JSON object (`$2`)",
    },
    ScriptKeyDef {
        key: "argument3",
        required: false,
        value: "third positional argument placeholder or JSON object (`$3`)",
    },
    ScriptKeyDef {
        key: "refreshTime",
        required: false,
        value: "inline refresh interval (`10s`..`7d`, e.g. `1m`, `5m`, `1h`)",
    },
    ScriptKeyDef {
        key: "packageName",
        required: false,
        value: "optional package group name (at most 64 bytes)",
    },
];

/// How a script command displays its output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScriptMode {
    /// Keep the panel open and show the last stdout line in the status line.
    Compact,
    /// Hide the panel and discard stdout.
    Silent,
    /// Keep the panel open and display the last 256 KiB of stdout on a detail page.
    FullOutput,
    /// Display the cached last stdout line inline on the command row and refresh periodically.
    Inline,
}

/// A parsed, valid script command header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptHeader {
    /// Display title.
    pub title: String,
    /// Output mode.
    pub mode: ScriptMode,
    /// Optional keyword.
    pub keyword: Option<String>,
    /// Optional description.
    pub description: Option<String>,
    /// First argument placeholder (kept for backwards compatibility; mirrors `arguments[0]`).
    pub argument: Option<String>,
    /// Declared positional arguments (`$1`, `$2`, `$3`).
    pub arguments: Vec<ScriptArgument>,
    /// Refresh interval in seconds for `inline` mode (`None` for other modes).
    pub refresh_time_secs: Option<u64>,
    /// Optional package / category group name.
    pub package_name: Option<String>,
}

/// One valid, runnable script command in a folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptCommand {
    /// File name directly inside the folder.
    pub file: String,
    /// Parsed header.
    pub header: ScriptHeader,
}

/// One broken script command in a folder, for `detail` reporting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrokenScript {
    /// File name directly inside the folder.
    pub file: String,
    /// First error message for this file.
    pub reason: String,
}

/// Result of inspecting a script folder.
#[derive(Debug, Clone, Default)]
pub struct ScriptFolderReport {
    /// Valid commands runnable on this OS, sorted by file name.
    pub commands: Vec<ScriptCommand>,
    /// Broken script commands (header, name, duplicate keyword, not executable, too many).
    pub broken: Vec<BrokenScript>,
    /// Count of valid script commands for another OS.
    pub other_os_count: usize,
    /// Total files that carried `@flash.schemaVersion` (valid, broken, or other OS).
    pub candidate_count: usize,
    /// All findings across the folder.
    pub findings: Vec<Finding>,
}

/// Whether `name` satisfies `[A-Za-z0-9._-]{1,128}` and does not start with `.`.
#[must_use]
pub fn is_valid_script_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= SCRIPT_NAME_BYTES
        && bytes[0] != b'.'
        && bytes
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// Computes `scripts/<slug>` from a folder path.
#[must_use]
pub fn script_folder_id(folder: &Path) -> String {
    let name = folder.file_name().and_then(|n| n.to_str()).unwrap_or("");
    format!("scripts/{}", script_folder_slug(name))
}

/// Computes the slug portion of a script folder id from its directory name.
#[must_use]
pub fn script_folder_slug(folder_name: &str) -> String {
    let mut slug = String::new();
    let mut prev_dash = false;
    for ch in folder_name.chars() {
        let lower = ch.to_ascii_lowercase();
        if lower.is_ascii_lowercase() || lower.is_ascii_digit() {
            slug.push(lower);
            prev_dash = false;
        } else if !prev_dash && !slug.is_empty() {
            slug.push('-');
            prev_dash = true;
        }
    }
    let trimmed = slug.trim_matches('-');
    let cut = if trimmed.len() > SCRIPT_SLUG_BYTES {
        trimmed[..SCRIPT_SLUG_BYTES].trim_end_matches('-')
    } else {
        trimmed
    };
    if cut.is_empty() {
        "scripts".to_owned()
    } else {
        cut.to_owned()
    }
}

/// Display name for a script folder: its last path component, cut to 64 bytes on a char boundary.
#[must_use]
pub fn script_display_name(folder: &Path) -> String {
    let raw = folder
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("scripts");
    cut_utf8(raw, SCRIPT_DISPLAY_NAME_BYTES).to_owned()
}

fn cut_utf8(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// Outcome of parsing a script file's `@flash.*` header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedHeader {
    /// Validated header, when no error finding was produced.
    pub header: Option<ScriptHeader>,
    /// All header findings (errors and warnings).
    pub findings: Vec<Finding>,
}

/// Reads the first [`SCRIPT_HEADER_BYTES`] of `path` and parses its `@flash.*` header.
///
/// Returns `Ok(None)` when the file has no `@flash.schemaVersion` line (not a script command).
pub fn read_script_header(
    path: &Path,
    rel_name: &str,
    include_warnings: bool,
) -> Result<Option<ParsedHeader>, std::io::Error> {
    let mut file = fs::File::open(path)?;
    let mut buf = Vec::new();
    let cap = u64::try_from(SCRIPT_HEADER_BYTES).unwrap_or(u64::MAX);
    file.by_ref().take(cap).read_to_end(&mut buf)?;
    let text = String::from_utf8_lossy(&buf);
    Ok(parse_script_header(&text, rel_name, include_warnings))
}

/// Parses `@flash.<key> <value>` lines (or community `@<ns>.<key> <value>` headers when no
/// `@flash.schemaVersion` is present) from header text (at most [`SCRIPT_HEADER_BYTES`]).
///
/// Returns `None` when no `schemaVersion` directive is present.
#[must_use]
pub fn parse_script_header(
    text: &str,
    rel_name: &str,
    include_warnings: bool,
) -> Option<ParsedHeader> {
    let slice = cut_utf8(text, SCRIPT_HEADER_BYTES);
    let mut directives: Vec<(usize, &str, &str, &str)> = Vec::new();
    let mut flash_schema = false;
    let mut compat_ns: Option<&str> = None;

    for (idx, raw_line) in slice.lines().enumerate() {
        let line = raw_line.trim_end_matches('\r');
        let Some((ns, key, value)) = extract_comment_directive(line) else {
            continue;
        };
        if key == "schemaVersion" {
            if ns == "flash" {
                flash_schema = true;
            } else if compat_ns.is_none() {
                compat_ns = Some(ns);
            }
        }
        directives.push((idx + 1, ns, key, value));
    }

    let active_ns = if flash_schema { "flash" } else { compat_ns? };
    let is_compat = active_ns != "flash";

    let mut seen: HashMap<&str, (usize, String)> = HashMap::new();
    let mut findings = Vec::new();

    for (line_no, ns, key, value) in directives {
        if ns != active_ns {
            continue;
        }
        if !is_known_key(key) {
            if !(is_compat && is_compat_ignored_key(key)) && include_warnings {
                findings.push(Finding::warning(
                    "script/unknown-key",
                    rel_name,
                    line_no,
                    1,
                    format!("unknown header key \"@{active_ns}.{key}\""),
                ));
            }
            continue;
        }
        if seen.contains_key(key) {
            findings.push(Finding::error(
                "script/header",
                rel_name,
                line_no,
                1,
                format!("duplicate header key \"@{active_ns}.{key}\""),
            ));
            continue;
        }
        seen.insert(key, (line_no, value.to_owned()));
    }

    let header = validate_header_fields(&seen, rel_name, is_compat, &mut findings);
    Some(ParsedHeader { header, findings })
}

fn is_known_key(key: &str) -> bool {
    SCRIPT_KEYS.iter().any(|k| k.key == key)
}

fn validate_header_fields(
    seen: &HashMap<&str, (usize, String)>,
    rel_name: &str,
    is_compat: bool,
    findings: &mut Vec<Finding>,
) -> Option<ScriptHeader> {
    let errors_before = count_errors(findings);
    check_schema_version(seen, rel_name, findings);
    let title = check_title(seen, rel_name, findings);
    let mode = check_mode(seen, rel_name, findings);
    let keyword = check_keyword(seen, rel_name, findings);
    let description = check_description(seen, rel_name, findings);
    let package_name = check_package_name(seen, rel_name, findings);
    let arguments = check_arguments(seen, rel_name, is_compat, findings);
    let refresh_time_secs = check_refresh_time(seen, mode, rel_name, findings);

    if count_errors(findings) > errors_before {
        return None;
    }
    let argument = arguments.first().map(|a| a.placeholder.clone());
    Some(ScriptHeader {
        title: title?,
        mode: mode?,
        keyword,
        description,
        argument,
        arguments,
        refresh_time_secs,
        package_name,
    })
}

fn count_errors(findings: &[Finding]) -> usize {
    findings
        .iter()
        .filter(|f| f.severity == crate::rules::Severity::Error)
        .count()
}

fn check_schema_version(
    seen: &HashMap<&str, (usize, String)>,
    rel_name: &str,
    findings: &mut Vec<Finding>,
) {
    if let Some((line, val)) = seen.get("schemaVersion")
        && val != "1"
    {
        findings.push(Finding::error(
            "script/header",
            rel_name,
            *line,
            1,
            "schemaVersion must be 1",
        ));
    }
}

fn check_title(
    seen: &HashMap<&str, (usize, String)>,
    rel_name: &str,
    findings: &mut Vec<Finding>,
) -> Option<String> {
    match seen.get("title") {
        Some((line, val))
            if val.is_empty()
                || val.len() > SCRIPT_TITLE_BYTES
                || val.chars().any(char::is_control) =>
        {
            findings.push(Finding::error(
                "script/header",
                rel_name,
                *line,
                1,
                "title: 1-64 bytes without control characters",
            ));
            None
        }
        Some((_, val)) => Some(val.clone()),
        None => {
            findings.push(Finding::error(
                "script/header",
                rel_name,
                1,
                1,
                "missing required header key \"@flash.title\"",
            ));
            None
        }
    }
}

fn check_mode(
    seen: &HashMap<&str, (usize, String)>,
    rel_name: &str,
    findings: &mut Vec<Finding>,
) -> Option<ScriptMode> {
    match seen.get("mode") {
        Some((_, val)) if val == "compact" => Some(ScriptMode::Compact),
        Some((_, val)) if val == "silent" => Some(ScriptMode::Silent),
        Some((_, val)) if val == "fullOutput" => Some(ScriptMode::FullOutput),
        Some((_, val)) if val == "inline" => Some(ScriptMode::Inline),
        Some((line, _)) => {
            findings.push(Finding::error(
                "script/header",
                rel_name,
                *line,
                1,
                "mode must be \"compact\", \"silent\", \"fullOutput\", or \"inline\"",
            ));
            None
        }
        None => {
            findings.push(Finding::error(
                "script/header",
                rel_name,
                1,
                1,
                "missing required header key \"@flash.mode\"",
            ));
            None
        }
    }
}

fn check_keyword(
    seen: &HashMap<&str, (usize, String)>,
    rel_name: &str,
    findings: &mut Vec<Finding>,
) -> Option<String> {
    let (line, val) = seen.get("keyword")?;
    let count = val.chars().count();
    if !(1..=16).contains(&count) || !val.chars().all(|c| c.is_alphanumeric() || c == '-') {
        findings.push(Finding::error(
            "script/header",
            rel_name,
            *line,
            1,
            "keyword: 1-16 letters, digits or -",
        ));
        return None;
    }
    Some(val.clone())
}

fn check_description(
    seen: &HashMap<&str, (usize, String)>,
    rel_name: &str,
    findings: &mut Vec<Finding>,
) -> Option<String> {
    let (line, val) = seen.get("description")?;
    if val.len() > SCRIPT_DESCRIPTION_BYTES || val.chars().any(char::is_control) {
        findings.push(Finding::error(
            "script/header",
            rel_name,
            *line,
            1,
            "description: at most 256 bytes without control characters",
        ));
        return None;
    }
    Some(val.clone())
}

fn check_package_name(
    seen: &HashMap<&str, (usize, String)>,
    rel_name: &str,
    findings: &mut Vec<Finding>,
) -> Option<String> {
    let (line, val) = seen.get("packageName")?;
    if val.len() > SCRIPT_TITLE_BYTES || val.chars().any(char::is_control) {
        findings.push(Finding::error(
            "script/header",
            rel_name,
            *line,
            1,
            "packageName: at most 64 bytes without control characters",
        ));
        return None;
    }
    (!val.is_empty()).then(|| val.clone())
}

fn check_arguments(
    seen: &HashMap<&str, (usize, String)>,
    rel_name: &str,
    is_compat: bool,
    findings: &mut Vec<Finding>,
) -> Vec<ScriptArgument> {
    if seen.contains_key("argument") && seen.contains_key("argument1") {
        let line = seen.get("argument1").map_or(1, |(l, _)| *l);
        findings.push(Finding::error(
            "script/header",
            rel_name,
            line,
            1,
            "cannot declare both \"argument\" and \"argument1\"",
        ));
        return Vec::new();
    }
    let slots = [
        seen.get("argument").or_else(|| seen.get("argument1")),
        seen.get("argument2"),
        seen.get("argument3"),
    ];
    let has_legacy_arg = seen.contains_key("argument");
    if has_legacy_arg && !is_compat && !seen.contains_key("keyword") {
        let line = seen.get("argument").map_or(1, |(l, _)| *l);
        findings.push(Finding::error(
            "script/argument-without-keyword",
            rel_name,
            line,
            1,
            "@flash.argument requires @flash.keyword",
        ));
    }
    let mut out = Vec::new();
    let mut saw_missing = false;
    for slot in slots {
        let Some((line, val)) = slot else {
            saw_missing = true;
            continue;
        };
        if saw_missing {
            findings.push(Finding::error(
                "script/header",
                rel_name,
                *line,
                1,
                "arguments must be numbered sequentially starting at argument1",
            ));
            continue;
        }
        match parse_argument_spec(val) {
            Ok(spec) => out.push(spec),
            Err(msg) => findings.push(Finding::error("script/header", rel_name, *line, 1, msg)),
        }
    }
    out
}

fn check_refresh_time(
    seen: &HashMap<&str, (usize, String)>,
    mode: Option<ScriptMode>,
    rel_name: &str,
    findings: &mut Vec<Finding>,
) -> Option<u64> {
    if let Some((line, val)) = seen.get("refreshTime") {
        match parse_refresh_time(val) {
            Ok(secs) => Some(secs),
            Err(msg) => {
                findings.push(Finding::error("script/header", rel_name, *line, 1, msg));
                None
            }
        }
    } else if mode == Some(ScriptMode::Inline) {
        Some(DEFAULT_INLINE_REFRESH_SECS)
    } else {
        None
    }
}

/// Runnability status of a script file on the current OS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Runnability {
    /// Runnable on this OS.
    Runnable,
    /// Unix `#!` file missing its execute bit.
    NotExecutable,
    /// For another OS.
    OtherOs,
}

/// Checks whether `path` can be executed on the current OS.
#[must_use]
pub fn check_runnability(path: &Path) -> Runnability {
    #[cfg(unix)]
    {
        check_runnability_unix(path)
    }
    #[cfg(windows)]
    {
        check_runnability_windows(path)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = path;
        Runnability::OtherOs
    }
}

#[cfg(unix)]
fn check_runnability_unix(path: &Path) -> Runnability {
    use std::os::unix::fs::PermissionsExt;
    let Ok(mut file) = fs::File::open(path) else {
        return Runnability::OtherOs;
    };
    let mut magic = [0_u8; 2];
    if file.read_exact(&mut magic).is_err() || magic != *b"#!" {
        return Runnability::OtherOs;
    }
    let Ok(meta) = file.metadata() else {
        return Runnability::NotExecutable;
    };
    if meta.permissions().mode() & 0o111 != 0 {
        Runnability::Runnable
    } else {
        Runnability::NotExecutable
    }
}

#[cfg(windows)]
fn check_runnability_windows(path: &Path) -> Runnability {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    if ext.eq_ignore_ascii_case("cmd")
        || ext.eq_ignore_ascii_case("bat")
        || ext.eq_ignore_ascii_case("ps1")
    {
        Runnability::Runnable
    } else {
        Runnability::OtherOs
    }
}

/// Inspects all regular top-level files in `folder` as a script folder.
pub fn check_script_folder(
    folder: &Path,
    include_warnings: bool,
) -> Result<ScriptFolderReport, std::io::Error> {
    let mut names: Vec<String> = Vec::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let meta = fs::symlink_metadata(entry.path())?;
        if meta.file_type().is_file() {
            names.push(entry.file_name().to_string_lossy().into_owned());
        }
    }
    names.sort_unstable();

    let mut report = ScriptFolderReport::default();
    let mut used_keywords: HashSet<String> = HashSet::new();
    for name in names {
        check_script_candidate(
            folder,
            name,
            include_warnings,
            &mut used_keywords,
            &mut report,
        )?;
    }
    Ok(report)
}

fn check_script_candidate(
    folder: &Path,
    name: String,
    include_warnings: bool,
    used_keywords: &mut HashSet<String>,
    report: &mut ScriptFolderReport,
) -> Result<(), std::io::Error> {
    let path = folder.join(&name);
    let Some(parsed) = read_script_header(&path, &name, include_warnings)? else {
        return Ok(());
    };
    let header_opt = parsed.header;
    let mut file_findings = parsed.findings;
    report.candidate_count += 1;

    if !is_valid_script_name(&name) {
        file_findings.push(Finding::error(
            "script/name",
            &name,
            0,
            0,
            "file name must match [A-Za-z0-9._-]{1,128} and not start with .",
        ));
    }
    if report.candidate_count > MAX_SCRIPTS {
        file_findings.push(Finding::error(
            "script/too-many",
            &name,
            0,
            0,
            "over 64 script commands in one folder",
        ));
    }

    let has_header_or_name_error = file_findings
        .iter()
        .any(|f| f.severity == crate::rules::Severity::Error);

    let runnability = check_runnability(&path);
    match runnability {
        Runnability::Runnable => {}
        Runnability::NotExecutable => {
            file_findings.push(Finding::error(
                "script/not-executable",
                &name,
                0,
                0,
                "script starts with #! but is not executable",
            ));
        }
        Runnability::OtherOs => {
            if include_warnings {
                file_findings.push(Finding::warning(
                    "script/other-os",
                    &name,
                    0,
                    0,
                    "script cannot run on this OS",
                ));
            }
        }
    }

    if runnability != Runnability::OtherOs
        && let Some(ref header) = header_opt
        && let Some(ref kw) = header.keyword
        && !used_keywords.insert(kw.to_ascii_lowercase())
    {
        file_findings.push(Finding::error(
            "script/keyword-duplicate",
            &name,
            0,
            0,
            format!("keyword \"{kw}\" is already used in this folder"),
        ));
    }

    let first_error = file_findings
        .iter()
        .find(|f| f.severity == crate::rules::Severity::Error)
        .map(|f| f.message.clone());

    report.findings.extend(file_findings);

    if let Some(reason) = first_error {
        report.broken.push(BrokenScript { file: name, reason });
    } else if !has_header_or_name_error {
        match runnability {
            Runnability::Runnable => {
                if let Some(header) = header_opt {
                    report.commands.push(ScriptCommand { file: name, header });
                }
            }
            Runnability::OtherOs => {
                report.other_os_count += 1;
            }
            Runnability::NotExecutable => {}
        }
    }
    Ok(())
}
