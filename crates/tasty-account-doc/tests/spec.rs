//! Checks the crate against the text of the specification.

mod common;

use common::{complete, read, round_trip, spec, toml_blocks};
use tasty_account_doc::actions::{ACTIONS, AndroidUse};
use tasty_account_doc::sections::{Theme, ThemeColors};
use tasty_account_doc::{Document, Platform, Problem, Section, SectionKind, SectionState, Target};

fn code_spans(text: &str) -> Vec<&str> {
    text.split('`').skip(1).step_by(2).collect()
}

fn rows(text: &str) -> impl Iterator<Item = Vec<&str>> {
    text.lines()
        .filter(|l| l.starts_with("| `") || l.starts_with("| [`"))
        .map(|l| l.trim_matches('|').split(" | ").map(str::trim).collect())
}

#[test]
fn the_action_table_is_the_registry() {
    let text = spec("actions.md");
    let table = text.split("## 등록부").nth(1).unwrap();
    let mut count = 0;
    for (row, action) in rows(table).zip(ACTIONS) {
        let [name, meaning, keys, desktop, android] = row[..] else {
            panic!("{row:?}");
        };
        assert_eq!(code_spans(name), [action.name]);
        assert_eq!(meaning, action.meaning, "{name}");
        assert_eq!(code_spans(keys), action.desktop_keys, "{name}");
        assert_eq!(desktop == "예", action.desktop, "{name}");
        let (android_use, android_keys) = match android {
            "예" => (AndroidUse::Keys, action.desktop_keys),
            "예. 기본 키 없음" => (AndroidUse::Keys, &[][..]),
            "손쉬운 조작에서만" => (AndroidUse::EasyControlsOnly, &[][..]),
            "아니요" => (AndroidUse::No, &[][..]),
            other => panic!("{name}: {other}"),
        };
        assert_eq!(action.android, android_use, "{name}");
        assert_eq!(action.android_keys, android_keys, "{name}");
        count += 1;
    }
    assert_eq!(rows(table).count(), ACTIONS.len());
    assert_eq!(count, 109);
}

#[test]
fn the_section_table_is_the_section_list() {
    let text = spec("sections.md");
    let table = text.split("## 섹션 목록").nth(1).unwrap();
    let table = table.split("\n## ").next().unwrap();
    let listed: Vec<(String, String)> = rows(table)
        .map(|row| {
            assert_eq!(row[2], "1");
            (code_spans(row[0])[0].to_owned(), row[1].to_owned())
        })
        .collect();
    let known: Vec<(String, String)> = SectionKind::ALL
        .iter()
        .map(|kind| {
            assert_eq!(kind.schema(), 1);
            let readers = match kind.readers() {
                tasty_account_doc::Readers::All => "공통",
                tasty_account_doc::Readers::Desktop => "데스크톱",
                tasty_account_doc::Readers::Android => "Android",
            };
            (kind.name().to_owned(), readers.to_owned())
        })
        .collect();
    assert_eq!(listed, known);
    assert_eq!(known.len(), 20);
}

#[test]
fn the_color_table_is_the_theme() {
    let text = spec("sections.md");
    let table = text.split("색 이름:").nth(1).unwrap();
    let table = table.split("색 표기:").next().unwrap();
    let mut listed = code_spans(table);
    assert_eq!(listed.len(), 47);
    listed.retain(|name| *name != "search_match_active_fg");
    assert_eq!(listed, ThemeColors::REQUIRED);
}

/// The defaults in the tables, for the sections whose tables have a default column.
#[test]
fn the_tables_give_the_defaults() {
    let text = spec("sections.md");
    let mut checked = 0;
    for kind in [
        SectionKind::General,
        SectionKind::Notification,
        SectionKind::Accessibility,
        SectionKind::Overlay,
        SectionKind::ModifierHint,
        SectionKind::RemoteAttach,
        SectionKind::TaskPipeline,
        SectionKind::AnomalyDetection,
        SectionKind::ChildGraph,
        SectionKind::Performance,
    ] {
        let name = kind.name();
        let part = text.split(&format!("\n### {name}\n")).nth(1).unwrap();
        let table = part.trim_start().split("\n\n").next().unwrap();
        assert!(table.starts_with("| 키 |"), "{name}");
        let mut body = format!("[{name}]\n");
        for row in rows(table) {
            let value = code_spans(row[2])[0];
            body.push_str(&format!("{} = {value}\n", code_spans(row[0])[0]));
            checked += 1;
        }
        let target = Target::new(Platform::Macos);
        let explicit = common::read_with(kind, &target, &body).unwrap();
        assert!(explicit.dropped.is_empty(), "{:?}", explicit.dropped);
        assert!(explicit.defaulted.is_empty(), "{:?}", explicit.defaulted);
        let missing = common::read_with(kind, &target, &format!("[{name}]\n")).unwrap();
        assert_eq!(explicit.section, missing.section);
        assert_eq!(missing.defaulted.len(), rows(table).count(), "{name}");
    }
    assert_eq!(checked, 24 + 3 + 1 + 1 + 1 + 2 + 2 + 9 + 1 + 1);
}

#[test]
fn the_document_example_reads() {
    let text = spec("document.md");
    let blocks = toml_blocks(&text);
    assert_eq!(blocks.len(), 1);
    let document = Document::parse(blocks[0].as_bytes()).unwrap();
    assert_eq!(document.as_str(), blocks[0]);
    assert_eq!(
        document.header().device_name.as_deref(),
        Some("작업용 노트북")
    );
    for platform in Platform::ALL {
        let list = document.list(&Target::new(platform));
        assert_eq!(list.len(), 2);
        for entry in list {
            assert!(
                matches!(&entry.state, SectionState::Available(r) if r.dropped.is_empty()),
                "{entry:?}"
            );
        }
    }
}

#[test]
fn the_section_examples_read_and_round_trip() {
    let text = spec("sections.md");
    let blocks = toml_blocks(&text);
    let mut names = Vec::new();
    for block in &blocks {
        let start = block.trim_start_matches('[');
        let name = start.split(['.', ']']).next().unwrap();
        let kind = SectionKind::from_name(name).unwrap();
        names.push(name);
        let read = read(kind, block);
        if kind == SectionKind::Theme {
            // The specification says that this example leaves out most colors.
            let error = read.unwrap_err();
            assert_eq!(error.path, "theme.colors.crust");
            assert_eq!(error.problem, Problem::Missing);
            continue;
        }
        let read = read.unwrap_or_else(|e| panic!("{e}\n{block}"));
        assert!(read.dropped.is_empty(), "{:?}", read.dropped);
        let platform = if kind.readers().includes(Platform::Linux) {
            Platform::Linux
        } else {
            Platform::Android
        };
        let section = complete(platform, read.section);
        assert_eq!(round_trip(platform, &section), section);
    }
    assert_eq!(
        names,
        [
            "language",
            "keybindings",
            "theme",
            "bars",
            "easy_controls",
            "key_remote",
            "layouts"
        ]
    );
}

#[test]
fn the_theme_example_reads_once_its_colors_are_complete() {
    let text = spec("sections.md");
    let block = *toml_blocks(&text)
        .iter()
        .find(|b| b.starts_with("[theme]"))
        .unwrap();
    let mut full = String::new();
    for line in block.lines() {
        full.push_str(line);
        full.push('\n');
        if line == "[theme.colors]" {
            for name in ThemeColors::REQUIRED {
                if !block.contains(&format!("\n{name} = ")) {
                    full.push_str(&format!("{name} = \"#000\"\n"));
                }
            }
        }
    }
    let Section::Theme(theme) = read(SectionKind::Theme, &full).unwrap().section else {
        panic!();
    };
    let Theme { label, colors, .. } = *theme.clone();
    assert_eq!(label, "Mocha");
    assert_eq!(colors.base.to_string(), "#1e1e2e");
    assert_eq!(colors.search_match_bg.to_string(), "#f9e2af4d");
    let section = Section::Theme(theme);
    assert_eq!(round_trip(Platform::Windows, &section), section);
}
