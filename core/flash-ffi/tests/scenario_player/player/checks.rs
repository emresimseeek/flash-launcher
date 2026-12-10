//! Lookup tables and expectation checks shared across scenario ops.

use std::collections::VecDeque;

use flash_ffi::{
    FLASH_INDEX_FLAG_DISCARDED, FLASH_INDEX_FLAG_STALE, FLASH_INDEX_FLAG_TRUNCATED,
    FLASH_INDEX_FLAG_UNREACHABLE, FlashClipKind, FlashDecisionKind, FlashExpandMode, FlashKeyKind,
    FlashStatus,
};

use super::super::bridge::{self, Called, status_name, status_of};
use super::super::format::{BlockExpect, DecisionExpect, Expect, RowExpect, Step};
use super::super::recorder::{Block, late_older_block};
use super::Out;
use super::Player;

pub(super) const SCOPES: [&str; 16] = [
    "root",
    "clipboard",
    "files",
    "plugin",
    "processes",
    "audio_output",
    "audio_input",
    "timers",
    "text",
    "open_windows",
    "menu_items",
    "translate",
    "define",
    "calculator",
    "projects",
    "obsidian",
];
pub(super) const ACTIONS: [&str; 37] = [
    "none",
    "open_app",
    "open_file",
    "open_url",
    "copy_text",
    "paste_text",
    "system",
    "show_list",
    "paste_clip",
    "paste_calc_result",
    "reveal_file",
    "flash_command",
    "copy_clip",
    "search_list",
    "open_plugin",
    "set_query",
    "pending",
    "show_message",
    "copy_image",
    "copy_file",
    "paste_clip_plain",
    "run_program",
    "quit_process",
    "force_quit_process",
    "set_audio_device",
    "timers_changed",
    "window",
    "window_layout",
    "copy_concealed",
    "pick_color",
    "paste_result",
    "focus_window",
    "paste_snippet",
    "copy_snippet",
    "press_menu_item",
    "show_definition",
    "open_in_app",
];
pub(super) const RECORDS: [&str; 24] = [
    "app",
    "file",
    "command",
    "clip",
    "snippet",
    "calc",
    "quicklink",
    "dir",
    "plugin",
    "plugin_item",
    "script",
    "settings_pane",
    "apple_shortcut",
    "process",
    "audio_device",
    "timer",
    "text_action",
    "color",
    "generator",
    "window",
    "menu_item",
    "lookup",
    "project",
    "note",
];
pub(super) const STATES: [&str; 4] = ["loading", "empty", "scanning", "ready"];
pub(super) const FLAGS: [(&str, u32); 4] = [
    ("stale", FLASH_INDEX_FLAG_STALE),
    ("discarded", FLASH_INDEX_FLAG_DISCARDED),
    ("truncated", FLASH_INDEX_FLAG_TRUNCATED),
    ("unreachable", FLASH_INDEX_FLAG_UNREACHABLE),
];
pub(super) const ROOT_STATES: [&str; 6] = [
    "unread",
    "read",
    "unreachable",
    "missing",
    "blocked",
    "expired",
];
pub(super) const EVENTS: [&str; 7] = [
    "results",
    "results_stale",
    "settings_changed",
    "error",
    "index_progress",
    "shortcuts_dangling_changed",
    "account_changed",
];
pub(super) const CHANGE_KINDS: [&str; 5] =
    ["created", "removed", "renamed", "rescan_dir", "rescan_all"];
pub(super) const SETTING_KINDS: [&str; 7] = [
    "bool",
    "integer",
    "float",
    "string",
    "string_list",
    "string_map",
    "string_list_map",
];
pub(super) const CLIP_KINDS: [&str; 3] = ["text", "image", "files"];

pub(super) fn core_label(step: &Step) -> Result<usize, String> {
    match step.core.as_deref() {
        None | Some("a") => Ok(0),
        Some("b") => Ok(1),
        Some(other) => Err(format!("unknown core label {other:?}")),
    }
}

pub(super) fn index_of(list: &[&str], name: &str, what: &str) -> Result<u32, String> {
    list.iter()
        .position(|n| *n == name)
        .map(|p| u32::try_from(p).unwrap())
        .ok_or_else(|| format!("unknown {what} {name:?}"))
}

pub(super) fn flags_of(names: &[String]) -> Result<u32, String> {
    names.iter().try_fold(0, |acc, n| {
        FLAGS
            .iter()
            .find(|(f, _)| f == n)
            .map(|(_, b)| acc | b)
            .ok_or_else(|| format!("unknown flag {n:?}"))
    })
}

pub(super) fn scope_num(name: &str) -> Result<u32, String> {
    match name {
        "contacts" => Ok(41),
        "reminders" => Ok(42),
        "reminder_add" => Ok(43),
        "app_notes" => Ok(44),
        "app_note_create" => Ok(45),
        "emoji" => Ok(46),
        "downloads" => Ok(47),
        "recent_files" => Ok(48),
        "flash_notes" => Ok(49),
        "flash_tasks" => Ok(50),
        "folder_browse" => Ok(51),
        "large_files" => Ok(52),
        "git_repos" => Ok(53),
        "ssh_hosts" => Ok(54),
        "dev_tester" => Ok(55),
        _ => index_of(&SCOPES, name, "scope"),
    }
}

pub(super) fn record_kind_num(name: &str) -> Result<u16, String> {
    match name {
        "contact" => Ok(44),
        "reminder" => Ok(45),
        "app_note" => Ok(46),
        "emoji" => Ok(47),
        "bang" => Ok(48),
        "flash_note" => Ok(49),
        "flash_task" => Ok(50),
        "git_repo" => Ok(51),
        "ssh_host" => Ok(52),
        "dev_tester" => Ok(53),
        _ => u16::try_from(index_of(&RECORDS, name, "record kind")?)
            .map_err(|_| format!("record kind overflow for {name:?}")),
    }
}

pub(super) fn record_kind_name(kind: u16) -> &'static str {
    match kind {
        44 => "contact",
        45 => "reminder",
        46 => "app_note",
        47 => "emoji",
        48 => "bang",
        49 => "flash_note",
        50 => "flash_task",
        51 => "git_repo",
        52 => "ssh_host",
        53 => "dev_tester",
        _ => RECORDS.get(usize::from(kind)).copied().unwrap_or("unknown"),
    }
}

fn action_kind_name(kind: u32) -> &'static str {
    match kind {
        70 => "complete_reminder",
        71 => "reopen_reminder",
        72 => "add_reminder",
        73 => "show_app_note",
        74 => "create_app_note",
        75 => "clean_keyboard",
        76 => "open_flash_notes_window",
        77 => "quick_add_flash_task",
        _ => ACTIONS.get(kind as usize).copied().unwrap_or("?"),
    }
}

pub(super) fn event_kind(name: &str) -> Result<u32, String> {
    index_of(&EVENTS, name, "event kind").map(|i| i + 1)
}

pub(super) fn search_scope(step: &Step) -> Result<u32, String> {
    scope_num(step.scope.as_deref().unwrap_or("root"))
}

pub(super) fn key_kind(kind: Option<&str>) -> Result<u32, String> {
    match kind {
        Some("char") => Ok(FlashKeyKind::Char as u32),
        Some("backspace") => Ok(FlashKeyKind::Backspace as u32),
        Some("enter") => Ok(FlashKeyKind::Enter as u32),
        Some("other") => Ok(FlashKeyKind::Other as u32),
        k => Err(format!("unknown key kind {k:?}")),
    }
}

pub(super) fn clip_kind(kind: Option<&str>) -> Result<u32, String> {
    match kind {
        Some("text") => Ok(FlashClipKind::Text as u32),
        Some("image") => Ok(FlashClipKind::Image as u32),
        Some("files") => Ok(FlashClipKind::Files as u32),
        k => Err(format!("unknown copy kind {k:?}")),
    }
}

fn want_status(step: &Step) -> Result<Vec<u32>, String> {
    let e = step.expect.as_ref();
    if let Some(any) = e.and_then(|e| e.status_any.as_ref()) {
        return any.iter().map(|s| status_of(s)).collect();
    }
    Ok(vec![status_of(
        e.and_then(|e| e.status.as_deref()).unwrap_or("ok"),
    )?])
}

pub(crate) fn check_status(step: &Step, c: &Called) -> Out {
    let want = want_status(step)?;
    if !want.contains(&(c.status as u32)) {
        return Err(format!(
            "{}: status {} (message {:?}, details {:?}), expected {}",
            step.op,
            status_name(c.status),
            c.message,
            c.details,
            want.iter()
                .map(|s| bridge::STATUS_NAMES[*s as usize])
                .collect::<Vec<_>>()
                .join("|")
        ));
    }
    Ok(())
}

pub(super) fn ok(c: &Called) -> bool {
    c.status == FlashStatus::Ok
}

pub(crate) fn eq<T: PartialEq + std::fmt::Debug + ?Sized>(what: &str, got: &T, want: &T) -> Out {
    if got != want {
        return Err(format!("{what}: got {got:?}, expected {want:?}"));
    }
    Ok(())
}

pub(super) fn titles(b: &Block) -> Vec<String> {
    b.rows.iter().map(|r| r.title.clone()).collect()
}

pub(super) fn check_block(
    b: &Block,
    want: &BlockExpect,
    x: &dyn Fn(&str) -> Result<String, String>,
) -> Out {
    let got = titles(b);
    let expand_list = |v: &Option<Vec<String>>| -> Result<Option<Vec<String>>, String> {
        v.as_ref()
            .map(|v| v.iter().map(|s| x(s)).collect())
            .transpose()
    };
    if let Some(t) = want.top.as_deref().map(x).transpose()? {
        eq("top", &got.first(), &Some(&t))?;
    }
    if let Some(ts) = expand_list(&want.titles)?
        && (got.len() < ts.len() || &got[..ts.len()] != ts.as_slice())
    {
        return Err(format!("titles: got {got:?}, expected prefix {ts:?}"));
    }
    for c in expand_list(&want.contains)?.iter().flatten() {
        if !got.contains(c) {
            return Err(format!("contains: {c:?} not in {got:?}"));
        }
    }
    for a in expand_list(&want.absent)?.iter().flatten() {
        if got.contains(a) {
            return Err(format!("absent: {a:?} is in {got:?}"));
        }
    }
    if let Some(n) = want.count {
        eq("count", &got.len(), &(n as usize))?;
    }
    if let Some(rows) = &want.rows {
        check_rows(b, &got, rows, x)?;
    }
    Ok(())
}

fn check_rows(
    b: &Block,
    got: &[String],
    rows: &[RowExpect],
    x: &dyn Fn(&str) -> Result<String, String>,
) -> Out {
    for (i, want) in rows.iter().enumerate() {
        let Some(r) = b.rows.get(i) else {
            return Err(format!("rows: no row {i} in {got:?}"));
        };
        if let Some(t) = &want.title {
            eq(&format!("row {i} title"), &r.title, &x(t)?)?;
        }
        if let Some(t) = &want.subtitle {
            eq(&format!("row {i} subtitle"), &r.subtitle, &x(t)?)?;
        }
        if let Some(k) = &want.kind {
            eq(&format!("row {i} kind"), &r.kind, &record_kind_num(k)?)?;
        }
        if let Some(p) = want.plugin {
            eq(&format!("row {i} plugin"), &r.plugin, &p)?;
        }
        if let Some(a) = &want.accessory {
            eq(&format!("row {i} accessory"), &r.accessory, a)?;
        }
        if let Some(a) = &want.icon_key {
            eq(&format!("row {i} icon_key"), &r.icon_key, a)?;
        }
        if let Some(m) = &want.matches {
            eq(&format!("row {i} matches"), &r.matches, m)?;
        }
    }
    Ok(())
}

pub(super) fn decision_matches(want: &DecisionExpect, got: &(u32, u32, u32, u32, String)) -> Out {
    match want {
        DecisionExpect::Word(w) if w == "none" => {
            eq("decision", &got.0, &(FlashDecisionKind::None as u32))
        }
        DecisionExpect::Word(w) => Err(format!("unknown decision {w:?}")),
        DecisionExpect::Expand(x) => match x.kind.as_str() {
            "expand" => {
                let mode = match x.mode.as_str() {
                    "type" => FlashExpandMode::Type as u32,
                    "paste" => FlashExpandMode::Paste as u32,
                    m => return Err(format!("unknown mode {m:?}")),
                };
                eq(
                    "decision",
                    &(got.0, got.1, got.2, got.3, got.4.as_str()),
                    &(
                        FlashDecisionKind::Expand as u32,
                        x.erase,
                        x.cursor_back,
                        mode,
                        x.text.as_str(),
                    ),
                )
            }
            "expand_template" => eq(
                "decision",
                &(got.0, got.1, got.2, got.3, got.4.as_str()),
                &(
                    FlashDecisionKind::ExpandTemplate as u32,
                    x.erase,
                    0,
                    FlashExpandMode::None as u32,
                    x.text.as_str(),
                ),
            ),
            k => Err(format!("unknown decision kind {k:?}")),
        },
    }
}

/// `final_block_is_newest`: the newest query's block is the last one queued, and no older block
/// arrived after its first one.
pub(super) fn check_newest_last(blocks: &VecDeque<Block>, q: u64) -> Out {
    if blocks.back().map(|b| b.query_no) != Some(q) {
        return Err("a block arrived after the newest query's".into());
    }
    let first = blocks
        .iter()
        .filter(|b| b.query_no == q)
        .map(|b| b.seq)
        .min()
        .unwrap_or(0);
    if let Some(l) = late_older_block(blocks, q, first) {
        return Err(format!(
            "a block of query {} arrived after the newest query's",
            l.query_no
        ));
    }
    Ok(())
}

pub(super) fn check_id_min(c: &Called, id: i64, e: &Expect) -> Out {
    if let Some(min) = e.id_min
        && ok(c)
        && id < min
    {
        return Err(format!("id {id} is below {min}"));
    }
    Ok(())
}

impl Player<'_> {
    pub(super) fn check_action(&self, e: &Expect, action: &(u32, String)) -> Out {
        if let Some(a) = &e.action {
            eq("action kind", &action_kind_name(action.0), &a.kind.as_str())?;
            if let Some(arg) = &a.arg {
                eq("action arg", &action.1, &self.expand(arg)?)?;
            }
        }
        Ok(())
    }
}
