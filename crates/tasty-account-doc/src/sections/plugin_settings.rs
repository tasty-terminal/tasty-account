use std::collections::BTreeMap;

use toml_edit::{Item, Table, Value};

use super::Body;
use crate::error::{Problem, SectionError};
use crate::fields::{Fields, Notes, Result, join, put};

/// The `plugin_settings` section: the settings of each plugin, by plugin id and setting name.
///
/// Values of plugins that are not installed are kept. Whether a value fits the plugin is decided
/// when the plugin is used.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PluginSettings {
    /// Setting values by plugin id, then by setting name.
    pub plugins: BTreeMap<String, BTreeMap<String, PluginValue>>,
}

/// The value of one plugin setting. Integers and real numbers stay apart.
#[derive(Debug, Clone, PartialEq)]
pub enum PluginValue {
    /// A flag.
    Bool(bool),
    /// An integer.
    Integer(i64),
    /// A finite real number.
    Float(f64),
    /// A text.
    String(String),
}

fn read_value(item: &Item, path: &str) -> Result<PluginValue> {
    match item {
        Item::Value(Value::Boolean(v)) => Ok(PluginValue::Bool(*v.value())),
        Item::Value(Value::Integer(v)) => Ok(PluginValue::Integer(*v.value())),
        Item::Value(Value::Float(v)) if v.value().is_finite() => Ok(PluginValue::Float(*v.value())),
        Item::Value(Value::Float(_)) => Err(SectionError::new(path, Problem::OutOfRange)),
        Item::Value(Value::String(v)) => Ok(PluginValue::String(v.value().clone())),
        _ => Err(SectionError::new(
            path,
            Problem::WrongType {
                expected: "a boolean, a number or a string",
            },
        )),
    }
}

impl Body for PluginSettings {
    fn read(fields: Fields<'_>, _notes: &mut Notes<'_>) -> Result<Self> {
        let mut plugins = BTreeMap::new();
        for (id, item) in fields.entries() {
            let plugin = Fields::from_item(item, fields.path_of(id))?;
            let settings: Result<BTreeMap<_, _>> = plugin
                .entries()
                .map(|(name, item)| Ok((name.to_owned(), read_value(item, &plugin.path_of(name))?)))
                .collect();
            plugins.insert(id.to_owned(), settings?);
        }
        Ok(Self { plugins })
    }

    fn write(&self) -> Table {
        let mut table = Table::new();
        for (id, settings) in &self.plugins {
            let mut plugin = Table::new();
            for (name, value) in settings {
                let value = match value {
                    PluginValue::Bool(v) => (*v).into(),
                    PluginValue::Integer(v) => (*v).into(),
                    PluginValue::Float(v) => (*v).into(),
                    PluginValue::String(v) => v.as_str().into(),
                };
                put(&mut plugin, name, value);
            }
            table.insert(id, Item::Table(plugin));
        }
        table
    }

    fn repair(&mut self) -> Vec<String> {
        let mut changed = Vec::new();
        for (id, settings) in &mut self.plugins {
            settings.retain(|name, value| {
                let keep = !matches!(value, PluginValue::Float(v) if !v.is_finite());
                if !keep {
                    // `join` quotes each part; the id is the first part here.
                    let path = join("", id);
                    changed.push(join(path.trim_start_matches('.'), name));
                }
                keep
            });
        }
        changed
    }
}
