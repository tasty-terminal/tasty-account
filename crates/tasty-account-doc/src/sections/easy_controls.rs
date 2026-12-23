use toml_edit::{InlineTable, Item, Table, Value};

use super::Body;
use super::icons::{Icon, UserSvg, read_svgs, write_svgs};
use crate::actions;
use crate::error::{DropReason, Problem, SectionError, ValueKind};
use crate::fields::{Field, Fields, Notes, Result, inline, put_tables, string_enum};
use crate::platform::Platform;

/// The `easy_controls` section.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EasyControls {
    /// The buttons from left to right. `None` means the app's first setup, an empty list means a
    /// bar without buttons.
    pub buttons: Option<Vec<Entry>>,
    /// The SVGs the buttons and items use.
    pub icons: Vec<UserSvg>,
}

/// A button of the bar or an item of a menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    /// Runs an action.
    Run(RunEntry),
    /// Opens a menu.
    Menu(MenuEntry),
}

/// An entry that runs an action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunEntry {
    /// The action name.
    pub run: String,
    /// The shown name. `None` shows the name of the action.
    pub name: Option<Words>,
    /// The picture.
    pub icon: Option<Icon>,
}

/// An entry that opens a menu. Take its fields with [`std::mem::take`] or by reference; it frees
/// its items itself, so they cannot be moved out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuEntry {
    /// The number in the default name `Custom <number>` (1 to 2147483647).
    pub number: u32,
    /// The items.
    pub items: Vec<Entry>,
    /// The shown name. `None` shows `Custom <number>`.
    pub name: Option<Words>,
    /// The text above the items.
    pub note: Option<Words>,
    /// The picture.
    pub icon: Option<Icon>,
}

/// Frees nested menus one by one. The derived way would call itself once per level, and a menu that
/// is far deeper than allowed would overflow a small stack.
impl Drop for MenuEntry {
    fn drop(&mut self) {
        let mut rest = std::mem::take(&mut self.items);
        while let Some(entry) = rest.pop() {
            if let Entry::Menu(mut menu) = entry {
                rest.append(&mut menu.items);
            }
        }
    }
}

/// The text of an entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Words {
    /// What the user typed.
    Own(String),
    /// A text of the app, shown in the display language.
    Given(GivenWords),
    /// The name of an action, shown in the display language.
    Action(String),
}

string_enum! {
    /// The texts the app gives.
    pub enum GivenWords {
        /// Workspace.
        Workspace = "group.workspace",
        /// Pane.
        Pane = "group.pane",
        /// Tab.
        Tab = "group.tab",
        /// Surface.
        Surface = "group.surface",
        /// The question before closing.
        ConfirmClose = "confirm_close",
        /// Confirm.
        Confirm = "confirm",
        /// Cancel.
        Cancel = "cancel",
    }
}

impl EasyControls {
    /// The most buttons the bar holds.
    pub const MAX_BUTTONS: usize = 10;
    /// The deepest menu. The menu of a button is at depth 1.
    pub const MAX_DEPTH: usize = 5;
}

/// Whether Android can run or name the action, or why not.
fn android_action(name: &str) -> std::result::Result<(), DropReason> {
    match actions::find(name) {
        Some(action) if action.runs_from_easy_controls() => Ok(()),
        Some(_) => Err(DropReason::NotOnThisPlatform),
        None => Err(DropReason::Unknown),
    }
}

impl Words {
    fn read(
        fields: &mut Fields<'_>,
        key: &'static str,
        notes: &mut Notes<'_>,
    ) -> Result<Option<Self>> {
        let path = fields.path_of(key);
        let Some(item) = fields.get(key) else {
            return Ok(None);
        };
        if let Some(text) = item.as_str() {
            return Ok(Some(Self::Own(text.to_owned())));
        }
        let expected = "a string, { given } or { action }";
        let wrong = || SectionError::new(path.as_str(), Problem::WrongType { expected });
        let table = item.as_table_like().ok_or_else(wrong)?;
        let mut table = Fields::new(table, path.as_str());
        let given: Option<String> = table.optional("given")?;
        let action: Option<String> = table.optional("action")?;
        let read = match (given, action) {
            (Some(id), None) => GivenWords::from_name(&id)
                .map(Self::Given)
                .ok_or(DropReason::Unknown),
            (None, Some(name)) => android_action(&name).map(|()| Self::Action(name)),
            _ => return Err(wrong()),
        };
        table.finish(notes);
        Ok(read
            .map_err(|reason| notes.drop_value(path.as_str(), ValueKind::Words, reason))
            .ok())
    }

    fn write(&self) -> Value {
        match self {
            Self::Own(text) => text.write(),
            Self::Given(given) => inline([("given", given.write())]).into(),
            Self::Action(name) => inline([("action", name.write())]).into(),
        }
    }
}

impl Entry {
    /// `depth` is the depth a menu at this place has. `None` when the entry is dropped.
    fn read(mut fields: Fields<'_>, depth: usize, notes: &mut Notes<'_>) -> Result<Option<Self>> {
        let run: Option<String> = fields.optional("run")?;
        let items = fields.tables("items")?;
        let name = Words::read(&mut fields, "name", notes)?;
        let icon = Icon::read(&mut fields, notes)?;
        let entry = match (run, items) {
            (Some(run), None) => match android_action(&run) {
                Ok(()) => Some(Self::Run(RunEntry { run, name, icon })),
                Err(reason) => {
                    notes.drop_value(fields.path(), ValueKind::EasyControl, reason);
                    None
                }
            },
            (None, Some(items)) => {
                if depth > EasyControls::MAX_DEPTH {
                    let max = EasyControls::MAX_DEPTH;
                    return Err(SectionError::new(fields.path(), Problem::TooDeep { max }));
                }
                let number = fields.number("number", 1..=i64::from(i32::MAX), None, notes)?;
                Some(Self::Menu(MenuEntry {
                    number: u32::try_from(number).unwrap_or_default(),
                    items: Self::read_list(items, depth + 1, notes)?,
                    name,
                    note: Words::read(&mut fields, "note", notes)?,
                    icon,
                }))
            }
            _ => {
                let expected = "either run or items";
                let problem = Problem::WrongType { expected };
                return Err(SectionError::new(fields.path(), problem));
            }
        };
        fields.finish(notes);
        Ok(entry)
    }

    fn read_list(list: Vec<Fields<'_>>, depth: usize, notes: &mut Notes<'_>) -> Result<Vec<Self>> {
        list.into_iter()
            .filter_map(|fields| Self::read(fields, depth, notes).transpose())
            .collect()
    }

    /// The icon of the entry.
    pub fn icon(&self) -> Option<&Icon> {
        match self {
            Self::Run(entry) => entry.icon.as_ref(),
            Self::Menu(entry) => entry.icon.as_ref(),
        }
    }

    /// Finds a menu that is too deep. Goes no deeper than the first one, however deep it is.
    fn check_depth(list: &[Self], depth: usize, path: &str) -> Result<()> {
        for (i, entry) in list.iter().enumerate() {
            if let Self::Menu(menu) = entry {
                let path = format!("{path}[{i}]");
                if depth > EasyControls::MAX_DEPTH {
                    let max = EasyControls::MAX_DEPTH;
                    return Err(SectionError::new(path, Problem::TooDeep { max }));
                }
                Self::check_depth(&menu.items, depth + 1, &format!("{path}.items"))?;
            }
        }
        Ok(())
    }

    fn collect_icons<'e>(list: &'e [Self], icons: &mut Vec<&'e Icon>) {
        for entry in list {
            icons.extend(entry.icon());
            if let Self::Menu(menu) = entry {
                Self::collect_icons(&menu.items, icons);
            }
        }
    }

    fn write(&self) -> InlineTable {
        let mut table = InlineTable::new();
        let (name, icon) = match self {
            Self::Run(entry) => {
                table.insert("run", entry.run.write());
                (&entry.name, &entry.icon)
            }
            Self::Menu(entry) => {
                table.insert("number", entry.number.write());
                (&entry.name, &entry.icon)
            }
        };
        if let Some(name) = name {
            table.insert("name", name.write());
        }
        if let Some(icon) = icon {
            table.insert("icon", icon.write());
        }
        if let Self::Menu(entry) = self {
            if let Some(note) = &entry.note {
                table.insert("note", note.write());
            }
            let items = entry.items.iter().map(|e| Value::InlineTable(e.write()));
            table.insert("items", Value::Array(items.collect()));
        }
        table
    }
}

impl Body for EasyControls {
    fn read(mut fields: Fields<'_>, notes: &mut Notes<'_>) -> Result<Self> {
        let buttons = match fields.tables("buttons")? {
            Some(list) if list.len() > Self::MAX_BUTTONS => {
                let max = Self::MAX_BUTTONS;
                return Err(fields.error("buttons", Problem::TooLong { max }));
            }
            Some(list) => Some(Entry::read_list(list, 1, notes)?),
            None => {
                notes.defaulted.push(fields.path_of("buttons"));
                None
            }
        };
        let mut used = Vec::new();
        Entry::collect_icons(buttons.as_deref().unwrap_or_default(), &mut used);
        let icons = read_svgs(&mut fields, used, notes)?;
        fields.finish(notes);
        Ok(Self { buttons, icons })
    }

    fn check_before_write(&self, _platform: Platform) -> Result<()> {
        let path = "easy_controls.buttons";
        let buttons = self.buttons.as_deref().unwrap_or_default();
        if buttons.len() > Self::MAX_BUTTONS {
            let max = Self::MAX_BUTTONS;
            return Err(SectionError::new(path, Problem::TooLong { max }));
        }
        Entry::check_depth(buttons, 1, path)
    }

    fn write(&self) -> Table {
        let mut table = Table::new();
        if let Some(buttons) = &self.buttons {
            let tables = buttons.iter().map(|button| {
                let mut table = Table::new();
                for (key, value) in button.write() {
                    table.insert(&key, Item::Value(value));
                }
                table
            });
            put_tables(&mut table, "buttons", tables.collect());
        }
        write_svgs(&mut table, &self.icons);
        table
    }
}
