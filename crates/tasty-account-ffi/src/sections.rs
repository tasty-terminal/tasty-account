//! The sections Android has, as records and enums (docs/spec/sections.md).

use std::collections::HashMap;

use tasty_account_doc::sections as core;
use tasty_account_doc::{KeyToken as CoreToken, Modifiers, Problem, SectionError};

use crate::document_error::SectionFailure;
use crate::{actions, count};

/// One section with its values.
#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
pub enum SettingsSection {
    /// The display language.
    Language {
        /// The values.
        values: LanguageSection,
    },
    /// Shortcuts.
    Keybindings {
        /// The values.
        values: KeybindingsSection,
    },
    /// The buttons of the easy controls.
    EasyControls {
        /// The values.
        values: EasyControlsSection,
    },
    /// The key remote.
    KeyRemote {
        /// The values.
        values: KeyRemoteSection,
    },
    /// The active layouts.
    Layouts {
        /// The values.
        values: LayoutsSection,
    },
}

/// The `language` section.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct LanguageSection {
    /// The language code, such as `ko` or `zh-Hans`. Null follows the device language. An unknown
    /// code is not an error; the app then uses the device language.
    pub code: Option<String>,
}

/// The part of the `keybindings` section that Android has.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct KeybindingsSection {
    /// The key tokens of each action. An action that is not here has the app's default, an empty
    /// list means no key. A section that is written has to have every action that takes shortcuts
    /// on Android; fill in the missing ones with `fill_actions` first.
    pub actions: HashMap<String, Vec<KeyToken>>,
}

/// A key combination such as `alt+shift+w`.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct KeyToken {
    /// Control.
    pub ctrl: bool,
    /// Alt.
    pub alt: bool,
    /// The key beside Alt, which Android calls Meta.
    pub extra: bool,
    /// Shift.
    pub shift: bool,
    /// The key name. Null for a modifier pressed twice (`shift+shift`), which only desktop has:
    /// sections read here never contain one.
    pub key: Option<String>,
}

/// The `easy_controls` section.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct EasyControlsSection {
    /// The buttons from left to right. Null means the app's first setup, an empty list means a bar
    /// without buttons.
    pub buttons: Option<Vec<EasyControlEntry>>,
    /// The SVGs the buttons and items use.
    pub icons: Vec<UserSvg>,
}

/// A button of the bar or an item of a menu.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum EasyControlEntry {
    /// Runs an action.
    Run {
        /// The action name.
        action: String,
        /// The shown name. Null shows the name of the action.
        name: Option<EntryText>,
        /// The picture.
        icon: Option<Icon>,
    },
    /// Opens a menu.
    Menu {
        /// The number in the default name `Custom <number>` (1 to 2147483647).
        number: u32,
        /// The items. Menus can be at most `Limits.easy_control_depth` deep.
        items: Vec<EasyControlEntry>,
        /// The shown name. Null shows `Custom <number>`.
        name: Option<EntryText>,
        /// The text above the items.
        note: Option<EntryText>,
        /// The picture.
        icon: Option<Icon>,
    },
}

/// The text of an entry.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum EntryText {
    /// What the user typed.
    Own {
        /// The text.
        text: String,
    },
    /// A text of the app, shown in the display language.
    Given {
        /// Which text.
        id: GivenText,
    },
    /// The name of an action, shown in the display language.
    ActionName {
        /// The action name.
        action: String,
    },
}

/// The texts the app gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum GivenText {
    /// Workspace.
    Workspace,
    /// Pane.
    Pane,
    /// Tab.
    Tab,
    /// Surface.
    Surface,
    /// The question before closing.
    ConfirmClose,
    /// Confirm.
    Confirm,
    /// Cancel.
    Cancel,
}

/// The picture of a button or key.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum Icon {
    /// An icon of the app.
    App {
        /// Its name.
        name: String,
    },
    /// A user SVG.
    User {
        /// Its [`UserSvg::id`] in the same section.
        id: String,
    },
}

/// An SVG the user added.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct UserSvg {
    /// The name icons use: 1 to 64 ASCII letters, digits, `-`, `_` and `.`. It has a meaning inside
    /// its section only; give an imported SVG a new file name.
    pub id: String,
    /// Whether it is drawn in its own colors rather than the theme color.
    pub colored: bool,
    /// The SVG source.
    pub svg: String,
}

/// The `key_remote` section: the grid of the key remote.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct KeyRemoteSection {
    /// The number of rows (1 to 5).
    pub rows: u32,
    /// The number of columns (1 to 6).
    pub cols: u32,
    /// One entry per cell in reading order, null for an empty cell.
    pub keys: Vec<Option<RemoteKey>>,
    /// The SVGs the keys use.
    pub icons: Vec<UserSvg>,
}

/// One key of the key remote.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct RemoteKey {
    /// The keys it sends.
    pub token: KeyToken,
    /// Its picture instead of the picture of the key.
    pub icon: Option<Icon>,
}

/// The `layouts` section: the active layouts of an Android device.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct LayoutsSection {
    /// The layouts, at most `Limits.layouts`.
    pub layouts: Vec<Layout>,
}

/// One layout.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct Layout {
    /// The name.
    pub name: String,
    /// The bars.
    pub bars: LayoutBars,
    /// Whether the easy controls bar shows.
    pub easy: bool,
    /// Whether the list shows.
    pub list: bool,
    /// Whether the key remote shows.
    pub pad: bool,
    /// Where the key remote is.
    pub place: PadPlace,
}

/// The bars of a layout.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct LayoutBars {
    /// The left sidebar.
    pub left: LayoutSideBar,
    /// The right sidebar.
    pub right: LayoutSideBar,
    /// The top bar.
    pub top: LayoutStripBar,
    /// The bottom bar.
    pub bottom: LayoutStripBar,
}

/// A sidebar of a layout.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct LayoutSideBar {
    /// Whether it is on.
    pub on: bool,
    /// The width. Null lets the app fit it to the window.
    pub width: Option<BarWidth>,
    /// The widgets in order.
    pub widgets: Vec<LayoutWidget>,
}

/// A top or bottom bar of a layout.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct LayoutStripBar {
    /// Whether it is on.
    pub on: bool,
    /// The widgets in order. Workspaces cannot be here.
    pub widgets: Vec<LayoutWidget>,
}

/// The width of a sidebar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum BarWidth {
    /// Narrow.
    Narrow,
    /// Medium.
    Medium,
    /// Wide.
    Wide,
}

/// A widget of a layout bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum LayoutWidget {
    /// The logo.
    Logo,
    /// The workspaces. In sidebars only.
    Workspaces,
    /// The easy controls buttons.
    Buttons,
}

/// Where the key remote is.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct PadPlace {
    /// Left to right.
    pub x: PadAxis,
    /// Top to bottom.
    pub y: PadAxis,
}

/// A position along one axis.
#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
pub enum PadAxis {
    /// At the left or top.
    Start,
    /// At the right or bottom.
    End,
    /// Between the two.
    At {
        /// The share (0 to 1) of the length it can move over. Written to four decimal places.
        share: f32,
    },
}

/// What adding received layouts to the spare layouts does.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct LayoutAddition {
    /// The layouts to add, in order.
    pub add: Vec<Layout>,
    /// How many are skipped because the same layout is already there.
    pub skipped: u64,
}

/// Decides which received layouts an import adds to the spare layouts. `existing` is every active
/// and spare layout of the app. Layouts that differ only in their name are the same.
#[uniffi::export]
pub fn layout_addition(received: LayoutsSection, existing: Vec<Layout>) -> LayoutAddition {
    let existing: Vec<core::Layout> = existing.into_iter().map(Into::into).collect();
    let plan = core::Layouts::from(received).addition(&existing);
    LayoutAddition {
        add: plan.add.into_iter().map(Into::into).collect(),
        skipped: count(plan.skipped),
    }
}

/// Reads a key token such as `alt+shift+w`, with modifiers in any order and case. Null when the
/// text is not one, or names a key or modifier the specification does not list.
#[uniffi::export]
pub fn parse_key_token(text: String) -> Option<KeyToken> {
    text.parse().ok().as_ref().map(KeyToken::from)
}

/// The form of a key token in a document. Null when the record is not a valid token.
#[uniffi::export]
pub fn key_token_text(token: KeyToken) -> Option<String> {
    token.to_core().map(|token| token.to_string())
}

impl From<&CoreToken> for KeyToken {
    fn from(token: &CoreToken) -> Self {
        let Modifiers {
            ctrl,
            alt,
            extra,
            shift,
        } = token.modifiers();
        Self {
            ctrl,
            alt,
            extra,
            shift,
            key: token.key().map(str::to_owned),
        }
    }
}

impl KeyToken {
    fn to_core(&self) -> Option<CoreToken> {
        let modifiers = Modifiers {
            ctrl: self.ctrl,
            alt: self.alt,
            extra: self.extra,
            shift: self.shift,
        };
        let text = match &self.key {
            None => format!("{modifiers}+{modifiers}"),
            Some(key) if modifiers.is_empty() => key.clone(),
            Some(key) => format!("{modifiers}+{key}"),
        };
        let token: CoreToken = text.parse().ok()?;
        // A key such as `shift+w` would add a modifier that the record does not have.
        let same_key = match (&self.key, token.key()) {
            (Some(given), Some(read)) => given.eq_ignore_ascii_case(read),
            (None, None) => true,
            _ => false,
        };
        (token.modifiers() == modifiers && same_key).then_some(token)
    }

    fn to_core_at(&self, path: impl FnOnce() -> String) -> Result<CoreToken, SectionError> {
        self.to_core().ok_or_else(|| SectionError {
            path: path(),
            problem: Problem::NotAllowed,
        })
    }
}

pub(crate) fn tokens_to_core(
    tokens: &[KeyToken],
    path: &str,
) -> Result<Vec<CoreToken>, SectionError> {
    let token = |(i, token): (usize, &KeyToken)| token.to_core_at(|| format!("{path}[{i}]"));
    tokens.iter().enumerate().map(token).collect()
}

pub(crate) fn tokens_from_core(tokens: &[CoreToken]) -> Vec<KeyToken> {
    tokens.iter().map(KeyToken::from).collect()
}

impl SettingsSection {
    /// `None` for a section Android does not have.
    pub(crate) fn from_core(section: core::Section) -> Option<Self> {
        Some(match section {
            core::Section::Language(s) => Self::Language {
                values: LanguageSection { code: s.code },
            },
            core::Section::Keybindings(s) => Self::Keybindings {
                values: KeybindingsSection {
                    actions: actions::from_core(&s.actions),
                },
            },
            core::Section::EasyControls(s) => Self::EasyControls {
                values: EasyControlsSection {
                    buttons: s.buttons.map(convert),
                    icons: convert(s.icons),
                },
            },
            core::Section::KeyRemote(s) => Self::KeyRemote {
                values: KeyRemoteSection {
                    rows: s.rows,
                    cols: s.cols,
                    keys: s.keys.into_iter().map(|key| key.map(Into::into)).collect(),
                    icons: convert(s.icons),
                },
            },
            core::Section::Layouts(s) => Self::Layouts {
                values: LayoutsSection {
                    layouts: convert(s.layouts),
                },
            },
            _ => return None,
        })
    }

    /// Fails when a key token is not one. Every other rule is checked when the section is written.
    pub(crate) fn into_core(self) -> Result<core::Section, SectionError> {
        Ok(match self {
            Self::Language { values } => core::Language { code: values.code }.into(),
            Self::Keybindings { values } => core::Keybindings {
                actions: actions::to_core(&values.actions)?,
                desktop: None,
            }
            .into(),
            Self::EasyControls { values } => core::EasyControls {
                buttons: values.buttons.map(convert),
                icons: convert(values.icons),
            }
            .into(),
            Self::KeyRemote { values } => core::KeyRemote {
                rows: values.rows,
                cols: values.cols,
                keys: remote_keys_to_core(values.keys)?,
                icons: convert(values.icons),
            }
            .into(),
            Self::Layouts { values } => core::Layouts::from(values).into(),
        })
    }
}

/// Converts a list item by item.
fn convert<A, B: From<A>>(list: Vec<A>) -> Vec<B> {
    list.into_iter().map(Into::into).collect()
}

fn remote_keys_to_core(
    keys: Vec<Option<RemoteKey>>,
) -> Result<Vec<Option<core::RemoteKey>>, SectionError> {
    let cell = |(i, key): (usize, Option<RemoteKey>)| {
        key.map(|RemoteKey { token, icon }| {
            Ok(core::RemoteKey {
                key: token.to_core_at(|| format!("key_remote.keys[{i}].key"))?,
                icon: icon.map(Into::into),
            })
        })
        .transpose()
    };
    keys.into_iter().enumerate().map(cell).collect()
}

impl From<core::RemoteKey> for RemoteKey {
    fn from(key: core::RemoteKey) -> Self {
        Self {
            token: KeyToken::from(&key.key),
            icon: key.icon.map(Into::into),
        }
    }
}

impl From<core::Entry> for EasyControlEntry {
    fn from(entry: core::Entry) -> Self {
        match entry {
            core::Entry::Run(run) => Self::Run {
                action: run.run,
                name: run.name.map(Into::into),
                icon: run.icon.map(Into::into),
            },
            // The type frees its items itself, so its fields are taken and not moved out.
            core::Entry::Menu(mut menu) => Self::Menu {
                number: menu.number,
                items: convert(std::mem::take(&mut menu.items)),
                name: menu.name.take().map(Into::into),
                note: menu.note.take().map(Into::into),
                icon: menu.icon.take().map(Into::into),
            },
        }
    }
}

impl From<EasyControlEntry> for core::Entry {
    fn from(entry: EasyControlEntry) -> Self {
        match entry {
            EasyControlEntry::Run { action, name, icon } => Self::Run(core::RunEntry {
                run: action,
                name: name.map(Into::into),
                icon: icon.map(Into::into),
            }),
            EasyControlEntry::Menu {
                number,
                items,
                name,
                note,
                icon,
            } => Self::Menu(core::MenuEntry {
                number,
                items: convert(items),
                name: name.map(Into::into),
                note: note.map(Into::into),
                icon: icon.map(Into::into),
            }),
        }
    }
}

impl From<core::Words> for EntryText {
    fn from(words: core::Words) -> Self {
        match words {
            core::Words::Own(text) => Self::Own { text },
            core::Words::Given(id) => Self::Given { id: id.into() },
            core::Words::Action(action) => Self::ActionName { action },
        }
    }
}

impl From<EntryText> for core::Words {
    fn from(text: EntryText) -> Self {
        match text {
            EntryText::Own { text } => Self::Own(text),
            EntryText::Given { id } => Self::Given(id.into()),
            EntryText::ActionName { action } => Self::Action(action),
        }
    }
}

impl From<core::Icon> for Icon {
    fn from(icon: core::Icon) -> Self {
        match icon {
            core::Icon::App(name) => Self::App { name },
            core::Icon::User(id) => Self::User { id },
        }
    }
}

impl From<Icon> for core::Icon {
    fn from(icon: Icon) -> Self {
        match icon {
            Icon::App { name } => Self::App(name),
            Icon::User { id } => Self::User(id),
        }
    }
}

/// Copies a struct field by field in both directions, converting each field.
macro_rules! same_fields {
    ($core:ident, $name:ident { $($field:ident: $how:ident),* $(,)? }) => {
        impl From<core::$core> for $name {
            fn from(value: core::$core) -> Self {
                Self { $($field: same_fields!(@$how value.$field)),* }
            }
        }

        impl From<$name> for core::$core {
            fn from(value: $name) -> Self {
                Self { $($field: same_fields!(@$how value.$field)),* }
            }
        }
    };
    (@one $value:expr) => { $value.into() };
    (@optional $value:expr) => { $value.map(Into::into) };
    (@list $value:expr) => { convert($value) };
}

same_fields!(
    UserSvg,
    UserSvg {
        id: one,
        colored: one,
        svg: one
    }
);
same_fields!(Layouts, LayoutsSection { layouts: list });
same_fields!(
    Layout,
    Layout {
        name: one,
        bars: one,
        easy: one,
        list: one,
        pad: one,
        place: one
    }
);
same_fields!(
    LayoutBars,
    LayoutBars {
        left: one,
        right: one,
        top: one,
        bottom: one
    }
);
same_fields!(
    LayoutSideBar,
    LayoutSideBar {
        on: one,
        width: optional,
        widgets: list
    }
);
same_fields!(
    LayoutStripBar,
    LayoutStripBar {
        on: one,
        widgets: list
    }
);
same_fields!(PadPlace, PadPlace { x: one, y: one });

impl From<core::PadAxis> for PadAxis {
    fn from(axis: core::PadAxis) -> Self {
        match axis {
            core::PadAxis::Start => Self::Start,
            core::PadAxis::End => Self::End,
            core::PadAxis::At(share) => Self::At { share },
        }
    }
}

impl From<PadAxis> for core::PadAxis {
    fn from(axis: PadAxis) -> Self {
        match axis {
            PadAxis::Start => Self::Start,
            PadAxis::End => Self::End,
            PadAxis::At { share } => Self::At(share),
        }
    }
}

macro_rules! both_ways {
    ($name:ident, $core:ident { $($variant:ident),* }) => {
        crate::same_variants!(core::$core => $name { $($variant),* });
        crate::same_variants!($name => core::$core { $($variant),* });
    };
}

both_ways!(
    BarWidth,
    BarWidth {
        Narrow,
        Medium,
        Wide
    }
);
both_ways!(
    LayoutWidget,
    LayoutWidget {
        Logo,
        Workspaces,
        Buttons
    }
);
both_ways!(
    GivenText,
    GivenWords {
        Workspace,
        Pane,
        Tab,
        Surface,
        ConfirmClose,
        Confirm,
        Cancel
    }
);

impl From<SectionError> for SectionFailure {
    fn from(error: SectionError) -> Self {
        Self::Invalid {
            path: error.path,
            problem: error.problem.into(),
        }
    }
}
