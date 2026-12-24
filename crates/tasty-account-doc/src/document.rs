use std::collections::BTreeMap;
use std::fmt;

use toml_edit::{DocumentMut, Item, Table, TableLike, Value};

use crate::error::{DocumentError, DropReason, Dropped, Problem, SectionError, ValueKind};
use crate::fields::{Field, Fields, join};
use crate::platform::{Platform, Target};
use crate::scan::{Piece, pieces, same_table};
use crate::sections::{Section, SectionKind};
use crate::time::Timestamp;

/// The `format` of every settings document.
pub const DOCUMENT_FORMAT: &str = "tasty-settings";
/// The newest document version this crate reads, and the one it writes.
pub const DOCUMENT_VERSION: i64 = 1;
/// The largest document, in bytes.
pub const MAX_DOCUMENT_BYTES: usize = 4 * 1024 * 1024;
/// The longest device name, in Unicode code points.
pub const MAX_DEVICE_NAME_CHARS: usize = 64;
/// The longest slot name, in Unicode code points.
pub const MAX_SLOT_NAME_CHARS: usize = 32;
/// The most paths in one [`LostValues`].
pub const MAX_LOST_PATHS: usize = 256;
/// The longest path in a [`LostValues`], in Unicode code points.
pub const MAX_LOST_PATH_CHARS: usize = 256;

const HEAD: &str = "tasty_export";

/// A settings document that was read or written. Its structure is valid; the values of its sections
/// are checked when they are listed or imported.
#[derive(Debug, Clone)]
pub struct Document {
    text: String,
    root: DocumentMut,
    header: Header,
    provenance: BTreeMap<String, Provenance>,
}

/// The head section without the per-section entries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Header {
    /// When the document was made.
    pub created_at: Timestamp,
    /// The name of the device that saved it.
    pub device_name: Option<String>,
    /// The name of the Hub slot it is in.
    pub slot_name: Option<String>,
}

/// Where a section comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Provenance {
    /// The platform that last wrote it.
    pub platform: Platform,
    /// The version of the app that wrote it.
    pub app_version: String,
    /// When it was written.
    pub saved_at: Timestamp,
    /// The schema of its content.
    pub schema: i64,
}

/// What a save records about the app and the moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveInfo {
    /// The platform of the app.
    pub platform: Platform,
    /// The version of the app.
    pub app_version: String,
    /// The current time, for `created_at` and the `saved_at` of each saved section.
    pub time: Timestamp,
    /// The device name the user set, at most [`MAX_DEVICE_NAME_CHARS`].
    pub device_name: Option<String>,
    /// The slot name, at most [`MAX_SLOT_NAME_CHARS`]. For documents that go into a Hub slot only.
    pub slot_name: Option<String>,
}

/// One section of a document as an app shows it before an import.
#[derive(Debug, Clone, PartialEq)]
pub struct SectionEntry<'d> {
    /// The name in the document.
    pub name: &'d str,
    /// Where it comes from.
    pub provenance: &'d Provenance,
    /// Whether the app can take it.
    pub state: SectionState,
}

/// Whether an app can take a section.
#[derive(Debug, Clone, PartialEq)]
pub enum SectionState {
    /// It can be chosen.
    Available(ReadSection),
    /// The platform does not use this section.
    NotOnThisPlatform,
    /// It cannot be chosen, for this reason.
    Unreadable(SectionError),
}

/// A section as the target reads it.
#[derive(Debug, Clone, PartialEq)]
pub struct ReadSection {
    /// The normalized values. Dropped values are not in it.
    pub section: Section,
    /// The values that were left out.
    pub dropped: Vec<Dropped>,
    /// The paths of the values that were missing and got their default.
    pub defaulted: Vec<String>,
}

/// Why sections cannot be imported.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ImportError {
    /// The document has no section of this name.
    NotInDocument(String),
    /// The platform does not use this section.
    NotOnThisPlatform(String),
    /// The section cannot be read.
    Unreadable(SectionError),
}

impl fmt::Display for ImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotInDocument(name) => write!(f, "the document has no section {name:?}"),
            Self::NotOnThisPlatform(name) => {
                write!(f, "this platform does not use section {name:?}")
            }
            Self::Unreadable(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for ImportError {}

/// Why a document cannot be written.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum WriteError {
    /// A section does not follow the specification, or this platform does not write it.
    Section(SectionError),
    /// The same section was given twice.
    DuplicateSection(SectionKind),
    /// The device name or slot name is too long.
    NameTooLong {
        /// `device_name` or `slot_name`.
        key: &'static str,
        /// The most code points allowed.
        max: usize,
    },
    /// The result would be larger than [`MAX_DOCUMENT_BYTES`].
    TooLarge {
        /// The size in bytes.
        size: usize,
    },
    /// The result did not read back as intended and was discarded.
    Inconsistent,
}

impl fmt::Display for WriteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Section(error) => error.fmt(f),
            Self::DuplicateSection(kind) => write!(f, "section {:?} given twice", kind.name()),
            Self::NameTooLong { key, max } => write!(f, "{key} is longer than {max} characters"),
            Self::TooLarge { size } => write!(f, "the document would be too large ({size} bytes)"),
            Self::Inconsistent => f.write_str("the written document did not read back as intended"),
        }
    }
}

impl std::error::Error for WriteError {}

/// A section that an overwrite replaces and that another platform wrote. The app asks the user
/// before it goes on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverwriteWarning {
    /// The section.
    pub section: SectionKind,
    /// The platform that wrote it.
    pub written_by: Platform,
    /// The values that this platform does not have and that would be gone, grouped by kind.
    /// `None` when the section cannot be read: then all of it is replaced by something this app
    /// could not compare.
    pub lost: Option<Vec<LostValues>>,
}

/// Values of one kind that an overwrite would remove.
#[derive(Debug, Clone, PartialEq, Eq)]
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
    /// escaped in it. At most [`MAX_LOST_PATHS`] paths of at most [`MAX_LOST_PATH_CHARS`] are
    /// listed. A longer path is left out, not cut, so every path here is a whole one.
    pub paths: Vec<String>,
    /// How many more values there are whose paths are not listed.
    pub unlisted: usize,
}

impl LostValues {
    /// How many values there are, listed or not.
    pub fn count(&self) -> usize {
        self.paths.len() + self.unlisted
    }

    fn add(&mut self, path: &str) {
        if self.paths.len() < MAX_LOST_PATHS && path.chars().nth(MAX_LOST_PATH_CHARS).is_none() {
            self.paths.push(path.to_owned());
        } else {
            self.unlisted += 1;
        }
    }
}

fn header_error(error: SectionError) -> DocumentError {
    DocumentError::Header {
        path: error.path,
        problem: error.problem,
    }
}

fn section_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_lowercase())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

fn read_time(
    fields: &mut Fields<'_>,
    key: &'static str,
    parse: fn(&str) -> Result<Timestamp, crate::InvalidTimestamp>,
) -> Result<Timestamp, SectionError> {
    let text: String = fields.required(key)?;
    parse(&text).map_err(|_| fields.error(key, Problem::NotAllowed))
}

fn read_name(
    fields: &mut Fields<'_>,
    key: &'static str,
    max: usize,
) -> Result<Option<String>, SectionError> {
    let name: Option<String> = fields.optional(key)?;
    if name.as_ref().is_some_and(|n| n.chars().count() > max) {
        return Err(fields.error(key, Problem::TooLong { max }));
    }
    Ok(name)
}

fn read_provenance(item: &Item, path: String) -> Result<Provenance, SectionError> {
    let mut fields = Fields::from_item(item, path)?;
    let platform: String = fields.required("platform")?;
    Ok(Provenance {
        platform: Platform::from_name(&platform)
            .ok_or_else(|| fields.error("platform", Problem::NotAllowed))?,
        app_version: fields.required("app_version")?,
        saved_at: read_time(&mut fields, "saved_at", Timestamp::parse_with_fraction)?,
        schema: fields.required("schema")?,
    })
}

fn read_head(head: &dyn TableLike) -> Result<(Header, BTreeMap<String, Provenance>), SectionError> {
    let mut fields = Fields::new(head, HEAD);
    let header = Header {
        created_at: read_time(&mut fields, "created_at", Timestamp::parse)?,
        device_name: read_name(&mut fields, "device_name", MAX_DEVICE_NAME_CHARS)?,
        slot_name: read_name(&mut fields, "slot_name", MAX_SLOT_NAME_CHARS)?,
    };
    let mut provenance = BTreeMap::new();
    if let Some(sections) = fields.table("sections")? {
        for (name, item) in sections.entries() {
            let read = read_provenance(item, sections.path_of(name))?;
            provenance.insert(name.to_owned(), read);
        }
    }
    Ok((header, provenance))
}

impl Document {
    /// Reads a document and checks its structure and head section.
    pub fn parse(bytes: &[u8]) -> Result<Self, DocumentError> {
        if bytes.len() > MAX_DOCUMENT_BYTES {
            return Err(DocumentError::TooLarge { size: bytes.len() });
        }
        let text = std::str::from_utf8(bytes).map_err(|_| DocumentError::NotUtf8)?;
        let root: DocumentMut = text
            .parse()
            .map_err(|e: toml_edit::TomlError| DocumentError::Syntax(e.message().to_owned()))?;
        // The format and version come first: a newer version may break any other rule.
        let head = root
            .get(HEAD)
            .and_then(Item::as_table_like)
            .ok_or(DocumentError::NotSettingsDocument)?;
        if head.get("format").and_then(Item::as_str) != Some(DOCUMENT_FORMAT) {
            return Err(DocumentError::NotSettingsDocument);
        }
        let version: i64 = Fields::new(head, HEAD)
            .required("version")
            .map_err(header_error)?;
        if version > DOCUMENT_VERSION {
            return Err(DocumentError::NewerVersion { found: version });
        }
        if version < 1 {
            return Err(DocumentError::Header {
                path: join(HEAD, "version"),
                problem: Problem::OutOfRange,
            });
        }
        let (header, provenance) = read_head(head).map_err(header_error)?;
        for (name, item) in root.iter() {
            if item.as_table_like().is_none() {
                return Err(DocumentError::NotATable(name.to_owned()));
            }
            if !section_name(name) {
                return Err(DocumentError::InvalidSectionName(name.to_owned()));
            }
            if name != HEAD && !provenance.contains_key(name) {
                return Err(DocumentError::MissingProvenance(name.to_owned()));
            }
        }
        if let Some(name) = provenance
            .keys()
            .find(|name| *name == HEAD || !root.contains_key(name))
        {
            return Err(DocumentError::MissingSection(name.clone()));
        }
        Ok(Self {
            text: text.to_owned(),
            root,
            header,
            provenance,
        })
    }

    /// The text of the document, exactly as it was read or written.
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// The head section.
    pub fn header(&self) -> &Header {
        &self.header
    }

    /// Where the section comes from, if the document has it.
    pub fn provenance(&self, name: &str) -> Option<&Provenance> {
        self.provenance.get(name)
    }

    fn body(&self, name: &str) -> Option<(&str, &dyn TableLike, &Provenance)> {
        let (name, provenance) = self.provenance.get_key_value(name)?;
        let table = self.root.get(name)?.as_table_like()?;
        Some((name, table, provenance))
    }

    fn state(
        name: &str,
        table: &dyn TableLike,
        provenance: &Provenance,
        target: &Target<'_>,
    ) -> SectionState {
        let Some(kind) = SectionKind::from_name(name) else {
            return SectionState::Unreadable(SectionError::new(name, Problem::UnknownSection));
        };
        if !kind.readers().includes(target.platform) {
            return SectionState::NotOnThisPlatform;
        }
        match read_kind(kind, table, provenance, target) {
            Ok(read) => SectionState::Available(read),
            Err(error) => SectionState::Unreadable(error),
        }
    }

    /// Every section in document order, with whether the target can take it.
    pub fn list(&self, target: &Target<'_>) -> Vec<SectionEntry<'_>> {
        self.root
            .iter()
            .filter_map(|(name, _)| self.body(name))
            .map(|(name, table, provenance)| SectionEntry {
                name,
                provenance,
                state: Self::state(name, table, provenance, target),
            })
            .collect()
    }

    /// Reads the chosen sections. Fails as a whole when one of them cannot be taken.
    pub fn import(
        &self,
        names: &[&str],
        target: &Target<'_>,
    ) -> Result<Vec<ReadSection>, ImportError> {
        names
            .iter()
            .map(|name| {
                let (name, table, provenance) = self
                    .body(name)
                    .ok_or_else(|| ImportError::NotInDocument((*name).to_owned()))?;
                match Self::state(name, table, provenance, target) {
                    SectionState::Available(read) => Ok(read),
                    SectionState::NotOnThisPlatform => {
                        Err(ImportError::NotOnThisPlatform(name.to_owned()))
                    }
                    SectionState::Unreadable(error) => Err(ImportError::Unreadable(error)),
                }
            })
            .collect()
    }

    /// The sections among `kinds` that another platform wrote, with what overwriting them would
    /// remove. `target` is the app that saves.
    pub fn overwrite_warnings(
        &self,
        kinds: &[SectionKind],
        target: &Target<'_>,
    ) -> Vec<OverwriteWarning> {
        let warning = |kind: &SectionKind| {
            let (_, table, provenance) = self.body(kind.name())?;
            if provenance.platform == target.platform {
                return None;
            }
            let read = read_kind(*kind, table, provenance, target);
            Some(OverwriteWarning {
                section: *kind,
                written_by: provenance.platform,
                lost: read.ok().map(|read| group_lost(&read.dropped)),
            })
        };
        kinds.iter().filter_map(warning).collect()
    }

    /// Writes a new document with these sections only.
    pub fn create(info: &SaveInfo, sections: &[Section]) -> Result<Self, WriteError> {
        let sections = render_sections(info, sections)?;
        let mut head = Table::new();
        head.insert("format", Item::Value(DOCUMENT_FORMAT.into()));
        head.insert("version", Item::Value(DOCUMENT_VERSION.into()));
        set_head(&mut head, info);
        let mut out = render(&[HEAD], head);
        for section in &sections {
            push_apart(&mut out, &section.provenance);
        }
        for section in &sections {
            push_apart(&mut out, &section.body);
        }
        Self::parse_written(&out)
    }

    /// Writes a document in which these sections replace the ones of the same name, or are added.
    ///
    /// Every other section and its entry in the head keep their original text, also when this crate
    /// does not know the section. The head gets the new time and names and loses `author` and
    /// `signature`, which no longer hold for the changed document. Other unknown keys of the head
    /// stay.
    pub fn overwrite(&self, info: &SaveInfo, sections: &[Section]) -> Result<Self, WriteError> {
        let sections = render_sections(info, sections)?;
        let find = |name: &str| sections.iter().find(|s| s.kind.name() == name);
        let pieces = pieces(&self.text).ok_or(WriteError::Inconsistent)?;
        let text = |piece: &Piece| self.text.get(piece.range.clone()).unwrap_or_default();

        // The head is written again except for the entries of the sections that stay, when they
        // have their own tables.
        let mut head_text = String::new();
        let mut kept_provenance = String::new();
        for piece in pieces.iter().filter(|p| p.section() == HEAD) {
            let entry = match piece.path.as_slice() {
                [_, sections, name, ..] if piece.header && sections == "sections" => Some(name),
                _ => None,
            };
            match entry {
                Some(name) if find(name).is_none() => push_line(&mut kept_provenance, text(piece)),
                Some(_) => {}
                None => push_line(&mut head_text, text(piece)),
            }
        }
        let (mut head, comments) = parse_head(&head_text).ok_or(WriteError::Inconsistent)?;
        for (name, item) in take_table(&mut head, "sections").unwrap_or_default() {
            if find(&name).is_none() {
                let table = item.into_table().map_err(|_| WriteError::Inconsistent)?;
                let entry = render(&[HEAD, "sections", &name], table);
                push_line(&mut kept_provenance, &entry);
            }
        }
        head.remove("author");
        head.remove("signature");
        set_head(&mut head, info);

        let start = pieces.first().map_or(self.text.len(), |p| p.range.start);
        let mut out = self.text.get(..start).unwrap_or_default().to_owned();
        // Keys above the first header have to stay there.
        for piece in &pieces {
            if !piece.header && piece.section() != HEAD && find(piece.section()).is_none() {
                push_line(&mut out, text(piece));
            }
        }
        push_line(&mut out, &render(&[HEAD], head));
        out.push_str(&comments);
        if !kept_provenance.is_empty() {
            push_apart(&mut out, &kept_provenance);
        }
        for section in &sections {
            push_apart(&mut out, &section.provenance);
        }
        // A replaced section takes the place of the old one; an added one goes to the end.
        let mut written: Vec<SectionKind> = Vec::new();
        let mut after_new = true;
        for piece in pieces.iter().filter(|p| p.header && p.section() != HEAD) {
            match find(piece.section()) {
                Some(section) if written.contains(&section.kind) => {}
                Some(section) => {
                    push_apart(&mut out, &section.body);
                    written.push(section.kind);
                    after_new = true;
                }
                None if after_new => {
                    push_apart(&mut out, text(piece));
                    after_new = false;
                }
                None => push_line(&mut out, text(piece)),
            }
        }
        for section in sections.iter().filter(|s| !written.contains(&s.kind)) {
            push_apart(&mut out, &section.body);
        }

        let result = Self::parse_written(&out)?;
        self.check_kept(&result, |name| find(name).is_some())?;
        Ok(result)
    }

    fn parse_written(text: &str) -> Result<Self, WriteError> {
        Self::parse(text.as_bytes()).map_err(|error| match error {
            DocumentError::TooLarge { size } => WriteError::TooLarge { size },
            _ => WriteError::Inconsistent,
        })
    }

    /// Checks that every section that was not replaced still holds the same data.
    fn check_kept(&self, new: &Self, replaced: impl Fn(&str) -> bool) -> Result<(), WriteError> {
        for name in self.provenance.keys().filter(|name| !replaced(name)) {
            let kept = match (self.body(name), new.body(name)) {
                (Some((_, old, old_from)), Some((_, new, new_from))) => {
                    old_from == new_from && same_table(old, new)
                }
                _ => false,
            };
            if !kept {
                return Err(WriteError::Inconsistent);
            }
        }
        Ok(())
    }
}

fn read_kind(
    kind: SectionKind,
    table: &dyn TableLike,
    provenance: &Provenance,
    target: &Target<'_>,
) -> Result<ReadSection, SectionError> {
    let found = provenance.schema;
    if !(1..=kind.schema()).contains(&found) {
        let problem = Problem::UnsupportedSchema { found };
        return Err(SectionError::new(kind.name(), problem));
    }
    let (section, notes) = kind.read(table, target)?;
    Ok(ReadSection {
        section,
        dropped: notes.dropped,
        defaulted: notes.defaulted,
    })
}

fn group_lost(dropped: &[Dropped]) -> Vec<LostValues> {
    let mut groups = BTreeMap::new();
    for value in dropped
        .iter()
        .filter(|d| d.reason != DropReason::Unreferenced)
    {
        groups
            .entry((value.kind, value.reason))
            .or_insert_with(|| LostValues {
                kind: value.kind,
                reason: value.reason,
                paths: Vec::new(),
                unlisted: 0,
            })
            .add(&value.path);
    }
    groups.into_values().collect()
}

/// The new text of one section and of its entry in the head.
struct Rendered {
    kind: SectionKind,
    provenance: String,
    body: String,
}

fn render_sections(info: &SaveInfo, sections: &[Section]) -> Result<Vec<Rendered>, WriteError> {
    for (key, name, max) in [
        ("device_name", &info.device_name, MAX_DEVICE_NAME_CHARS),
        ("slot_name", &info.slot_name, MAX_SLOT_NAME_CHARS),
    ] {
        if name.as_ref().is_some_and(|n| n.chars().count() > max) {
            return Err(WriteError::NameTooLong { key, max });
        }
    }
    let mut rendered: Vec<Rendered> = Vec::new();
    for section in sections {
        let kind = section.kind();
        if rendered.iter().any(|r| r.kind == kind) {
            return Err(WriteError::DuplicateSection(kind));
        }
        let table = section
            .to_table(info.platform)
            .map_err(WriteError::Section)?;
        let mut entry = Table::new();
        for (key, value) in [
            ("platform", Value::from(info.platform.as_str())),
            ("app_version", info.app_version.write()),
            ("saved_at", info.time.as_str().into()),
            ("schema", kind.schema().into()),
        ] {
            entry.insert(key, Item::Value(value));
        }
        rendered.push(Rendered {
            kind,
            provenance: render(&[HEAD, "sections", kind.name()], entry),
            body: render(&[kind.name()], table),
        });
    }
    Ok(rendered)
}

/// Sets the values that every save renews.
fn set_head(head: &mut Table, info: &SaveInfo) {
    head.insert("created_at", Item::Value(info.time.as_str().into()));
    for (key, name) in [
        ("device_name", &info.device_name),
        ("slot_name", &info.slot_name),
    ] {
        match name {
            Some(name) => {
                head.insert(key, Item::Value(name.write()));
            }
            None => {
                head.remove(key);
            }
        }
    }
}

/// Reads the head section from its own pieces, as a table that is written with a header, and the
/// comments after it.
fn parse_head(text: &str) -> Option<(Table, String)> {
    let mut root: DocumentMut = text.parse().ok()?;
    let mut head = root.remove(HEAD)?.into_table().ok()?;
    head.set_implicit(false);
    head.set_dotted(false);
    let comments = root.trailing().as_str().unwrap_or_default().to_owned();
    Some((head, comments))
}

fn take_table(table: &mut Table, key: &str) -> Option<Table> {
    table.remove(key)?.into_table().ok()
}

/// Writes a table under the header `[path]`.
fn render(path: &[&str], mut table: Table) -> String {
    table.set_implicit(false);
    table.set_dotted(false);
    let mut item = Item::Table(table);
    for key in path.iter().skip(1).rev() {
        let mut parent = Table::new();
        parent.set_implicit(true);
        parent.insert(key, item);
        item = Item::Table(parent);
    }
    let mut root = DocumentMut::new();
    root.insert(path.first().copied().unwrap_or_default(), item);
    root.to_string()
}

/// Appends text that has to start on its own line.
fn push_line(out: &mut String, text: &str) {
    if !out.is_empty() && !out.ends_with(['\n', '\u{feff}']) {
        out.push('\n');
    }
    out.push_str(text);
}

/// Appends text after an empty line.
fn push_apart(out: &mut String, text: &str) {
    push_line(out, "");
    if !(out.is_empty()
        || out.ends_with("\n\n")
        || out.ends_with("\n\r\n")
        || text.starts_with('\n'))
    {
        out.push('\n');
    }
    out.push_str(text);
}
