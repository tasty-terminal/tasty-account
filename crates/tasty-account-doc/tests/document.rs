//! Reading, creating and overwriting documents.

mod common;

use common::{TIME, info, spec, toml_blocks, with_section};
use tasty_account_doc::sections::{
    Accessibility, DesktopKeybindings, Font, FontOverride, General, Keybindings, Language, Layouts,
    PluginSettings, PluginValue,
};
use tasty_account_doc::*;

fn head(extra: &str) -> String {
    format!(
        "[tasty_export]\nformat = \"tasty-settings\"\nversion = 1\ncreated_at = \"{TIME}\"\n{extra}\n"
    )
}

fn entry(name: &str, platform: &str) -> String {
    format!(
        "[tasty_export.sections.{name}]\nplatform = \"{platform}\"\napp_version = \"1\"\n\
         saved_at = \"{TIME}\"\nschema = 1\n"
    )
}

fn parse(text: &str) -> Result<Document, DocumentError> {
    Document::parse(text.as_bytes())
}

fn language(code: &str) -> Section {
    Language {
        code: Some(code.to_owned()),
    }
    .into()
}

#[test]
fn refuses_what_is_not_a_settings_document() {
    for text in [
        "",
        "[language]\ncode = \"ko\"\n",
        "tasty_export = 1\n",
        "[tasty_export]\nversion = 1\n",
        "[tasty_export]\nformat = \"other\"\nversion = 1\n",
    ] {
        assert_eq!(
            parse(text).unwrap_err(),
            DocumentError::NotSettingsDocument,
            "{text}"
        );
    }
    assert!(matches!(parse("a = "), Err(DocumentError::Syntax(_))));
    assert!(matches!(
        parse(&(head("") + "[tasty_export]\n")),
        Err(DocumentError::Syntax(_))
    ));
    assert_eq!(
        Document::parse(b"a = \"\xff\"").unwrap_err(),
        DocumentError::NotUtf8
    );
}

#[test]
fn a_newer_version_is_refused_before_anything_else() {
    let text = "foo = 1\n[tasty_export]\nformat = \"tasty-settings\"\nversion = 2\n";
    assert_eq!(
        parse(text).unwrap_err(),
        DocumentError::NewerVersion { found: 2 }
    );
    for (version, problem) in [
        ("0", Problem::OutOfRange),
        (
            "\"1\"",
            Problem::WrongType {
                expected: "an integer",
            },
        ),
    ] {
        let text = head("").replace("version = 1", &format!("version = {version}"));
        let path = "tasty_export.version".to_owned();
        assert_eq!(
            parse(&text).unwrap_err(),
            DocumentError::Header { path, problem }
        );
    }
}

#[test]
fn the_head_is_checked() {
    assert!(parse(&head("")).is_ok());
    let ok = |extra: &str| parse(&head(extra)).is_ok();
    // Code points count, not bytes.
    assert!(ok(&format!("device_name = \"{}\"", "가".repeat(64))));
    assert!(!ok(&format!("device_name = \"{}\"", "가".repeat(65))));
    assert!(ok(&format!("slot_name = \"{}\"", "가".repeat(32))));
    assert!(!ok(&format!("slot_name = \"{}\"", "a".repeat(33))));
    assert!(ok("future = { a = 1 }\nauthor = \"x\""));
    assert!(!ok("sections = 1"));
    assert!(!ok("sections.language = 1"));
    let created = |value: &str| {
        parse(&head("").replace(&format!("\"{TIME}\""), value)).map_err(|e| e.to_string())
    };
    // A TOML date-time is not a string.
    assert!(created(TIME).unwrap_err().contains("expected a string"));
    assert!(created("\"2026-12-23T09:30:00.5Z\"").is_err());
    assert!(created("\"2026-12-23\"").is_err());
}

#[test]
fn provenance_and_sections_have_to_match() {
    let lang = "[language]\ncode = \"ko\"\n";
    let good = head("") + &entry("language", "linux") + lang;
    assert!(parse(&good).is_ok());
    assert_eq!(
        parse(&(head("") + lang)).unwrap_err(),
        DocumentError::MissingProvenance("language".to_owned())
    );
    assert_eq!(
        parse(&(head("") + &entry("language", "linux"))).unwrap_err(),
        DocumentError::MissingSection("language".to_owned())
    );
    assert_eq!(
        parse(&(head("") + &entry("tasty_export", "linux"))).unwrap_err(),
        DocumentError::MissingSection("tasty_export".to_owned())
    );
    for line in [
        "platform = \"linux\"\n",
        "app_version = \"1\"\n",
        &format!("saved_at = \"{TIME}\"\n"),
        "schema = 1\n",
    ] {
        assert!(good.contains(line));
        let at = good.find("[tasty_export.sections").unwrap();
        let (a, b) = good.split_at(at);
        assert!(parse(&(a.to_owned() + &b.replacen(line, "", 1))).is_err());
    }
    assert!(parse(&good.replace("\"linux\"", "\"beos\"")).is_err());
}

#[test]
fn top_level_values_and_names_are_checked() {
    assert_eq!(
        parse(&("foo = 1\n".to_owned() + &head(""))).unwrap_err(),
        DocumentError::NotATable("foo".to_owned())
    );
    assert_eq!(
        parse(&(head("") + "[[foo]]\n")).unwrap_err(),
        DocumentError::NotATable("foo".to_owned())
    );
    for name in ["Foo", "1a", "_a", "a-b", "\"\"", "\"가\""] {
        let text = head("") + &entry(name, "linux") + &format!("[{name}]\n");
        assert!(
            matches!(parse(&text), Err(DocumentError::InvalidSectionName(_))),
            "{name}"
        );
    }
}

#[test]
fn the_size_limit_holds_for_reading_and_writing() {
    let base = head("") + "#";
    let fill = |size: usize| base.clone() + &"x".repeat(size - base.len());
    assert!(parse(&fill(MAX_DOCUMENT_BYTES)).is_ok());
    assert_eq!(
        parse(&fill(MAX_DOCUMENT_BYTES + 1)).unwrap_err(),
        DocumentError::TooLarge {
            size: MAX_DOCUMENT_BYTES + 1
        }
    );
    let big = |len: usize| -> Section {
        let settings = [("a".to_owned(), PluginValue::String("x".repeat(len)))];
        let plugins = [("p".to_owned(), settings.into())].into();
        PluginSettings { plugins }.into()
    };
    let linux = info(Platform::Linux);
    assert!(Document::create(&linux, &[big(MAX_DOCUMENT_BYTES - 1000)]).is_ok());
    assert!(matches!(
        Document::create(&linux, &[big(MAX_DOCUMENT_BYTES)]),
        Err(WriteError::TooLarge { .. })
    ));
    let full = parse(&fill(MAX_DOCUMENT_BYTES)).unwrap();
    assert!(matches!(
        full.overwrite(&linux, &[language("ko")]),
        Err(WriteError::TooLarge { .. })
    ));
}

#[test]
fn sections_are_sorted_into_three_groups() {
    let mut text = head("");
    for (name, platform) in [
        ("language", "linux"),
        ("theme", "linux"),
        ("layouts", "android"),
        ("future", "linux"),
        ("overlay", "linux"),
    ] {
        text += &entry(name, platform);
    }
    text += "[language]\n[theme]\n[layouts]\n[future]\n[overlay]\ntoast_duration_ms = -1\n";
    let document = parse(&text).unwrap();
    let states = |platform| {
        let target = Target::new(platform);
        let list = document.list(&target);
        list.into_iter()
            .map(|e| match e.state {
                SectionState::Available(_) => format!("{} ok", e.name),
                SectionState::NotOnThisPlatform => format!("{} elsewhere", e.name),
                SectionState::Unreadable(error) => error.to_string(),
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        states(Platform::Linux),
        [
            "language ok",
            "theme.label: missing",
            "layouts elsewhere",
            "future: unknown section",
            "overlay.toast_duration_ms: out of range"
        ]
    );
    assert_eq!(
        states(Platform::Android),
        [
            "language ok",
            "theme elsewhere",
            "layouts ok",
            "future: unknown section",
            "overlay elsewhere"
        ]
    );

    let linux = Target::new(Platform::Linux);
    assert_eq!(document.import(&["language"], &linux).unwrap().len(), 1);
    assert_eq!(
        document.import(&["language", "layouts"], &linux),
        Err(ImportError::NotOnThisPlatform("layouts".to_owned()))
    );
    assert_eq!(
        document.import(&["general"], &linux),
        Err(ImportError::NotInDocument("general".to_owned()))
    );
    assert!(matches!(
        document.import(&["future"], &linux),
        Err(ImportError::Unreadable(_))
    ));
}

#[test]
fn an_unknown_schema_spoils_only_its_section() {
    for schema in [0, 2, -1] {
        let newer = entry("overlay", "linux").replace("schema = 1", &format!("schema = {schema}"));
        let text = head("") + &newer + &entry("language", "linux") + "[overlay]\n[language]\n";
        let document = parse(&text).unwrap();
        let target = Target::new(Platform::Linux);
        assert!(document.import(&["language"], &target).is_ok());
        assert_eq!(
            document.import(&["overlay"], &target),
            Err(ImportError::Unreadable(SectionError {
                path: "overlay".to_owned(),
                problem: Problem::UnsupportedSchema { found: schema }
            }))
        );
    }
}

#[test]
fn create_writes_only_the_given_sections() {
    let mut save = info(Platform::Linux);
    save.device_name = Some("작업용 \"노트북\"".to_owned());
    let document = Document::create(&save, &[language("ko"), General::default().into()]).unwrap();
    assert_eq!(document.header().device_name, save.device_name);
    assert_eq!(document.header().slot_name, None);
    let names: Vec<_> = document
        .list(&Target::new(Platform::Linux))
        .iter()
        .map(|e| e.name.to_owned())
        .collect();
    assert_eq!(names, ["language", "general"]);
    let from = document.provenance("general").unwrap();
    assert_eq!(from.platform, Platform::Linux);
    assert_eq!(from.app_version, "9.9.9");
    assert_eq!(from.saved_at, save.time);
    assert_eq!(from.schema, 1);
    assert!(document.as_str().starts_with(
        "[tasty_export]\nformat = \"tasty-settings\"\nversion = 1\n\
         created_at = \"2027-01-02T03:04:05Z\"\ndevice_name = "
    ));
    // Every value is written, also when it is the default.
    assert!(document.as_str().contains("\nwheel_line_scroll = 50.0\n"));
    assert!(!document.as_str().contains("option_as_meta"));
}

#[test]
fn create_refuses_bad_input() {
    let linux = info(Platform::Linux);
    assert_eq!(
        Document::create(&linux, &[language("ko"), language("en")]).unwrap_err(),
        WriteError::DuplicateSection(SectionKind::Language)
    );
    assert!(matches!(
        Document::create(&linux, &[Layouts::default().into()]),
        Err(WriteError::Section(SectionError {
            problem: Problem::WouldBeDropped(DropReason::NotOnThisPlatform),
            ..
        }))
    ));
    let mut long = linux.clone();
    long.slot_name = Some("a".repeat(33));
    assert_eq!(
        Document::create(&long, &[]).unwrap_err(),
        WriteError::NameTooLong {
            key: "slot_name",
            max: 32
        }
    );
    let general = General {
        option_as_meta: Some(true),
        ..General::default()
    };
    assert!(Document::create(&linux, &[general.clone().into()]).is_err());
    assert!(Document::create(&info(Platform::Macos), &[general.into()]).is_ok());
}

/// A document that uses many notations, with sections spread over the file.
const MESSY: &str = concat!(
    "\u{feff}# My settings\r\n",
    "\r\n",
    "# about zeta\r\n",
    "zeta.deep.\"key\" = [ 1,   2, # two\r\n  0x3 ] # after\r\n",
    "\r\n",
    "# the head\r\n",
    "[tasty_export] # head\r\n",
    "format = 'tasty-settings'\r\n",
    "version = 1\r\n",
    "created_at = \"2026-12-23T09:30:00Z\"\r\n",
    "slot_name = \"old\"\r\n",
    "future = { a = 1,b = [ ] }\r\n",
    "signature = \"abc\"\r\n",
    "[tasty_export.author]\r\n",
    "name = \"someone\"\r\n",
    "[language]\r\n",
    "code   =   \"ko\" # keep?\r\n",
    "\r\n",
    "  [ alpha . \"b c\" ]\r\n",
    "text = \"\"\"\r\n[language]\r\n\\\"\"\"\" # x\r\n",
    "when = 2026-12-23T09:30:00Z\r\n",
    "x = -inf\r\n",
    "# belongs to alpha\r\n",
    "\r\n",
    "[tasty_export.sections.language]\r\n",
    "platform = \"android\"\r\napp_version = \"1\"\r\nsaved_at = \"2026-12-23T09:30:00Z\"\r\nschema = 1\r\n",
    "# about alpha\r\n",
    "[tasty_export.sections.alpha]\r\n",
    "schema   = 7\r\nplatform = \"macos\"\r\napp_version = \"1\"\r\n",
    "saved_at = \"2026-12-23T09:30:00.25Z\"\r\nextra = true\r\n",
    "[tasty_export.sections.zeta]\r\n",
    "platform = \"linux\"\r\napp_version = \"1\"\r\nsaved_at = \"2026-12-23T09:30:00Z\"\r\nschema = 1\r\n",
    "[language.sub]\r\nold = true\r\n",
    "[[alpha.list]]\r\n[[alpha.list]]\r\nn = 0b1",
);

#[test]
fn overwrite_keeps_the_text_of_every_other_section() {
    let old = parse(MESSY).unwrap();
    let mut save = info(Platform::Linux);
    save.device_name = Some("new device".to_owned());
    let new = old
        .overwrite(&save, &[language("ja"), Accessibility::default().into()])
        .unwrap();
    let text = new.as_str();
    for kept in [
        "\u{feff}# My settings\r\n\r\n",
        "# about zeta\r\nzeta.deep.\"key\" = [ 1,   2, # two\r\n  0x3 ] # after\r\n",
        "  [ alpha . \"b c\" ]\r\ntext = \"\"\"\r\n[language]\r\n\\\"\"\"\" # x\r\n",
        "x = -inf\r\n# belongs to alpha\r\n",
        "# about alpha\r\n[tasty_export.sections.alpha]\r\nschema   = 7\r\n",
        "saved_at = \"2026-12-23T09:30:00.25Z\"\r\nextra = true\r\n",
        "[[alpha.list]]\r\n[[alpha.list]]\r\nn = 0b1",
        "future = { a = 1,b = [ ] }",
        "[tasty_export] # head\n",
    ] {
        assert!(text.contains(kept), "{kept:?} is not in\n{text}");
    }
    for gone in [
        "\"ko\"",
        "language.sub",
        "signature",
        "author",
        "someone",
        "\"old\"",
    ] {
        assert!(!text.contains(gone), "{gone:?} is in\n{text}");
    }
    assert_eq!(new.header().created_at, save.time);
    assert_eq!(new.header().device_name, save.device_name);
    assert_eq!(new.header().slot_name, None);
    assert_eq!(new.provenance("alpha"), old.provenance("alpha"));
    let from = new.provenance("language").unwrap();
    assert_eq!(
        (from.platform, &from.saved_at),
        (Platform::Linux, &save.time)
    );
    let read = new
        .import(
            &["language", "accessibility"],
            &Target::new(Platform::Linux),
        )
        .unwrap();
    assert_eq!(read[0].section, language("ja"));

    // Saving again changes nothing but the values given.
    let again = new
        .overwrite(&save, &[language("ja"), Accessibility::default().into()])
        .unwrap();
    assert_eq!(again.as_str(), text);
}

#[test]
fn overwrite_keeps_comments_after_the_head() {
    let text = head("") + "# one\n\n# two";
    let save = info(Platform::Linux);
    let new = parse(&text).unwrap().overwrite(&save, &[language("ko")]);
    let new = new.unwrap();
    assert!(
        new.as_str().contains("# one\n\n# two\n"),
        "{}",
        new.as_str()
    );
    let again = new.overwrite(&save, &[language("ko")]).unwrap();
    assert_eq!(again.as_str(), new.as_str());
}

#[test]
fn overwrite_handles_provenance_in_other_notations() {
    let fields =
        format!("platform = \"linux\", app_version = \"1\", saved_at = \"{TIME}\", schema = 1");
    let inline = format!(
        "tasty_export = {{ format = \"tasty-settings\", version = 1, created_at = \"{TIME}\", \
         sections = {{ language = {{ {fields} }}, other = {{ {fields}, more = 1 }} }} }}\n\
         language = {{ code = \"ko\" }}\nother = {{ a = 1 }}\n"
    );
    let dotted = head(&format!(
        "sections.language = {{ {fields} }}\nsections.other = {{ {fields}, more = 1 }}"
    )) + "[language]\ncode = \"ko\"\n[other]\na = 1\n";
    let nested = head("")
        + &format!(
            "[tasty_export.sections]\nlanguage = {{ {fields} }}\nother.platform = \"linux\"\n\
         other.app_version = \"1\"\nother.saved_at = \"{TIME}\"\nother.schema = 1\nother.more = 1\n\
         [language]\n[other]\na = 1\n"
        );
    for text in [inline, dotted, nested] {
        let old = parse(&text).unwrap();
        let new = old
            .overwrite(&info(Platform::Windows), &[language("en")])
            .unwrap();
        assert_eq!(new.provenance("other"), old.provenance("other"));
        assert_eq!(
            new.provenance("language").unwrap().platform,
            Platform::Windows
        );
        assert!(new.as_str().contains("more = 1"), "{}", new.as_str());
        assert!(!new.as_str().contains("\"ko\""));
        let read = new
            .import(&["language"], &Target::new(Platform::Linux))
            .unwrap();
        assert_eq!(read[0].section, language("en"));
    }
}

#[test]
fn overwrite_works_on_the_example_of_the_specification() {
    let text = spec("document.md");
    let old = parse(toml_blocks(&text)[0]).unwrap();
    let new = old
        .overwrite(&info(Platform::Android), &[language("en")])
        .unwrap();
    let keybindings = "[keybindings.actions]\nnew_workspace = [\"alt+n\"]\n";
    assert!(new.as_str().ends_with(keybindings), "{}", new.as_str());
    assert_eq!(new.header().device_name, None);
}

fn desktop_keybindings(platform: Platform) -> Section {
    let mut desktop = DesktopKeybindings::defaults(platform);
    desktop.plugin_commands = [(
        "example.viewer".to_owned(),
        ["a", "b", "c"]
            .map(|c| (c.to_owned(), sections::PluginCommand::None))
            .into(),
    )]
    .into();
    Keybindings {
        actions: actions::default_actions(platform),
        desktop: Some(desktop),
    }
    .into()
}

#[test]
fn overwriting_another_platform_counts_what_is_lost() {
    let old = Document::create(
        &info(Platform::Linux),
        &[desktop_keybindings(Platform::Linux), language("ko")],
    )
    .unwrap();
    let kinds = [SectionKind::Keybindings, SectionKind::Theme];
    assert!(
        old.overwrite_warnings(&kinds, &Target::new(Platform::Linux))
            .is_empty()
    );
    let warnings = old.overwrite_warnings(&kinds, &Target::new(Platform::Android));
    assert_eq!(warnings.len(), 1);
    assert_eq!(warnings[0].section, SectionKind::Keybindings);
    assert_eq!(warnings[0].written_by, Platform::Linux);
    let lost = warnings[0].lost.as_ref().unwrap();
    let count = |kind| lost.iter().find(|l| l.kind == kind).map(LostValues::count);
    // The numbers of the example in the specification.
    assert_eq!(count(ValueKind::Action), Some(92));
    assert_eq!(count(ValueKind::PluginCommand), Some(3));
    assert_eq!(count(ValueKind::NumberSwitch), Some(12));
    assert_eq!(count(ValueKind::DragModifier), Some(1));
    assert_eq!(count(ValueKind::MacAltKey), Some(1));
    assert_eq!(count(ValueKind::SubEvent), None);
    let paths = |kind| &lost.iter().find(|l| l.kind == kind).unwrap().paths;
    assert_eq!(paths(ValueKind::Action).len(), 92);
    assert_eq!(paths(ValueKind::MacAltKey), &["keybindings.mac.alt_key"]);
    assert_eq!(
        paths(ValueKind::PluginCommand),
        &["a", "b", "c"].map(|c| format!("keybindings.plugin_commands.\"example.viewer\".{c}"))
    );
    assert!(
        lost.iter()
            .all(|l| l.reason == DropReason::NotOnThisPlatform)
    );

    // A section without values of one platform only still has to be confirmed.
    let warnings = old.overwrite_warnings(&[SectionKind::Language], &Target::new(Platform::Macos));
    assert_eq!(warnings[0].lost.as_deref(), Some(&[][..]));
}

#[test]
fn values_a_desktop_would_drop_are_lost_too() {
    let old = with_section(
        "keybindings",
        "linux",
        "[keybindings]\nfuture = 1\n\
         [keybindings.number_switch]\nfuture = true\ntab_switch_next_key = \"cmd\"\n\
         [keybindings.mac]\nzzz = 1\n\
         [keybindings.plugin_commands.p]\n\
         a = { mode = \"key\", value = [\"cmd+x\"] }\n\
         b = { mode = \"inherit\", source = \"future\" }\n\
         c = { mode = \"none\", new = 1 }",
    );
    let target = Target::new(Platform::Android);
    let read = old.import(&["keybindings"], &target).unwrap().remove(0);
    let mut paths: Vec<_> = read.dropped.iter().map(|d| d.path.as_str()).collect();
    paths.sort_unstable();
    assert_eq!(
        paths,
        [
            "keybindings.future",
            "keybindings.mac.zzz",
            "keybindings.number_switch.future",
            "keybindings.number_switch.tab_switch_next_key",
            "keybindings.plugin_commands.p.a",
            "keybindings.plugin_commands.p.b",
            "keybindings.plugin_commands.p.c",
            "keybindings.plugin_commands.p.c.new",
        ]
    );
    let warnings = old.overwrite_warnings(&[SectionKind::Keybindings], &target);
    let lost = warnings[0].lost.as_ref().unwrap().iter();
    let lost: Vec<_> = lost.map(|l| (l.kind, l.reason, l.count())).collect();
    assert_eq!(
        lost,
        [
            (ValueKind::NumberSwitch, DropReason::NotOnThisPlatform, 1),
            (ValueKind::PluginCommand, DropReason::NotOnThisPlatform, 3),
            (ValueKind::UnknownKey, DropReason::Unknown, 4),
        ]
    );
}

#[test]
fn overwriting_what_cannot_be_read_has_no_counts() {
    let old = with_section("general", "macos", "[general]\nrestore_layout = 1");
    let warnings = old.overwrite_warnings(&[SectionKind::General], &Target::new(Platform::Linux));
    assert_eq!(warnings[0].lost, None);
    let old = with_section(
        "general",
        "macos",
        "[general]\noption_as_meta = true\nlink_click_modifier = \"super\"\nnewer = 1",
    );
    let warnings = old.overwrite_warnings(&[SectionKind::General], &Target::new(Platform::Linux));
    let lost = warnings[0].lost.as_ref().unwrap();
    assert_eq!(lost.len(), 2);
    assert_eq!((lost[0].kind, lost[0].count()), (ValueKind::MacSetting, 2));
    assert_eq!(
        lost[0].paths,
        ["general.option_as_meta", "general.link_click_modifier"]
    );
    assert_eq!((lost[1].kind, lost[1].count()), (ValueKind::UnknownKey, 1));
    assert_eq!(lost[1].paths, ["general.newer"]);
}

/// What overwriting a `general` section with these unknown keys would remove.
fn lost_keys(keys: impl IntoIterator<Item = String>) -> LostValues {
    let lines: String = keys.into_iter().map(|k| format!("{k} = 1\n")).collect();
    let old = with_section("general", "macos", &format!("[general]\n{lines}"));
    let mut warnings =
        old.overwrite_warnings(&[SectionKind::General], &Target::new(Platform::Linux));
    let mut lost = warnings.remove(0).lost.unwrap();
    assert_eq!(lost.len(), 1);
    lost.remove(0)
}

#[test]
fn the_list_of_lost_values_is_limited_but_all_are_counted() {
    let key = |i: usize| format!("k{i}");
    let lost = lost_keys((0..MAX_LOST_PATHS).map(key));
    assert_eq!((lost.paths.len(), lost.unlisted), (MAX_LOST_PATHS, 0));
    let lost = lost_keys((0..MAX_LOST_PATHS + 3).map(key));
    assert_eq!((lost.paths.len(), lost.unlisted), (MAX_LOST_PATHS, 3));
    assert_eq!(lost.count(), MAX_LOST_PATHS + 3);
    assert_eq!(lost.paths[0], "general.k0");

    // A path that is too long is not cut: the rest could be the path of another value.
    let longest = "x".repeat(MAX_LOST_PATH_CHARS - "general.".len());
    let lost = lost_keys([format!("{longest}x"), longest.clone(), "short".into()]);
    assert_eq!(
        lost.paths,
        [format!("general.{longest}"), "general.short".into()]
    );
    assert_eq!((lost.unlisted, lost.count()), (1, 3));
}

#[test]
fn paths_of_lost_values_have_no_control_characters() {
    let keys = [
        r#""a\nb""#,
        r#""\u001b[31m""#,
        r#""\u202e\u2066""#,
        r#""\u2028\u0085""#,
        r#""q\"d.e""#,
        r#""한글""#,
    ];
    let lost = lost_keys(keys.map(str::to_owned));
    assert_eq!(
        lost.paths,
        [
            r#"general."a\nb""#,
            r#"general."\u{1b}[31m""#,
            r#"general."\u{202e}\u{2066}""#,
            r#"general."\u{2028}\u{85}""#,
            r#"general."q\"d.e""#,
            r#"general."한글""#,
        ]
    );
}

#[test]
fn repair_follows_the_export_rules() {
    let mut general: Section = General {
        wheel_line_scroll: f32::NAN,
        screenshot_history: 500,
        ..General::default()
    }
    .into();
    assert!(general.check(Platform::Linux).is_err());
    assert_eq!(
        general.repair(),
        ["general.wheel_line_scroll", "general.screenshot_history"]
    );
    assert!(general.check(Platform::Linux).is_ok());
    assert!(general.repair().is_empty());

    let mut appearance: Section = sections::Appearance {
        background_opacity: 1.5,
        tab_width: 0.0,
        default_font: Font {
            line_height: f32::INFINITY,
            ..Font::default()
        },
        terminal_font: FontOverride {
            font_size: Some(-1.0),
            ..FontOverride::default()
        },
        ..sections::Appearance::default()
    }
    .into();
    assert_eq!(
        appearance.repair(),
        [
            "appearance.background_opacity",
            "appearance.tab_width",
            "appearance.default_font.line_height",
            "appearance.terminal_font.font_size"
        ]
    );
    assert_eq!(appearance, sections::Appearance::default().into());

    let mut attach: Section = sections::RemoteAttach {
        heartbeat_timeout_secs: 5,
        reconnect_timeout_secs: 7,
    }
    .into();
    assert_eq!(attach.repair().len(), 2);
    assert_eq!(attach, sections::RemoteAttach::default().into());

    let mut plugins = PluginSettings::default();
    plugins.plugins.insert(
        "a.b".to_owned(),
        [
            ("x".to_owned(), PluginValue::Float(f64::NAN)),
            ("y".to_owned(), PluginValue::Float(2.0)),
        ]
        .into(),
    );
    let mut plugins = Section::from(plugins);
    assert_eq!(plugins.repair(), ["plugin_settings.\"a.b\".x"]);
    assert!(plugins.check(Platform::Linux).is_ok());
}
