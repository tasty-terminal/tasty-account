//! Settings documents (docs/spec/document.md), read and written as Android does.

use std::sync::Arc;

use tasty_account_doc as core;

use crate::checks::{AppCheckError, AppChecks, with_target};
use crate::count;
use crate::document_error::{
    DocumentFailure, DropReason, ImportFailure, SectionFailure, ValueKind, ValueProblem,
    WriteFailure,
};
use crate::sections::SettingsSection;

/// The platforms a section can come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum Platform {
    /// Desktop Tasty on Linux.
    Linux,
    /// Desktop Tasty on macOS.
    Macos,
    /// Desktop Tasty on Windows.
    Windows,
    /// Tasty Android.
    Android,
}

crate::same_variants!(core::Platform => Platform { Linux, Macos, Windows, Android });

/// The sections Android can save.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum AndroidSection {
    /// `language`
    Language,
    /// `keybindings`
    Keybindings,
    /// `easy_controls`
    EasyControls,
    /// `key_remote`
    KeyRemote,
    /// `layouts`
    Layouts,
}

crate::same_variants!(AndroidSection => core::SectionKind {
    Language, Keybindings, EasyControls, KeyRemote, Layouts,
});

#[uniffi::export]
impl AndroidSection {
    /// The name in a document.
    pub fn document_name(&self) -> String {
        core::SectionKind::from(*self).name().to_owned()
    }
}

/// The head section without the per-section entries.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct DocumentHeader {
    /// When the document was made (RFC 3339, UTC).
    pub created_at: String,
    /// The name of the device that saved it.
    pub device_name: Option<String>,
    /// The name of the Hub slot it is in.
    pub slot_name: Option<String>,
}

/// Where a section comes from.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct SectionProvenance {
    /// The platform that last wrote it.
    pub platform: Platform,
    /// The version of the app that wrote it.
    pub app_version: String,
    /// When it was written (RFC 3339, UTC).
    pub saved_at: String,
    /// The schema of its content.
    pub schema: i64,
}

impl From<&core::Provenance> for SectionProvenance {
    fn from(provenance: &core::Provenance) -> Self {
        Self {
            platform: provenance.platform.into(),
            app_version: provenance.app_version.clone(),
            saved_at: provenance.saved_at.as_str().to_owned(),
            schema: provenance.schema,
        }
    }
}

/// What a save records about the app and the moment. The platform is always Android.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct SaveInfo {
    /// The version of the app.
    pub app_version: String,
    /// The current time in seconds since 1970-01-01T00:00:00Z.
    pub unix_seconds: u64,
    /// The device name the user set, at most `Limits.device_name_chars`.
    pub device_name: Option<String>,
    /// The slot name, at most `Limits.slot_name_chars`. For documents that go into a Hub slot
    /// only.
    pub slot_name: Option<String>,
}

impl SaveInfo {
    fn into_core(self) -> Result<core::SaveInfo, WriteFailure> {
        Ok(core::SaveInfo {
            platform: core::Platform::Android,
            app_version: self.app_version,
            time: core::Timestamp::from_unix_seconds(self.unix_seconds)?,
            device_name: self.device_name,
            slot_name: self.slot_name,
        })
    }
}

/// One section of a document as the app shows it before an import.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct SectionEntry {
    /// The name in the document.
    pub name: String,
    /// Where it comes from.
    pub provenance: SectionProvenance,
    /// Whether the app can take it.
    pub state: SectionState,
}

/// Whether the app can take a section.
#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
pub enum SectionState {
    /// It can be chosen.
    Available {
        /// The section as Android reads it.
        read: ReadSection,
    },
    /// Android does not use this section.
    NotOnThisPlatform,
    /// It cannot be chosen.
    Unreadable {
        /// The dotted path of the value, starting with the section name.
        path: String,
        /// What is wrong with it.
        problem: ValueProblem,
    },
}

impl From<core::SectionState> for SectionState {
    fn from(state: core::SectionState) -> Self {
        match state {
            core::SectionState::Available(read) => match ReadSection::from_core(read) {
                Some(read) => Self::Available { read },
                None => Self::NotOnThisPlatform,
            },
            core::SectionState::NotOnThisPlatform => Self::NotOnThisPlatform,
            core::SectionState::Unreadable(error) => Self::Unreadable {
                path: error.path,
                problem: error.problem.into(),
            },
        }
    }
}

/// A section as Android reads it.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct ReadSection {
    /// The normalized values. Dropped values are not in it.
    pub section: SettingsSection,
    /// The values that were left out.
    pub dropped: Vec<DroppedValue>,
    /// The paths of the values that were missing and got their default.
    pub defaulted: Vec<String>,
}

impl ReadSection {
    /// `None` for a section Android does not have, which an Android target never reads.
    fn from_core(read: core::ReadSection) -> Option<Self> {
        Some(Self {
            section: SettingsSection::from_core(read.section)?,
            dropped: read.dropped.into_iter().map(Into::into).collect(),
            defaulted: read.defaulted,
        })
    }
}

/// One value that reading a section left out.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct DroppedValue {
    /// The dotted path of the value, starting with the section name.
    pub path: String,
    /// What kind of value it is.
    pub kind: ValueKind,
    /// Why it was left out.
    pub reason: DropReason,
}

impl From<core::Dropped> for DroppedValue {
    fn from(dropped: core::Dropped) -> Self {
        Self {
            path: dropped.path,
            kind: dropped.kind.into(),
            reason: dropped.reason.into(),
        }
    }
}

/// A section that an overwrite replaces and that another platform wrote. Ask the user before going
/// on.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct OverwriteWarning {
    /// The name of the section.
    pub section: String,
    /// The platform that wrote it.
    pub written_by: Platform,
    /// The values that Android does not have and that would be gone, grouped by kind. Null when the
    /// section cannot be read: then all of it is replaced by something this app could not compare.
    pub lost: Option<Vec<LostValues>>,
}

/// Values of one kind that an overwrite would remove.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct LostValues {
    /// The kind of value.
    pub kind: ValueKind,
    /// [`DropReason::NotOnThisPlatform`] for values of other platforms, [`DropReason::Unknown`]
    /// for values this app does not know, [`DropReason::UnstableName`] for rules of an application
    /// whose name is ambiguous.
    pub reason: DropReason,
    /// The dotted paths of the values, starting with the section name, in the order in which the
    /// section is read. The app finds the name of a setting by its path. List items have their
    /// index: `keybindings.sub_events[0]`.
    ///
    /// The document can come from another device, so a path can contain text that nobody checked.
    /// Do not show a path that the app does not know. A key that is not a bare TOML key is quoted,
    /// and control characters, line breaks and characters that change the text direction are
    /// escaped in it. At most 256 paths of at most 256 code points are listed. A longer path is
    /// left out, not cut, so every path here is a whole one.
    pub paths: Vec<String>,
    /// How many more values there are whose paths are not listed.
    pub unlisted: u64,
}

#[uniffi::export]
impl LostValues {
    /// How many values there are, listed or not.
    pub fn count(&self) -> u64 {
        count(self.paths.len()).saturating_add(self.unlisted)
    }
}

impl From<core::OverwriteWarning> for OverwriteWarning {
    fn from(warning: core::OverwriteWarning) -> Self {
        let lost = |lost: core::LostValues| LostValues {
            kind: lost.kind.into(),
            reason: lost.reason.into(),
            paths: lost.paths,
            unlisted: count(lost.unlisted),
        };
        Self {
            section: warning.section.name().to_owned(),
            written_by: warning.written_by.into(),
            lost: warning
                .lost
                .map(|list| list.into_iter().map(lost).collect()),
        }
    }
}

/// A settings document that was read or written. Its structure is valid; the values of its sections
/// are checked when they are listed or imported.
#[derive(Debug, uniffi::Object)]
pub struct SettingsDocument {
    document: core::Document,
}

impl SettingsDocument {
    fn wrap(document: core::Document) -> Arc<Self> {
        Arc::new(Self { document })
    }
}

#[uniffi::export]
impl SettingsDocument {
    /// Reads a document and checks its structure and head section. Refuses more than
    /// `Limits.document_bytes`; check the size of a file before reading it into memory.
    #[uniffi::constructor]
    pub fn parse(bytes: Vec<u8>) -> Result<Arc<Self>, DocumentFailure> {
        Ok(Self::wrap(core::Document::parse(&bytes)?))
    }

    /// Writes a new document with these sections only.
    #[uniffi::constructor]
    pub fn create(
        info: SaveInfo,
        sections: Vec<SettingsSection>,
    ) -> Result<Arc<Self>, WriteFailure> {
        let document = core::Document::create(&info.into_core()?, &sections_to_core(sections)?)?;
        Ok(Self::wrap(document))
    }

    /// Writes a document in which these sections replace the ones of the same name, or are added.
    /// This document stays as it is.
    ///
    /// Every other section and its provenance keep their original text, also when this version does
    /// not know the section.
    pub fn overwrite(
        &self,
        info: SaveInfo,
        sections: Vec<SettingsSection>,
    ) -> Result<Arc<Self>, WriteFailure> {
        let sections = sections_to_core(sections)?;
        Ok(Self::wrap(
            self.document.overwrite(&info.into_core()?, &sections)?,
        ))
    }

    /// The bytes of the document (UTF-8), exactly as it was read or written: what goes into a file
    /// or into `seal_slot`.
    pub fn bytes(&self) -> Vec<u8> {
        self.document.as_str().as_bytes().to_vec()
    }

    /// The head section.
    pub fn header(&self) -> DocumentHeader {
        let header = self.document.header();
        DocumentHeader {
            created_at: header.created_at.as_str().to_owned(),
            device_name: header.device_name.clone(),
            slot_name: header.slot_name.clone(),
        }
    }

    /// Where the section comes from, if the document has it.
    pub fn provenance(&self, name: String) -> Option<SectionProvenance> {
        self.document.provenance(&name).map(Into::into)
    }

    /// Every section in document order, with whether the app can take it.
    pub fn list_sections(
        &self,
        checks: Arc<dyn AppChecks>,
    ) -> Result<Vec<SectionEntry>, AppCheckError> {
        let entry = |entry: core::SectionEntry<'_>| SectionEntry {
            name: entry.name.to_owned(),
            provenance: entry.provenance.into(),
            state: entry.state.into(),
        };
        with_target(checks.as_ref(), |target| {
            self.document.list(target).into_iter().map(entry).collect()
        })
    }

    /// Reads the chosen sections, in the order of `names`. Fails as a whole when one of them cannot
    /// be taken.
    pub fn import_sections(
        &self,
        names: Vec<String>,
        checks: Arc<dyn AppChecks>,
    ) -> Result<Vec<ReadSection>, ImportFailure> {
        let chosen: Vec<&str> = names.iter().map(String::as_str).collect();
        let read = with_target(checks.as_ref(), |target| {
            self.document.import(&chosen, target)
        })??;
        read.into_iter()
            .zip(names)
            .map(|(read, name)| {
                ReadSection::from_core(read).ok_or(ImportFailure::NotOnThisPlatform { name })
            })
            .collect()
    }

    /// The sections among `sections` that another platform wrote, with what overwriting them would
    /// remove. Show them and ask before `overwrite`.
    pub fn overwrite_warnings(
        &self,
        sections: Vec<AndroidSection>,
        checks: Arc<dyn AppChecks>,
    ) -> Result<Vec<OverwriteWarning>, AppCheckError> {
        let kinds: Vec<core::SectionKind> = sections.into_iter().map(Into::into).collect();
        let warnings = with_target(checks.as_ref(), |target| {
            self.document.overwrite_warnings(&kinds, target)
        })?;
        Ok(warnings.into_iter().map(Into::into).collect())
    }
}

fn sections_to_core(
    sections: Vec<SettingsSection>,
) -> Result<Vec<core::Section>, core::SectionError> {
    sections
        .into_iter()
        .map(SettingsSection::into_core)
        .collect()
}

/// A section after [`repair_section`].
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct RepairedSection {
    /// The section to write.
    pub section: SettingsSection,
    /// The paths of the values that were changed. Tell the user when there are any.
    pub changed: Vec<String>,
}

/// Applies the export rules for app values that are out of range. Values those rules do not cover
/// stay as they are and fail when written. The app's own settings are not to be changed by this.
#[uniffi::export]
pub fn repair_section(section: SettingsSection) -> Result<RepairedSection, SectionFailure> {
    let mut repaired = section.clone().into_core()?;
    let changed = repaired.repair();
    Ok(RepairedSection {
        section: SettingsSection::from_core(repaired).unwrap_or(section),
        changed,
    })
}

/// Checks that the section can be written. Writing a document makes the same check.
#[uniffi::export]
pub fn check_section(section: SettingsSection) -> Result<(), SectionFailure> {
    Ok(section.into_core()?.check(core::Platform::Android)?)
}
