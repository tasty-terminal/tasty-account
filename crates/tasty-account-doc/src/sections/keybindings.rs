use std::collections::BTreeMap;

use toml_edit::{Item, Table, Value};

use super::Body;
use super::key_remote::known_token;
use crate::actions;
use crate::error::{DropReason, Problem, SectionError, ValueKind};
use crate::fields::{Field, Fields, Notes, Result, put, put_tables, string_enum};
use crate::platform::{Platform, Target};
use crate::token::{KeyToken, Modifiers};

/// The `keybindings` section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Keybindings {
    /// The key tokens of each action. An action that is not here has the app's default, an empty
    /// list means no key. A section that is written has to have every action that takes shortcuts
    /// on the platform; fill in the missing ones with [`actions::fill_actions`] first.
    pub actions: BTreeMap<String, Vec<KeyToken>>,
    /// The parts only desktop reads and writes. Always present when a desktop reads the section,
    /// and required when it writes one. Always `None` on Android.
    pub desktop: Option<DesktopKeybindings>,
}

/// The parts of `keybindings` that only desktop has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopKeybindings {
    /// The keys that switch by number.
    pub number_switch: NumberSwitch,
    /// The modifiers that turn a move into a copy while dragging in the explorer.
    pub explorer_drag_flip: Modifiers,
    /// The key that `alt` means on macOS. Applies on macOS only.
    pub mac_alt_key: MacAltKey,
    /// The ten sub events. `None` means the app's defaults.
    pub sub_events: Option<[SubEvent; 10]>,
    /// Shortcuts of plugin commands the user changed, by plugin id and command id. Commands of
    /// plugins that are not installed are kept.
    pub plugin_commands: BTreeMap<String, BTreeMap<String, PluginCommand>>,
}

/// The keys that switch tabs, workspaces and categories by number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NumberSwitch {
    /// Tabs.
    pub tab: SwitchAxis<10>,
    /// Workspaces.
    pub workspace: SwitchAxis<9>,
    /// Categories.
    pub category: SwitchAxis<10>,
}

/// The keys of one kind of switching, with `N` numbered slots.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwitchAxis<const N: usize> {
    /// The modifiers shared by every key, or individual keys.
    pub modifier: SwitchModifier,
    /// The key of each slot, `None` for no key. Without modifiers unless the axis is individual.
    pub slots: [Option<KeyToken>; N],
    /// The key for the next one.
    pub next: Option<KeyToken>,
    /// The key for the previous one.
    pub prev: Option<KeyToken>,
}

/// How the keys of a [`SwitchAxis`] get their modifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwitchModifier {
    /// These modifiers, at least one, are held with each key.
    Held(Modifiers),
    /// Each key holds its own modifiers.
    Individual,
}

string_enum! {
    /// The key that the `alt` position means on macOS.
    pub enum MacAltKey {
        /// Command.
        Command = "command",
        /// Option.
        Option = "option",
    }
}

string_enum! {
    /// What a sub event does.
    pub enum SubEventAction {
        /// Sends a key.
        SendKey = "send_key",
        /// Goes to the next tab.
        NextTab = "next_tab",
        /// Goes to the previous tab.
        PrevTab = "prev_tab",
    }
}

/// One sub event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubEvent {
    /// The key tokens that run it.
    pub combo: Vec<KeyToken>,
    /// What it does.
    pub action: SubEventAction,
    /// The key to send, `None` while it is not set.
    pub key: Option<KeyToken>,
}

/// The shortcut of a plugin command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginCommand {
    /// These key tokens.
    Key(Vec<KeyToken>),
    /// The shortcut of this action.
    Inherit(String),
    /// No shortcut.
    None,
}

impl Default for SubEvent {
    fn default() -> Self {
        Self {
            combo: Vec::new(),
            action: SubEventAction::SendKey,
            key: None,
        }
    }
}

/// The names and defaults of one axis in `keybindings.number_switch`.
struct AxisKeys {
    modifier: (&'static str, Modifiers),
    slots: (&'static str, &'static [&'static str]),
    next: (&'static str, &'static str),
    prev: (&'static str, &'static str),
}

const NO_MODIFIERS: Modifiers = Modifiers {
    ctrl: false,
    alt: false,
    extra: false,
    shift: false,
};
const DIGITS: &[&str] = &["1", "2", "3", "4", "5", "6", "7", "8", "9", "0"];
const TAB: AxisKeys = AxisKeys {
    modifier: (
        "tab_switch_modifier",
        Modifiers {
            ctrl: true,
            ..NO_MODIFIERS
        },
    ),
    slots: ("tab_switch_slot_keys", DIGITS),
    next: ("tab_switch_next_key", "l"),
    prev: ("tab_switch_prev_key", "h"),
};
const WORKSPACE: AxisKeys = AxisKeys {
    modifier: (
        "workspace_switch_modifier",
        Modifiers {
            alt: true,
            ..NO_MODIFIERS
        },
    ),
    slots: ("workspace_switch_slot_keys", DIGITS),
    next: ("workspace_switch_next_key", "j"),
    prev: ("workspace_switch_prev_key", "k"),
};
const CATEGORY: AxisKeys = AxisKeys {
    modifier: (
        "category_switch_modifier",
        Modifiers {
            ctrl: true,
            shift: true,
            ..NO_MODIFIERS
        },
    ),
    slots: ("category_switch_slot_keys", DIGITS),
    next: ("category_switch_next_key", "j"),
    prev: ("category_switch_prev_key", "k"),
};

fn default_slot(keys: &AxisKeys, i: usize) -> Option<KeyToken> {
    keys.slots.1.get(i).and_then(|key| key.parse().ok())
}

impl<const N: usize> SwitchAxis<N> {
    fn defaults(keys: &AxisKeys) -> Self {
        Self {
            modifier: SwitchModifier::Held(keys.modifier.1),
            slots: std::array::from_fn(|i| default_slot(keys, i)),
            next: keys.next.1.parse().ok(),
            prev: keys.prev.1.parse().ok(),
        }
    }

    fn read(fields: &mut Fields<'_>, keys: &AxisKeys, notes: &mut Notes<'_>) -> Result<Self> {
        let default = Self::defaults(keys);
        let (name, held) = keys.modifier;
        let text = fields.or_default(name, held.to_string(), notes)?;
        let modifier = if text == "individual" {
            SwitchModifier::Individual
        } else {
            let held = text
                .parse()
                .map_err(|_| fields.error(name, Problem::NotAllowed))?;
            SwitchModifier::Held(held)
        };
        // An unknown key gets the default of its place. On an individual axis it becomes no key:
        // the defaults have no modifiers there and would take plain typing.
        let key = |text: &str, path: String, default, notes: &mut Notes<'_>| {
            if text.is_empty() {
                return Ok(None);
            }
            match known_token(text, &path, notes) {
                Some(key)
                    if modifier != SwitchModifier::Individual
                        && (key.is_double_tap() || !key.modifiers().is_empty()) =>
                {
                    Err(SectionError::new(path, Problem::NotAllowed))
                }
                Some(key) => Ok(Some(key)),
                None if modifier == SwitchModifier::Individual => Ok(None),
                None => {
                    notes.defaulted.push(path);
                    Ok(default)
                }
            }
        };
        let name = keys.slots.0;
        let slots = match fields.optional::<Vec<String>>(name)? {
            Some(list) if list.len() != N => {
                return Err(fields.error(name, Problem::WrongLength { expected: N }));
            }
            Some(list) => {
                let mut slots = default.slots;
                for (i, (slot, text)) in slots.iter_mut().zip(&list).enumerate() {
                    let path = format!("{}[{i}]", fields.path_of(name));
                    *slot = key(text, path, slot.take(), notes)?;
                }
                slots
            }
            None => {
                notes.defaulted.push(fields.path_of(name));
                default.slots
            }
        };
        let mut step = |(name, _): (&'static str, &str), default| {
            let path = fields.path_of(name);
            match fields.optional::<String>(name)? {
                Some(text) => key(&text, path, default, notes),
                None => {
                    notes.defaulted.push(path);
                    Ok(default)
                }
            }
        };
        Ok(Self {
            modifier,
            slots,
            next: step(keys.next, default.next)?,
            prev: step(keys.prev, default.prev)?,
        })
    }

    fn write(&self, keys: &AxisKeys, table: &mut Table) {
        let text = |key: &Option<KeyToken>| -> Value {
            key.as_ref()
                .map(KeyToken::to_string)
                .unwrap_or_default()
                .into()
        };
        let modifier = match self.modifier {
            SwitchModifier::Held(held) => held.to_string(),
            SwitchModifier::Individual => "individual".to_owned(),
        };
        put(table, keys.modifier.0, modifier.into());
        let slots = self.slots.iter().map(text).collect();
        put(table, keys.slots.0, Value::Array(slots));
        put(table, keys.next.0, text(&self.next));
        put(table, keys.prev.0, text(&self.prev));
    }
}

impl Default for NumberSwitch {
    fn default() -> Self {
        Self {
            tab: SwitchAxis::defaults(&TAB),
            workspace: SwitchAxis::defaults(&WORKSPACE),
            category: SwitchAxis::defaults(&CATEGORY),
        }
    }
}

impl DesktopKeybindings {
    /// The defaults on the platform.
    pub fn defaults(platform: Platform) -> Self {
        let mac = platform == Platform::Macos;
        Self {
            number_switch: NumberSwitch::default(),
            explorer_drag_flip: Modifiers {
                extra: mac,
                ctrl: !mac,
                ..NO_MODIFIERS
            },
            mac_alt_key: MacAltKey::Command,
            sub_events: None,
            plugin_commands: BTreeMap::new(),
        }
    }

    fn read(fields: &mut Fields<'_>, notes: &mut Notes<'_>) -> Result<Self> {
        let default = Self::defaults(notes.target.platform);
        let number_switch = match fields.table("number_switch")? {
            Some(mut table) => {
                let read = NumberSwitch {
                    tab: SwitchAxis::read(&mut table, &TAB, notes)?,
                    workspace: SwitchAxis::read(&mut table, &WORKSPACE, notes)?,
                    category: SwitchAxis::read(&mut table, &CATEGORY, notes)?,
                };
                table.finish(notes);
                read
            }
            None => {
                notes.defaulted.push(fields.path_of("number_switch"));
                default.number_switch
            }
        };
        let explorer_drag_flip = match fields.table("modifiers")? {
            Some(mut table) => {
                let key = "explorer_drag_flip";
                let text = table.or_default(key, default.explorer_drag_flip.to_string(), notes)?;
                let read = text
                    .parse()
                    .map_err(|_| table.error(key, Problem::NotAllowed))?;
                table.finish(notes);
                read
            }
            None => {
                notes.defaulted.push(fields.path_of("modifiers"));
                default.explorer_drag_flip
            }
        };
        let mac_alt_key = match fields.table("mac")? {
            Some(mut table) => {
                let read = table.or_default("alt_key", default.mac_alt_key, notes)?;
                table.finish(notes);
                read
            }
            None => {
                notes.defaulted.push(fields.path_of("mac"));
                default.mac_alt_key
            }
        };
        let sub_events = match fields.tables("sub_events")? {
            Some(list) => {
                let list: Vec<SubEvent> = list
                    .into_iter()
                    .map(|event| read_sub_event(event, notes))
                    .collect::<Result<_>>()?;
                let events = list.try_into().map_err(|_| {
                    fields.error("sub_events", Problem::WrongLength { expected: 10 })
                })?;
                Some(events)
            }
            None => {
                notes.defaulted.push(fields.path_of("sub_events"));
                None
            }
        };
        let mut plugin_commands = BTreeMap::new();
        if let Some(plugins) = fields.table("plugin_commands")? {
            for (id, item) in plugins.entries() {
                let plugin = Fields::from_item(item, plugins.path_of(id))?;
                let mut commands = BTreeMap::new();
                for (command, item) in plugin.entries() {
                    let fields = Fields::from_item(item, plugin.path_of(command))?;
                    if let Some(read) = read_command(fields, notes)? {
                        commands.insert(command.to_owned(), read);
                    }
                }
                if !commands.is_empty() {
                    plugin_commands.insert(id.to_owned(), commands);
                }
            }
        }
        Ok(Self {
            number_switch,
            explorer_drag_flip,
            mac_alt_key,
            sub_events,
            plugin_commands,
        })
    }

    fn write(&self, table: &mut Table) {
        let mut switch = Table::new();
        self.number_switch.tab.write(&TAB, &mut switch);
        self.number_switch.workspace.write(&WORKSPACE, &mut switch);
        self.number_switch.category.write(&CATEGORY, &mut switch);
        table.insert("number_switch", Item::Table(switch));
        let mut modifiers = Table::new();
        let flip = self.explorer_drag_flip.to_string();
        put(&mut modifiers, "explorer_drag_flip", flip.into());
        table.insert("modifiers", Item::Table(modifiers));
        let mut mac = Table::new();
        put(&mut mac, "alt_key", self.mac_alt_key.write());
        table.insert("mac", Item::Table(mac));
        if let Some(events) = &self.sub_events {
            let events = events.iter().map(|event| {
                let mut table = Table::new();
                put(&mut table, "combo", write_tokens(&event.combo));
                put(&mut table, "action", event.action.write());
                let key = event.key.as_ref().map(KeyToken::to_string);
                put(&mut table, "key", key.unwrap_or_default().into());
                table
            });
            put_tables(table, "sub_events", events.collect());
        }
        let mut plugins = Table::new();
        plugins.set_implicit(true);
        for (id, commands) in &self.plugin_commands {
            let mut plugin = Table::new();
            plugin.set_implicit(true);
            for (command, shortcut) in commands {
                let mut table = Table::new();
                let mode = match shortcut {
                    PluginCommand::Key(_) => "key",
                    PluginCommand::Inherit(_) => "inherit",
                    PluginCommand::None => "none",
                };
                put(&mut table, "mode", mode.into());
                match shortcut {
                    PluginCommand::Key(tokens) => put(&mut table, "value", write_tokens(tokens)),
                    PluginCommand::Inherit(source) => put(&mut table, "source", source.write()),
                    PluginCommand::None => {}
                }
                plugin.insert(command, Item::Table(table));
            }
            plugins.insert(id, Item::Table(plugin));
        }
        table.insert("plugin_commands", Item::Table(plugins));
    }
}

/// Reads a list of tokens and leaves out the unknown ones. `None` when a list that was not empty
/// has none left; it then counts as missing.
fn read_tokens(item: &Item, path: &str, notes: &mut Notes<'_>) -> Result<Option<Vec<KeyToken>>> {
    let list = Vec::<String>::read(item, path)?;
    let tokens: Vec<KeyToken> = list
        .iter()
        .enumerate()
        .filter_map(|(i, text)| known_token(text, &format!("{path}[{i}]"), notes))
        .collect();
    Ok((list.is_empty() || !tokens.is_empty()).then_some(tokens))
}

fn write_tokens(tokens: &[KeyToken]) -> Value {
    Value::Array(tokens.iter().map(KeyToken::to_string).collect())
}

fn read_sub_event(mut fields: Fields<'_>, notes: &mut Notes<'_>) -> Result<SubEvent> {
    let default = SubEvent::default();
    let path = fields.path_of("combo");
    let combo = match fields.get("combo") {
        Some(item) => read_tokens(item, &path, notes)?.unwrap_or_else(|| {
            notes.defaulted.push(path);
            default.combo
        }),
        None => {
            notes.defaulted.push(path);
            default.combo
        }
    };
    let action = fields.or_default("action", default.action, notes)?;
    let path = fields.path_of("key");
    let text: String = fields.or_default("key", String::new(), notes)?;
    let key = if text.is_empty() {
        None
    } else {
        let key = known_token(&text, &path, notes);
        if key.is_none() {
            notes.defaulted.push(path);
        }
        key
    };
    fields.finish(notes);
    Ok(SubEvent { combo, action, key })
}

/// `None` when the command is dropped, which leaves it at its own default.
fn read_command(mut fields: Fields<'_>, notes: &mut Notes<'_>) -> Result<Option<PluginCommand>> {
    let mode: String = fields.required("mode")?;
    let command = match mode.as_str() {
        "key" => {
            let path = fields.path_of("value");
            let item = fields
                .get("value")
                .ok_or_else(|| fields.error("value", Problem::Missing))?;
            read_tokens(item, &path, notes)?.map(PluginCommand::Key)
        }
        "inherit" => {
            let source: String = fields.required("source")?;
            let reason = match actions::find(&source) {
                Some(action) if action.takes_keys(notes.target.platform) => None,
                Some(_) => Some(DropReason::NotOnThisPlatform),
                None => Some(DropReason::Unknown),
            };
            match reason {
                None => Some(PluginCommand::Inherit(source)),
                Some(reason) => {
                    notes.drop_value(fields.path(), ValueKind::PluginCommand, reason);
                    None
                }
            }
        }
        "none" => Some(PluginCommand::None),
        _ => return Err(fields.error("mode", Problem::NotAllowed)),
    };
    fields.finish(notes);
    Ok(command)
}

fn read_actions(
    table: &Fields<'_>,
    notes: &mut Notes<'_>,
) -> Result<BTreeMap<String, Vec<KeyToken>>> {
    let mut read = BTreeMap::new();
    for (name, item) in table.entries() {
        let path = table.path_of(name);
        let Some(action) = actions::find(name) else {
            notes.drop_value(path, ValueKind::Action, DropReason::Unknown);
            continue;
        };
        if !action.takes_keys(notes.target.platform) {
            // The value still has to have the right type.
            Vec::<String>::read(item, &path)?;
            notes.drop_value(path, ValueKind::Action, DropReason::NotOnThisPlatform);
            continue;
        }
        if let Some(tokens) = read_tokens(item, &path, notes)? {
            read.insert(name.to_owned(), tokens);
        }
    }
    Ok(read)
}

/// Checks the desktop parts for a target that does not have them, and notes each value as dropped.
fn drop_desktop(fields: &mut Fields<'_>, notes: &mut Notes<'_>) -> Result<()> {
    let desktop = Target::new(Platform::Linux);
    let mut unused = Notes::new(&desktop);
    let read = DesktopKeybindings::read(fields, &mut unused)?;
    // What a desktop would drop for another reason is counted below with everything else.
    let unknown = unused.dropped.into_iter();
    notes
        .dropped
        .extend(unknown.filter(|d| d.kind == ValueKind::UnknownKey));
    let mut drop_value = |path: String, kind| {
        notes.drop_value(path, kind, DropReason::NotOnThisPlatform);
    };
    if let Some(table) = fields.table("number_switch")? {
        for axis in [&TAB, &WORKSPACE, &CATEGORY] {
            for key in [axis.modifier.0, axis.slots.0, axis.next.0, axis.prev.0] {
                if table.has(key) {
                    drop_value(table.path_of(key), ValueKind::NumberSwitch);
                }
            }
        }
    }
    for (name, key, kind) in [
        ("modifiers", "explorer_drag_flip", ValueKind::DragModifier),
        ("mac", "alt_key", ValueKind::MacAltKey),
    ] {
        if let Some(table) = fields.table(name)?.filter(|t| t.has(key)) {
            drop_value(table.path_of(key), kind);
        }
    }
    for i in 0..read.sub_events.map_or(0, |events| events.len()) {
        let path = format!("{}[{i}]", fields.path_of("sub_events"));
        drop_value(path, ValueKind::SubEvent);
    }
    if let Some(plugins) = fields.table("plugin_commands")? {
        for (id, item) in plugins.entries() {
            let plugin = Fields::from_item(item, plugins.path_of(id))?;
            for (command, _) in plugin.entries() {
                drop_value(plugin.path_of(command), ValueKind::PluginCommand);
            }
        }
    }
    Ok(())
}

impl Body for Keybindings {
    fn read(mut fields: Fields<'_>, notes: &mut Notes<'_>) -> Result<Self> {
        let actions = match fields.table("actions")? {
            Some(table) => read_actions(&table, notes)?,
            None => {
                notes.defaulted.push(fields.path_of("actions"));
                BTreeMap::new()
            }
        };
        let desktop = if notes.target.platform.is_desktop() {
            Some(DesktopKeybindings::read(&mut fields, notes)?)
        } else {
            drop_desktop(&mut fields, notes)?;
            None
        };
        fields.finish(notes);
        Ok(Self { actions, desktop })
    }

    fn check_before_write(&self, platform: Platform) -> Result<()> {
        let missing = |path: String| Err(SectionError::new(path, Problem::Missing));
        if platform.is_desktop() && self.desktop.is_none() {
            return missing("keybindings.number_switch".to_owned());
        }
        let mut required = actions::ACTIONS.iter().filter(|a| a.takes_keys(platform));
        match required.find(|a| !self.actions.contains_key(a.name)) {
            Some(action) => missing(format!("keybindings.actions.{}", action.name)),
            None => Ok(()),
        }
    }

    fn write(&self) -> Table {
        let mut table = Table::new();
        let mut actions = Table::new();
        for (name, tokens) in &self.actions {
            put(&mut actions, name, write_tokens(tokens));
        }
        table.insert("actions", Item::Table(actions));
        if let Some(desktop) = &self.desktop {
            desktop.write(&mut table);
        }
        table
    }
}
