//! Scenario format 1 (tests/scenarios/README.md): typed structs that reject unknown
//! fields, wrong types and duplicate keys, a per-op table of allowed fields and expect keys, and
//! the placeholder expander.

use std::collections::BTreeMap;

use serde::Deserialize;

/// One area file.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct File {
    pub format: u32,
    pub area: String,
    pub scenarios: Vec<Scenario>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scenario {
    pub name: String,
    pub doc: String,
    #[serde(default)]
    pub review: bool,
    pub tree: Option<Tree>,
    pub config_toml: Option<String>,
    pub steps: Vec<Step>,
}

/// A JSON string (UTF-8) or `{"hex": "ff41"}` for bytes that need not be UTF-8.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum Text {
    Utf8(String),
    Hex(Hex),
    Repeat(Repeat),
}

/// `{"repeat": "a", "times": 10485761}`: a long text without a long JSON string.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Repeat {
    pub repeat: String,
    pub times: u32,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hex {
    pub hex: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tree {
    #[serde(default)]
    pub files: Vec<String>,
    #[serde(default)]
    pub dirs: Vec<String>,
    #[serde(default)]
    pub packages: Vec<String>,
    pub generate: Option<Generate>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Generate {
    pub dirs: u32,
    pub files_per_dir: u32,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct App {
    pub stable_id: Text,
    pub name: Text,
    #[serde(default)]
    pub alt_names: Vec<Text>,
    pub launch: Text,
    pub icon_key: Option<Text>,
    pub modified_ms: Option<i64>,
    /// The file the reveal entry shows; absent is empty, an app with nothing to reveal.
    pub reveal_path: Option<Text>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    pub kind: String,
    #[serde(default)]
    pub path: Option<Text>,
    pub old_path: Option<Text>,
    #[serde(default)]
    pub is_dir: bool,
}

/// `(app_id, x, y, width, height)` entry in a `window_layout_save` scenario step.
pub type DraftWindowTuple = (String, f64, f64, f64, f64);

/// An id given as a number or as a bound `$name`.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum IdRef {
    Number(i64),
    Name(String),
}

/// Every field any op may carry; [`check_fields`] limits them per op.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub op: String,
    #[serde(rename = "as")]
    pub bind: Option<String>,
    pub core: Option<String>,
    pub label: Option<String>,
    pub expect: Option<Expect>,
    pub decimal_separator: Option<String>,
    pub fallbacks: Option<bool>,
    pub seed_web_searches: Option<bool>,
    pub app_actions: Option<bool>,
    pub file_actions: Option<bool>,
    pub clip_actions: Option<bool>,
    pub media_commands: Option<bool>,
    pub app_commands: Option<bool>,
    pub hidden_files_command: Option<bool>,
    pub dark_mode_command: Option<bool>,
    pub settings_panes: Option<bool>,
    pub processes: Option<bool>,
    pub audio_devices: Option<bool>,
    pub timers: Option<bool>,
    pub selected_text: Option<bool>,
    pub source: Option<String>,
    pub turkish: Option<bool>,
    pub not_editable: Option<bool>,
    pub windows: Option<bool>,
    pub window_layouts: Option<bool>,
    pub row_controls: Option<bool>,
    pub dev_tools: Option<bool>,
    pub color_picker: Option<bool>,
    pub open_windows: Option<bool>,
    pub tertiary_key: Option<bool>,
    pub snippet_templates: Option<bool>,
    pub menu_items: Option<bool>,
    pub lookups: Option<bool>,
    pub calc_history: Option<bool>,
    pub icon_key: Option<String>,
    pub link_entries: Option<bool>,
    pub integrations: Option<bool>,
    pub contacts: Option<bool>,
    pub reminders: Option<bool>,
    pub app_notes: Option<bool>,
    pub app_note_create: Option<bool>,
    pub emoji: Option<bool>,
    pub small_wins: Option<bool>,
    pub notes: Option<bool>,
    pub pack16_a: Option<bool>,
    pub today: Option<i32>,
    pub now_minute: Option<u32>,
    pub default_list: Option<Text>,
    pub default_folder: Option<Text>,
    pub host_services: Option<bool>,
    pub integration_home: Option<String>,
    pub url: Option<Text>,
    pub status: Option<String>,
    pub result: Option<String>,
    pub term: Option<String>,
    pub from_name: Option<String>,
    pub to_name: Option<String>,
    pub random_key: Option<String>,
    pub at_ms: Option<i64>,
    pub utc_offset_s: Option<i32>,
    pub words: Option<String>,
    pub unrecorded: Option<bool>,
    pub rgba: Option<String>,
    pub screens: Option<Vec<[f64; 9]>>,
    pub window: Option<[f64; 4]>,
    pub token: Option<u64>,
    pub command: Option<String>,
    pub layout_id: Option<serde_json::Value>,
    pub entry: Option<u32>,
    pub anchor: Option<String>,
    pub width: Option<(f64, String)>,
    pub height: Option<(f64, String)>,
    pub offset_x: Option<(f64, String)>,
    pub offset_y: Option<(f64, String)>,
    pub others: Option<String>,
    pub draft_windows: Option<Vec<DraftWindowTuple>>,
    pub pinned: Option<bool>,
    pub clip_kinds: Option<Vec<String>>,
    pub fill_rows: Option<u32>,
    pub timeout_ms: Option<u32>,
    pub plus_ms: Option<i64>,
    pub plus_days: Option<i64>,
    pub path: Option<Text>,
    pub text: Option<Text>,
    pub hex: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub toml: Option<Text>,
    pub section: Option<String>,
    pub apps: Option<Vec<App>>,
    pub fixture: Option<String>,
    pub added: Option<Vec<App>>,
    pub removed: Option<Vec<Text>>,
    pub kind: Option<String>,
    pub html: Option<Text>,
    pub rtf: Option<Text>,
    pub png: Option<String>,
    pub paths: Option<Vec<Text>>,
    pub paths_times: Option<u32>,
    pub source_app: Option<Text>,
    pub ch: Option<String>,
    pub changes: Option<Vec<Change>>,
    pub cursor: Option<u64>,
    pub priority: Option<String>,
    pub combo: Option<Text>,
    pub scope: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
    pub blocks: Option<u8>,
    pub superseded: Option<bool>,
    pub query: Option<String>,
    pub block: Option<String>,
    pub row: Option<u32>,
    pub title: Option<String>,
    pub pick: Option<String>,
    pub key: Option<Text>,
    pub value: Option<Text>,
    pub index: Option<u32>,
    pub name: Option<Text>,
    pub url_template: Option<Text>,
    pub id: Option<IdRef>,
    pub item_key: Option<Text>,
    pub alias: Option<Text>,
    pub keyword: Option<Text>,
    pub mode: Option<String>,
    pub before_plus_ms: Option<i64>,
    pub items: Option<u32>,
    #[serde(rename = "match")]
    pub matching: Option<Match>,
    pub events: Option<Vec<String>>,
    pub count: Option<u32>,
    pub threads: Option<Vec<Vec<Step>>>,
    pub repeat: Option<u32>,
    pub calls: Option<Vec<Step>>,
    pub then_free: Option<bool>,
    pub case: Option<String>,
    pub sql: Option<String>,
    pub rows: Option<u32>,
    pub suggestion_limit: Option<u32>,
    pub whats_new: Option<bool>,
    pub position: Option<u32>,
    pub edit: Option<String>,
    pub plugin: Option<String>,
    pub records: Option<Vec<serde_json::Value>>,
    pub time_zone: Option<String>,
    pub hour_cycle: Option<u32>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Match {
    pub section: Option<String>,
    pub status: Option<String>,
    pub message_contains: Option<String>,
    pub details_contains: Option<String>,
    pub state: Option<String>,
    pub flags: Option<Vec<String>>,
    pub aliases: Option<u32>,
    pub hotkeys: Option<u32>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActionExpect {
    pub kind: String,
    pub arg: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RowExpect {
    pub title: Option<String>,
    pub subtitle: Option<String>,
    pub kind: Option<String>,
    pub plugin: Option<u16>,
    pub accessory: Option<String>,
    pub icon_key: Option<String>,
    pub matches: Option<Vec<[u16; 2]>>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BlockExpect {
    pub top: Option<String>,
    pub titles: Option<Vec<String>>,
    pub contains: Option<Vec<String>>,
    pub absent: Option<Vec<String>>,
    pub count: Option<u32>,
    pub rows: Option<Vec<RowExpect>>,
}

/// A key decision: `"none"` or an expansion.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum DecisionExpect {
    Word(String),
    Expand(ExpandExpect),
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExpandExpect {
    pub kind: String,
    pub erase: u32,
    #[serde(default)]
    pub cursor_back: u32,
    #[serde(default)]
    pub mode: String,
    pub text: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OkTotal {
    pub labels: Vec<String>,
    pub count: u32,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SnippetExpect {
    pub keyword: String,
    #[serde(default)]
    pub flags: Vec<String>,
}

/// Every expect key any op may carry; [`check_fields`] limits them per op.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Expect {
    pub status: Option<String>,
    pub status_any: Option<Vec<String>>,
    // search
    pub top: Option<String>,
    pub titles: Option<Vec<String>>,
    pub contains: Option<Vec<String>>,
    pub absent: Option<Vec<String>>,
    pub count: Option<u32>,
    pub rows: Option<Vec<RowExpect>>,
    pub absent_kinds: Option<Vec<String>>,
    pub first: Option<BlockExpect>,
    // activate, hotkey_fired
    pub action: Option<ActionExpect>,
    pub arg_as: Option<String>,
    // setting_get / setting_describe
    pub value: Option<String>,
    pub key: Option<String>,
    pub kind: Option<String>,
    pub default: Option<String>,
    // lists
    pub names: Option<Vec<String>>,
    pub keywords: Option<Vec<String>>,
    pub snippets: Option<Vec<SnippetExpect>>,
    pub alias_pairs: Option<Vec<[String; 2]>>,
    pub hotkey_pairs: Option<Vec<[String; 2]>>,
    // clip_get
    pub text: Option<String>,
    pub formats: Option<Vec<String>>,
    pub has_image: Option<bool>,
    pub has_html: Option<bool>,
    pub has_rtf: Option<bool>,
    pub source_app: Option<String>,
    pub removed: Option<u64>,
    pub id_min: Option<i64>,
    // files
    pub skipped: Option<u32>,
    pub state: Option<String>,
    pub entries: Option<u64>,
    pub entries_min: Option<u64>,
    pub flags: Option<Vec<String>>,
    pub screen: Option<u32>,
    pub frame: Option<[f64; 4]>,
    pub cursor: Option<u64>,
    pub skipped_total: Option<u64>,
    pub skipped_min: Option<u64>,
    pub state_any: Option<Vec<String>>,
    // shortcuts_dangling
    pub aliases: Option<u32>,
    pub hotkeys: Option<u32>,
    // abi
    pub abi_version: Option<u32>,
    pub build_version: Option<String>,
    // keys
    pub last: Option<DecisionExpect>,
    pub others: Option<String>,
    pub decision: Option<DecisionExpect>,
    // hooks, parallel
    pub statuses: Option<Vec<String>>,
    pub all_ok: Option<bool>,
    pub ok_total: Option<OkTotal>,
    pub allowed_statuses: Option<BTreeMap<String, Vec<String>>>,
    pub final_block_is_newest: Option<bool>,
    // config_file
    pub lines: Option<Vec<String>>,
    pub no_lines: Option<Vec<String>>,
    pub line_count: Option<Vec<LineCount>>,
    pub same_as: Option<String>,
    // fault checks
    pub exists: Option<Vec<String>>,
    pub missing: Option<Vec<String>>,
    // account
    pub account_state: Option<String>,
    pub account_reason: Option<String>,
    pub account_flags: Option<Vec<String>>,
    pub host_calls: Option<u32>,
    pub matching_files: Option<FileCount>,
    pub rows_on_disk: Option<RowsOnDisk>,
    pub unchanged: Option<bool>,
    // home (the parts of the empty window), search (`[results, files, fallbacks]`), pin_list
    pub sections: Option<SectionsExpect>,
    // fallback_list: `[item_key, hidden]` per entry, in list order (`entries` is index_status's
    // count)
    pub fallback_entries: Option<Vec<(String, bool)>>,
    // disabled_list: `[item_key, missing]` per entry, in config order.
    pub disabled_entries: Option<Vec<(String, bool)>>,
    // root_sources: `[name, title, off]` per entry, in registry order.
    pub sources: Option<Vec<(String, String, bool)>>,
    // query_history: recent root search texts, newest first.
    pub texts: Option<Vec<String>>,
    pub keys: Option<Vec<String>>,
    // row_actions: `[kind, pick, key, modifiers, flags]` per entry, or `{ "macos": [...], "windows": [...] }`
    pub actions: Option<ActionsExpect>,
    // row_action_shortcuts: `[key, modifiers]` pairs the list must hold, in any order
    pub shortcuts: Option<Vec<[u32; 2]>>,
    // index_roots: `[path, state]` per root, in config order
    pub roots: Option<Vec<[String; 2]>>,
    // plugin_list: `[id, state, flags]` per installed plugin, in `[plugins] local` order
    pub plugins: Option<Vec<(String, String, Vec<String>)>>,
    // timer_list: `[kind, state, short_text]` per active item, in end order
    pub timers: Option<Vec<(u32, u32, String)>>,
    // snippet_render
    pub cursor_at: Option<u32>,
    pub mode: Option<String>,
    // links
    pub scope: Option<String>,
    pub item_key: Option<String>,
    pub link: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LineCount {
    pub prefix: String,
    pub count: u32,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileCount {
    pub dir: String,
    pub prefix: String,
    pub count: u32,
}

/// Expected `row_actions`: one list for both OSes, or per-OS lists when keys or entries differ.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum ActionsExpect {
    All(Vec<[u32; 5]>),
    PerOs {
        macos: Vec<[u32; 5]>,
        windows: Vec<[u32; 5]>,
    },
}

/// A search block's `[results, files, fallbacks]` (optional 4th: `pinned`), or a home block's parts.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum SectionsExpect {
    Search(Vec<u32>),
    Home(HomeParts),
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HomeParts {
    pub flash_rows: u32,
    pub pinned: u32,
    pub suggested: u32,
    /// Only with `fill_rows`; absent means not checked.
    pub commands: Option<u32>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RowsOnDisk {
    pub table: String,
    pub count: i64,
}

#[path = "format_ops.rs"]
mod ops;

pub use self::ops::OPS;

/// The ops allowed inside `parallel` threads.
pub const PARALLEL_OPS: &[&str] = &[
    "search",
    "keys",
    "key",
    "copy",
    "setting_get",
    "setting_set",
    "shortcuts_dangling",
    "index_status",
    "flush",
    "snippet_add",
    "alias_add",
    "apps_sync",
    "apps_changed",
    "files_changed",
    "index_scan",
    "activate",
];

/// The calls allowed inside an `on_next_event` hook.
pub const HOOK_OPS: &[&str] = &[
    "search",
    "activate",
    "setting_get",
    "setting_set",
    "flush",
    "key",
    "shortcuts_dangling",
    "index_status",
    "index_scan",
    "clip_get",
    "poll_search_until_cancelled",
];

macro_rules! present {
    ($s:expr, $($f:ident),*) => {{
        let mut v: Vec<&'static str> = Vec::new();
        $( if $s.$f.is_some() { v.push(stringify!($f)); } )*
        v
    }};
}

fn step_fields(s: &Step) -> Vec<&'static str> {
    let mut v = present!(
        s,
        decimal_separator,
        timeout_ms,
        plus_ms,
        plus_days,
        path,
        text,
        hex,
        from,
        to,
        toml,
        section,
        apps,
        fixture,
        added,
        removed,
        kind,
        html,
        rtf,
        png,
        paths,
        paths_times,
        source_app,
        ch,
        changes,
        cursor,
        priority,
        combo,
        scope,
        limit,
        offset,
        blocks,
        superseded,
        query,
        block,
        row,
        title,
        pick,
        key,
        value,
        index,
        name,
        url_template,
        id,
        item_key,
        alias,
        keyword,
        mode,
        before_plus_ms,
        items,
        events,
        count,
        threads,
        repeat,
        calls,
        then_free,
        case,
        sql,
        rows,
        suggestion_limit,
        whats_new,
        position,
        selected_text,
        source,
        turkish,
        not_editable,
        time_zone,
        hour_cycle,
        contacts,
        reminders,
        app_notes,
        app_note_create,
        emoji,
        small_wins,
        notes,
        pack16_a,
        today,
        now_minute,
        default_list,
        default_folder,
        host_services
    );
    if s.matching.is_some() {
        v.push("match");
    }
    v
}

/// Refuses a field or expect key the op does not take, so a typo is never a silent no-op.
/// Expect keys come straight from the raw JSON object so the list can never drift from `Expect`.
pub fn check_fields(step: &Step, raw_step: &serde_json::Value, at: &str) -> Result<(), String> {
    let Some((_, fields, expects)) = OPS.iter().find(|(op, _, _)| *op == step.op) else {
        return Err(format!("{at}: unknown op {:?}", step.op));
    };
    for f in step_fields(step) {
        if !fields.contains(&f) {
            return Err(format!("{at}: op {:?} takes no field {f:?}", step.op));
        }
    }
    if let Some(map) = raw_step
        .get("expect")
        .and_then(serde_json::Value::as_object)
    {
        for key in map.keys() {
            // Every op accepts `expect.status`, so it is not listed per op in `OPS`.
            if key != "status" && !expects.contains(&key.as_str()) {
                return Err(format!("{at}: op {:?} takes no expect.{key}", step.op));
            }
        }
    }
    let raw_threads = raw_step
        .get("threads")
        .and_then(serde_json::Value::as_array);
    for (t, thread) in step.threads.iter().flatten().enumerate() {
        let raw_thread = raw_threads
            .and_then(|ts| ts.get(t))
            .and_then(serde_json::Value::as_array);
        for (i, s) in thread.iter().enumerate() {
            if !PARALLEL_OPS.contains(&s.op.as_str()) {
                return Err(format!(
                    "{at}.threads[{t}][{i}]: {:?} not allowed here",
                    s.op
                ));
            }
            let raw_inner = raw_thread
                .and_then(|arr| arr.get(i))
                .unwrap_or(&serde_json::Value::Null);
            check_fields(s, raw_inner, &format!("{at}.threads[{t}][{i}]"))?;
        }
    }
    let raw_calls = raw_step.get("calls").and_then(serde_json::Value::as_array);
    for (i, s) in step.calls.iter().flatten().enumerate() {
        if !HOOK_OPS.contains(&s.op.as_str()) {
            return Err(format!("{at}.calls[{i}]: {:?} not allowed in a hook", s.op));
        }
        let raw_inner = raw_calls
            .and_then(|arr| arr.get(i))
            .unwrap_or(&serde_json::Value::Null);
        check_fields(s, raw_inner, &format!("{at}.calls[{i}]"))?;
    }
    Ok(())
}

/// Whether a scenario is played by Rust only: it has a `fault` step.
pub fn is_rust_only(s: &Scenario) -> bool {
    s.steps.iter().any(|st| st.op == "fault")
}

/// After a config disk op, a no-event check of settings, error or dangling events needs a
/// `wait_event` or a `config_settle` first.
pub fn check_settle_rule(s: &Scenario) -> Result<(), String> {
    let mut dirty = false;
    for (i, st) in s.steps.iter().enumerate() {
        let touches_config =
            |p: &Option<Text>| matches!(p, Some(Text::Utf8(p)) if p.ends_with("config.toml"));
        match st.op.as_str() {
            "write_config" => dirty = true,
            "write_file" | "remove_path" if touches_config(&st.path) => dirty = true,
            "rename_path"
                if st
                    .from
                    .as_deref()
                    .is_some_and(|p| p.ends_with("config.toml"))
                    || st.to.as_deref().is_some_and(|p| p.ends_with("config.toml")) =>
            {
                dirty = true;
            }
            "wait_event" | "config_settle" => dirty = false,
            "expect_no_event" | "expect_events"
                if dirty
                    && matches!(
                        st.kind.as_deref(),
                        Some("settings_changed" | "error" | "shortcuts_dangling_changed")
                    ) =>
            {
                return Err(format!(
                    "{}: step {i}: a no-event check after a config.toml disk op needs a config_settle or wait_event first",
                    s.name
                ));
            }
            _ => {}
        }
    }
    Ok(())
}

/// Parses one area file strictly and checks every scenario's shape.
pub fn load(text: &str, file: &str) -> Result<File, String> {
    let raw: serde_json::Value = serde_json::from_str(text).map_err(|e| format!("{file}: {e}"))?;
    let parsed: File = serde_json::from_str(text).map_err(|e| format!("{file}: {e}"))?;
    if parsed.format != 1 {
        return Err(format!("{file}: format {} is not 1", parsed.format));
    }
    let raw_scenarios = raw.get("scenarios").and_then(serde_json::Value::as_array);
    for (si, s) in parsed.scenarios.iter().enumerate() {
        let ok_name = s.name.split('.').count() >= 2
            && s.name.split('.').all(|p| {
                !p.is_empty()
                    && p.bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
            });
        if !ok_name {
            return Err(format!(
                "{file}: scenario name {:?} is not dotted lower snake_case",
                s.name
            ));
        }
        if s.doc.trim().is_empty() {
            return Err(format!("{file}: {}: empty doc", s.name));
        }
        let raw_steps = raw_scenarios
            .and_then(|arr| arr.get(si))
            .and_then(|v| v.get("steps"))
            .and_then(serde_json::Value::as_array);
        for (i, st) in s.steps.iter().enumerate() {
            let raw_step = raw_steps
                .and_then(|arr| arr.get(i))
                .unwrap_or(&serde_json::Value::Null);
            check_fields(st, raw_step, &format!("{}: step {i}", s.name))?;
            if st.op == "parallel" {
                let keyed = st
                    .threads
                    .iter()
                    .flatten()
                    .filter(|t| t.iter().any(|s| s.op == "key" || s.op == "keys"))
                    .count();
                if keyed > 1 {
                    return Err(format!(
                        "{}: step {i}: key and keys may run on one thread only (flash.h flash_key_typed)",
                        s.name
                    ));
                }
            }
        }
        check_settle_rule(s)?;
    }
    Ok(parsed)
}

/// Expands `${data}`, `${data_b}`, `${root}`, `${sep}`, `${rep}` and `$name` bound values.
pub fn expand(
    text: &str,
    vars: &BTreeMap<&str, String>,
    bound: &dyn Fn(&str) -> Option<String>,
) -> Result<String, String> {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('$') {
        out.push_str(&rest[..at]);
        let tail = &rest[at + 1..];
        if let Some(inner) = tail.strip_prefix('{') {
            let end = inner
                .find('}')
                .ok_or_else(|| format!("unclosed placeholder in {text:?}"))?;
            let name = &inner[..end];
            let value = vars
                .get(name)
                .ok_or_else(|| format!("unknown placeholder ${{{name}}} in {text:?}"))?;
            out.push_str(value);
            rest = &inner[end + 1..];
        } else {
            let len = tail
                .bytes()
                .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
                .count();
            if len == 0 {
                out.push('$');
                rest = tail;
                continue;
            }
            let name = &tail[..len];
            let value =
                bound(name).ok_or_else(|| format!("unknown bound name ${name} in {text:?}"))?;
            out.push_str(&value);
            rest = &tail[len..];
        }
    }
    out.push_str(rest);
    Ok(out)
}

pub use super::hex;

#[cfg(test)]
#[path = "format_tests.rs"]
mod tests;
