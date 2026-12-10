//! Generated markdown tables inside `sdk/docs/*.md` delimited by
//! `<!-- flash:table <kind> <name> -->` ... `<!-- /flash:table -->`, plus the TypeScript version
//! pin check between `flash-plugin-check` and `sdk/package.json`.

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use flash_plugin_check::{RULES, SCRIPT_KEYS, TYPESCRIPT_VERSION};
use flash_plugin_protocol::Limits;
use flash_plugin_protocol::limits::{
    ACTIONS_PER_ROW, CLIP_TEXT_BYTES, MANIFEST_BYTES, PATH_BYTES, QUERY_TEXT_BYTES,
    QUERY_TEXT_MULTILINE_BYTES, ROW_ID_BYTES, ROWS_PER_REPLY, RUN_DATA_BYTES, RUN_ID_BYTES,
    TEXT_BYTES, URL_BYTES,
};
use serde_json::Value;

const OPEN_PREFIX: &str = "<!-- flash:table ";
const OPEN_SUFFIX: &str = " -->";
const CLOSE_TAG: &str = "<!-- /flash:table -->";

/// Verifies that `sdk/package.json`'s `devDependencies.typescript` matches `TYPESCRIPT_VERSION`.
pub fn check_typescript_pin(root: &Path) -> Result<(), String> {
    let pkg_path = root.join("sdk/package.json");
    let text = fs::read_to_string(&pkg_path).map_err(|e| format!("sdk/package.json: {e}"))?;
    let value: Value = serde_json::from_str(&text).map_err(|e| format!("sdk/package.json: {e}"))?;
    let pinned = value
        .get("devDependencies")
        .and_then(|d| d.get("typescript"))
        .and_then(Value::as_str)
        .ok_or("sdk/package.json: missing devDependencies.typescript")?;
    if pinned != TYPESCRIPT_VERSION {
        return Err(format!(
            "sdk/package.json pins typescript {pinned}, but flash-plugin-check pins {TYPESCRIPT_VERSION}"
        ));
    }
    Ok(())
}

/// Reads every `sdk/docs/*.md` (other than fully generated `api.md`) and returns its filled text
/// when it contains at least one table marker.
pub fn doc_outputs(
    root: &Path,
    messages: &Value,
    plugin: &Value,
) -> Result<Vec<(PathBuf, String)>, String> {
    let dir = root.join("sdk/docs");
    let mut paths: Vec<PathBuf> = fs::read_dir(&dir)
        .map_err(|e| format!("sdk/docs: {e}"))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.extension().is_some_and(|e| e == "md") && p.file_name().is_some_and(|n| n != "api.md")
        })
        .collect();
    paths.sort();

    let mut out = Vec::new();
    for path in paths {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or("non-UTF-8 doc file name")?;
        let raw = fs::read_to_string(&path).map_err(|e| format!("sdk/docs/{name}: {e}"))?;
        let text = raw.replace('\r', "");
        if !text.contains(OPEN_PREFIX) {
            continue;
        }
        let filled = fill_markers(&text, name, messages, plugin)?;
        out.push((PathBuf::from(format!("sdk/docs/{name}")), filled));
    }
    Ok(out)
}

/// Expands all `<!-- flash:table ... -->` markers in `text`.
pub fn fill_markers(
    text: &str,
    source_name: &str,
    messages: &Value,
    plugin: &Value,
) -> Result<String, String> {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open_start) = rest.find(OPEN_PREFIX) {
        out.push_str(&rest[..open_start]);
        let after_prefix = &rest[open_start + OPEN_PREFIX.len()..];
        let Some(open_end) = after_prefix.find(OPEN_SUFFIX) else {
            return Err(format!("{source_name}: malformed flash:table opening tag"));
        };
        let args = after_prefix[..open_end].trim();
        let after_open = &after_prefix[open_end + OPEN_SUFFIX.len()..];
        let Some(close_start) = after_open.find(CLOSE_TAG) else {
            return Err(format!("{source_name}: unclosed flash:table `{args}`"));
        };
        let table = render_marker(args, source_name, messages, plugin)?;
        let _ = write!(
            out,
            "{OPEN_PREFIX}{args}{OPEN_SUFFIX}\n{table}\n{CLOSE_TAG}"
        );
        rest = &after_open[close_start + CLOSE_TAG.len()..];
    }
    out.push_str(rest);
    Ok(out)
}

fn render_marker(
    args: &str,
    source_name: &str,
    messages: &Value,
    plugin: &Value,
) -> Result<String, String> {
    let parts: Vec<&str> = args.split_whitespace().collect();
    if parts.len() != 2 {
        return Err(format!("{source_name}: invalid marker `{args}`"));
    }
    match (parts[0], parts[1]) {
        ("fields", name) => render_fields(name, source_name, messages, plugin),
        ("variants", name) => render_variants(name, source_name, messages, plugin),
        ("limits", "author") => Ok(render_author_limits()),
        ("rules", "check") => Ok(render_check_rules()),
        ("script-keys", "header") => Ok(render_script_keys()),
        _ => Err(format!("{source_name}: unknown table marker `{args}`")),
    }
}

fn find_schema<'a>(name: &str, messages: &'a Value, plugin: &'a Value) -> Option<&'a Value> {
    if name == "PluginManifest" || name == "Manifest" {
        return Some(plugin);
    }
    messages
        .get("$defs")
        .and_then(|d| d.get(name))
        .or_else(|| plugin.get("$defs").and_then(|d| d.get(name)))
}

fn render_fields(
    name: &str,
    source_name: &str,
    messages: &Value,
    plugin: &Value,
) -> Result<String, String> {
    let schema = find_schema(name, messages, plugin)
        .ok_or_else(|| format!("{source_name}: unknown schema type `{name}`"))?;
    let props = schema
        .get("properties")
        .and_then(Value::as_object)
        .ok_or_else(|| format!("{source_name}: `{name}` has no properties"))?;
    let required: Vec<&str> = schema
        .get("required")
        .and_then(Value::as_array)
        .map_or_else(Vec::new, |r| r.iter().filter_map(Value::as_str).collect());

    let mut out = String::from("| Field | Type | Required | Meaning |\n|---|---|---|---|\n");
    for (key, prop) in props {
        let req = if required.contains(&key.as_str()) {
            "yes"
        } else {
            "no"
        };
        let ty = inline_type(prop);
        let desc = prop
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("")
            .replace('|', "\\|");
        let _ = writeln!(out, "| `{key}` | `{ty}` | {req} | {desc} |");
    }
    Ok(out.trim_end_matches('\n').to_owned())
}

fn render_variants(
    name: &str,
    source_name: &str,
    messages: &Value,
    plugin: &Value,
) -> Result<String, String> {
    let schema = find_schema(name, messages, plugin)
        .ok_or_else(|| format!("{source_name}: unknown schema type `{name}`"))?;
    let members = schema
        .get("oneOf")
        .and_then(Value::as_array)
        .ok_or_else(|| format!("{source_name}: `{name}` is not a oneOf"))?;

    let mut out = String::from("| Kind | Fields | Meaning |\n|---|---|---|\n");
    for member in members {
        let props = member.get("properties").and_then(Value::as_object);
        let tag = props
            .and_then(|p| p.get("kind"))
            .and_then(|k| k.get("const"))
            .and_then(Value::as_str)
            .unwrap_or("?");
        let fields = props.map_or_else(String::new, |p| {
            p.keys()
                .filter(|k| k.as_str() != "kind")
                .map(|k| format!("`{k}`"))
                .collect::<Vec<_>>()
                .join(", ")
        });
        let desc = member
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("")
            .replace('|', "\\|");
        let _ = writeln!(out, "| `{tag}` | {fields} | {desc} |");
    }
    Ok(out.trim_end_matches('\n').to_owned())
}

fn render_author_limits() -> String {
    let l = Limits::default();
    let rows = [
        (
            "Startup timeout",
            format!("{} s", l.start.as_secs()),
            "Spawn to `start` reply",
        ),
        (
            "Soft query deadline",
            format!("{} s", l.soft.as_secs()),
            "Query to rows or `loading`",
        ),
        (
            "Loading query cap",
            format!("{} s", l.loading_cap.as_secs()),
            "Query after `loading` before `cancel`",
        ),
        (
            "Cancel grace",
            format!("{} s", l.grace.as_secs()),
            "Wait after `cancel` before kill",
        ),
        (
            "Action timeout",
            format!("{} s", l.action.as_secs()),
            "`run` action before `cancel`",
        ),
        (
            "Script run timeout",
            format!("{} s", l.script_run.as_secs()),
            "One-shot script command before kill",
        ),
        (
            "Idle timeout",
            format!("{} s", l.idle.as_secs()),
            "Idle plugin process shutdown",
        ),
        (
            "Max plugin.json size",
            format!("{} KiB", MANIFEST_BYTES / 1024),
            "Largest manifest read",
        ),
        (
            "Max rows per reply",
            ROWS_PER_REPLY.to_string(),
            "Rows kept per query reply",
        ),
        (
            "Max actions per row",
            ACTIONS_PER_ROW.to_string(),
            "Actions kept per row",
        ),
        (
            "Max text field",
            format!("{} KiB", TEXT_BYTES / 1024),
            "Title, subtitle, accessory, action title",
        ),
        (
            "Max row id",
            format!("{ROW_ID_BYTES} B"),
            "Rows with longer ids are dropped",
        ),
        (
            "Max query text",
            format!("{QUERY_TEXT_BYTES} B"),
            "Query and `setQuery` text cap",
        ),
        (
            "Max multiline query text",
            format!("{} KiB", QUERY_TEXT_MULTILINE_BYTES / 1024),
            "Query text cap in a scope whose latest reply set `multiline`",
        ),
        (
            "Max URL",
            format!("{} KiB", URL_BYTES / 1024),
            "`openUrl` URL cap",
        ),
        (
            "Max path",
            format!("{PATH_BYTES} B"),
            "`openFile` / `revealFile` path cap",
        ),
        (
            "Max clipboard text",
            format!("{} KiB", CLIP_TEXT_BYTES / 1024),
            "`copyText` / `pasteText` cap",
        ),
        (
            "Max run id / data",
            format!("{RUN_ID_BYTES} B / {} KiB", RUN_DATA_BYTES / 1024),
            "`run` action id and JSON payload",
        ),
    ];
    let mut out = String::from("| Limit | Value | Meaning |\n|---|---|---|\n");
    for (name, val, meaning) in rows {
        let _ = writeln!(out, "| {name} | {val} | {meaning} |");
    }
    out.trim_end_matches('\n').to_owned()
}

fn render_check_rules() -> String {
    let mut out = String::from("| Rule | Severity | Where | When |\n|---|---|---|---|\n");
    for rule in RULES {
        let _ = writeln!(
            out,
            "| `{}` | {} | {} | {} |",
            rule.id,
            rule.severity.as_str(),
            rule.scope.as_str(),
            rule.when.replace('|', "\\|")
        );
    }
    out.trim_end_matches('\n').to_owned()
}

fn render_script_keys() -> String {
    let mut out = String::from("| Key | Required | Value |\n|---|---|---|\n");
    for key in SCRIPT_KEYS {
        let req = if key.required { "yes" } else { "no" };
        let _ = writeln!(out, "| `{}` | {} | {} |", key.key, req, key.value);
    }
    out.trim_end_matches('\n').to_owned()
}

fn inline_type(schema: &Value) -> String {
    if let Some(target) = schema.get("$ref").and_then(Value::as_str) {
        return target.strip_prefix("#/$defs/").unwrap_or(target).to_owned();
    }
    if let Some(c) = schema.get("const") {
        return c.to_string();
    }
    if let Some(any) = schema.get("anyOf").and_then(Value::as_array) {
        return any
            .iter()
            .map(inline_type)
            .collect::<Vec<_>>()
            .join(" \\| ");
    }
    match schema.get("type") {
        Some(Value::String(s)) if s == "array" => {
            let item = schema
                .get("items")
                .map_or_else(|| "unknown".to_owned(), inline_type);
            format!("{item}[]")
        }
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(arr)) => arr
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(" \\| "),
        _ => "unknown".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{messages_schema, plugin_schema};

    #[test]
    fn unknown_and_unclosed_markers_fail() {
        let m = messages_schema();
        let p = plugin_schema();
        assert!(
            fill_markers(
                "<!-- flash:table nope foo --><!-- /flash:table -->",
                "t.md",
                &m,
                &p
            )
            .is_err()
        );
        assert!(
            fill_markers("<!-- flash:table rules check -->\nno close", "t.md", &m, &p).is_err()
        );
    }

    #[test]
    fn planted_stale_table_differs_from_filled() {
        let m = messages_schema();
        let p = plugin_schema();
        let stale =
            "# Check\n<!-- flash:table rules check -->\nstale content\n<!-- /flash:table -->\n";
        let filled = fill_markers(stale, "check.md", &m, &p).unwrap();
        assert_ne!(filled, stale);
        assert!(filled.contains("`folder/empty`"));
        assert!(filled.contains("`ts/TS<code>`"));
    }
}
