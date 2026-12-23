//! The errors of reading and writing settings documents. Each has the variants of the error of
//! `tasty-account-doc` it stands for, and its text (`toString()` in Kotlin) is the same sentence.
//! `Other` stands for what a later version of that crate may add.

use std::fmt;

use tasty_account_doc as core;

use crate::checks::AppCheckError;
use crate::count;

/// What is wrong with a value.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ValueProblem {
    /// The section name is not one this version knows.
    UnknownSection,
    /// The section schema is newer than this version knows, or below 1.
    UnsupportedSchema {
        /// The schema in the document.
        found: i64,
    },
    /// The value has another type.
    WrongType {
        /// The expected type.
        expected: String,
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
        expected: u64,
    },
    /// A list or a text is longer than allowed.
    TooLong {
        /// The most items, characters or bytes allowed.
        max: u64,
    },
    /// Menus are nested deeper than allowed.
    TooDeep {
        /// The deepest level allowed.
        max: u64,
    },
    /// The value appears twice where it may appear once.
    Duplicate,
    /// The value refers to something the section does not contain.
    DanglingReference,
    /// The app refused the SVG.
    SvgRefused,
    /// The value cannot be written because a reader would drop it.
    WouldBeDropped {
        /// Why it would be dropped.
        reason: DropReason,
    },
    /// Another problem.
    Other {
        /// Its text.
        detail: String,
    },
}

impl From<core::Problem> for ValueProblem {
    fn from(problem: core::Problem) -> Self {
        use core::Problem as P;
        match problem {
            P::UnknownSection => Self::UnknownSection,
            P::UnsupportedSchema { found } => Self::UnsupportedSchema { found },
            P::WrongType { expected } => Self::WrongType {
                expected: expected.to_owned(),
            },
            P::Missing => Self::Missing,
            P::OutOfRange => Self::OutOfRange,
            P::NotAllowed => Self::NotAllowed,
            P::WrongLength { expected } => Self::WrongLength {
                expected: count(expected),
            },
            P::TooLong { max } => Self::TooLong { max: count(max) },
            P::TooDeep { max } => Self::TooDeep { max: count(max) },
            P::Duplicate => Self::Duplicate,
            P::DanglingReference => Self::DanglingReference,
            P::SvgRefused => Self::SvgRefused,
            P::WouldBeDropped(reason) => Self::WouldBeDropped {
                reason: reason.into(),
            },
            other => Self::Other {
                detail: other.to_string(),
            },
        }
    }
}

impl fmt::Display for ValueProblem {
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
            Self::WouldBeDropped { reason } => write!(f, "cannot be written: {reason}"),
            Self::Other { detail } => f.write_str(detail),
        }
    }
}

/// Why a value was left out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum DropReason {
    /// The value belongs to another platform.
    NotOnThisPlatform,
    /// The key, action, icon or token is unknown.
    Unknown,
    /// Nothing in the section uses the SVG.
    Unreferenced,
    /// Normalizing the application name a second time would change it again.
    UnstableName,
    /// Another reason.
    Other,
}

impl From<core::DropReason> for DropReason {
    fn from(reason: core::DropReason) -> Self {
        use core::DropReason as R;
        match reason {
            R::NotOnThisPlatform => Self::NotOnThisPlatform,
            R::Unknown => Self::Unknown,
            R::Unreferenced => Self::Unreferenced,
            R::UnstableName => Self::UnstableName,
            _ => Self::Other,
        }
    }
}

impl fmt::Display for DropReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotOnThisPlatform => "not on this platform",
            Self::Unknown => "unknown",
            Self::Unreferenced => "not referenced",
            Self::UnstableName => "the application name is ambiguous",
            Self::Other => "another reason",
        })
    }
}

/// The kind of a dropped or lost value, for messages that count values by kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ValueKind {
    /// The shortcut of an action.
    ActionShortcut,
    /// One key token.
    KeyToken,
    /// A key that switches by number.
    NumberSwitch,
    /// The modifiers that turn a move into a copy.
    DragModifier,
    /// The key that `alt` means on macOS.
    MacAltKey,
    /// A sub event.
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
    AppIcon,
    /// A user SVG.
    Svg,
    /// A terminal input rule.
    TerminalInputRule,
    /// A key this version does not know.
    UnknownKey,
    /// Another kind.
    Other,
}

impl From<core::ValueKind> for ValueKind {
    fn from(kind: core::ValueKind) -> Self {
        use core::ValueKind as K;
        match kind {
            K::Action => Self::ActionShortcut,
            K::KeyToken => Self::KeyToken,
            K::NumberSwitch => Self::NumberSwitch,
            K::DragModifier => Self::DragModifier,
            K::MacAltKey => Self::MacAltKey,
            K::SubEvent => Self::SubEvent,
            K::PluginCommand => Self::PluginCommand,
            K::MacSetting => Self::MacSetting,
            K::EasyControl => Self::EasyControl,
            K::Words => Self::Words,
            K::Icon => Self::AppIcon,
            K::Svg => Self::Svg,
            K::TerminalInputRule => Self::TerminalInputRule,
            K::UnknownKey => Self::UnknownKey,
            _ => Self::Other,
        }
    }
}

/// Why a whole document cannot be read.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Error)]
#[uniffi::export(Display)]
pub enum DocumentFailure {
    /// Larger than `Limits.document_bytes`.
    TooLarge {
        /// The size in bytes.
        size: u64,
    },
    /// Not UTF-8.
    NotUtf8,
    /// Not valid TOML.
    Syntax {
        /// The parser's message.
        detail: String,
    },
    /// Not a Tasty settings document.
    NotSettingsDocument,
    /// The document version is newer than this version knows. The app needs an update.
    NewerVersion {
        /// The version in the document.
        found: i64,
    },
    /// A value in the head section is missing or does not follow the specification.
    Header {
        /// The dotted path of the value.
        path: String,
        /// What is wrong with it.
        problem: ValueProblem,
    },
    /// A top-level key holds something other than a table.
    NotATable {
        /// The key.
        name: String,
    },
    /// A top-level table name is not a valid section name.
    InvalidSectionName {
        /// The name.
        name: String,
    },
    /// A section has no entry in the head section.
    MissingProvenance {
        /// The section.
        name: String,
    },
    /// The head section has an entry for a section that is not there.
    MissingSection {
        /// The section.
        name: String,
    },
    /// Another failure.
    Other {
        /// Its text.
        detail: String,
    },
}

impl From<core::DocumentError> for DocumentFailure {
    fn from(error: core::DocumentError) -> Self {
        use core::DocumentError as E;
        match error {
            E::TooLarge { size } => Self::TooLarge { size: count(size) },
            E::NotUtf8 => Self::NotUtf8,
            E::Syntax(detail) => Self::Syntax { detail },
            E::NotSettingsDocument => Self::NotSettingsDocument,
            E::NewerVersion { found } => Self::NewerVersion { found },
            E::Header { path, problem } => Self::Header {
                path,
                problem: problem.into(),
            },
            E::NotATable(name) => Self::NotATable { name },
            E::InvalidSectionName(name) => Self::InvalidSectionName { name },
            E::MissingProvenance(name) => Self::MissingProvenance { name },
            E::MissingSection(name) => Self::MissingSection { name },
            other => Self::Other {
                detail: other.to_string(),
            },
        }
    }
}

impl fmt::Display for DocumentFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge { size } => write!(f, "the document is too large ({size} bytes)"),
            Self::NotUtf8 => f.write_str("the document is not UTF-8"),
            Self::Syntax { detail } => write!(f, "the document is not valid TOML: {detail}"),
            Self::NotSettingsDocument => f.write_str("not a Tasty settings document"),
            Self::NewerVersion { found } => write!(f, "document version {found} is not supported"),
            Self::Header { path, problem } => write!(f, "{path}: {problem}"),
            Self::NotATable { name } => write!(f, "top-level value {name:?} is not a table"),
            Self::InvalidSectionName { name } => write!(f, "invalid section name {name:?}"),
            Self::MissingProvenance { name } => write!(f, "section {name:?} has no provenance"),
            Self::MissingSection { name } => {
                write!(f, "provenance of {name:?} has no section in the document")
            }
            Self::Other { detail } => f.write_str(detail),
        }
    }
}

impl std::error::Error for DocumentFailure {}

/// Why one section is not valid.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Error)]
#[uniffi::export(Display)]
pub enum SectionFailure {
    /// A value does not follow the specification.
    Invalid {
        /// The dotted path of the value, starting with the section name.
        path: String,
        /// What is wrong with it.
        problem: ValueProblem,
    },
}

impl fmt::Display for SectionFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self::Invalid { path, problem } = self;
        write!(f, "{path}: {problem}")
    }
}

impl std::error::Error for SectionFailure {}

/// Why sections cannot be imported. None of the chosen sections was read.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Error)]
#[uniffi::export(Display)]
pub enum ImportFailure {
    /// The document has no section of this name.
    NotInDocument {
        /// The name.
        name: String,
    },
    /// Android does not use this section.
    NotOnThisPlatform {
        /// The name.
        name: String,
    },
    /// The section cannot be read.
    Unreadable {
        /// The dotted path of the value, starting with the section name.
        path: String,
        /// What is wrong with it.
        problem: ValueProblem,
    },
    /// The app could not answer a check.
    AppCheck {
        /// The app's error text.
        reason: String,
    },
    /// Another failure.
    Other {
        /// Its text.
        detail: String,
    },
}

impl From<core::ImportError> for ImportFailure {
    fn from(error: core::ImportError) -> Self {
        use core::ImportError as E;
        match error {
            E::NotInDocument(name) => Self::NotInDocument { name },
            E::NotOnThisPlatform(name) => Self::NotOnThisPlatform { name },
            E::Unreadable(core::SectionError { path, problem }) => Self::Unreadable {
                path,
                problem: problem.into(),
            },
            other => Self::Other {
                detail: other.to_string(),
            },
        }
    }
}

impl From<AppCheckError> for ImportFailure {
    fn from(error: AppCheckError) -> Self {
        let AppCheckError::Failed { reason } = error;
        Self::AppCheck { reason }
    }
}

impl fmt::Display for ImportFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotInDocument { name } => write!(f, "the document has no section {name:?}"),
            Self::NotOnThisPlatform { name } => {
                write!(f, "this platform does not use section {name:?}")
            }
            Self::Unreadable { path, problem } => write!(f, "{path}: {problem}"),
            Self::AppCheck { reason } => {
                write!(f, "the app could not check the section: {reason}")
            }
            Self::Other { detail } => f.write_str(detail),
        }
    }
}

impl std::error::Error for ImportFailure {}

/// Why a document cannot be written.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Error)]
#[uniffi::export(Display)]
pub enum WriteFailure {
    /// A section does not follow the specification.
    Section {
        /// The dotted path of the value, starting with the section name.
        path: String,
        /// What is wrong with it.
        problem: ValueProblem,
    },
    /// The same section was given twice.
    DuplicateSection {
        /// The section.
        name: String,
    },
    /// The device name or slot name is too long.
    NameTooLong {
        /// `device_name` or `slot_name`.
        key: String,
        /// The most code points allowed.
        max: u64,
    },
    /// The result would be larger than `Limits.document_bytes`.
    TooLarge {
        /// The size in bytes.
        size: u64,
    },
    /// The time is after the year 9999.
    InvalidTime,
    /// The result did not read back as intended and was discarded.
    Inconsistent,
    /// Another failure.
    Other {
        /// Its text.
        detail: String,
    },
}

impl From<core::WriteError> for WriteFailure {
    fn from(error: core::WriteError) -> Self {
        use core::WriteError as E;
        match error {
            E::Section(error) => error.into(),
            E::DuplicateSection(kind) => Self::DuplicateSection {
                name: kind.name().to_owned(),
            },
            E::NameTooLong { key, max } => Self::NameTooLong {
                key: key.to_owned(),
                max: count(max),
            },
            E::TooLarge { size } => Self::TooLarge { size: count(size) },
            E::Inconsistent => Self::Inconsistent,
            other => Self::Other {
                detail: other.to_string(),
            },
        }
    }
}

impl From<core::SectionError> for WriteFailure {
    fn from(error: core::SectionError) -> Self {
        Self::Section {
            path: error.path,
            problem: error.problem.into(),
        }
    }
}

impl From<core::InvalidTimestamp> for WriteFailure {
    fn from(_: core::InvalidTimestamp) -> Self {
        Self::InvalidTime
    }
}

impl fmt::Display for WriteFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Section { path, problem } => write!(f, "{path}: {problem}"),
            Self::DuplicateSection { name } => write!(f, "section {name:?} given twice"),
            Self::NameTooLong { key, max } => write!(f, "{key} is longer than {max} characters"),
            Self::TooLarge { size } => write!(f, "the document would be too large ({size} bytes)"),
            Self::InvalidTime => f.write_str("the time cannot be written"),
            Self::Inconsistent => f.write_str("the written document did not read back as intended"),
            Self::Other { detail } => f.write_str(detail),
        }
    }
}

impl std::error::Error for WriteFailure {}
