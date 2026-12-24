//! The Tasty settings document: its format, its sections and the action names (docs/spec/document.md).
//!
//! A [`Document`] is one TOML file. [`Document::parse`] checks its structure, [`Document::list`]
//! tells an app which sections it can take, and [`Document::import`] returns the chosen ones as
//! typed values. [`Document::create`] writes a new document, and [`Document::overwrite`] replaces
//! sections of an existing one while every other section keeps its original text.
//!
//! The crate knows the sections, not how an app stores its own settings. Each app converts between
//! the two.
#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing,
        clippy::string_slice,
        clippy::unreachable
    )
)]

pub mod actions;
mod document;
mod error;
mod fields;
mod platform;
mod scan;
pub mod sections;
mod time;
mod token;

pub use document::{
    DOCUMENT_FORMAT, DOCUMENT_VERSION, Document, Header, ImportError, LostValues,
    MAX_DEVICE_NAME_CHARS, MAX_DOCUMENT_BYTES, MAX_LOST_PATH_CHARS, MAX_LOST_PATHS,
    MAX_SLOT_NAME_CHARS, OverwriteWarning, Provenance, ReadSection, SaveInfo, SectionEntry,
    SectionState, WriteError,
};
pub use error::{DocumentError, DropReason, Dropped, Problem, SectionError, ValueKind};
pub use platform::{Platform, Target};
pub use sections::{Readers, Section, SectionKind};
pub use time::{InvalidTimestamp, Timestamp};
pub use token::{InvalidToken, KeyToken, Modifiers};
