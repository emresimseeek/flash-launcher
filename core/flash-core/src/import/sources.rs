//! Source-specific parsers: Raycast JSON snippets & quicklinks, Flash backup JSON import,
//! Alfred folder (`snippets/<collection>/<file>.json` + `info.plist`), and `FILE` auto-detection.

use std::collections::HashMap;

use serde::Deserialize;

use super::ImportFile;
use super::csv::{RawSnippet, parse_textexpander_csv};
use super::plist::{decode_xml_bytes, parse_alfred_info_plist, parse_text_replacements_plist};
use super::yaml::parse_espanso_yaml;
use crate::error::Error;
use crate::export::BackupDocument;
use crate::plugins::apps::AppsView;

/// One parsed raw candidate quicklink from a source reader.
#[derive(Debug, Clone)]
pub(crate) struct RawQuicklink {
    pub(crate) name: String,
    pub(crate) link: String,
    pub(crate) open_with: String,
    pub(crate) tags: Vec<String>,
    pub(crate) options_ignored: u32,
}

/// All raw candidates parsed from an import request before duplicate/conflict resolution.
#[derive(Debug, Default)]
pub(crate) struct ParsedImport {
    pub(crate) snippets: Vec<RawSnippet>,
    pub(crate) quicklinks: Vec<RawQuicklink>,
    pub(crate) invalid_items: u32,
    pub(crate) options_ignored: u32,
}

#[derive(Deserialize)]
struct RaycastSnippetJson {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    keyword: Option<String>,
}

#[derive(Deserialize)]
struct RaycastQuicklinkJson {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    link: Option<String>,
    #[serde(rename = "openWith", default)]
    open_with: Option<String>,
}

#[derive(Deserialize)]
struct AlfredWrapper {
    alfredsnippet: AlfredSnippetJson,
}

#[derive(Deserialize)]
struct AlfredSnippetJson {
    #[serde(default)]
    name: String,
    #[serde(default)]
    keyword: String,
    #[serde(default)]
    snippet: String,
}

/// Auto-detects and parses a single file (`FLASH_IMPORT_SOURCE_FILE`).
pub(crate) fn parse_single_file(
    bytes: &[u8],
    apps: Option<&AppsView>,
) -> Result<ParsedImport, Error> {
    if bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]) {
        return parse_plist_into(bytes);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| Error::InvalidArgument {
        what: "import file not recognised",
    })?;
    let trimmed = text.strip_prefix('\u{feff}').unwrap_or(text).trim_start();
    if trimmed.starts_with('[') || trimmed.starts_with('{') {
        return parse_json_file(trimmed.as_bytes(), apps);
    }
    if trimmed.starts_with("<?xml")
        || trimmed.starts_with("<plist")
        || trimmed.starts_with("<!DOCTYPE")
    {
        return parse_plist_into(bytes);
    }
    if trimmed.lines().any(|l| l.trim() == "matches:") {
        let esp = parse_espanso_yaml(bytes)?;
        return Ok(ParsedImport {
            snippets: esp.snippets,
            quicklinks: Vec::new(),
            invalid_items: esp.skipped_items,
            options_ignored: 0,
        });
    }
    Err(Error::InvalidArgument {
        what: "import file not recognised",
    })
}

fn parse_plist_into(bytes: &[u8]) -> Result<ParsedImport, Error> {
    let text = decode_xml_bytes(bytes)?;
    let _ = text;
    let snippets = parse_text_replacements_plist(bytes)?;
    Ok(ParsedImport {
        snippets,
        ..ParsedImport::default()
    })
}

fn parse_json_file(bytes: &[u8], apps: Option<&AppsView>) -> Result<ParsedImport, Error> {
    let value: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|_| Error::InvalidArgument {
            what: "import file not recognised",
        })?;
    if let Some(obj) = value.as_object() {
        if obj.get("format").and_then(serde_json::Value::as_str) == Some("flash-backup") {
            let doc: BackupDocument =
                serde_json::from_value(value).map_err(|_| Error::InvalidArgument {
                    what: "import file not recognised",
                })?;
            return Ok(parsed_from_backup(doc));
        }
        return Err(Error::InvalidArgument {
            what: "import file not recognised",
        });
    }
    let Some(arr) = value.as_array() else {
        return Err(Error::InvalidArgument {
            what: "import file not recognised",
        });
    };
    if arr.is_empty() {
        return Ok(ParsedImport::default());
    }
    let is_quicklinks =
        arr.iter().any(|v| v.get("link").is_some()) && !arr.iter().any(|v| v.get("text").is_some());
    let is_snippets = arr.iter().any(|v| v.get("text").is_some());
    if !is_quicklinks && !is_snippets {
        return Err(Error::InvalidArgument {
            what: "import file not recognised",
        });
    }
    let mut out = ParsedImport::default();
    if is_quicklinks {
        for elem in arr {
            match serde_json::from_value::<RaycastQuicklinkJson>(elem.clone()) {
                Ok(q) => {
                    let (Some(name), Some(link)) = (q.name, q.link) else {
                        out.invalid_items = out.invalid_items.saturating_add(1);
                        continue;
                    };
                    let (open_with, ignored) = resolve_open_with(q.open_with.as_deref(), apps);
                    out.quicklinks.push(RawQuicklink {
                        name,
                        link,
                        open_with,
                        tags: Vec::new(),
                        options_ignored: ignored,
                    });
                }
                Err(_) => {
                    out.invalid_items = out.invalid_items.saturating_add(1);
                }
            }
        }
    } else {
        for elem in arr {
            match serde_json::from_value::<RaycastSnippetJson>(elem.clone()) {
                Ok(s) => {
                    let (Some(name), Some(text)) = (s.name, s.text) else {
                        out.invalid_items = out.invalid_items.saturating_add(1);
                        continue;
                    };
                    out.snippets.push(RawSnippet {
                        name,
                        keyword: s.keyword.unwrap_or_default(),
                        text,
                        tags: Vec::new(),
                        kept_placeholders: 0,
                        options_ignored: 0,
                    });
                }
                Err(_) => {
                    out.invalid_items = out.invalid_items.saturating_add(1);
                }
            }
        }
    }
    Ok(out)
}

pub(crate) fn parsed_from_backup(doc: BackupDocument) -> ParsedImport {
    let snippets = doc
        .snippets
        .into_iter()
        .map(|s| RawSnippet {
            name: s.name,
            keyword: s.keyword,
            text: s.text,
            tags: s.tags,
            kept_placeholders: 0,
            options_ignored: 0,
        })
        .collect();
    let quicklinks = doc
        .quicklinks
        .into_iter()
        .map(|q| RawQuicklink {
            name: q.name,
            link: q.link,
            open_with: q.open_with,
            tags: q.tags,
            options_ignored: 0,
        })
        .collect();
    ParsedImport {
        snippets,
        quicklinks,
        invalid_items: 0,
        options_ignored: 0,
    }
}

fn resolve_open_with(raw: Option<&str>, apps: Option<&AppsView>) -> (String, u32) {
    let Some(raw) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return (String::new(), 0);
    };
    if let Some(matched) = apps.and_then(|v| v.match_open_with(raw)) {
        (matched, 0)
    } else {
        (String::new(), 1)
    }
}

/// Parses `TextExpander` CSV (`FLASH_IMPORT_SOURCE_TEXTEXPANDER_CSV`).
pub(crate) fn parse_textexpander(files: &[ImportFile<'_>]) -> Result<ParsedImport, Error> {
    if files.len() != 1 {
        return Err(Error::InvalidArgument {
            what: "import file count",
        });
    }
    let snippets = parse_textexpander_csv(files[0].bytes)?;
    Ok(ParsedImport {
        snippets,
        ..ParsedImport::default()
    })
}

/// Parses an Espanso folder (`FLASH_IMPORT_SOURCE_ESPANSO`) of `.yml`/`.yaml` files.
pub(crate) fn parse_espanso_folder(files: &[ImportFile<'_>]) -> Result<ParsedImport, Error> {
    let mut out = ParsedImport::default();
    let mut any_yaml = false;
    for file in files {
        let is_yaml = std::path::Path::new(file.name)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("yml") || ext.eq_ignore_ascii_case("yaml"));
        if !is_yaml {
            continue;
        }
        any_yaml = true;
        if let Ok(parsed) = parse_espanso_yaml(file.bytes) {
            out.snippets.extend(parsed.snippets);
            out.invalid_items = out.invalid_items.saturating_add(parsed.skipped_items);
        }
    }
    if !any_yaml {
        return Err(Error::InvalidArgument {
            what: "import file not recognised",
        });
    }
    Ok(out)
}

/// Parses an Alfred snippets folder (`FLASH_IMPORT_SOURCE_ALFRED`):
/// `snippets/<collection>/info.plist` + `snippets/<collection>/<item>.json`.
pub(crate) fn parse_alfred_folder(files: &[ImportFile<'_>]) -> Result<ParsedImport, Error> {
    let mut affixes: HashMap<String, (String, String)> = HashMap::new();
    for file in files {
        let norm = file.name.replace('\\', "/");
        if norm.ends_with("/info.plist") || norm == "info.plist" {
            let dir = alfred_collection_dir(&norm);
            if let Ok(pair) = parse_alfred_info_plist(file.bytes) {
                affixes.insert(dir, pair);
            }
        }
    }
    let mut out = ParsedImport::default();
    let mut any_snippet = false;
    for file in files {
        let norm = file.name.replace('\\', "/");
        if !norm.to_ascii_lowercase().ends_with(".json") {
            continue;
        }
        let Ok(wrapper) = serde_json::from_slice::<AlfredWrapper>(file.bytes) else {
            continue;
        };
        any_snippet = true;
        let dir = alfred_collection_dir(&norm);
        let (prefix, suffix) = affixes
            .get(&dir)
            .map_or(("", ""), |(p, s)| (p.as_str(), s.as_str()));
        let keyword = if wrapper.alfredsnippet.keyword.is_empty() {
            String::new()
        } else {
            format!("{prefix}{}{suffix}", wrapper.alfredsnippet.keyword)
        };
        let (text, kept_placeholders) = map_alfred_placeholders(&wrapper.alfredsnippet.snippet);
        let tag = alfred_collection_name(&dir);
        let tags = if tag.is_empty() {
            Vec::new()
        } else {
            vec![tag]
        };
        out.snippets.push(RawSnippet {
            name: wrapper.alfredsnippet.name,
            keyword,
            text,
            tags,
            kept_placeholders,
            options_ignored: 0,
        });
    }
    if !any_snippet {
        return Err(Error::InvalidArgument {
            what: "import file not recognised",
        });
    }
    Ok(out)
}

fn alfred_collection_dir(norm_path: &str) -> String {
    norm_path
        .rsplit_once('/')
        .map_or_else(String::new, |(dir, _)| dir.to_owned())
}

fn alfred_collection_name(dir: &str) -> String {
    dir.rsplit('/').next().unwrap_or("").trim().to_owned()
}

/// Maps Alfred `{random:UUID}` -> `{uuid}`, keeps shared `{clipboard}`/`{cursor}`/`{date}`/
/// `{time}`/`{datetime}`, and counts any other `{...}` placeholder left as text.
fn map_alfred_placeholders(input: &str) -> (String, u32) {
    let mut out = String::with_capacity(input.len());
    let mut kept = 0_u32;
    let mut rest = input;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            out.push_str(&rest[open..]);
            return (out, kept);
        };
        let inner = &after[..close];
        if inner.eq_ignore_ascii_case("random:uuid") {
            out.push_str("{uuid}");
        } else if matches!(inner, "clipboard" | "cursor" | "date" | "time" | "datetime") {
            out.push('{');
            out.push_str(inner);
            out.push('}');
        } else {
            kept = kept.saturating_add(1);
            out.push('{');
            out.push_str(inner);
            out.push('}');
        }
        rest = &after[close + 1..];
    }
    out.push_str(rest);
    (out, kept)
}
