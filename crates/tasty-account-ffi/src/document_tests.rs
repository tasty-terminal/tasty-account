use std::sync::{Arc, Mutex};

use tasty_account_doc as core;

use crate::*;

/// Knows everything but the listed names, and fails when it is asked about `fail`.
#[derive(Default)]
struct App {
    unknown: Vec<&'static str>,
    fail: Option<&'static str>,
    asked: Mutex<Vec<String>>,
}

impl App {
    fn answer(&self, about: String) -> Result<bool, AppCheckError> {
        let known = !self.unknown.contains(&about.as_str());
        let fails = self.fail == Some(about.as_str());
        self.asked.lock().unwrap().push(about);
        if fails {
            return Err(AppCheckError::Failed {
                reason: "broken".into(),
            });
        }
        Ok(known)
    }
}

impl AppChecks for App {
    fn knows_icon(&self, name: String) -> Result<bool, AppCheckError> {
        self.answer(name)
    }

    fn knows_key(&self, token: KeyToken) -> Result<bool, AppCheckError> {
        self.answer(key_token_text(token).unwrap())
    }

    fn accepts_svg(&self, svg: String) -> Result<bool, AppCheckError> {
        self.answer(svg)
    }
}

fn app() -> Arc<App> {
    Arc::new(App::default())
}

fn info() -> SaveInfo {
    SaveInfo {
        app_version: "0.2.0".into(),
        unix_seconds: 1_798_018_200,
        device_name: Some("phone".into()),
        slot_name: Some("home".into()),
    }
}

fn token(text: &str) -> KeyToken {
    parse_key_token(text.into()).unwrap()
}

fn language(code: Option<&str>) -> SettingsSection {
    SettingsSection::Language {
        values: LanguageSection {
            code: code.map(Into::into),
        },
    }
}

fn svg() -> UserSvg {
    UserSvg {
        id: "star".into(),
        colored: true,
        svg: "<svg/>".into(),
    }
}

fn layout(name: &str) -> Layout {
    let side = |on, width, widgets| LayoutSideBar { on, width, widgets };
    let strip = |on, widgets| LayoutStripBar { on, widgets };
    Layout {
        name: name.into(),
        bars: LayoutBars {
            left: side(
                true,
                Some(BarWidth::Wide),
                vec![LayoutWidget::Logo, LayoutWidget::Workspaces],
            ),
            right: side(false, None, vec![]),
            top: strip(false, vec![]),
            bottom: strip(true, vec![LayoutWidget::Buttons]),
        },
        easy: true,
        list: false,
        pad: true,
        place: PadPlace {
            x: PadAxis::End,
            y: PadAxis::At { share: 0.25 },
        },
    }
}

/// One value of every kind an Android section can hold.
fn all_sections() -> Vec<SettingsSection> {
    let text = |text: &str| EntryText::Own { text: text.into() };
    let run = |icon| EasyControlEntry::Run {
        action: "close_active".into(),
        name: Some(EntryText::Given {
            id: GivenText::ConfirmClose,
        }),
        icon,
    };
    let menu = |number, items| EasyControlEntry::Menu {
        number,
        items,
        name: Some(EntryText::ActionName {
            action: "new_tab".into(),
        }),
        note: Some(text("note")),
        icon: Some(Icon::User { id: "star".into() }),
    };
    vec![
        language(Some("ko")),
        SettingsSection::Keybindings {
            values: KeybindingsSection {
                actions: default_actions(),
            },
        },
        SettingsSection::EasyControls {
            values: EasyControlsSection {
                buttons: Some(vec![
                    run(Some(Icon::App {
                        name: "close".into(),
                    })),
                    menu(1, vec![run(None), menu(2, vec![run(None)])]),
                ]),
                icons: vec![svg()],
            },
        },
        SettingsSection::KeyRemote {
            values: KeyRemoteSection {
                rows: 1,
                cols: 2,
                keys: vec![
                    Some(RemoteKey {
                        token: token("ctrl+c"),
                        icon: Some(Icon::User { id: "star".into() }),
                    }),
                    None,
                ],
                icons: vec![svg()],
            },
        },
        SettingsSection::Layouts {
            values: LayoutsSection {
                layouts: vec![layout("one"), layout("two")],
            },
        },
    ]
}

const NAMES: [&str; 5] = [
    "language",
    "keybindings",
    "easy_controls",
    "key_remote",
    "layouts",
];

fn names(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

const DESKTOP: &str = r#"# kept
[tasty_export]
format = "tasty-settings"
version = 1
created_at = "2026-12-23T09:30:00Z"
device_name = "laptop"

[tasty_export.sections.language]
platform = "linux"
app_version = "0.17.0"
saved_at = "2026-12-20T09:30:00Z"
schema = 1

[tasty_export.sections.keybindings]
platform = "macos"
app_version = "0.17.0"
saved_at = "2026-12-21T09:30:00Z"
schema = 1

[tasty_export.sections.theme]
platform = "windows"
app_version = "0.17.0"
saved_at = "2026-12-22T09:30:00Z"
schema = 1

[tasty_export.sections.layouts]
platform = "android"
app_version = "0.1.0"
saved_at = "2026-12-22T09:30:00Z"
schema = 9

[language]
code = "de"   # as written

[keybindings.actions]
new_tab = ["alt+t", "alt+n"]
later_action = ["alt+l"]

[theme]
[layouts]
"#;

fn desktop() -> Arc<SettingsDocument> {
    SettingsDocument::parse(DESKTOP.as_bytes().to_vec()).unwrap()
}

#[test]
fn every_section_survives_writing_and_reading() {
    let sections = all_sections();
    for section in &sections {
        check_section(section.clone()).unwrap();
    }
    let written = SettingsDocument::create(info(), sections.clone()).unwrap();
    let read = SettingsDocument::parse(written.bytes()).unwrap();
    let app = app();
    let imported = read.import_sections(names(&NAMES), app.clone()).unwrap();
    for (read, sent) in imported.iter().zip(&sections) {
        assert_eq!(&read.section, sent);
        assert_eq!((read.dropped.len(), read.defaulted.len()), (0, 0));
    }
    assert_eq!(imported.len(), 5);
    let asked = app.asked.lock().unwrap();
    for about in ["close", "ctrl+c", "<svg/>"] {
        assert!(asked.contains(&about.to_owned()), "{about}");
    }

    assert_eq!(
        read.header(),
        DocumentHeader {
            created_at: "2026-12-23T09:30:00Z".into(),
            device_name: Some("phone".into()),
            slot_name: Some("home".into()),
        }
    );
    assert_eq!(
        read.provenance("layouts".into()),
        Some(SectionProvenance {
            platform: Platform::Android,
            app_version: "0.2.0".into(),
            saved_at: "2026-12-23T09:30:00Z".into(),
            schema: 1,
        })
    );
    assert_eq!(read.provenance("theme".into()), None);
}

#[test]
fn the_list_tells_what_android_can_take() {
    let app = Arc::new(App {
        unknown: vec!["alt+n"],
        ..App::default()
    });
    let list = desktop().list_sections(app).unwrap();
    let names: Vec<_> = list.iter().map(|entry| entry.name.as_str()).collect();
    assert_eq!(names, ["language", "keybindings", "theme", "layouts"]);
    assert_eq!(list[1].provenance.platform, Platform::Macos);
    let SectionState::Available { read } = &list[1].state else {
        panic!("{:?}", list[1].state);
    };
    let reasons: Vec<_> = read
        .dropped
        .iter()
        .map(|dropped| (dropped.kind, dropped.reason))
        .collect();
    assert!(reasons.contains(&(ValueKind::KeyToken, DropReason::Unknown)));
    assert!(reasons.contains(&(ValueKind::ActionShortcut, DropReason::Unknown)));
    assert_eq!(list[2].state, SectionState::NotOnThisPlatform);
    assert_eq!(
        list[3].state,
        SectionState::Unreadable {
            path: "layouts".into(),
            problem: ValueProblem::UnsupportedSchema { found: 9 },
        }
    );
}

#[test]
fn overwriting_keeps_the_text_of_other_sections() {
    let document = desktop();
    let warnings = document
        .overwrite_warnings(
            vec![
                AndroidSection::Language,
                AndroidSection::Keybindings,
                AndroidSection::Layouts,
            ],
            app(),
        )
        .unwrap();
    let warned: Vec<_> = warnings
        .iter()
        .map(|w| (w.section.as_str(), w.written_by))
        .collect();
    assert_eq!(
        warned,
        [
            ("language", Platform::Linux),
            ("keybindings", Platform::Macos)
        ]
    );
    assert_eq!(
        warnings[1].lost,
        Some(vec![LostValues {
            kind: ValueKind::ActionShortcut,
            reason: DropReason::Unknown,
            paths: vec!["keybindings.actions.later_action".into()],
            unlisted: 0,
        }])
    );
    let mut lost = warnings[1].lost.clone().unwrap().remove(0);
    assert_eq!(lost.count(), 1);
    lost.unlisted = 2;
    assert_eq!(lost.count(), 3);

    let written = document
        .overwrite(info(), vec![language(Some("ko"))])
        .unwrap();
    let text = String::from_utf8(written.bytes()).unwrap();
    assert!(text.starts_with("# kept\n"));
    assert!(text.contains("later_action = [\"alt+l\"]"));
    assert!(text.contains("code = \"ko\"") && !text.contains("code = \"de\""));
    assert_eq!(document.bytes(), DESKTOP.as_bytes());
}

#[test]
fn a_failed_check_of_the_app_fails_the_call() {
    let failing = || {
        Arc::new(App {
            fail: Some("alt+t"),
            ..App::default()
        })
    };
    let document = desktop();
    let failed = AppCheckError::Failed {
        reason: "broken".into(),
    };
    assert_eq!(document.list_sections(failing()), Err(failed.clone()));
    assert_eq!(
        document.overwrite_warnings(vec![AndroidSection::Keybindings], failing()),
        Err(failed.clone())
    );
    let app = failing();
    let error = document
        .import_sections(names(&["keybindings"]), app.clone())
        .unwrap_err();
    assert_eq!(
        error,
        ImportFailure::AppCheck {
            reason: "broken".into()
        }
    );
    assert_eq!(error.to_string(), failed.to_string());
    // Nothing is asked after the failure.
    assert_eq!(*app.asked.lock().unwrap(), ["alt+t"]);
}

#[test]
fn import_errors_are_those_of_the_document_crate() {
    let core_document = core::Document::parse(DESKTOP.as_bytes()).unwrap();
    let target = core::Target {
        platform: core::Platform::Android,
        knows_icon: None,
        knows_key: None,
        accepts_svg: None,
    };
    for (name, expected) in [
        (
            "absent",
            ImportFailure::NotInDocument {
                name: "absent".into(),
            },
        ),
        (
            "theme",
            ImportFailure::NotOnThisPlatform {
                name: "theme".into(),
            },
        ),
        (
            "layouts",
            ImportFailure::Unreadable {
                path: "layouts".into(),
                problem: ValueProblem::UnsupportedSchema { found: 9 },
            },
        ),
    ] {
        let error = desktop()
            .import_sections(names(&[name]), app())
            .unwrap_err();
        assert_eq!(error, expected);
        let core_error = core_document.import(&[name], &target).unwrap_err();
        assert_eq!(error.to_string(), core_error.to_string());
    }
}

#[test]
fn error_texts_are_those_of_the_document_crate() {
    use core::{DocumentError as D, Problem as P, SectionError, WriteError as W};
    let problems = [
        P::UnknownSection,
        P::UnsupportedSchema { found: 2 },
        P::WrongType { expected: "string" },
        P::Missing,
        P::OutOfRange,
        P::NotAllowed,
        P::WrongLength { expected: 3 },
        P::TooLong { max: 4 },
        P::TooDeep { max: 5 },
        P::Duplicate,
        P::DanglingReference,
        P::SvgRefused,
        P::WouldBeDropped(core::DropReason::NotOnThisPlatform),
        P::WouldBeDropped(core::DropReason::Unknown),
        P::WouldBeDropped(core::DropReason::Unreferenced),
        P::WouldBeDropped(core::DropReason::UnstableName),
    ];
    for problem in problems {
        let text = problem.to_string();
        let mirrored = ValueProblem::from(problem);
        assert!(!matches!(mirrored, ValueProblem::Other { .. }), "{text}");
        assert_eq!(mirrored.to_string(), text);
    }
    for error in [
        D::TooLarge { size: 5 },
        D::NotUtf8,
        D::Syntax("s".into()),
        D::NotSettingsDocument,
        D::NewerVersion { found: 2 },
        D::Header {
            path: "tasty_export.version".into(),
            problem: P::Missing,
        },
        D::NotATable("a\"".into()),
        D::InvalidSectionName("A".into()),
        D::MissingProvenance("a".into()),
        D::MissingSection("a".into()),
    ] {
        let text = error.to_string();
        let mirrored = DocumentFailure::from(error);
        assert!(!matches!(mirrored, DocumentFailure::Other { .. }), "{text}");
        assert_eq!(mirrored.to_string(), text);
    }
    let section = SectionError {
        path: "language.code".into(),
        problem: P::NotAllowed,
    };
    assert_eq!(
        SectionFailure::from(section.clone()).to_string(),
        section.to_string()
    );
    for error in [
        W::Section(section),
        W::DuplicateSection(core::SectionKind::Layouts),
        W::NameTooLong {
            key: "device_name",
            max: 64,
        },
        W::TooLarge { size: 5 },
        W::Inconsistent,
    ] {
        let text = error.to_string();
        let mirrored = WriteFailure::from(error);
        assert!(!matches!(mirrored, WriteFailure::Other { .. }), "{text}");
        assert_eq!(mirrored.to_string(), text);
    }
}

#[test]
fn writing_reports_its_errors() {
    let create = |info, sections| SettingsDocument::create(info, sections).unwrap_err();
    assert_eq!(
        create(info(), vec![language(None), language(None)]),
        WriteFailure::DuplicateSection {
            name: "language".into()
        }
    );
    let late = SaveInfo {
        unix_seconds: u64::MAX,
        ..info()
    };
    assert_eq!(create(late, vec![]), WriteFailure::InvalidTime);
    let long = SaveInfo {
        device_name: Some("x".repeat(65)),
        ..info()
    };
    assert_eq!(
        create(long, vec![]),
        WriteFailure::NameTooLong {
            key: "device_name".into(),
            max: limits().device_name_chars,
        }
    );
    let too_large = vec![b' '; core::MAX_DOCUMENT_BYTES + 1];
    assert_eq!(
        SettingsDocument::parse(too_large).unwrap_err(),
        DocumentFailure::TooLarge {
            size: limits().document_bytes + 1
        }
    );
}

#[test]
fn key_tokens_have_to_be_exact() {
    let token = token("SHIFT+alt+w");
    assert_eq!(key_token_text(token.clone()).unwrap(), "alt+shift+w");
    assert_eq!(token.key.as_deref(), Some("w"));
    assert!(token.alt && token.shift && !token.ctrl && !token.extra);
    let double = parse_key_token("shift+shift".into()).unwrap();
    assert_eq!(double.key, None);
    assert_eq!(key_token_text(double).unwrap(), "shift+shift");

    // A modifier inside the key name would become another token.
    let smuggled = KeyToken {
        shift: false,
        key: Some("shift+w".into()),
        ..token
    };
    assert_eq!(key_token_text(smuggled.clone()), None);
    assert_eq!(parse_key_token("alt+nonsense".into()), None);
    let actions = [("new_tab".to_owned(), vec![smuggled.clone()])].into();
    assert_eq!(
        check_section(SettingsSection::Keybindings {
            values: KeybindingsSection { actions }
        }),
        Err(SectionFailure::Invalid {
            path: "keybindings.actions.new_tab[0]".into(),
            problem: ValueProblem::NotAllowed,
        })
    );
    let remote = SettingsSection::KeyRemote {
        values: KeyRemoteSection {
            rows: 1,
            cols: 2,
            keys: vec![
                None,
                Some(RemoteKey {
                    token: smuggled,
                    icon: None,
                }),
            ],
            icons: vec![],
        },
    };
    let SectionFailure::Invalid { path, .. } = check_section(remote).unwrap_err();
    assert_eq!(path, "key_remote.keys[1].key");
}

#[test]
fn the_registry_is_that_of_the_document_crate() {
    let list = actions();
    assert_eq!(list.len(), core::actions::ACTIONS.len());
    for (info, action) in list.iter().zip(core::actions::ACTIONS) {
        assert_eq!(info.name, action.name);
        assert_eq!(find_action(info.name.clone()).as_ref(), Some(info));
        let keys = action.default_keys(core::Platform::Android);
        assert_eq!(info.android_keys.len(), keys.len(), "{}", info.name);
    }
    assert_eq!(find_action("nothing".into()), None);
    let with_keys = list
        .iter()
        .filter(|info| info.android == AndroidUse::Keys)
        .count();
    assert!(with_keys > 0);
    assert_eq!(default_actions().len(), with_keys);
}

#[test]
fn filling_leaves_out_taken_defaults_unless_they_may_be_shared() {
    let section = || [("new_tab".to_owned(), vec![token("alt+w")])].into();
    let defaults = || {
        [(
            "close_active".to_owned(),
            vec![token("alt+w"), token("alt+q")],
        )]
        .into()
    };
    let filled = fill_actions(section(), defaults(), vec![]).unwrap();
    assert_eq!(filled["close_active"], [token("alt+q")]);
    assert_eq!(filled["new_tab"], [token("alt+w")]);
    let pair = ActionPair {
        filled: "close_active".into(),
        in_section: "new_tab".into(),
    };
    let shared = fill_actions(section(), defaults(), vec![pair]).unwrap();
    assert_eq!(shared["close_active"], [token("alt+w"), token("alt+q")]);
}

#[test]
fn repair_reports_what_it_changed() {
    for section in all_sections() {
        let repaired = repair_section(section.clone()).unwrap();
        assert_eq!(repaired.section, section);
        assert_eq!(repaired.changed, Vec::<String>::new());
    }
    let mut broken = layout("x");
    broken.place.x = PadAxis::At { share: 7.0 };
    let section = SettingsSection::Layouts {
        values: LayoutsSection {
            layouts: vec![broken],
        },
    };
    let mut expected = section.clone().into_core().unwrap();
    let changed = expected.repair();
    assert!(!changed.is_empty());
    let repaired = repair_section(section).unwrap();
    assert_eq!(repaired.changed, changed);
    assert_eq!(Some(repaired.section), SettingsSection::from_core(expected));
}

#[test]
fn layouts_that_differ_in_name_only_are_skipped() {
    let mut other = layout("other");
    other.list = true;
    let received = LayoutsSection {
        layouts: vec![layout("renamed"), other.clone()],
    };
    assert_eq!(
        layout_addition(received, vec![layout("one")]),
        LayoutAddition {
            add: vec![other],
            skipped: 1,
        }
    );
}
