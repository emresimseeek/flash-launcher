//! Neutral format detection and JSON/ZIP/Flash-backup parsers for the 30-Second Full Migrator.

use std::collections::HashMap;
use std::path::Path;

use serde::Deserialize;
use serde_json::{Map, Value as JsonValue};

use super::archive::{ExtractedEntry, UnwrappedInput, unwrap_input};
pub use super::normalize::{normalize_hotkey, normalize_target_key};
use super::normalize::{parse_csv_document, parse_window_layouts_array, resolve_open_with};
use super::{
    CandidateAlias, CandidateHotkey, CandidateQuicklink, CandidateSnippet, MAX_MIGRATOR_ITEMS,
    MigratorFormatId, ParsedArchive,
};
use crate::encrypted_backup::EncryptedBackupPayload;
use crate::error::Error;
use crate::export::{BACKUP_FORMAT, BackupDocument};
use crate::import::plist::parse_alfred_info_plist;
use crate::plugins::apps::AppsView;

/// Parses raw migration bytes into a [`ParsedArchive`] using `requested_format` (or auto-detect).
pub fn parse_migration_bytes(
    bytes: &[u8],
    requested_format: MigratorFormatId,
    ext_hint: Option<&str>,
    passphrase: Option<&str>,
    apps: Option<&AppsView>,
) -> Result<ParsedArchive, Error> {
    let unwrapped = unwrap_input(bytes, passphrase)?;
    match unwrapped {
        UnwrappedInput::NeedsPassphrase { is_flash_backup } => {
            let detected = if is_flash_backup {
                MigratorFormatId::FlashExport
            } else {
                MigratorFormatId::LauncherArchive
            };
            Ok(ParsedArchive {
                detected_format: detected,
                needs_passphrase: true,
                warnings: vec!["Archive is encrypted; provide a passphrase to preview".to_owned()],
                ..ParsedArchive::default()
            })
        }
        UnwrappedInput::Zip { entries, warnings } => {
            parse_zip_entries(&entries, warnings, requested_format, apps)
        }
        UnwrappedInput::Single {
            bytes: payload,
            from_flash_backup,
        } => {
            if from_flash_backup {
                return parse_decrypted_flash_backup(&payload);
            }
            parse_single_document(&payload, requested_format, ext_hint, apps)
        }
    }
}

fn parse_decrypted_flash_backup(bytes: &[u8]) -> Result<ParsedArchive, Error> {
    let payload: EncryptedBackupPayload =
        serde_json::from_slice(bytes).map_err(|_| Error::InvalidArgument {
            what: "decrypted flash backup json",
        })?;
    let mut out = ParsedArchive {
        detected_format: MigratorFormatId::FlashExport,
        ..ParsedArchive::default()
    };
    for s in payload.snippets {
        out.snippets.push(CandidateSnippet {
            name: s.name,
            keyword: s.keyword,
            text: s.text,
            tags: s.tags,
        });
    }
    for q in payload.quicklinks {
        out.quicklinks.push(CandidateQuicklink {
            name: q.name,
            link: q.link,
            open_with: q.open_with,
            tags: q.tags,
            opens_in: q.opens_in,
            prefer_existing_tab: q.prefer_existing_tab,
        });
    }
    extract_toml_shortcuts(&payload.config_toml, &mut out);
    check_total_cap(&out)?;
    Ok(out)
}

fn parse_zip_entries(
    entries: &[ExtractedEntry],
    zip_warnings: Vec<String>,
    requested_format: MigratorFormatId,
    apps: Option<&AppsView>,
) -> Result<ParsedArchive, Error> {
    let mut out = ParsedArchive {
        warnings: zip_warnings,
        ..ParsedArchive::default()
    };
    let mut collection_affixes: HashMap<String, (String, String)> = HashMap::new();
    for entry in entries {
        if entry_basename(&entry.name).eq_ignore_ascii_case("info.plist")
            && let Ok(affixes) = parse_alfred_info_plist(&entry.bytes)
        {
            collection_affixes.insert(parent_dir(&entry.name), affixes);
        }
    }

    let mut matched_alfred = false;
    let mut matched_launcher = false;
    for entry in entries {
        let path = Path::new(&entry.name);
        if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("csv"))
        {
            let csv_parsed = parse_csv_document(&entry.bytes, apps)?;
            merge_parsed(&mut out, csv_parsed);
            continue;
        }
        let is_json_like = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("json") || e.eq_ignore_ascii_case("config"));
        if !is_json_like {
            continue;
        }
        let Ok(value) = serde_json::from_slice::<JsonValue>(&entry.bytes) else {
            out.push_warning(format!(
                "Skipped unreadable JSON entry in archive ({})",
                entry_basename(&entry.name)
            ));
            continue;
        };
        if value.get("alfredsnippet").is_some() {
            matched_alfred = true;
            let affixes = collection_affixes.get(&parent_dir(&entry.name));
            parse_alfred_snippet_value(&value, affixes, &mut out);
        } else if let Ok(sub) = parse_json_value(&value, requested_format, apps) {
            matched_launcher = true;
            merge_parsed(&mut out, sub);
        }
    }

    if out.total_items() == 0 && !matched_alfred && !matched_launcher {
        return Err(Error::InvalidArgument {
            what: "no recognized migration entries found in archive",
        });
    }
    out.detected_format = match requested_format {
        MigratorFormatId::Auto => {
            if matched_alfred && !matched_launcher {
                MigratorFormatId::AlfredSnippets
            } else {
                MigratorFormatId::LauncherArchive
            }
        }
        explicit => explicit,
    };
    check_total_cap(&out)?;
    Ok(out)
}

fn parse_single_document(
    bytes: &[u8],
    requested_format: MigratorFormatId,
    ext_hint: Option<&str>,
    apps: Option<&AppsView>,
) -> Result<ParsedArchive, Error> {
    let text = std::str::from_utf8(bytes).map_err(|_| Error::InvalidArgument {
        what: "migration input must be valid utf-8",
    })?;
    let trimmed = text.strip_prefix('\u{feff}').unwrap_or(text).trim_start();
    if trimmed.is_empty() {
        return Err(Error::InvalidArgument {
            what: "empty migration input",
        });
    }
    let is_csv = requested_format == MigratorFormatId::SnippetsCsv
        || (requested_format == MigratorFormatId::Auto
            && !trimmed.starts_with('{')
            && !trimmed.starts_with('[')
            && (ext_hint == Some("csv") || trimmed.contains(',')));
    if is_csv {
        let mut parsed = parse_csv_document(trimmed.as_bytes(), apps)?;
        parsed.detected_format = MigratorFormatId::SnippetsCsv;
        check_total_cap(&parsed)?;
        return Ok(parsed);
    }

    let value: JsonValue = serde_json::from_str(trimmed).map_err(|_| Error::InvalidArgument {
        what: "migration input is not valid json or csv",
    })?;
    let parsed = parse_json_value(&value, requested_format, apps)?;
    check_total_cap(&parsed)?;
    Ok(parsed)
}

fn parse_json_value(
    value: &JsonValue,
    requested_format: MigratorFormatId,
    apps: Option<&AppsView>,
) -> Result<ParsedArchive, Error> {
    if let Some(arr) = value.as_array() {
        return parse_json_array(arr, requested_format, apps);
    }
    let Some(obj) = value.as_object() else {
        return Err(Error::InvalidArgument {
            what: "migration json must be an object or array",
        });
    };
    if obj.get("alfredsnippet").is_some() {
        let mut out = ParsedArchive {
            detected_format: MigratorFormatId::AlfredSnippets,
            ..ParsedArchive::default()
        };
        parse_alfred_snippet_value(value, None, &mut out);
        return Ok(out);
    }
    if obj.get("format").and_then(JsonValue::as_str) == Some(BACKUP_FORMAT) {
        return parse_flash_backup_object(value, obj);
    }
    parse_launcher_archive_object(obj, requested_format, apps)
}

fn parse_flash_backup_object(
    value: &JsonValue,
    obj: &Map<String, JsonValue>,
) -> Result<ParsedArchive, Error> {
    let doc: BackupDocument =
        serde_json::from_value(value.clone()).map_err(|_| Error::InvalidArgument {
            what: "invalid flash export json",
        })?;
    let mut out = ParsedArchive {
        detected_format: MigratorFormatId::FlashExport,
        ..ParsedArchive::default()
    };
    for s in doc.snippets {
        out.snippets.push(CandidateSnippet {
            name: s.name,
            keyword: s.keyword,
            text: s.text,
            tags: s.tags,
        });
    }
    for q in doc.quicklinks {
        out.quicklinks.push(CandidateQuicklink {
            name: q.name,
            link: q.link,
            open_with: q.open_with,
            tags: q.tags,
            opens_in: q.opens_in,
            prefer_existing_tab: q.prefer_existing_tab,
        });
    }
    extract_toml_shortcuts(&doc.config_toml, &mut out);
    if let Some(arr) = obj
        .get("window_layouts")
        .or_else(|| obj.get("windowLayouts"))
        .and_then(JsonValue::as_array)
    {
        parse_window_layouts_array(arr, &mut out);
    }
    if let Some(val) = obj.get("aliases") {
        parse_aliases_value(val, &mut out);
    }
    if let Some(val) = obj.get("hotkeys") {
        parse_hotkeys_value(val, &mut out);
    }
    Ok(out)
}

fn parse_launcher_archive_object(
    obj: &Map<String, JsonValue>,
    requested_format: MigratorFormatId,
    apps: Option<&AppsView>,
) -> Result<ParsedArchive, Error> {
    const KEYS: &[&str] = &[
        "snippets",
        "quicklinks",
        "quickLinks",
        "aliases",
        "hotkeys",
        "shortcuts",
        "window_layouts",
        "windowLayouts",
        "layouts",
        "customSites",
        "webSearches",
        "commands",
    ];
    if !KEYS.iter().any(|k| obj.contains_key(*k)) {
        return Err(Error::InvalidArgument {
            what: "unrecognized migration json structure",
        });
    }
    let mut out = ParsedArchive {
        detected_format: match requested_format {
            MigratorFormatId::Auto => MigratorFormatId::LauncherArchive,
            explicit => explicit,
        },
        ..ParsedArchive::default()
    };

    if let Some(arr) = obj.get("snippets").and_then(JsonValue::as_array) {
        parse_snippets_array(arr, &mut out);
    }
    if let Some(arr) = obj
        .get("quicklinks")
        .or_else(|| obj.get("quickLinks"))
        .and_then(JsonValue::as_array)
    {
        parse_quicklinks_array(arr, apps, &mut out);
    }
    if let Some(arr) = obj
        .get("customSites")
        .or_else(|| obj.get("webSearches"))
        .and_then(JsonValue::as_array)
    {
        parse_quicklinks_array(arr, apps, &mut out);
    }
    if let Some(val) = obj.get("aliases") {
        parse_aliases_value(val, &mut out);
    }
    if let Some(val) = obj.get("hotkeys").or_else(|| obj.get("shortcuts")) {
        parse_hotkeys_value(val, &mut out);
    }
    if let Some(cmd_obj) = obj.get("commands").and_then(JsonValue::as_object) {
        if let Some(val) = cmd_obj.get("aliases") {
            parse_aliases_value(val, &mut out);
        }
        if let Some(val) = cmd_obj.get("hotkeys") {
            parse_hotkeys_value(val, &mut out);
        }
    }
    if let Some(arr) = obj
        .get("window_layouts")
        .or_else(|| obj.get("windowLayouts"))
        .or_else(|| obj.get("layouts"))
        .and_then(JsonValue::as_array)
    {
        parse_window_layouts_array(arr, &mut out);
    }
    Ok(out)
}

fn parse_json_array(
    arr: &[JsonValue],
    requested_format: MigratorFormatId,
    apps: Option<&AppsView>,
) -> Result<ParsedArchive, Error> {
    let mut out = ParsedArchive {
        detected_format: match requested_format {
            MigratorFormatId::Auto => MigratorFormatId::QuicklinksJson,
            explicit => explicit,
        },
        ..ParsedArchive::default()
    };
    if arr.is_empty() {
        return Ok(out);
    }
    if arr.iter().any(|v| v.get("alfredsnippet").is_some()) {
        out.detected_format = MigratorFormatId::AlfredSnippets;
        for elem in arr {
            parse_alfred_snippet_value(elem, None, &mut out);
        }
        return Ok(out);
    }
    let has_links = arr
        .iter()
        .any(|v| v.get("link").is_some() || v.get("url").is_some());
    let has_text = arr
        .iter()
        .any(|v| v.get("text").is_some() || v.get("snippet").is_some());
    if !has_links && !has_text {
        return Err(Error::InvalidArgument {
            what: "unrecognized migration json array",
        });
    }
    if has_links && !has_text {
        parse_quicklinks_array(arr, apps, &mut out);
    } else if has_text && !has_links {
        parse_snippets_array(arr, &mut out);
    } else {
        for elem in arr {
            if elem.get("link").is_some() || elem.get("url").is_some() {
                parse_quicklinks_array(std::slice::from_ref(elem), apps, &mut out);
            } else {
                parse_snippets_array(std::slice::from_ref(elem), &mut out);
            }
        }
    }
    Ok(out)
}

#[derive(Deserialize)]
struct SnippetJsonEntry {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    snippet: Option<String>,
    #[serde(default)]
    keyword: Option<String>,
    #[serde(default)]
    abbreviation: Option<String>,
    #[serde(default)]
    tags: Vec<String>,
}

fn parse_snippets_array(arr: &[JsonValue], out: &mut ParsedArchive) {
    for (idx, elem) in arr.iter().enumerate() {
        let Ok(entry) = serde_json::from_value::<SnippetJsonEntry>(elem.clone()) else {
            out.push_warning(format!("Skipped malformed snippet entry #{}", idx + 1));
            continue;
        };
        let keyword = entry
            .keyword
            .or(entry.abbreviation)
            .unwrap_or_default()
            .trim()
            .to_owned();
        let name = entry
            .name
            .or(entry.title)
            .unwrap_or_else(|| keyword.clone());
        let Some(text) = entry.text.or(entry.snippet) else {
            out.push_warning(format!("Skipped snippet #{}: missing text body", idx + 1));
            continue;
        };
        if name.trim().is_empty() || text.is_empty() {
            out.push_warning(format!(
                "Skipped snippet #{}: empty name or text body",
                idx + 1
            ));
            continue;
        }
        out.snippets.push(CandidateSnippet {
            name,
            keyword,
            text,
            tags: entry.tags,
        });
    }
}

#[derive(Deserialize)]
struct QuicklinkJsonEntry {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    link: Option<String>,
    #[serde(default)]
    url: Option<String>,
    #[serde(rename = "openWith", alias = "open_with", default)]
    open_with: Option<String>,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(rename = "opensIn", alias = "opens_in", default)]
    opens_in: u32,
    #[serde(rename = "preferExistingTab", alias = "prefer_existing_tab", default)]
    prefer_existing_tab: bool,
}

fn parse_quicklinks_array(arr: &[JsonValue], apps: Option<&AppsView>, out: &mut ParsedArchive) {
    for (idx, elem) in arr.iter().enumerate() {
        let Ok(entry) = serde_json::from_value::<QuicklinkJsonEntry>(elem.clone()) else {
            out.push_warning(format!("Skipped malformed quicklink entry #{}", idx + 1));
            continue;
        };
        let name = entry.name.or(entry.title).unwrap_or_default();
        let link = entry.link.or(entry.url).unwrap_or_default();
        if name.trim().is_empty() || link.trim().is_empty() {
            out.push_warning(format!(
                "Skipped quicklink #{}: missing name or URL",
                idx + 1
            ));
            continue;
        }
        let open_with = resolve_open_with(entry.open_with.as_deref(), apps, out);
        out.quicklinks.push(CandidateQuicklink {
            name,
            link: link.trim().to_owned(),
            open_with,
            tags: entry.tags,
            opens_in: entry.opens_in,
            prefer_existing_tab: entry.prefer_existing_tab,
        });
    }
}

fn parse_alfred_snippet_value(
    value: &JsonValue,
    affixes: Option<&(String, String)>,
    out: &mut ParsedArchive,
) {
    let Some(inner) = value.get("alfredsnippet").and_then(JsonValue::as_object) else {
        out.push_warning("Skipped malformed snippet archive object");
        return;
    };
    let name = inner
        .get("name")
        .and_then(JsonValue::as_str)
        .unwrap_or("")
        .trim();
    let raw_kw = inner
        .get("keyword")
        .and_then(JsonValue::as_str)
        .unwrap_or("")
        .trim();
    let text = inner
        .get("snippet")
        .and_then(JsonValue::as_str)
        .unwrap_or("");
    if name.is_empty() || text.is_empty() {
        out.push_warning("Skipped snippet archive entry with empty name or body");
        return;
    }
    let keyword = if raw_kw.is_empty() {
        String::new()
    } else if let Some((prefix, suffix)) = affixes {
        format!("{prefix}{raw_kw}{suffix}")
    } else {
        raw_kw.to_owned()
    };
    out.snippets.push(CandidateSnippet {
        name: name.to_owned(),
        keyword,
        text: text.to_owned(),
        tags: Vec::new(),
    });
}

fn parse_aliases_value(val: &JsonValue, out: &mut ParsedArchive) {
    match val {
        JsonValue::Object(map) => {
            for (raw_target, raw_val) in map {
                let target = normalize_target_key(raw_target);
                match raw_val {
                    JsonValue::String(alias) => push_alias_candidate(&target, alias, out),
                    JsonValue::Array(items) => {
                        for item in items {
                            if let Some(alias) = item.as_str() {
                                push_alias_candidate(&target, alias, out);
                            } else {
                                out.push_warning("Skipped non-string alias in aliases array");
                            }
                        }
                    }
                    _ => out.push_warning("Skipped malformed alias value in aliases map"),
                }
            }
        }
        JsonValue::Array(items) => {
            for (idx, item) in items.iter().enumerate() {
                let Some(obj) = item.as_object() else {
                    out.push_warning(format!("Skipped malformed alias entry #{}", idx + 1));
                    continue;
                };
                let raw_target = obj
                    .get("item_key")
                    .or_else(|| obj.get("itemKey"))
                    .or_else(|| obj.get("target"))
                    .or_else(|| obj.get("command"))
                    .and_then(JsonValue::as_str)
                    .unwrap_or("");
                let alias = obj
                    .get("alias")
                    .or_else(|| obj.get("name"))
                    .and_then(JsonValue::as_str)
                    .unwrap_or("");
                if raw_target.trim().is_empty() || alias.trim().is_empty() {
                    out.push_warning(format!(
                        "Skipped alias #{}: missing target or alias",
                        idx + 1
                    ));
                    continue;
                }
                push_alias_candidate(&normalize_target_key(raw_target), alias, out);
            }
        }
        _ => out.push_warning("Ignored aliases field with unsupported JSON type"),
    }
}

fn push_alias_candidate(target: &str, raw_alias: &str, out: &mut ParsedArchive) {
    let trimmed = raw_alias.trim();
    if trimmed.is_empty() {
        out.push_warning("Skipped empty alias entry");
        return;
    }
    out.aliases.push(CandidateAlias {
        item_key: target.to_owned(),
        alias: trimmed.to_owned(),
    });
}

fn parse_hotkeys_value(val: &JsonValue, out: &mut ParsedArchive) {
    match val {
        JsonValue::Object(map) => {
            for (raw_target, raw_combo) in map {
                let Some(combo) = raw_combo.as_str() else {
                    out.push_warning("Skipped non-string hotkey value in hotkeys map");
                    continue;
                };
                out.hotkeys.push(CandidateHotkey {
                    item_key: normalize_target_key(raw_target),
                    combo: combo.trim().to_owned(),
                });
            }
        }
        JsonValue::Array(items) => {
            for (idx, item) in items.iter().enumerate() {
                let Some(obj) = item.as_object() else {
                    out.push_warning(format!("Skipped malformed hotkey entry #{}", idx + 1));
                    continue;
                };
                let raw_target = obj
                    .get("item_key")
                    .or_else(|| obj.get("itemKey"))
                    .or_else(|| obj.get("target"))
                    .or_else(|| obj.get("command"))
                    .and_then(JsonValue::as_str)
                    .unwrap_or("");
                let combo = obj
                    .get("hotkey")
                    .or_else(|| obj.get("combo"))
                    .or_else(|| obj.get("shortcut"))
                    .and_then(JsonValue::as_str)
                    .unwrap_or("");
                if raw_target.trim().is_empty() || combo.trim().is_empty() {
                    out.push_warning(format!(
                        "Skipped hotkey #{}: missing target or shortcut combo",
                        idx + 1
                    ));
                    continue;
                }
                out.hotkeys.push(CandidateHotkey {
                    item_key: normalize_target_key(raw_target),
                    combo: combo.trim().to_owned(),
                });
            }
        }
        _ => out.push_warning("Ignored hotkeys field with unsupported JSON type"),
    }
}

fn extract_toml_shortcuts(config_toml: &str, out: &mut ParsedArchive) {
    let Ok(doc) = toml_edit::Document::parse(config_toml) else {
        return;
    };
    let Some(commands) = doc.get("commands").and_then(toml_edit::Item::as_table_like) else {
        return;
    };
    if let Some(aliases_tbl) = commands
        .get("aliases")
        .and_then(toml_edit::Item::as_table_like)
    {
        for (item_key, item_val) in aliases_tbl.iter() {
            if let Some(arr) = item_val.as_array() {
                for v in arr {
                    if let Some(alias) = v.as_str() {
                        push_alias_candidate(item_key, alias, out);
                    }
                }
            }
        }
    }
    if let Some(hotkeys_tbl) = commands
        .get("hotkeys")
        .and_then(toml_edit::Item::as_table_like)
    {
        for (item_key, item_val) in hotkeys_tbl.iter() {
            if let Some(combo) = item_val.as_str() {
                out.hotkeys.push(CandidateHotkey {
                    item_key: item_key.to_owned(),
                    combo: combo.trim().to_owned(),
                });
            }
        }
    }
}

fn merge_parsed(dst: &mut ParsedArchive, src: ParsedArchive) {
    dst.snippets.extend(src.snippets);
    dst.quicklinks.extend(src.quicklinks);
    dst.aliases.extend(src.aliases);
    dst.hotkeys.extend(src.hotkeys);
    dst.window_layouts.extend(src.window_layouts);
    for w in src.warnings {
        dst.push_warning(w);
    }
}

fn check_total_cap(parsed: &ParsedArchive) -> Result<(), Error> {
    if parsed.total_items() > MAX_MIGRATOR_ITEMS {
        return Err(Error::InvalidArgument {
            what: "migration archive exceeds 20000 item limit",
        });
    }
    Ok(())
}

fn parent_dir(path: &str) -> String {
    path.rsplit_once('/')
        .map_or_else(String::new, |(parent, _)| parent.to_owned())
}

fn entry_basename(path: &str) -> &str {
    path.rsplit_once('/').map_or(path, |(_, name)| name)
}
