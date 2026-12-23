//! Helpers shared by the integration tests.
#![allow(dead_code)]

use tasty_account_doc::{
    Document, Platform, ReadSection, SaveInfo, Section, SectionError, SectionKind, SectionState,
    Target, Timestamp,
};

pub const TIME: &str = "2026-12-23T09:30:00Z";

/// A document with one section, written by `platform`, whose TOML is `body`.
pub fn with_section(name: &str, platform: &str, body: &str) -> Document {
    let text = format!(
        "[tasty_export]\nformat = \"tasty-settings\"\nversion = 1\ncreated_at = \"{TIME}\"\n\n\
         [tasty_export.sections.{name}]\nplatform = \"{platform}\"\napp_version = \"0.1.0\"\n\
         saved_at = \"{TIME}\"\nschema = 1\n\n{body}\n"
    );
    Document::parse(text.as_bytes()).unwrap_or_else(|e| panic!("{e}\n{text}"))
}

pub fn read_with(
    kind: SectionKind,
    target: &Target,
    body: &str,
) -> Result<ReadSection, SectionError> {
    let document = with_section(kind.name(), target.platform.as_str(), body);
    match document.list(target).remove(0).state {
        SectionState::Available(read) => Ok(read),
        SectionState::Unreadable(error) => Err(error),
        SectionState::NotOnThisPlatform => panic!("{} is not on {}", kind.name(), target.platform),
    }
}

/// Reads a section on a platform that has it.
pub fn read(kind: SectionKind, body: &str) -> Result<ReadSection, SectionError> {
    let platform = if kind.readers().includes(Platform::Linux) {
        Platform::Linux
    } else {
        Platform::Android
    };
    read_with(kind, &Target::new(platform), body)
}

pub fn info(platform: Platform) -> SaveInfo {
    SaveInfo {
        platform,
        app_version: "9.9.9".to_owned(),
        time: Timestamp::parse("2027-01-02T03:04:05Z").unwrap(),
        device_name: None,
        slot_name: None,
    }
}

/// Fills in the actions a written `keybindings` section has to have. Others stay as they are.
pub fn complete(platform: Platform, mut section: Section) -> Section {
    if let Section::Keybindings(keybindings) = &mut section {
        for (name, tokens) in tasty_account_doc::actions::default_actions(platform) {
            keybindings.actions.entry(name).or_insert(tokens);
        }
    }
    section
}

/// Writes the section on the platform and reads it back.
pub fn round_trip(platform: Platform, section: &Section) -> Section {
    let name = section.kind().name();
    let written = Document::create(&info(platform), std::slice::from_ref(section))
        .unwrap_or_else(|e| panic!("{name}: {e}"));
    let again = Document::parse(written.as_str().as_bytes()).unwrap();
    let mut read = again.import(&[name], &Target::new(platform)).unwrap();
    assert!(read[0].dropped.is_empty(), "{:?}", read[0].dropped);
    read.remove(0).section
}

pub fn spec(file: &str) -> String {
    let path = format!("{}/../../docs/spec/{file}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{path}: {e}"))
        .replace("\r\n", "\n")
}

/// The contents of every TOML code block.
pub fn toml_blocks(markdown: &str) -> Vec<&str> {
    markdown
        .split("```toml\n")
        .skip(1)
        .map(|rest| rest.split("```").next().unwrap())
        .collect()
}
