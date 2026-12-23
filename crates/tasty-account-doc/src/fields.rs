//! Reading and writing the values of a section with the common rules of docs/spec/sections.md.

use std::ops::RangeInclusive;

use toml_edit::{Array, ArrayOfTables, InlineTable, Item, Table, TableLike, Value};

use crate::error::{DropReason, Dropped, Problem, SectionError, ValueKind};
use crate::platform::Target;

pub(crate) type Result<T> = std::result::Result<T, SectionError>;

/// What reading a section noted besides its values.
pub(crate) struct Notes<'t> {
    pub target: &'t Target<'t>,
    pub dropped: Vec<Dropped>,
    pub defaulted: Vec<String>,
}

impl<'t> Notes<'t> {
    pub fn new(target: &'t Target<'t>) -> Self {
        Self {
            target,
            dropped: Vec::new(),
            defaulted: Vec::new(),
        }
    }

    pub fn drop_value(&mut self, path: impl Into<String>, kind: ValueKind, reason: DropReason) {
        self.dropped.push(Dropped {
            path: path.into(),
            kind,
            reason,
        });
    }
}

/// `path.key`, with the key quoted when TOML needs it.
pub(crate) fn join(path: &str, key: &str) -> String {
    let bare = !key.is_empty()
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    if bare {
        format!("{path}.{key}")
    } else {
        format!("{path}.{key:?}")
    }
}

/// A value that one TOML value holds.
pub(crate) trait Field: Sized {
    fn read(item: &Item, path: &str) -> Result<Self>;
    fn write(&self) -> Value;
}

fn typed<T>(value: Option<T>, path: &str, expected: &'static str) -> Result<T> {
    value.ok_or_else(|| SectionError::new(path, Problem::WrongType { expected }))
}

impl Field for bool {
    fn read(item: &Item, path: &str) -> Result<Self> {
        typed(item.as_bool(), path, "a boolean")
    }
    fn write(&self) -> Value {
        (*self).into()
    }
}

impl Field for i64 {
    fn read(item: &Item, path: &str) -> Result<Self> {
        typed(item.as_integer(), path, "an integer")
    }
    fn write(&self) -> Value {
        (*self).into()
    }
}

impl Field for u32 {
    fn read(item: &Item, path: &str) -> Result<Self> {
        Self::try_from(i64::read(item, path)?)
            .map_err(|_| SectionError::new(path, Problem::OutOfRange))
    }
    fn write(&self) -> Value {
        i64::from(*self).into()
    }
}

/// Every real number outside `plugin_settings` is 32-bit in the apps.
impl Field for f32 {
    fn read(item: &Item, path: &str) -> Result<Self> {
        let wide = item
            .as_float()
            .or_else(|| item.as_integer().map(|n| n as f64));
        let value = typed(wide, path, "a number")? as Self;
        if value.is_finite() {
            // Adding zero turns -0.0 into 0.0.
            Ok(value + 0.0)
        } else {
            Err(SectionError::new(path, Problem::OutOfRange))
        }
    }
    fn write(&self) -> Value {
        // The shortest decimal that reads back as the same 32-bit value: 0.1, not 0.10000000149.
        self.to_string()
            .parse()
            .unwrap_or_else(|_| f64::from(*self))
            .into()
    }
}

/// Reads a real number from 0 to 1. The value has to be in range before and after it becomes 32-bit.
pub(crate) fn unit_number(item: &Item, path: &str) -> Result<f32> {
    let number = f32::read(item, path)?;
    let wide = item.as_float().unwrap_or_else(|| f64::from(number));
    if (0.0..=1.0).contains(&wide) && (0.0..=1.0).contains(&number) {
        Ok(number)
    } else {
        Err(SectionError::new(path, Problem::OutOfRange))
    }
}

impl Field for String {
    fn read(item: &Item, path: &str) -> Result<Self> {
        typed(item.as_str(), path, "a string").map(str::to_owned)
    }
    fn write(&self) -> Value {
        self.as_str().into()
    }
}

impl<T: Field> Field for Vec<T> {
    fn read(item: &Item, path: &str) -> Result<Self> {
        // `[[a]]` is an array too, but no list read here holds tables.
        typed(item.as_array(), path, "a list")?
            .iter()
            .enumerate()
            .map(|(i, v)| T::read(&Item::Value(v.clone()), &format!("{path}[{i}]")))
            .collect()
    }
    fn write(&self) -> Value {
        Value::Array(self.iter().map(Field::write).collect())
    }
}

/// The keys of one table. Tracks the keys that were asked for, so that [`Fields::finish`] can
/// report the rest as unknown.
pub(crate) struct Fields<'a> {
    table: &'a dyn TableLike,
    path: String,
    known: Vec<&'static str>,
}

impl<'a> Fields<'a> {
    pub fn new(table: &'a dyn TableLike, path: impl Into<String>) -> Self {
        Self {
            table,
            path: path.into(),
            known: Vec::new(),
        }
    }

    pub fn from_item(item: &'a Item, path: impl Into<String>) -> Result<Self> {
        let path = path.into();
        let table = typed(item.as_table_like(), &path, "a table")?;
        Ok(Self::new(table, path))
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn path_of(&self, key: &str) -> String {
        join(&self.path, key)
    }

    pub fn error(&self, key: &str, problem: Problem) -> SectionError {
        SectionError::new(self.path_of(key), problem)
    }

    pub fn get(&mut self, key: &'static str) -> Option<&'a Item> {
        self.known.push(key);
        self.table.get(key)
    }

    pub fn has(&self, key: &str) -> bool {
        self.table.contains_key(key)
    }

    /// Every entry, for tables whose keys are data.
    pub fn entries(&self) -> impl Iterator<Item = (&'a str, &'a Item)> + use<'a> {
        self.table.iter()
    }

    pub fn optional<T: Field>(&mut self, key: &'static str) -> Result<Option<T>> {
        let path = self.path_of(key);
        self.get(key).map(|item| T::read(item, &path)).transpose()
    }

    pub fn required<T: Field>(&mut self, key: &'static str) -> Result<T> {
        self.optional(key)?
            .ok_or_else(|| self.error(key, Problem::Missing))
    }

    pub fn or_default<T: Field>(
        &mut self,
        key: &'static str,
        default: T,
        notes: &mut Notes<'_>,
    ) -> Result<T> {
        Ok(self.optional(key)?.unwrap_or_else(|| {
            notes.defaulted.push(self.path_of(key));
            default
        }))
    }

    /// Like [`Self::or_default`] for an integer that has to be in a range.
    pub fn number(
        &mut self,
        key: &'static str,
        range: RangeInclusive<i64>,
        default: Option<i64>,
        notes: &mut Notes<'_>,
    ) -> Result<i64> {
        let value = match default {
            Some(default) => self.or_default(key, default, notes)?,
            None => self.required(key)?,
        };
        if range.contains(&value) {
            Ok(value)
        } else {
            Err(self.error(key, Problem::OutOfRange))
        }
    }

    pub fn table(&mut self, key: &'static str) -> Result<Option<Fields<'a>>> {
        let path = self.path_of(key);
        self.get(key)
            .map(|item| Fields::from_item(item, path))
            .transpose()
    }

    /// A list of tables, written as `[[key]]` or as an array of inline tables.
    pub fn tables(&mut self, key: &'static str) -> Result<Option<Vec<Fields<'a>>>> {
        let path = self.path_of(key);
        let Some(item) = self.get(key) else {
            return Ok(None);
        };
        let at = |i: usize| format!("{path}[{i}]");
        let list = match item {
            Item::ArrayOfTables(tables) => tables
                .iter()
                .enumerate()
                .map(|(i, t)| Fields::new(t, at(i)))
                .collect(),
            Item::Value(Value::Array(values)) => values
                .iter()
                .enumerate()
                .map(|(i, v)| {
                    let table = typed(v.as_inline_table(), &at(i), "a table")?;
                    Ok(Fields::new(table, at(i)))
                })
                .collect::<Result<_>>()?,
            _ => return typed(None, &path, "a list of tables"),
        };
        Ok(Some(list))
    }

    /// Reports every key that was not asked for as unknown.
    pub fn finish(self, notes: &mut Notes<'_>) {
        for (key, _) in self.table.iter() {
            if !self.known.contains(&key) {
                notes.drop_value(
                    self.path_of(key),
                    ValueKind::UnknownKey,
                    DropReason::Unknown,
                );
            }
        }
    }
}

pub(crate) fn put(table: &mut Table, key: &str, value: Value) {
    table.insert(key, Item::Value(value));
}

pub(crate) fn put_optional<T: Field>(table: &mut Table, key: &str, value: Option<&T>) {
    if let Some(value) = value {
        put(table, key, value.write());
    }
}

/// Writes `[[key]]` tables, or `key = []` when there are none.
pub(crate) fn put_tables(table: &mut Table, key: &str, tables: Vec<Table>) {
    let item = if tables.is_empty() {
        Item::Value(Array::new().into())
    } else {
        Item::ArrayOfTables(tables.into_iter().collect::<ArrayOfTables>())
    };
    table.insert(key, item);
}

pub(crate) fn inline<const N: usize>(entries: [(&str, Value); N]) -> InlineTable {
    entries.into_iter().collect()
}

/// A field that holds one of a fixed set of strings.
macro_rules! string_enum {
    ($(#[$meta:meta])* pub enum $name:ident {
        $($(#[$vmeta:meta])* $variant:ident = $text:literal,)*
    }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum $name {
            $($(#[$vmeta])* $variant,)*
        }

        impl $name {
            /// Every value.
            pub const ALL: &'static [Self] = &[$(Self::$variant),*];

            /// The string used in a document.
            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $text,)*
                }
            }

            /// The value with this document string.
            pub fn from_name(name: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|v| v.as_str() == name)
            }
        }

        impl $crate::fields::Field for $name {
            fn read(
                item: &toml_edit::Item,
                path: &str,
            ) -> std::result::Result<Self, $crate::error::SectionError> {
                let text = <String as $crate::fields::Field>::read(item, path)?;
                Self::from_name(&text).ok_or_else(|| {
                    $crate::error::SectionError::new(path, $crate::error::Problem::NotAllowed)
                })
            }
            fn write(&self) -> toml_edit::Value {
                self.as_str().into()
            }
        }
    };
}
pub(crate) use string_enum;

/// A table of plain keys: those with a default, and those whose absence has a meaning.
macro_rules! flat_table {
    ($(#[$meta:meta])* pub struct $name:ident {
        $($(#[$fmeta:meta])* $field:ident: $ty:ty = $default:expr $(, if $check:expr)?;)*
        $(@optional {
            $($(#[$ometa:meta])* $ofield:ident: $oty:ty $(, if $ocheck:expr)?;)*
        })?
    }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq)]
        pub struct $name {
            $($(#[$fmeta])* pub $field: $ty,)*
            $($($(#[$ometa])* pub $ofield: Option<$oty>,)*)?
        }

        impl Default for $name {
            fn default() -> Self {
                Self {
                    $($field: $default,)*
                    $($($ofield: None,)*)?
                }
            }
        }

        impl $name {
            #[allow(unused_variables)]
            pub(crate) fn read_flat(
                fields: &mut $crate::fields::Fields<'_>,
                notes: &mut $crate::fields::Notes<'_>,
            ) -> $crate::fields::Result<Self> {
                let default = Self::default();
                Ok(Self {
                    $($field: {
                        let value: $ty =
                            fields.or_default(stringify!($field), default.$field, notes)?;
                        $($crate::fields::check(fields, stringify!($field), &value, $check)?;)?
                        value
                    },)*
                    $($($ofield: {
                        let value: Option<$oty> = fields.optional(stringify!($ofield))?;
                        $(if let Some(value) = &value {
                            $crate::fields::check(fields, stringify!($ofield), value, $ocheck)?;
                        })?
                        value
                    },)*)?
                })
            }

            pub(crate) fn write_flat(&self) -> toml_edit::Table {
                let mut table = toml_edit::Table::new();
                $($crate::fields::put(
                    &mut table,
                    stringify!($field),
                    $crate::fields::Field::write(&self.$field),
                );)*
                $($($crate::fields::put_optional(
                    &mut table,
                    stringify!($ofield),
                    self.$ofield.as_ref(),
                );)*)?
                table
            }
        }
    };
}
pub(crate) use flat_table;

pub(crate) fn check<T>(
    fields: &Fields<'_>,
    key: &str,
    value: &T,
    in_range: fn(&T) -> bool,
) -> Result<()> {
    if in_range(value) {
        Ok(())
    } else {
        Err(fields.error(key, Problem::OutOfRange))
    }
}
