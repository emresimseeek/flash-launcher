//! Config file parsing, validation, snapshots and default file generation.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use super::schema::{CORE_SCHEMA, Schema, SettingDescriptor, UI_SCHEMA};
use super::value::{Table, Value, fragment};
use crate::abi::SettingKind;
use crate::error::Error;

/// The typed `[core]` section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoreSettings {
    /// Debug-level logging, applied live.
    pub developer_mode: bool,
    /// Whether opening an item teaches ranking; applied live.
    pub learning: bool,
}

/// The typed `[ui]` keys the core reads when building the empty window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiSettings {
    /// Whether the empty window shows suggestions.
    pub suggestions: bool,
    /// How many suggestions the empty window asks for when the request passes 0.
    pub suggestion_count: usize,
}

/// A key the file has but no schema declares: logged by path and line, never by value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Warning {
    /// `section` or `section.key`.
    pub key_path: String,
    /// 1-based line in the file.
    pub line: u32,
}

/// The effective settings of every known section: file values over defaults.
#[derive(Debug, Clone, PartialEq)]
pub struct SettingsSnapshot {
    // Shared with the cached defaults until the file sets a key of the section.
    sections: Vec<(&'static str, Arc<Table>)>,
    plugin_settings: Arc<BTreeMap<String, Table>>,
    core: CoreSettings,
    ui: UiSettings,
}

impl SettingsSnapshot {
    /// The effective value of `section.key` as a canonical TOML fragment (`"false"`, `"500"`,
    /// `["a", "b"]`); `None` for an unknown key.
    #[must_use]
    pub fn get(&self, key_path: &str) -> Option<String> {
        let (section, key) = key_path.split_once('.')?;
        self.section(section)?.get(key).map(fragment)
    }

    /// The effective values of one section.
    #[must_use]
    pub fn section(&self, name: &str) -> Option<&Table> {
        self.sections
            .iter()
            .find(|(s, _)| *s == name)
            .map(|(_, t)| t.as_ref())
    }

    /// The typed `[core]` section.
    #[must_use]
    pub fn core(&self) -> &CoreSettings {
        &self.core
    }

    /// The typed `[ui]` keys read by the core.
    #[must_use]
    pub fn ui(&self) -> &UiSettings {
        &self.ui
    }

    /// Raw stored `[plugin_settings."<id>"]` sub-tables, read without warning or schema validation.
    #[must_use]
    pub fn plugin_settings(&self) -> &BTreeMap<String, Table> {
        self.plugin_settings.as_ref()
    }
}

fn kind_name(kind: SettingKind) -> &'static str {
    match kind {
        SettingKind::Bool => "a boolean",
        SettingKind::Integer => "an integer",
        SettingKind::Float => "a number",
        SettingKind::String => "a string",
        SettingKind::StringList => "a list of strings",
        SettingKind::StringMap => "a table of strings",
        SettingKind::StringListMap => "a table of string lists",
    }
}

fn all_strings(items: &[Value]) -> bool {
    items.iter().all(Value::is_str)
}

/// `value` in the descriptor's kind, or why not. An integer is accepted for a float.
fn conform(kind: SettingKind, value: Value) -> Result<Value, &'static str> {
    use Value as V;
    match (kind, value) {
        (SettingKind::Bool, v @ V::Boolean(_))
        | (SettingKind::Integer, v @ V::Integer(_))
        | (SettingKind::Float, v @ V::Float(_))
        | (SettingKind::String, v @ V::String(_)) => Ok(v),
        #[expect(
            clippy::cast_precision_loss,
            reason = "a hand-written integer setting is far below 2^53"
        )]
        (SettingKind::Float, V::Integer(i)) => Ok(V::Float(i as f64)),
        (SettingKind::StringList, V::Array(items)) if all_strings(&items) => Ok(V::Array(items)),
        (SettingKind::StringMap, V::Table(table)) if table.values().all(V::is_str) => {
            Ok(V::Table(table))
        }
        (SettingKind::StringListMap, V::Table(table))
            if table
                .values()
                .all(|v| v.as_array().is_some_and(all_strings)) =>
        {
            Ok(V::Table(table))
        }
        (kind, _) => Err(kind_name(kind)),
    }
}

/// Checks one value against its descriptor; the error is the reason text without the value.
pub(super) fn validate(
    section: &str,
    desc: &SettingDescriptor,
    value: Value,
) -> Result<Value, String> {
    let value = conform(desc.kind, value)
        .map_err(|kind| format!("{section}.{} must be {kind}", desc.key))?;
    if let Some(check) = desc.check {
        check(&value).map_err(|why| format!("{section}.{}: {why}", desc.key))?;
    }
    Ok(value)
}

/// Checks whether `value` equals the descriptor's declared default value.
#[must_use]
pub fn is_default_value(desc: &SettingDescriptor, value: &Value) -> bool {
    parse_fragment(desc.default)
        .and_then(|v| conform(desc.kind, v).map_err(str::to_owned))
        .is_ok_and(|def| def == *value)
}

fn parse_fragment(text: &str) -> Result<Value, String> {
    let value: toml_edit::Value = text
        .parse()
        .map_err(|e: toml_edit::TomlError| e.message().to_owned())?;
    Ok(Value::from_edit(&value))
}

/// 1-based line and column (in chars) of byte `offset` in `text`.
fn line_col(text: &str, offset: usize) -> (u32, u32) {
    let mut end = offset.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let before = text.get(..end).unwrap_or("");
    // A plain byte count: the compiler vectorises it, where a `str` pattern search did not.
    let line = before.bytes().filter(|&b| b == b'\n').count() + 1;
    let column = before.rsplit('\n').next().map_or(0, |l| l.chars().count()) + 1;
    (
        u32::try_from(line).unwrap_or(u32::MAX),
        u32::try_from(column).unwrap_or(u32::MAX),
    )
}

fn invalid(text: &str, offset: usize, reason: String) -> Error {
    let (line, column) = line_col(text, offset);
    Error::ConfigInvalid {
        line,
        column,
        reason,
    }
}

/// Builds a `ConfigInvalid` error at the first invalid UTF-8 byte of `bytes`.
pub(super) fn not_utf8(bytes: &[u8], valid_up_to: usize) -> Error {
    let valid = std::str::from_utf8(bytes.get(..valid_up_to).unwrap_or_default()).unwrap_or("");
    invalid(valid, valid_up_to, "the file is not UTF-8".to_owned())
}

fn defaults(schemas: &[&'static Schema]) -> Result<Vec<(&'static str, Arc<Table>)>, Error> {
    let mut sections = Vec::with_capacity(schemas.len());
    for schema in schemas {
        sections.push((schema.section, schema_defaults(schema)?));
    }
    Ok(sections)
}

/// One schema's validated defaults, parsed once per process: a schema is `'static` and
/// never changes, and parsing every default fragment again on each file parse was a third of
/// the parse cost.
fn schema_defaults(schema: &'static Schema) -> Result<Arc<Table>, Error> {
    // Keyed by address: a `'static` schema is never freed, so an address names one schema for the
    // whole process. A handful of entries, so a linear scan.
    static CACHE: Mutex<Vec<(usize, Arc<Table>)>> = Mutex::new(Vec::new());
    let key = std::ptr::from_ref(schema).addr();
    let mut cache = crate::sync::lock(&CACHE);
    if let Some((_, table)) = cache.iter().find(|(k, _)| *k == key) {
        return Ok(Arc::clone(table));
    }
    let mut table = Table::new();
    for desc in schema.settings {
        let value = parse_fragment(desc.default)
            .and_then(|v| validate(schema.section, desc, v))
            .map_err(|why| Error::Internal {
                message: format!("default of {}.{}: {why}", schema.section, desc.key),
            })?;
        table.insert(desc.key.to_owned(), value);
    }
    let table = Arc::new(table);
    cache.push((key, Arc::clone(&table)));
    Ok(table)
}

/// Where one section's header and each of its values start in the file (byte offsets).
type Places = (Option<usize>, Vec<(&'static str, usize)>);

/// Parses and validates a whole config file.
///
/// A syntax error, a wrong kind or a failed check is [`Error::ConfigInvalid`] with the 1-based
/// line and column of the value. Unknown sections and keys are returned as warnings.
pub fn parse(
    text: &str,
    schemas: &[&'static Schema],
) -> Result<(SettingsSnapshot, Vec<Warning>), Error> {
    let doc = toml_edit::Document::parse(text).map_err(|e| syntax_error(text, &e))?;
    read(doc.as_table(), text, schemas)
}

pub(super) fn syntax_error(text: &str, e: &toml_edit::TomlError) -> Error {
    let at = e.span().map_or(0, |s| s.start);
    invalid(text, at, e.message().trim().to_owned())
}

/// The snapshot of a parsed document. `text` is the document's source, for line numbers; a
/// document edited in memory has no spans, and its positions all read as the file's start.
pub(super) fn read(
    root: &toml_edit::Table,
    text: &str,
    schemas: &[&'static Schema],
) -> Result<(SettingsSnapshot, Vec<Warning>), Error> {
    let mut sections = defaults(schemas)?;
    let mut plugin_settings: BTreeMap<String, Table> = BTreeMap::new();
    let mut warnings = Vec::new();
    // Where each section's header and each of its values start, for section checks.
    let mut places: Vec<Places> = schemas.iter().map(|_| (None, Vec::new())).collect();
    // In key order, as toml's sorted tables gave them, so the first error reported and the order
    // of the warnings stay what they were before the switch to toml_edit.
    let mut names: Vec<&str> = root.iter().map(|(name, _)| name).collect();
    names.sort_unstable();
    for name in names {
        // One hash lookup for key and item: the parse walks every key of a lived-in file.
        let Some((name_key, item)) = root.get_key_value(name) else {
            continue;
        };
        let name_at = start_of(name_key.span());
        if name == "plugin_settings" {
            read_plugin_settings_section(item, &mut plugin_settings);
            continue;
        }
        let Some(index) = schemas.iter().position(|s| s.section == name) else {
            warnings.push(Warning {
                key_path: name.to_owned(),
                line: line_col(text, name_at).0,
            });
            continue;
        };
        if let Some(place) = places.get_mut(index) {
            place.0 = Some(name_at);
        }
        let Some(table) = item.as_table_like() else {
            return Err(invalid(
                text,
                start_of(item.span()),
                format!("[{name}] must be a table"),
            ));
        };
        let schema = schemas[index];
        let mut keys: Vec<&str> = table.iter().map(|(key, _)| key).collect();
        keys.sort_unstable();
        for key in keys {
            let Some((key_item, value)) = table.get_key_value(key) else {
                continue;
            };
            let key_at = start_of(key_item.span());
            let Some(desc) = schema.settings.iter().find(|d| d.key == key) else {
                warnings.push(Warning {
                    key_path: format!("{name}.{key}"),
                    line: line_col(text, key_at).0,
                });
                continue;
            };
            let at = value.span().map_or(key_at, |s| s.start);
            let Some(raw) = Value::from_item(value) else {
                continue;
            };
            let value = validate(name, desc, raw).map_err(|why| invalid(text, at, why))?;
            if let Some((_, effective)) = sections.get_mut(index) {
                Arc::make_mut(effective).insert(desc.key.to_owned(), value);
            }
            if let Some(place) = places.get_mut(index) {
                place.1.push((desc.key, at));
            }
        }
    }
    for ((schema, (_, effective)), (header, keys)) in schemas.iter().zip(&sections).zip(&places) {
        let Some(check) = schema.check else {
            continue;
        };
        if let Err((key, why)) = check(effective) {
            let at = keys
                .iter()
                .find(|(k, _)| *k == key)
                .map(|(_, at)| *at)
                .or(*header)
                .unwrap_or(0);
            return Err(invalid(
                text,
                at,
                format!("{}.{key}: {why}", schema.section),
            ));
        }
    }
    // Read by hand rather than through `typed`: the kinds are already checked, and building a
    // toml_edit table for a handful of typed fields on every parse cost more than the rest.
    let core = core_settings(&sections)?;
    let ui = ui_settings(&sections)?;
    Ok((
        SettingsSnapshot {
            sections,
            plugin_settings: Arc::new(plugin_settings),
            core,
            ui,
        },
        warnings,
    ))
}

fn read_plugin_settings_section(
    item: &toml_edit::Item,
    out: &mut std::collections::BTreeMap<String, Table>,
) {
    let Some(table) = item.as_table_like() else {
        return;
    };
    for (plugin_id, sub_item) in table.iter() {
        let Some(sub_table) = sub_item.as_table_like() else {
            continue;
        };
        let mut map = Table::new();
        for (k, v) in sub_table.iter() {
            if let Some(val) = Value::from_item(v) {
                map.insert(k.to_owned(), val);
            }
        }
        out.insert(plugin_id.to_owned(), map);
    }
}

fn section_or_defaults<'a>(
    sections: &'a [(&'static str, Arc<Table>)],
    schema: &'static Schema,
    fallback: &'a mut Option<Arc<Table>>,
) -> Result<&'a Table, Error> {
    if let Some((_, table)) = sections.iter().find(|(s, _)| *s == schema.section) {
        return Ok(table.as_ref());
    }
    Ok(&**fallback.insert(schema_defaults(schema)?))
}

fn bool_in(table: &Table, section: &str, key: &str) -> Result<bool, Error> {
    table
        .get(key)
        .and_then(Value::as_bool)
        .ok_or_else(|| Error::Internal {
            message: format!("missing boolean default {section}.{key}"),
        })
}

fn usize_in(table: &Table, section: &str, key: &str) -> Result<usize, Error> {
    table
        .get(key)
        .and_then(Value::as_integer)
        .and_then(|n| usize::try_from(n).ok())
        .ok_or_else(|| Error::Internal {
            message: format!("missing integer default {section}.{key}"),
        })
}

fn core_settings(sections: &[(&'static str, Arc<Table>)]) -> Result<CoreSettings, Error> {
    let mut fallback = None;
    let table = section_or_defaults(sections, &CORE_SCHEMA, &mut fallback)?;
    Ok(CoreSettings {
        developer_mode: bool_in(table, CORE_SCHEMA.section, "developer_mode")?,
        learning: bool_in(table, CORE_SCHEMA.section, "learning")?,
    })
}

fn ui_settings(sections: &[(&'static str, Arc<Table>)]) -> Result<UiSettings, Error> {
    let mut fallback = None;
    let table = section_or_defaults(sections, &UI_SCHEMA, &mut fallback)?;
    Ok(UiSettings {
        suggestions: bool_in(table, UI_SCHEMA.section, "suggestions")?,
        suggestion_count: usize_in(table, UI_SCHEMA.section, "suggestion_count")?,
    })
}

fn start_of(span: Option<std::ops::Range<usize>>) -> usize {
    span.map_or(0, |s| s.start)
}

/// The commented default file written on first run: every key commented out under
/// its doc line, so a later default change still reaches users who never touched the key.
#[must_use]
pub fn default_file(schemas: &[&'static Schema]) -> String {
    let mut out = String::from(
        "# flash settings. Hand edits apply live, a moment after you save.\n\
         # Every key below shows its default; remove the leading \"# \" to change it.\n",
    );
    for schema in schemas {
        out.push('\n');
        out.push('[');
        out.push_str(schema.section);
        out.push_str("]\n");
        for desc in schema.settings {
            out.push_str("# ");
            out.push_str(desc.doc);
            out.push_str("\n# ");
            out.push_str(desc.key);
            out.push_str(" = ");
            out.push_str(desc.default);
            out.push('\n');
        }
    }
    out
}
