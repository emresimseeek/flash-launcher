//! Plain comparable setting values and conversions to/from `toml_edit`.

use std::collections::BTreeMap;

use serde::de::{DeserializeOwned, IntoDeserializer};

use super::parse::syntax_error;
use crate::error::Error;

/// A setting value as the core keeps it: plain data, no formatting, comparable.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// A string.
    String(String),
    /// An integer.
    Integer(i64),
    /// A float.
    Float(f64),
    /// A boolean.
    Boolean(bool),
    /// An offset or local date-time, date or time.
    Datetime(toml_edit::Datetime),
    /// An array.
    Array(Vec<Value>),
    /// An inline table, a `[a.b]` table, or the keys of a dotted key path.
    Table(Table),
}

/// A table of values. Sorted, so a fragment of a table always prints its keys in one order.
pub type Table = BTreeMap<String, Value>;

impl Value {
    /// The string, if this is one.
    #[must_use]
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::String(s) => Some(s),
            _ => None,
        }
    }

    /// The integer, if this is one.
    #[must_use]
    pub fn as_integer(&self) -> Option<i64> {
        match self {
            Value::Integer(i) => Some(*i),
            _ => None,
        }
    }

    /// The float, if this is one.
    #[must_use]
    pub fn as_float(&self) -> Option<f64> {
        match self {
            Value::Float(f) => Some(*f),
            _ => None,
        }
    }

    /// The boolean, if this is one.
    #[must_use]
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Boolean(b) => Some(*b),
            _ => None,
        }
    }

    /// The items, if this is an array.
    #[must_use]
    pub fn as_array(&self) -> Option<&[Value]> {
        match self {
            Value::Array(items) => Some(items),
            _ => None,
        }
    }

    /// The table, if this is one.
    #[must_use]
    pub fn as_table(&self) -> Option<&Table> {
        match self {
            Value::Table(table) => Some(table),
            _ => None,
        }
    }

    /// Whether this is a string.
    #[must_use]
    pub fn is_str(&self) -> bool {
        matches!(self, Value::String(_))
    }

    /// The value at `key` when this is a table.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.as_table().and_then(|t| t.get(key))
    }

    pub(crate) fn from_edit(value: &toml_edit::Value) -> Value {
        match value {
            toml_edit::Value::String(s) => Value::String(s.value().clone()),
            toml_edit::Value::Integer(i) => Value::Integer(*i.value()),
            toml_edit::Value::Float(f) => Value::Float(*f.value()),
            toml_edit::Value::Boolean(b) => Value::Boolean(*b.value()),
            toml_edit::Value::Datetime(d) => Value::Datetime(*d.value()),
            toml_edit::Value::Array(items) => {
                Value::Array(items.iter().map(Value::from_edit).collect())
            }
            toml_edit::Value::InlineTable(table) => Value::Table(
                table
                    .iter()
                    .map(|(k, v)| (k.to_owned(), Value::from_edit(v)))
                    .collect(),
            ),
        }
    }

    pub(super) fn from_item(item: &toml_edit::Item) -> Option<Value> {
        match item {
            toml_edit::Item::None => None,
            toml_edit::Item::Value(value) => Some(Value::from_edit(value)),
            toml_edit::Item::Table(table) => Some(Value::Table(table_of(table.iter()))),
            toml_edit::Item::ArrayOfTables(tables) => Some(Value::Array(
                tables
                    .iter()
                    .map(|t| Value::Table(table_of(t.iter())))
                    .collect(),
            )),
        }
    }
}

fn table_of<'a>(items: impl Iterator<Item = (&'a str, &'a toml_edit::Item)>) -> Table {
    items
        .filter_map(|(k, v)| Value::from_item(v).map(|v| (k.to_owned(), v)))
        .collect()
}

/// A whole TOML document as values, with no schema applied: what the quality and replay sets
/// read their files with. A syntax error is [`Error::ConfigInvalid`] with its line and column.
pub fn read_document(text: &str) -> Result<Table, Error> {
    let doc = toml_edit::Document::parse(text).map_err(|e| syntax_error(text, &e))?;
    Ok(table_of(doc.as_table().iter()))
}

/// A section's effective values read into its serde struct: the struct
/// sees the same data a TOML deserializer would, through `toml_edit::de`.
pub fn typed<T: DeserializeOwned>(values: &Table) -> Result<T, Error> {
    let value = to_edit(&Value::Table(values.clone()));
    T::deserialize(value.into_deserializer()).map_err(|e| Error::Internal {
        message: format!("reading a section: {}", e.message()),
    })
}

/// `value` as a canonical TOML fragment: no comments or padding, standard spacing.
#[must_use]
pub fn fragment(value: &Value) -> String {
    let mut edit = to_edit(value);
    edit.decor_mut().clear();
    edit.to_string()
}

fn to_edit(value: &Value) -> toml_edit::Value {
    match value {
        Value::String(s) => s.as_str().into(),
        Value::Integer(i) => (*i).into(),
        Value::Float(f) => (*f).into(),
        Value::Boolean(b) => (*b).into(),
        Value::Datetime(d) => (*d).into(),
        Value::Array(items) => items
            .iter()
            .map(to_edit)
            .collect::<toml_edit::Array>()
            .into(),
        Value::Table(table) => table
            .iter()
            .map(|(k, v)| (k.as_str(), to_edit(v)))
            .collect::<toml_edit::InlineTable>()
            .into(),
    }
}
