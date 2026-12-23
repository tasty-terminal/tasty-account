//! Icons and user SVGs shared by the Android sections.

use std::collections::BTreeSet;

use toml_edit::{Item, Table, Value};

use crate::error::{DropReason, Problem, ValueKind};
use crate::fields::{Field, Fields, Notes, Result, inline, put, put_tables};

/// The largest SVG a document holds, in bytes of UTF-8.
pub const MAX_SVG_BYTES: usize = 262_144;

/// The picture of a button or key.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Icon {
    /// An icon of the app, by name.
    App(String),
    /// A user SVG, by its [`UserSvg::id`] in the same section.
    User(String),
}

/// An SVG the user added. The id has a meaning inside its section only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserSvg {
    /// The name icons use: 1 to 64 ASCII letters, digits, `-`, `_` and `.`.
    pub id: String,
    /// Whether it is drawn in its own colors rather than the theme color.
    pub colored: bool,
    /// The SVG source, at most [`MAX_SVG_BYTES`].
    pub svg: String,
}

impl Icon {
    /// Reads `{ tasty = "…" }` or `{ user = "…" }`. An icon the app does not know is dropped.
    pub(super) fn read(fields: &mut Fields<'_>, notes: &mut Notes<'_>) -> Result<Option<Self>> {
        let Some(mut icon) = fields.table("icon")? else {
            return Ok(None);
        };
        let app: Option<String> = icon.optional("tasty")?;
        let user: Option<String> = icon.optional("user")?;
        let read = match (app, user) {
            (Some(name), None) => {
                if notes.target.knows_icon.is_none_or(|knows| knows(&name)) {
                    Some(Self::App(name))
                } else {
                    notes.drop_value(icon.path(), ValueKind::Icon, DropReason::Unknown);
                    None
                }
            }
            (None, Some(id)) => Some(Self::User(id)),
            _ => {
                let expected = "either tasty or user";
                return Err(fields.error("icon", Problem::WrongType { expected }));
            }
        };
        icon.finish(notes);
        Ok(read)
    }

    pub(super) fn write(&self) -> Value {
        match self {
            Self::App(name) => inline([("tasty", name.write())]).into(),
            Self::User(id) => inline([("user", id.write())]).into(),
        }
    }
}

fn valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

/// Reads the `icons` list and checks it against the icons the section uses.
pub(super) fn read_svgs<'i>(
    fields: &mut Fields<'_>,
    used: impl IntoIterator<Item = &'i Icon>,
    notes: &mut Notes<'_>,
) -> Result<Vec<UserSvg>> {
    let mut used: BTreeSet<&str> = used
        .into_iter()
        .filter_map(|icon| match icon {
            Icon::User(id) => Some(id.as_str()),
            Icon::App(_) => None,
        })
        .collect();
    let mut seen = BTreeSet::new();
    let mut svgs = Vec::new();
    for mut item in fields.tables("icons")?.unwrap_or_default() {
        let id: String = item.required("id")?;
        if !valid_id(&id) {
            return Err(item.error("id", Problem::NotAllowed));
        }
        let colored = item.or_default("colored", false, notes)?;
        let svg: String = item.required("svg")?;
        if svg.len() > MAX_SVG_BYTES {
            return Err(item.error("svg", Problem::TooLong { max: MAX_SVG_BYTES }));
        }
        if !seen.insert(id.clone()) {
            return Err(item.error("id", Problem::Duplicate));
        }
        if used.remove(id.as_str()) {
            if notes
                .target
                .accepts_svg
                .is_some_and(|accepts| !accepts(&svg))
            {
                return Err(item.error("svg", Problem::SvgRefused));
            }
            item.finish(notes);
            svgs.push(UserSvg { id, colored, svg });
        } else {
            notes.drop_value(item.path(), ValueKind::Svg, DropReason::Unreferenced);
        }
    }
    if used.is_empty() {
        Ok(svgs)
    } else {
        Err(fields.error("icons", Problem::DanglingReference))
    }
}

pub(super) fn write_svgs(table: &mut Table, svgs: &[UserSvg]) {
    let tables = svgs.iter().map(|svg| {
        let mut table = Table::new();
        put(&mut table, "id", svg.id.write());
        put(&mut table, "colored", svg.colored.write());
        table.insert("svg", Item::Value(svg.svg.write()));
        table
    });
    put_tables(table, "icons", tables.collect());
}
