use toml_edit::{InlineTable, Table, Value};

use super::Body;
use super::icons::{Icon, UserSvg, read_svgs, write_svgs};
use crate::error::{DropReason, Problem, ValueKind};
use crate::fields::{Field, Fields, Notes, Result, put};
use crate::token::KeyToken;

/// The `key_remote` section: the grid of the key remote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyRemote {
    /// The number of rows (1 to 5).
    pub rows: u32,
    /// The number of columns (1 to 6).
    pub cols: u32,
    /// One entry per cell in reading order, `None` for an empty cell.
    pub keys: Vec<Option<RemoteKey>>,
    /// The SVGs the keys use.
    pub icons: Vec<UserSvg>,
}

/// One key of the key remote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteKey {
    /// The keys it sends.
    pub key: KeyToken,
    /// Its picture instead of the picture of the key.
    pub icon: Option<Icon>,
}

/// Reads a token and drops it when the target does not know it.
pub(super) fn known_token(text: &str, path: &str, notes: &mut Notes<'_>) -> Option<KeyToken> {
    let target = notes.target;
    let reason = match text.parse::<KeyToken>() {
        Ok(token) if token.is_double_tap() && !target.platform.is_desktop() => {
            DropReason::NotOnThisPlatform
        }
        Ok(token) if target.knows_key.is_none_or(|knows| knows(&token)) => return Some(token),
        _ => DropReason::Unknown,
    };
    notes.drop_value(path, ValueKind::KeyToken, reason);
    None
}

impl Body for KeyRemote {
    fn read(mut fields: Fields<'_>, notes: &mut Notes<'_>) -> Result<Self> {
        let rows = fields.number("rows", 1..=5, None, notes)?;
        let cols = fields.number("cols", 1..=6, None, notes)?;
        let cells = fields
            .tables("keys")?
            .ok_or_else(|| fields.error("keys", Problem::Missing))?;
        let expected = usize::try_from(rows * cols).unwrap_or_default();
        if cells.len() != expected {
            return Err(fields.error("keys", Problem::WrongLength { expected }));
        }
        let mut keys = Vec::with_capacity(expected);
        for mut cell in cells {
            let text: Option<String> = cell.optional("key")?;
            let icon = Icon::read(&mut cell, notes)?;
            let key = match text {
                Some(text) => known_token(&text, &cell.path_of("key"), notes),
                None if icon.is_some() => return Err(cell.error("key", Problem::Missing)),
                None => None,
            };
            cell.finish(notes);
            keys.push(key.map(|key| RemoteKey { key, icon }));
        }
        let used = keys.iter().flatten().filter_map(|k| k.icon.as_ref());
        let icons = read_svgs(&mut fields, used, notes)?;
        fields.finish(notes);
        Ok(Self {
            rows: u32::try_from(rows).unwrap_or_default(),
            cols: u32::try_from(cols).unwrap_or_default(),
            keys,
            icons,
        })
    }

    fn write(&self) -> Table {
        let mut table = Table::new();
        put(&mut table, "rows", self.rows.write());
        put(&mut table, "cols", self.cols.write());
        let cells = self.keys.iter().map(|key| {
            let mut cell = InlineTable::new();
            if let Some(key) = key {
                cell.insert("key", key.key.to_string().into());
                if let Some(icon) = &key.icon {
                    cell.insert("icon", icon.write());
                }
            }
            Value::InlineTable(cell)
        });
        put(&mut table, "keys", Value::Array(cells.collect()));
        write_svgs(&mut table, &self.icons);
        table
    }
}
