use std::fmt;

/// Why a whole document cannot be read.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum DocumentError {
    /// Larger than [`crate::MAX_DOCUMENT_BYTES`].
    TooLarge {
        /// The size in bytes.
        size: usize,
    },
    /// Not UTF-8.
    NotUtf8,
    /// Not valid TOML. The text is the parser's message.
    Syntax(String),
    /// No head section, or its `format` is not `tasty-settings`.
    NotSettingsDocument,
    /// The document version is newer than this crate knows. The app needs an update.
    NewerVersion {
        /// The version in the document.
        found: i64,
    },
    /// A value in the head section is missing or does not follow the specification.
    Header {
        /// The dotted path of the value.
        path: String,
        /// What is wrong with it.
        problem: Problem,
    },
    /// A top-level key holds something other than a table.
    NotATable(String),
    /// A top-level table name is not a valid section name.
    InvalidSectionName(String),
    /// A section has no entry in `tasty_export.sections`.
    MissingProvenance(String),
    /// An entry in `tasty_export.sections` has no section.
    MissingSection(String),
}

impl fmt::Display for DocumentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge { size } => write!(f, "the document is too large ({size} bytes)"),
            Self::NotUtf8 => f.write_str("the document is not UTF-8"),
            Self::Syntax(message) => write!(f, "the document is not valid TOML: {message}"),
            Self::NotSettingsDocument => f.write_str("not a Tasty settings document"),
            Self::NewerVersion { found } => write!(f, "document version {found} is not supported"),
            Self::Header { path, problem } => write!(f, "{path}: {problem}"),
            Self::NotATable(name) => write!(f, "top-level value {name:?} is not a table"),
            Self::InvalidSectionName(name) => write!(f, "invalid section name {name:?}"),
            Self::MissingProvenance(name) => write!(f, "section {name:?} has no provenance"),
            Self::MissingSection(name) => {
                write!(f, "provenance of {name:?} has no section in the document")
            }
        }
    }
}

impl std::error::Error for DocumentError {}

/// Why one section cannot be read or written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SectionError {
    /// The dotted path of the value, starting with the section name.
    pub path: String,
    /// What is wrong with it.
    pub problem: Problem,
}

impl SectionError {
    pub(crate) fn new(path: impl Into<String>, problem: Problem) -> Self {
        Self {
            path: path.into(),
            problem,
        }
    }
}

impl fmt::Display for SectionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.path, self.problem)
    }
}

impl std::error::Error for SectionError {}

/// What is wrong with a value.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Problem {
    /// The section name is not one this crate knows.
    UnknownSection,
    /// The section schema is newer than this crate knows, or below 1.
    UnsupportedSchema {
        /// The schema in the document.
        found: i64,
    },
    /// The value has another type.
    WrongType {
        /// The expected type.
        expected: &'static str,
    },
    /// A required key is missing.
    Missing,
    /// A number is out of range or not finite.
    OutOfRange,
    /// A string is not one of the allowed ones, or does not have the required form.
    NotAllowed,
    /// A list does not have the required number of items.
    WrongLength {
        /// The required number.
        expected: usize,
    },
    /// A list or a text is longer than allowed.
    TooLong {
        /// The most items, characters or bytes allowed.
        max: usize,
    },
    /// Menus are nested deeper than allowed.
    TooDeep {
        /// The deepest level allowed.
        max: usize,
    },
    /// The value appears twice where it may appear once.
    Duplicate,
    /// The value refers to something the section does not contain.
    DanglingReference,
    /// The app refused the SVG.
    SvgRefused,
    /// The value cannot be written because a reader would drop it.
    WouldBeDropped(DropReason),
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownSection => f.write_str("unknown section"),
            Self::UnsupportedSchema { found } => write!(f, "schema {found} is not supported"),
            Self::WrongType { expected } => write!(f, "expected {expected}"),
            Self::Missing => f.write_str("missing"),
            Self::OutOfRange => f.write_str("out of range"),
            Self::NotAllowed => f.write_str("value not allowed"),
            Self::WrongLength { expected } => write!(f, "expected exactly {expected} items"),
            Self::TooLong { max } => write!(f, "longer than {max}"),
            Self::TooDeep { max } => write!(f, "nested deeper than {max}"),
            Self::Duplicate => f.write_str("duplicate"),
            Self::DanglingReference => f.write_str("refers to something that is not there"),
            Self::SvgRefused => f.write_str("the SVG was refused"),
            Self::WouldBeDropped(reason) => write!(f, "cannot be written: {reason}"),
        }
    }
}

/// One value that reading a section left out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dropped {
    /// The dotted path of the value, starting with the section name.
    pub path: String,
    /// What kind of value it is.
    pub kind: ValueKind,
    /// Why it was left out.
    pub reason: DropReason,
}

/// The kind of a dropped or lost value, for messages that count values by kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum ValueKind {
    /// The shortcut of an action.
    Action,
    /// One key token.
    KeyToken,
    /// A key of `keybindings.number_switch`.
    NumberSwitch,
    /// `keybindings.modifiers.explorer_drag_flip`.
    DragModifier,
    /// `keybindings.mac.alt_key`.
    MacAltKey,
    /// An entry of `keybindings.sub_events`.
    SubEvent,
    /// The shortcut of a plugin command.
    PluginCommand,
    /// A general setting that exists on macOS only.
    MacSetting,
    /// A button or menu item of the easy controls.
    EasyControl,
    /// A text given by the app or taken from an action.
    Words,
    /// An app icon.
    Icon,
    /// A user SVG.
    Svg,
    /// A rule of `terminal_input.rules`.
    TerminalInputRule,
    /// A key this crate does not know.
    UnknownKey,
}

/// Why a value was left out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum DropReason {
    /// The value belongs to another platform.
    NotOnThisPlatform,
    /// The key, action, icon or token is unknown.
    Unknown,
    /// Nothing in the section uses the SVG.
    Unreferenced,
    /// Normalizing the application name a second time would change it again.
    UnstableName,
}

impl fmt::Display for DropReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotOnThisPlatform => "not on this platform",
            Self::Unknown => "unknown",
            Self::Unreferenced => "not referenced",
            Self::UnstableName => "the application name is ambiguous",
        })
    }
}
