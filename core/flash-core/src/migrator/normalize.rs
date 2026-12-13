//! Normalization helpers for CSV tables, hotkeys, command targets, and window layout geometry.

use serde::Deserialize;
use serde_json::Value as JsonValue;

use super::{
    CandidateLayout, CandidateQuicklink, CandidateSnippet, MigratorFormatId, ParsedArchive,
};
use crate::error::Error;
use crate::hotkey;
use crate::import::csv::parse_csv;
use crate::plugins::apps::AppsView;
use crate::plugins::windows::{
    LAYOUT_OTHERS_LEAVE, LAYOUT_OTHERS_MINIMIZE, MAX_SCREENS, WindowLayoutDraft,
    WindowLayoutDraftWindow, WindowRect, WindowScreen,
};
use crate::shortcuts::valid_item_key;

/// Resolves an optional `openWith` app name against the installed app table.
pub(crate) fn resolve_open_with(
    raw: Option<&str>,
    apps: Option<&AppsView>,
    out: &mut ParsedArchive,
) -> String {
    let Some(raw) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return String::new();
    };
    if let Some(matched) = apps.and_then(|v| v.match_open_with(raw)) {
        return matched;
    }
    out.push_warning("Quicklink Open With app was not found on this machine; using default app");
    String::new()
}

/// Parses an RFC 4180 CSV file into snippets or quicklinks based on its header columns.
pub(crate) fn parse_csv_document(
    bytes: &[u8],
    apps: Option<&AppsView>,
) -> Result<ParsedArchive, Error> {
    let rows = parse_csv(bytes)?;
    let mut out = ParsedArchive {
        detected_format: MigratorFormatId::SnippetsCsv,
        ..ParsedArchive::default()
    };
    if rows.is_empty() {
        return Ok(out);
    }
    let header: Vec<String> = rows[0]
        .iter()
        .map(|c| c.trim().to_ascii_lowercase())
        .collect();
    if let Some(link_col) = header
        .iter()
        .position(|h| matches!(h.as_str(), "link" | "url"))
    {
        parse_csv_quicklinks(&rows, &header, link_col, apps, &mut out);
        return Ok(out);
    }
    parse_csv_snippets(&rows, &header, &mut out)?;
    Ok(out)
}

fn parse_csv_quicklinks(
    rows: &[Vec<String>],
    header: &[String],
    link_col: usize,
    apps: Option<&AppsView>,
    out: &mut ParsedArchive,
) {
    let name_col = header
        .iter()
        .position(|h| matches!(h.as_str(), "name" | "title" | "label"));
    let open_col = header
        .iter()
        .position(|h| matches!(h.as_str(), "open_with" | "openwith" | "app"));
    let tags_col = header.iter().position(|h| h == "tags");

    for (idx, row) in rows[1..].iter().enumerate() {
        let link = row.get(link_col).map_or("", String::as_str).trim();
        let name = name_col
            .and_then(|c| row.get(c))
            .map_or("", String::as_str)
            .trim();
        if name.is_empty() || link.is_empty() {
            out.push_warning(format!(
                "Skipped CSV quicklink row {}: missing name or URL",
                idx + 2
            ));
            continue;
        }
        let open_with = resolve_open_with(
            open_col.and_then(|c| row.get(c)).map(String::as_str),
            apps,
            out,
        );
        let tags = parse_csv_tags(tags_col.and_then(|c| row.get(c)).map(String::as_str));
        out.quicklinks.push(CandidateQuicklink {
            name: name.to_owned(),
            link: link.to_owned(),
            open_with,
            tags,
            opens_in: 0,
            prefer_existing_tab: false,
        });
    }
}

fn parse_csv_snippets(
    rows: &[Vec<String>],
    header: &[String],
    out: &mut ParsedArchive,
) -> Result<(), Error> {
    let mut kw_col = None;
    let mut text_col = None;
    let mut name_col = None;
    let mut tags_col = None;
    let mut is_header = !header.is_empty();
    for (idx, col) in header.iter().enumerate() {
        match col.as_str() {
            "abbreviation" | "keyword" | "trigger" => kw_col = Some(idx),
            "snippet" | "text" | "body" | "content" => text_col = Some(idx),
            "label" | "name" | "title" => name_col = Some(idx),
            "tags" => tags_col = Some(idx),
            _ => is_header = false,
        }
    }
    let (kw_c, text_c, name_c, tags_c, start) = if is_header && let Some(tc) = text_col {
        (kw_col, tc, name_col, tags_col, 1_usize)
    } else if rows[0].len() >= 2 {
        (
            Some(0),
            1,
            (rows[0].len() >= 3).then_some(2),
            (rows[0].len() >= 4).then_some(3),
            0_usize,
        )
    } else {
        return Err(Error::InvalidArgument {
            what: "unrecognized csv column layout",
        });
    };

    for (idx, row) in rows[start..].iter().enumerate() {
        let keyword = kw_c
            .and_then(|c| row.get(c))
            .map_or("", String::as_str)
            .trim();
        let text = row.get(text_c).map_or("", String::as_str);
        let label = name_c
            .and_then(|c| row.get(c))
            .map_or("", String::as_str)
            .trim();
        let name = if label.is_empty() { keyword } else { label };
        if name.is_empty() || text.is_empty() {
            out.push_warning(format!(
                "Skipped CSV snippet row {}: missing name or text",
                idx + start + 1
            ));
            continue;
        }
        let tags = parse_csv_tags(tags_c.and_then(|c| row.get(c)).map(String::as_str));
        out.snippets.push(CandidateSnippet {
            name: name.to_owned(),
            keyword: keyword.to_owned(),
            text: text.to_owned(),
            tags,
        });
    }
    Ok(())
}

fn parse_csv_tags(raw: Option<&str>) -> Vec<String> {
    let Some(raw) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Vec::new();
    };
    raw.split([';', '|'])
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(ToOwned::to_owned)
        .collect()
}

#[derive(Deserialize)]
struct LayoutScreenJson {
    #[serde(default)]
    x: f64,
    #[serde(default)]
    y: f64,
    width: f64,
    height: f64,
    #[serde(default = "default_scale")]
    scale: f64,
}

const fn default_scale() -> f64 {
    1.0
}

#[derive(Deserialize)]
struct LayoutRectJson {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

#[derive(Deserialize)]
struct LayoutWindowJson {
    app: String,
    #[serde(default)]
    frame: Option<LayoutRectJson>,
    #[serde(default)]
    display: u32,
    #[serde(default)]
    x: Option<f64>,
    #[serde(default)]
    y: Option<f64>,
    #[serde(default)]
    width: Option<f64>,
    #[serde(default)]
    height: Option<f64>,
}

/// Parses an array of saved window layout JSON objects into [`CandidateLayout`]s.
pub(crate) fn parse_window_layouts_array(arr: &[JsonValue], out: &mut ParsedArchive) {
    for (idx, elem) in arr.iter().enumerate() {
        let Some(obj) = elem.as_object() else {
            out.push_warning(format!("Skipped malformed window layout #{}", idx + 1));
            continue;
        };
        let name = obj
            .get("name")
            .or_else(|| obj.get("title"))
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .trim();
        if name.is_empty() {
            out.push_warning(format!("Skipped window layout #{}: missing name", idx + 1));
            continue;
        }
        let others = match obj.get("others") {
            Some(JsonValue::Number(n)) if n.as_u64() == Some(1) => LAYOUT_OTHERS_MINIMIZE,
            Some(JsonValue::String(s)) if s.eq_ignore_ascii_case("minimize") => {
                LAYOUT_OTHERS_MINIMIZE
            }
            _ => LAYOUT_OTHERS_LEAVE,
        };
        let Some(win_arr) = obj
            .get("windows")
            .or_else(|| obj.get("entries"))
            .and_then(JsonValue::as_array)
        else {
            out.push_warning(format!(
                "Skipped window layout #{}: missing windows/entries list",
                idx + 1
            ));
            continue;
        };
        let mut parsed_wins = Vec::with_capacity(win_arr.len());
        let mut bad_win = false;
        for w in win_arr {
            if let Ok(parsed) = serde_json::from_value::<LayoutWindowJson>(w.clone()) {
                parsed_wins.push(parsed);
            } else {
                bad_win = true;
            }
        }
        if bad_win {
            out.push_warning(format!(
                "Window layout #{} contained malformed window entries that were skipped",
                idx + 1
            ));
        }
        if parsed_wins.is_empty() {
            out.push_warning(format!(
                "Skipped window layout #{}: no valid window entries",
                idx + 1
            ));
            continue;
        }
        let explicit_screens = parse_explicit_screens(obj.get("screens"));
        let (screens, windows) = build_layout_geometry(explicit_screens, &parsed_wins);
        if windows.is_empty() {
            out.push_warning(format!(
                "Skipped window layout #{}: no valid window geometry",
                idx + 1
            ));
            continue;
        }
        out.window_layouts.push(CandidateLayout {
            draft: WindowLayoutDraft {
                layout_id: 0,
                name: name.to_owned(),
                others,
                screens,
                windows,
            },
        });
    }
}

fn parse_explicit_screens(raw: Option<&JsonValue>) -> Option<Vec<WindowScreen>> {
    let arr = raw?.as_array()?;
    let mut screens = Vec::with_capacity(arr.len());
    for s in arr {
        let parsed: LayoutScreenJson = serde_json::from_value(s.clone()).ok()?;
        let rect = WindowRect {
            x: parsed.x,
            y: parsed.y,
            width: parsed.width,
            height: parsed.height,
        };
        screens.push(WindowScreen {
            frame: rect,
            visible: rect,
            scale: parsed.scale,
        });
    }
    (!screens.is_empty()).then_some(screens)
}

fn build_layout_geometry(
    explicit_screens: Option<Vec<WindowScreen>>,
    wins: &[LayoutWindowJson],
) -> (Vec<WindowScreen>, Vec<WindowLayoutDraftWindow>) {
    if let Some(screens) = explicit_screens {
        let mut out_wins = Vec::with_capacity(wins.len());
        for w in wins {
            let app = w.app.trim();
            if app.is_empty() {
                continue;
            }
            if let Some(f) = &w.frame {
                let rect = WindowRect {
                    x: f.x,
                    y: f.y,
                    width: f.width,
                    height: f.height,
                };
                if rect.is_valid() {
                    out_wins.push(WindowLayoutDraftWindow {
                        app: app.to_owned(),
                        frame: rect,
                    });
                }
            }
        }
        return (screens, out_wins);
    }

    let max_display = wins
        .iter()
        .map(|w| usize::try_from(w.display).unwrap_or(0))
        .max()
        .unwrap_or(0)
        .min(MAX_SCREENS.saturating_sub(1));
    let mut screens = Vec::with_capacity(max_display + 1);
    for slot in 0..=max_display {
        let origin_x = f64::from(u32::try_from(slot).unwrap_or(0)) * 1000.0;
        let rect = WindowRect {
            x: origin_x,
            y: 0.0,
            width: 1000.0,
            height: 1000.0,
        };
        screens.push(WindowScreen {
            frame: rect,
            visible: rect,
            scale: 1.0,
        });
    }

    let mut out_wins = Vec::with_capacity(wins.len());
    for w in wins {
        let app = w.app.trim();
        if app.is_empty() {
            continue;
        }
        let slot = usize::try_from(w.display).unwrap_or(0).min(max_display);
        let origin_x = f64::from(u32::try_from(slot).unwrap_or(0)) * 1000.0;
        let rect = if let Some(f) = &w.frame {
            WindowRect {
                x: f.x,
                y: f.y,
                width: f.width,
                height: f.height,
            }
        } else if let (Some(x), Some(y), Some(width), Some(height)) = (w.x, w.y, w.width, w.height)
        {
            if width <= 1.0 && height <= 1.0 && (0.0..=1.0).contains(&x) && (0.0..=1.0).contains(&y)
            {
                WindowRect {
                    x: origin_x + x * 1000.0,
                    y: y * 1000.0,
                    width: width * 1000.0,
                    height: height * 1000.0,
                }
            } else {
                WindowRect {
                    x,
                    y,
                    width,
                    height,
                }
            }
        } else {
            continue;
        };
        if rect.is_valid() {
            out_wins.push(WindowLayoutDraftWindow {
                app: app.to_owned(),
                frame: rect,
            });
        }
    }
    (screens, out_wins)
}

/// Normalizes external shortcut strings (e.g. `"Cmd+Shift+L"`, `"⌘⌥1"`, `"Ctrl+Alt+Space"`,
/// `"shift+cmd+KeyK"`) into Flash's canonical hotkey format via [`hotkey::canonical`].
pub fn normalize_hotkey(raw: &str) -> Result<String, &'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("empty hotkey");
    }
    if let Ok(canon) = hotkey::canonical(trimmed) {
        return Ok(canon);
    }

    let mut tokens: Vec<String> = Vec::new();
    if trimmed.contains('+') {
        for part in trimmed.split('+') {
            let p = part.trim();
            if !p.is_empty() {
                tokens.push(p.to_owned());
            }
        }
    } else if trimmed.contains('-') {
        for part in trimmed.split('-') {
            let p = part.trim();
            if !p.is_empty() {
                tokens.push(p.to_owned());
            }
        }
    } else {
        let mut rest = String::new();
        for ch in trimmed.chars() {
            match ch {
                '⌃' => tokens.push("ctrl".to_owned()),
                '⌥' => tokens.push("alt".to_owned()),
                '⇧' => tokens.push("shift".to_owned()),
                '⌘' => tokens.push("cmd".to_owned()),
                ' ' => {}
                other => rest.push(other),
            }
        }
        if !rest.is_empty() {
            tokens.push(rest);
        }
    }

    let key_raw = tokens.pop().ok_or("empty hotkey")?;
    let mut mods: Vec<&'static str> = Vec::with_capacity(tokens.len());
    for m in &tokens {
        let norm_mod = match m.to_ascii_lowercase().as_str() {
            "ctrl" | "control" | "ctl" | "⌃" => "ctrl",
            "alt" | "opt" | "option" | "⌥" => "alt",
            "shift" | "shft" | "⇧" => "shift",
            "cmd" | "command" | "super" | "win" | "windows" | "meta" | "⌘" => "cmd",
            _ => return Err("unknown modifier"),
        };
        mods.push(norm_mod);
    }
    let key_code = normalize_key_code(&key_raw);
    let assembled = if mods.is_empty() {
        key_code
    } else {
        format!("{}+{key_code}", mods.join("+"))
    };
    hotkey::canonical(&assembled)
}

fn normalize_key_code(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() == 1 {
        let b = trimmed.as_bytes()[0];
        if b.is_ascii_alphabetic() {
            return format!("Key{}", char::from(b.to_ascii_uppercase()));
        }
        if b.is_ascii_digit() {
            return format!("Digit{}", char::from(b));
        }
    }
    let upper = trimmed.to_ascii_uppercase();
    if let Some(num) = upper.strip_prefix('F')
        && !num.is_empty()
        && num.bytes().all(|b| b.is_ascii_digit())
    {
        return upper;
    }
    let mapped = match trimmed.to_ascii_lowercase().as_str() {
        "space" | "spacebar" => "Space",
        "enter" | "return" => "Enter",
        "tab" => "Tab",
        "esc" | "escape" => "Escape",
        "backspace" | "bksp" => "Backspace",
        "delete" | "del" => "Delete",
        "insert" | "ins" => "Insert",
        "home" => "Home",
        "end" => "End",
        "pageup" | "pgup" => "PageUp",
        "pagedown" | "pgdn" => "PageDown",
        "up" | "arrowup" => "ArrowUp",
        "down" | "arrowdown" => "ArrowDown",
        "left" | "arrowleft" => "ArrowLeft",
        "right" | "arrowright" => "ArrowRight",
        "-" | "minus" => "Minus",
        "=" | "equal" | "equals" => "Equal",
        "[" | "bracketleft" => "BracketLeft",
        "]" | "bracketright" => "BracketRight",
        "\\" | "backslash" => "Backslash",
        ";" | "semicolon" => "Semicolon",
        "'" | "quote" => "Quote",
        "`" | "backquote" | "grave" => "Backquote",
        "," | "comma" => "Comma",
        "." | "period" => "Period",
        "/" | "slash" => "Slash",
        _ => return trimmed.to_owned(),
    };
    mapped.to_owned()
}

/// Maps common external bare command slugs into Flash `commands:*` item keys while leaving
/// explicit `<plugin>:<id>` item keys intact.
#[must_use]
pub fn normalize_target_key(raw: &str) -> String {
    let trimmed = raw.trim();
    if valid_item_key(trimmed) {
        return trimmed.to_owned();
    }
    let slug = trimmed.to_ascii_lowercase().replace([' ', '_'], "-");
    match slug.as_str() {
        "lock" | "lock-screen" | "system.lock" => "commands:system.lock".to_owned(),
        "sleep" | "system.sleep" => "commands:system.sleep".to_owned(),
        "restart" | "system.restart" => "commands:system.restart".to_owned(),
        "shutdown" | "shut-down" | "system.shut-down" => "commands:system.shut_down".to_owned(),
        "empty-trash" | "system.empty-trash" => "commands:system.empty_trash".to_owned(),
        "clipboard" | "clipboard-history" | "clipboard.history" => {
            "commands:clipboard.history".to_owned()
        }
        "snippets" | "search-snippets" | "snippets.search" => "commands:snippets.search".to_owned(),
        "quicklinks" | "search-quicklinks" | "quicklinks.search" => {
            "commands:quicklinks.search".to_owned()
        }
        "files" | "search-files" | "files.search" => "commands:files.search".to_owned(),
        "settings" | "preferences" | "flash.settings" => "commands:flash.settings".to_owned(),
        "notes" | "flash-notes" => "commands:notes.floating".to_owned(),
        "migrator" | "migrate" | "migrator.open" => "commands:migrator.open".to_owned(),
        _ => trimmed.to_owned(),
    }
}
