//! The rules of each section: values that are taken, at the limit, and refused.

mod common;

use common::{complete, read, read_with, round_trip};
use tasty_account_doc::sections::*;
use tasty_account_doc::*;

macro_rules! take {
    ($kind:ident, $body:expr) => {
        match read(SectionKind::$kind, $body).unwrap().section {
            Section::$kind(section) => *section,
            other => panic!("{other:?}"),
        }
    };
}

/// Asserts that the body is refused at `path` because of `problem`.
#[track_caller]
fn refused(kind: SectionKind, body: &str, path: &str, problem: Problem) {
    let error = read(kind, body).expect_err(body);
    let path = format!("{}{path}", kind.name());
    assert_eq!((error.path, error.problem), (path, problem), "{body}");
}

fn wrong(expected: &'static str) -> Problem {
    Problem::WrongType { expected }
}

fn dropped(read: &ReadSection) -> Vec<(&str, ValueKind, DropReason)> {
    read.dropped
        .iter()
        .map(|d| (d.path.as_str(), d.kind, d.reason))
        .collect()
}

#[test]
fn defaults_round_trip() {
    for section in [
        Language::default().into(),
        General::default().into(),
        TerminalInput::default().into(),
        Appearance::default().into(),
        Notification::default().into(),
        Accessibility::default().into(),
        Overlay::default().into(),
        ModifierHint::default().into(),
        RemoteAttach::default().into(),
        Bars::default().into(),
        TaskPipeline::default().into(),
        AnomalyDetection::default().into(),
        ChildGraph::default().into(),
        Performance::default().into(),
        PluginSettings::default().into(),
    ] {
        assert_eq!(round_trip(Platform::Linux, &section), section);
        let kind = section.kind();
        let empty = read(kind, &format!("[{}]", kind.name())).unwrap();
        assert_eq!(empty.section, section);
    }
    for section in [
        Section::from(EasyControls::default()),
        Layouts::default().into(),
    ] {
        assert_eq!(round_trip(Platform::Android, &section), section);
    }
}

#[test]
fn language() {
    assert_eq!(
        take!(Language, "[language]\ncode = \"xx\"").code.unwrap(),
        "xx"
    );
    refused(
        SectionKind::Language,
        "[language]\ncode = \"\"",
        ".code",
        Problem::NotAllowed,
    );
    refused(
        SectionKind::Language,
        "[language]\ncode = 1",
        ".code",
        wrong("a string"),
    );
}

#[test]
fn numbers_are_checked_at_their_limits() {
    for (kind, key, least, most) in [
        (SectionKind::General, "scrollback_lines", 0, i64::MAX),
        (SectionKind::General, "screenshot_history", 0, 100),
        (SectionKind::Notification, "coalesce_ms", 0, i64::MAX),
        (SectionKind::Overlay, "toast_duration_ms", 0, i64::MAX),
        (SectionKind::RemoteAttach, "heartbeat_timeout_secs", 10, 600),
        (SectionKind::RemoteAttach, "reconnect_timeout_secs", 0, 3600),
        (SectionKind::AnomalyDetection, "rss_surge_samples", 3, 20),
        (
            SectionKind::AnomalyDetection,
            "rss_surge_min_mib",
            0,
            65_536,
        ),
        (
            SectionKind::AnomalyDetection,
            "slow_loop_window_secs",
            30,
            3600,
        ),
        (
            SectionKind::AnomalyDetection,
            "slow_loop_threshold",
            2,
            10_000,
        ),
        (
            SectionKind::AnomalyDetection,
            "call_burst_window_secs",
            1,
            600,
        ),
        (
            SectionKind::AnomalyDetection,
            "call_burst_threshold",
            10,
            100_000,
        ),
        (SectionKind::Bars, "next_toolbar", 2, 2_147_483_648),
    ] {
        let body = |n: i64| format!("[{}]\n{key} = {n}", kind.name());
        for n in [least, most] {
            let section = read(kind, &body(n))
                .unwrap_or_else(|e| panic!("{e}: {n}"))
                .section;
            assert_eq!(round_trip(Platform::Linux, &section), section);
        }
        for n in [Some(least - 1), most.checked_add(1)].into_iter().flatten() {
            refused(kind, &body(n), &format!(".{key}"), Problem::OutOfRange);
        }
        refused(
            kind,
            &format!("[{}]\n{key} = 1.0", kind.name()),
            &format!(".{key}"),
            wrong("an integer"),
        );
    }
}

#[test]
fn task_report_blocks_are_larger_than_records() {
    let body = |a: i64, b: i64| {
        format!("[task_pipeline]\nreport_append_bytes = {a}\nreport_block_bytes = {b}")
    };
    for (a, b) in [(64, 128), (65_536, 131_072), (1000, 1001)] {
        assert!(read(SectionKind::TaskPipeline, &body(a, b)).is_ok());
    }
    for (a, b) in [
        (63, 128),
        (65_537, 131_072),
        (1000, 1000),
        (64, 127),
        (64, 131_073),
    ] {
        assert!(
            read(SectionKind::TaskPipeline, &body(a, b)).is_err(),
            "{a} {b}"
        );
    }
    // The default of the missing key counts.
    assert!(
        read(
            SectionKind::TaskPipeline,
            "[task_pipeline]\nreport_append_bytes = 20000"
        )
        .is_err()
    );
}

#[test]
fn real_numbers_fit_32_bits() {
    let body = |v: &str| format!("[general]\nwheel_line_scroll = {v}");
    assert_eq!(take!(General, &body("3")).wheel_line_scroll, 3.0);
    assert_eq!(take!(General, &body("0.1")).wheel_line_scroll, 0.1);
    for v in ["nan", "inf", "-inf", "1e100", "0", "0.0", "-1.0", "1e-60"] {
        refused(
            SectionKind::General,
            &body(v),
            ".wheel_line_scroll",
            Problem::OutOfRange,
        );
    }
    refused(
        SectionKind::General,
        &body("\"3\""),
        ".wheel_line_scroll",
        wrong("a number"),
    );
    // Written as the short decimal, not as the 64-bit expansion.
    let general = General {
        wheel_line_scroll: 0.1,
        ..General::default()
    };
    let document = Document::create(&common::info(Platform::Linux), &[general.into()]).unwrap();
    assert!(document.as_str().contains("wheel_line_scroll = 0.1\n"));
}

#[test]
fn general_strings_and_mac_values() {
    refused(
        SectionKind::General,
        "[general]\nclose_behavior = \"Ask\"",
        ".close_behavior",
        Problem::NotAllowed,
    );
    refused(
        SectionKind::General,
        "[general]\nmouse_capture_blacklist = [\"a\", 1]",
        ".mouse_capture_blacklist[1]",
        wrong("a string"),
    );
    let general = take!(General, "[general]\nexplorer_props_time_format = \"new\"");
    assert_eq!(general.explorer_props_time_format, "new");

    let body = "[general]\noption_as_meta = true\nlink_click_modifier = \"super\"";
    let mac = read_with(SectionKind::General, &Target::new(Platform::Macos), body).unwrap();
    assert!(mac.dropped.is_empty());
    let linux = read(SectionKind::General, body).unwrap();
    assert_eq!(linux.section, General::default().into());
    assert_eq!(
        dropped(&linux),
        [
            (
                "general.option_as_meta",
                ValueKind::MacSetting,
                DropReason::NotOnThisPlatform
            ),
            (
                "general.link_click_modifier",
                ValueKind::MacSetting,
                DropReason::NotOnThisPlatform
            ),
        ]
    );
}

#[test]
fn unknown_keys_are_dropped_and_reported() {
    let read = read(
        SectionKind::Appearance,
        "[appearance]\nnew = 1\n[appearance.default_font]\n\"odd key\" = 1",
    )
    .unwrap();
    assert_eq!(read.section, Appearance::default().into());
    assert_eq!(
        dropped(&read),
        [
            (
                "appearance.default_font.\"odd key\"",
                ValueKind::UnknownKey,
                DropReason::Unknown
            ),
            ("appearance.new", ValueKind::UnknownKey, DropReason::Unknown),
        ]
    );
    assert!(read.defaulted.contains(&"appearance.ui_scale".to_owned()));
}

#[test]
fn terminal_input() {
    let rule = |app: &str| {
        format!("[[terminal_input.rules]]\napp = {app:?}\nshift_enter_newline = true\n")
    };
    let read_app = |app: &str| take!(TerminalInput, &rule(app)).rules[0].app.clone();
    assert_eq!(read_app("C:\\Tools\\Claude.EXE"), "claude");
    assert_eq!(read_app("/usr/bin/vim"), "vim");
    assert_eq!(read_app(".exe"), ".exe");
    let kind = SectionKind::TerminalInput;
    for app in ["", " ", "/usr/bin/", "a\u{1}b"] {
        // Rust's escape of U+0001 is not TOML's.
        let body = rule(app).replace("\\u{1}", "\\u0001");
        refused(kind, &body, ".rules[0].app", Problem::NotAllowed);
    }
    let twice = rule("vim") + &rule("VIM.exe");
    refused(kind, &twice, ".rules[1].app", Problem::Duplicate);
    refused(
        kind,
        "[[terminal_input.rules]]\napp = \"vim\"",
        ".rules[0].shift_enter_newline",
        Problem::Missing,
    );
    refused(
        kind,
        "[terminal_input]\nrules = [1]",
        ".rules[0]",
        wrong("a table"),
    );
}

#[test]
fn appearance_fonts() {
    let appearance = take!(
        Appearance,
        "[appearance]\nbackground_opacity = 0\n[appearance.default_font]\nfont_size = 12\n\
         [appearance.terminal_font]\nline_height = 1.2\n\
         [appearance.plugin_font_overrides.markdown]\nfont_scale_mode = \"fixed\"\n\
         [appearance.plugin_font_overrides.\"my kind\"]"
    );
    assert_eq!(appearance.default_font.font_size, 12.0);
    assert_eq!(appearance.default_font.line_height, 1.0);
    assert_eq!(appearance.terminal_font.line_height, Some(1.2));
    assert_eq!(appearance.terminal_font.font_size, None);
    assert_eq!(appearance.plugin_font_overrides.len(), 2);
    let section = appearance.into();
    assert_eq!(round_trip(Platform::Linux, &section), section);
    for (body, path) in [
        ("background_opacity = 1.01", ".background_opacity"),
        ("background_opacity = -0.01", ".background_opacity"),
        ("tab_width = 0", ".tab_width"),
        ("default_font.font_size = 0", ".default_font.font_size"),
        (
            "terminal_font.line_height = nan",
            ".terminal_font.line_height",
        ),
        (
            "plugin_font_overrides.x.font_size = -1",
            ".plugin_font_overrides.x.font_size",
        ),
    ] {
        let body = format!("[appearance]\n{body}");
        refused(SectionKind::Appearance, &body, path, Problem::OutOfRange);
    }
}

fn theme(label: &str) -> Theme {
    Theme {
        label: label.to_owned(),
        is_light: false,
        colors: ThemeColors::filled("#102030".parse().unwrap()),
        surfaces: Default::default(),
    }
}

#[test]
fn colors_are_normalized() {
    for (text, written) in [
        ("#1e1e2e", "#1e1e2e"),
        ("#ABCDEF", "#abcdef"),
        ("#aBc", "#aabbcc"),
        ("#f9e2af4d", "#f9e2af4d"),
        ("#F9E2AFFF", "#f9e2af"),
        ("#00000000", "#00000000"),
    ] {
        assert_eq!(text.parse::<Color>().unwrap().to_string(), written);
    }
    for bad in [
        "", "#", "1e1e2e", "#12", "#1234", "#12345", "#1234567", "#gggggg", "#가나",
    ] {
        assert_eq!(bad.parse::<Color>(), Err(InvalidColor), "{bad}");
    }
}

#[test]
fn themes_need_every_color() {
    let written = Document::create(&common::info(Platform::Linux), &[theme("T").into()]).unwrap();
    let body = written.as_str().split("[theme]").nth(1).unwrap();
    let body = format!("[theme]{body}");
    assert_eq!(take!(Theme, &body), theme("T"));
    let kind = SectionKind::Theme;
    let without = |line: &str| {
        assert!(body.contains(line));
        body.replacen(line, "", 1)
    };
    refused(
        kind,
        &without("ansi_bright_white = \"#102030\"\n"),
        ".colors.ansi_bright_white",
        Problem::Missing,
    );
    refused(
        kind,
        &without("is_light = false\n"),
        ".is_light",
        Problem::Missing,
    );
    refused(
        kind,
        &body.replace("label = \"T\"", "label = \"\""),
        ".label",
        Problem::NotAllowed,
    );
    refused(
        kind,
        &body.replacen("#102030", "#10203", 1),
        ".colors.crust",
        Problem::NotAllowed,
    );
    refused(
        kind,
        &(body + "\n[theme.surfaces.terminal]\nfocused_bg = \"#000\""),
        ".surfaces.terminal.focused_fg",
        Problem::Missing,
    );
}

#[test]
fn themes_compare_by_content() {
    let one = theme("One");
    let mut two = theme("Two");
    assert!(one.same_content(&two));
    two.colors.search_match_active_fg = Some("#fff".parse().unwrap());
    assert!(!one.same_content(&two));
    let mut light = theme("One");
    light.is_light = true;
    assert!(!one.same_content(&light));
}

#[test]
fn bars() {
    let kind = SectionKind::Bars;
    // The other bars keep their defaults, so the left one is replaced.
    let left =
        |widgets: &str, rest: &str| format!("[bars]\n{rest}\nleft = {{ widgets = [{widgets}] }}");
    let read_bars = take!(
        Bars,
        &left(
            "{ kind = \"workspaces\", length = 8192, n = 3 }",
            "next_toolbar = 9\ntoolbars = { \"8\" = [\"new\", \"tools\"] }\n\
             corners = { top_left = \"top\" }"
        )
    );
    assert!(read_bars.left.on);
    assert_eq!(read_bars.toolbars[&8], ["new", "tools"]);
    assert_eq!(read_bars.corners.top_left, CornerOwner::Strip);
    assert_eq!(read_bars.corners.top_right, CornerOwner::Side);
    let section = read_bars.into();
    assert_eq!(round_trip(Platform::Linux, &section), section);

    let logo = "{ kind = \"logo\", length = 1 }";
    let toolbar = |n: i64| format!("{{ kind = \"toolbar\", n = {n}, length = 9 }}");
    let two = |a: &str, b: &str| format!("{a}, {b}");
    for (body, path, problem) in [
        (
            left(&two(logo, logo), ""),
            ".left.widgets",
            Problem::Duplicate,
        ),
        (
            left(&two(&toolbar(1), &toolbar(1)), ""),
            ".left.widgets",
            Problem::Duplicate,
        ),
        (left(&toolbar(2), ""), ".next_toolbar", Problem::OutOfRange),
        (
            left(&toolbar(0), ""),
            ".left.widgets[0].n",
            Problem::OutOfRange,
        ),
        (
            left(&toolbar(1 << 31), ""),
            ".left.widgets[0].n",
            Problem::OutOfRange,
        ),
        (
            left("{ kind = \"toolbar\", length = 9 }", ""),
            ".left.widgets[0].n",
            Problem::Missing,
        ),
        (
            left("{ kind = \"logo\", length = 8193 }", ""),
            ".left.widgets[0].length",
            Problem::OutOfRange,
        ),
        (
            left("{ kind = \"logo\", length = \"fill\" }", ""),
            ".left.widgets[0].length",
            wrong("an integer"),
        ),
        (
            left("{ kind = \"workspaces\", length = \"full\" }", ""),
            ".left.widgets[0].length",
            Problem::NotAllowed,
        ),
        (
            left("{ kind = \"clock\", length = 9 }", ""),
            ".left.widgets[0].kind",
            Problem::NotAllowed,
        ),
        // The logo of the default left bar counts.
        (
            format!("[bars]\nright = {{ widgets = [{logo}] }}"),
            ".right.widgets",
            Problem::Duplicate,
        ),
        (
            left(
                "",
                "top = { widgets = [{ kind = \"workspaces\", length = 9 }] }",
            ),
            ".top.widgets[0].kind",
            Problem::NotAllowed,
        ),
        (
            left("", "corners = { top_left = \"right\" }"),
            ".corners.top_left",
            Problem::NotAllowed,
        ),
        (
            left("", "toolbars = { \"01\" = [] }"),
            ".toolbars.01",
            Problem::OutOfRange,
        ),
        (
            left("", "toolbars = { \"1\" = [\"a\", \"b\", \"a\"] }"),
            ".toolbars.1",
            Problem::Duplicate,
        ),
        (
            left("", "toolbars = { \"2\" = [] }"),
            ".next_toolbar",
            Problem::OutOfRange,
        ),
    ] {
        refused(kind, &body, path, problem);
    }
}

#[test]
fn plugin_settings_keep_types_apart() {
    let settings = take!(
        PluginSettings,
        "[plugin_settings.\"a.b\"]\ni = 1\nf = 1.0\nb = true\ns = \"\"\nbig = 1e300"
    );
    let plugin = &settings.plugins["a.b"];
    assert_eq!(plugin["i"], PluginValue::Integer(1));
    assert_eq!(plugin["f"], PluginValue::Float(1.0));
    assert_eq!(plugin["big"], PluginValue::Float(1e300));
    let section = settings.into();
    assert_eq!(round_trip(Platform::Linux, &section), section);
    let document = Document::create(&common::info(Platform::Linux), &[section]).unwrap();
    assert!(document.as_str().contains("f = 1.0\n"));
    let kind = SectionKind::PluginSettings;
    refused(
        kind,
        "[plugin_settings.a]\nx = nan",
        ".a.x",
        Problem::OutOfRange,
    );
    let expected = wrong("a boolean, a number or a string");
    for value in ["[]", "{}", "2026-12-23"] {
        let body = format!("[plugin_settings.a]\nx = {value}");
        refused(kind, &body, ".a.x", expected.clone());
    }
    refused(kind, "[plugin_settings]\na = 1", ".a", wrong("a table"));
}

fn tokens(list: &[&str]) -> Vec<KeyToken> {
    list.iter().map(|t| t.parse().unwrap()).collect()
}

#[test]
fn shortcuts_tell_missing_from_empty() {
    let body = "[keybindings.actions]\n\
        new_tab = []\n\
        new_workspace = [\"Shift+Alt+N\", \"cmd+n\"]\n\
        close_pane = [\"cmd+w\"]\n\
        find = [\"ctrl+f\"]\n\
        rename_tab = [\"ctrl+ctrl\"]\n\
        from_the_future = 1\n";
    let linux = read(SectionKind::Keybindings, body).unwrap();
    let Section::Keybindings(k) = &linux.section else {
        panic!();
    };
    assert_eq!(k.actions["new_tab"], []);
    assert_eq!(k.actions["new_workspace"], tokens(&["alt+shift+n"]));
    // Every token was unknown, so the action counts as missing.
    assert!(!k.actions.contains_key("close_pane"));
    assert_eq!(k.actions["find"], tokens(&["ctrl+f"]));
    assert_eq!(
        k.desktop,
        Some(DesktopKeybindings::defaults(Platform::Linux))
    );
    assert_eq!(linux.dropped.len(), 3);

    let android = read_with(
        SectionKind::Keybindings,
        &Target::new(Platform::Android),
        body,
    );
    let android = android.unwrap();
    let Section::Keybindings(k) = &android.section else {
        panic!();
    };
    assert_eq!(k.desktop, None);
    assert_eq!(k.actions.len(), 2);
    let find = "keybindings.actions.find";
    let reason = DropReason::NotOnThisPlatform;
    assert!(dropped(&android).contains(&(find, ValueKind::Action, reason)));
    let double = "keybindings.actions.rename_tab[0]";
    assert!(dropped(&android).contains(&(double, ValueKind::KeyToken, reason)));

    let kind = SectionKind::Keybindings;
    refused(
        kind,
        "[keybindings.actions]\nnew_tab = \"alt+t\"",
        ".actions.new_tab",
        wrong("a list"),
    );
}

#[test]
fn an_app_can_refuse_keys_it_does_not_know() {
    let knows = |token: &KeyToken| token.key() != Some("f13");
    let target = Target {
        knows_key: Some(&knows),
        ..Target::new(Platform::Android)
    };
    let body = "[keybindings.actions]\nnew_tab = [\"f13\", \"f1\"]\nclose_pane = [\"f13\"]";
    let read = read_with(SectionKind::Keybindings, &target, body).unwrap();
    let Section::Keybindings(k) = read.section else {
        panic!();
    };
    assert_eq!(k.actions["new_tab"], tokens(&["f1"]));
    assert_eq!(k.actions.len(), 1);
}

#[test]
fn number_switch() {
    let body = |rest: &str| format!("[keybindings.number_switch]\n{rest}");
    let switch = |rest: &str| {
        take!(Keybindings, &body(rest))
            .desktop
            .unwrap()
            .number_switch
    };
    let defaults = switch("");
    assert_eq!(defaults, NumberSwitch::default());
    assert_eq!(defaults.tab.slots[9], Some("0".parse().unwrap()));
    assert_eq!(defaults.workspace.slots[8], Some("9".parse().unwrap()));

    let read_switch = switch(
        "tab_switch_modifier = \"Shift+Ctrl\"\ntab_switch_next_key = \"\"\n\
         workspace_switch_modifier = \"individual\"\nworkspace_switch_prev_key = \"ctrl+up\"\n\
         category_switch_slot_keys = [\"\", \"cmd\", \"a\", \"4\", \"5\", \"6\", \"7\", \"8\", \"9\", \"0\"]",
    );
    let SwitchModifier::Held(held) = read_switch.tab.modifier else {
        panic!();
    };
    assert_eq!(held.to_string(), "ctrl+shift");
    assert_eq!(read_switch.tab.next, None);
    assert_eq!(read_switch.workspace.prev, Some("ctrl+up".parse().unwrap()));
    assert_eq!(read_switch.category.slots[0], None);
    // An unknown key falls back to the default of its slot.
    assert_eq!(read_switch.category.slots[1], Some("2".parse().unwrap()));

    let mut desktop = DesktopKeybindings::defaults(Platform::Linux);
    desktop.number_switch = read_switch;
    let section = Keybindings {
        actions: actions::default_actions(Platform::Linux),
        desktop: Some(desktop),
    }
    .into();
    assert_eq!(round_trip(Platform::Linux, &section), section);

    for (rest, path, problem) in [
        (
            "tab_switch_modifier = \"\"",
            "tab_switch_modifier",
            Problem::NotAllowed,
        ),
        (
            "tab_switch_modifier = \"super\"",
            "tab_switch_modifier",
            Problem::NotAllowed,
        ),
        (
            "tab_switch_next_key = \"ctrl+l\"",
            "tab_switch_next_key",
            Problem::NotAllowed,
        ),
        (
            "workspace_switch_slot_keys = [\"1\"]",
            "workspace_switch_slot_keys",
            Problem::WrongLength { expected: 9 },
        ),
    ] {
        let path = format!(".number_switch.{path}");
        refused(SectionKind::Keybindings, &body(rest), &path, problem);
    }
}

#[test]
fn an_unknown_individual_key_becomes_no_key() {
    let read = read(
        SectionKind::Keybindings,
        "[keybindings.number_switch]\ntab_switch_modifier = \"individual\"\n\
         tab_switch_slot_keys = [\"cmd+1\", \"alt+2\", \"\", \"\", \"\", \"\", \"\", \"\", \"\", \"\"]\n\
         tab_switch_next_key = \"cmd+l\"\ntab_switch_prev_key = \"alt+h\"\n\
         workspace_switch_next_key = \"cmd\"",
    )
    .unwrap();
    let Section::Keybindings(k) = &read.section else {
        panic!();
    };
    let switch = &k.desktop.as_ref().unwrap().number_switch;
    assert_eq!(switch.tab.slots[0], None);
    assert_eq!(switch.tab.slots[1], Some("alt+2".parse().unwrap()));
    assert_eq!(switch.tab.next, None);
    assert_eq!(switch.tab.prev, Some("alt+h".parse().unwrap()));
    // With shared modifiers the default stays.
    assert_eq!(switch.workspace.next, Some("j".parse().unwrap()));
    let paths: Vec<_> = dropped(&read).iter().map(|d| d.0).collect();
    assert_eq!(
        paths,
        [
            "keybindings.number_switch.tab_switch_slot_keys[0]",
            "keybindings.number_switch.tab_switch_next_key",
            "keybindings.number_switch.workspace_switch_next_key",
        ]
    );
}

#[test]
fn drag_modifiers_are_the_same_on_every_desktop() {
    for platform in [Platform::Linux, Platform::Macos, Platform::Windows] {
        for flip in ["ctrl", "alt", "extra", "shift", "ctrl+alt+extra+shift"] {
            let body = format!("[keybindings.modifiers]\nexplorer_drag_flip = \"{flip}\"");
            let read = read_with(SectionKind::Keybindings, &Target::new(platform), &body).unwrap();
            assert!(read.dropped.is_empty());
            let Section::Keybindings(k) = read.section else {
                panic!();
            };
            assert_eq!(k.desktop.unwrap().explorer_drag_flip.to_string(), flip);
        }
    }
}

#[test]
fn drag_modifier_defaults_differ_by_platform() {
    let flip = |platform, body: &str| {
        let read = read_with(SectionKind::Keybindings, &Target::new(platform), body).unwrap();
        let Section::Keybindings(k) = read.section else {
            panic!();
        };
        k.desktop.unwrap().explorer_drag_flip.to_string()
    };
    assert_eq!(flip(Platform::Macos, "[keybindings]"), "extra");
    assert_eq!(flip(Platform::Windows, "[keybindings]"), "ctrl");
    let body = "[keybindings.modifiers]\nexplorer_drag_flip = \"shift+alt\"";
    assert_eq!(flip(Platform::Macos, body), "alt+shift");
}

#[test]
fn sub_events_and_plugin_commands() {
    let event = "[[keybindings.sub_events]]\n";
    let ten = event.repeat(9)
        + event
        + "combo = [\"alt+alt\"]\naction = \"next_tab\"\nkey = \"ctrl+c\"\n";
    let read_keys = take!(
        Keybindings,
        &(ten.clone()
            + "[keybindings.plugin_commands.\"a.b\"]\n\
               x = { mode = \"key\", value = [] }\n\
               y = { mode = \"inherit\", source = \"find\" }\n\
               z = { mode = \"none\" }\n\
               gone = { mode = \"inherit\", source = \"nothing\" }\n\
               lost = { mode = \"key\", value = [\"cmd+x\"] }\n")
    );
    let desktop = read_keys.desktop.as_ref().unwrap();
    let events = desktop.sub_events.as_ref().unwrap();
    assert_eq!(events[0], SubEvent::default());
    assert_eq!(events[9].action, SubEventAction::NextTab);
    let commands = &desktop.plugin_commands["a.b"];
    assert_eq!(commands.len(), 3);
    assert_eq!(commands["x"], PluginCommand::Key(Vec::new()));
    let section = complete(Platform::Linux, read_keys.into());
    assert_eq!(round_trip(Platform::Linux, &section), section);

    let kind = SectionKind::Keybindings;
    refused(
        kind,
        &event.repeat(9),
        ".sub_events",
        Problem::WrongLength { expected: 10 },
    );
    for (value, key, problem) in [
        ("{}", ".mode", Problem::Missing),
        ("{ mode = \"other\" }", ".mode", Problem::NotAllowed),
        ("{ mode = \"key\" }", ".value", Problem::Missing),
        ("{ mode = \"inherit\" }", ".source", Problem::Missing),
    ] {
        let body = format!("[keybindings.plugin_commands.p]\nc = {value}");
        refused(kind, &body, &format!(".plugin_commands.p.c{key}"), problem);
    }
    // Android checks what it does not use, so that the section reads the same everywhere.
    let android = Target::new(Platform::Android);
    assert!(read_with(kind, &android, &event.repeat(9)).is_err());
    let read = read_with(kind, &android, &ten).unwrap();
    assert_eq!(read.dropped.len(), 10);
}

const SVG: &str = "<svg/>";

#[test]
fn easy_controls_buttons() {
    let easy = |body: &str| take!(EasyControls, &format!("[easy_controls]\n{body}"));
    assert_eq!(easy("").buttons, None);
    assert_eq!(easy("buttons = []").buttons, Some(Vec::new()));
    let run = "{ run = \"new_tab\" }";
    let many = |n: usize| format!("buttons = [{}]", vec![run; n].join(", "));
    assert_eq!(easy(&many(10)).buttons.unwrap().len(), 10);
    let kind = SectionKind::EasyControls;
    let refuse = |body: &str, path: &str, problem| {
        refused(kind, &format!("[easy_controls]\n{body}"), path, problem);
    };
    refuse(&many(11), ".buttons", Problem::TooLong { max: 10 });
    let either = || wrong("either run or items");
    refuse("buttons = [{}]", ".buttons[0]", either());
    refuse(
        "buttons = [{ run = \"new_tab\", items = [], number = 1 }]",
        ".buttons[0]",
        either(),
    );
    refuse(
        "buttons = [{ items = [] }]",
        ".buttons[0].number",
        Problem::Missing,
    );
    refuse(
        "buttons = [{ items = [], number = 0 }]",
        ".buttons[0].number",
        Problem::OutOfRange,
    );
    refuse(
        "buttons = [{ items = [], number = 2147483648 }]",
        ".buttons[0].number",
        Problem::OutOfRange,
    );
    let words = wrong("a string, { given } or { action }");
    refuse(
        "buttons = [{ run = \"new_tab\", name = {} }]",
        ".buttons[0].name",
        words,
    );
}

#[test]
fn easy_controls_depth() {
    let nested = |depth: usize| {
        (0..depth).fold("{ run = \"new_tab\" }".to_owned(), |inner, _| {
            format!("{{ number = 1, items = [{inner}] }}")
        })
    };
    let body = |depth| format!("[easy_controls]\nbuttons = [{}]", nested(depth));
    let section = read(SectionKind::EasyControls, &body(5)).unwrap().section;
    assert_eq!(round_trip(Platform::Android, &section), section);
    let path = format!(".buttons[0]{}", ".items[0]".repeat(5));
    refused(
        SectionKind::EasyControls,
        &body(6),
        &path,
        Problem::TooDeep { max: 5 },
    );
}

#[test]
fn easy_controls_drop_only_what_is_unknown() {
    let knows = |name: &str| name == "list";
    let target = Target {
        knows_icon: Some(&knows),
        ..Target::new(Platform::Android)
    };
    let body = format!(
        "[easy_controls]\nbuttons = [\n\
         {{ run = \"future\", icon = {{ user = \"gone\" }} }},\n\
         {{ run = \"find\" }},\n\
         {{ run = \"close_menu\", icon = {{ tasty = \"odd\" }}, name = {{ given = \"odd\" }} }},\n\
         {{ number = 1, name = {{ action = \"find\" }}, icon = {{ tasty = \"list\" }}, items = [\n\
           {{ run = \"future\" }}, {{ run = \"new_tab\", icon = {{ user = \"a\" }} }} ] }},\n]\n\
         icons = [{{ id = \"a\", svg = \"{SVG}\" }}, {{ id = \"b\", svg = \"\" }}]"
    );
    let read = read_with(SectionKind::EasyControls, &target, &body).unwrap();
    let Section::EasyControls(easy) = &read.section else {
        panic!();
    };
    let buttons = easy.buttons.as_ref().unwrap();
    assert_eq!(
        buttons[0],
        Entry::Run(RunEntry {
            run: "close_menu".to_owned(),
            name: None,
            icon: None
        })
    );
    let Entry::Menu(menu) = &buttons[1] else {
        panic!();
    };
    assert_eq!((menu.items.len(), &menu.name), (1, &None));
    assert_eq!(buttons.len(), 2);
    assert_eq!(easy.icons.len(), 1);
    let kinds: Vec<_> = dropped(&read).iter().map(|d| (d.1, d.2)).collect();
    assert_eq!(
        kinds,
        [
            (ValueKind::EasyControl, DropReason::Unknown),
            (ValueKind::EasyControl, DropReason::NotOnThisPlatform),
            (ValueKind::Words, DropReason::Unknown),
            (ValueKind::Icon, DropReason::Unknown),
            (ValueKind::Words, DropReason::NotOnThisPlatform),
            (ValueKind::EasyControl, DropReason::Unknown),
            (ValueKind::Svg, DropReason::Unreferenced),
        ]
    );
}

#[test]
fn user_svgs() {
    let kind = SectionKind::KeyRemote;
    let body = |id: &str, icons: &str| {
        format!(
            "[key_remote]\nrows = 1\ncols = 1\n\
             keys = [{{ key = \"a\", icon = {{ user = \"{id}\" }} }}]\nicons = [{icons}]"
        )
    };
    let icon = |id: &str, svg: &str| format!("{{ id = \"{id}\", svg = \"{svg}\" }}");
    let long = "a".repeat(64);
    let read_remote = take!(KeyRemote, &body(&long, &icon(&long, SVG)));
    assert!(!read_remote.icons[0].colored);
    let section = read_remote.into();
    assert_eq!(round_trip(Platform::Android, &section), section);
    let largest = "x".repeat(MAX_SVG_BYTES);
    assert!(read(kind, &body("a", &icon("a", &largest))).is_ok());
    refused(
        kind,
        &body("a", &icon("a", &(largest + "x"))),
        ".icons[0].svg",
        Problem::TooLong { max: MAX_SVG_BYTES },
    );
    for id in ["", "a b", "가", &"a".repeat(65)] {
        refused(
            kind,
            &body("a", &icon(id, SVG)),
            ".icons[0].id",
            Problem::NotAllowed,
        );
    }
    let twice = format!("{0}, {0}", icon("a", SVG));
    refused(kind, &body("a", &twice), ".icons[1].id", Problem::Duplicate);
    refused(kind, &body("a", ""), ".icons", Problem::DanglingReference);
    let accepts = |svg: &str| svg.starts_with("<svg");
    let target = Target {
        accepts_svg: Some(&accepts),
        ..Target::new(Platform::Android)
    };
    assert!(read_with(kind, &target, &body("a", &icon("a", SVG))).is_ok());
    let error = read_with(kind, &target, &body("a", &icon("a", "no"))).unwrap_err();
    assert_eq!(error.problem, Problem::SvgRefused);
}

#[test]
fn unused_svgs_are_not_written() {
    let remote = KeyRemote {
        rows: 1,
        cols: 1,
        keys: vec![None],
        icons: vec![UserSvg {
            id: "a".to_owned(),
            colored: true,
            svg: SVG.to_owned(),
        }],
    };
    let Section::KeyRemote(read) = round_trip(Platform::Android, &remote.into()) else {
        panic!();
    };
    assert!(read.icons.is_empty());
}

#[test]
fn key_remote_grid() {
    let kind = SectionKind::KeyRemote;
    let body = |rows: i64, cols: i64, cells: usize| {
        let keys = vec!["{}"; cells].join(", ");
        format!("[key_remote]\nrows = {rows}\ncols = {cols}\nkeys = [{keys}]")
    };
    assert_eq!(take!(KeyRemote, &body(5, 6, 30)).keys.len(), 30);
    refused(kind, &body(6, 1, 6), ".rows", Problem::OutOfRange);
    refused(kind, &body(0, 1, 0), ".rows", Problem::OutOfRange);
    refused(kind, &body(1, 7, 7), ".cols", Problem::OutOfRange);
    refused(
        kind,
        &body(2, 2, 3),
        ".keys",
        Problem::WrongLength { expected: 4 },
    );
    refused(
        kind,
        "[key_remote]\nrows = 1\ncols = 1",
        ".keys",
        Problem::Missing,
    );
    let unknown =
        "[key_remote]\nrows = 1\ncols = 2\nkeys = [{ key = \"cmd\" }, { key = \"alt+alt\" }]";
    let read = read(kind, unknown).unwrap();
    let Section::KeyRemote(remote) = &read.section else {
        panic!();
    };
    assert_eq!(remote.keys, [None, None]);
    assert_eq!(read.dropped.len(), 2);
}

#[test]
fn layouts_are_checked() {
    let kind = SectionKind::Layouts;
    let layout = |rest: &str| format!("[[layouts.layout]]\nname = \"a\"\n{rest}\n");
    let Layouts { layouts } = take!(Layouts, &layout(""));
    assert_eq!(layouts[0].place, PadPlace::default());
    assert!(layouts[0].easy && layouts[0].pad && !layouts[0].list);
    assert_eq!(take!(Layouts, &layout("").repeat(5)).layouts.len(), 5);
    refused(
        kind,
        &layout("").repeat(6),
        ".layout",
        Problem::TooLong { max: 5 },
    );
    refused(
        kind,
        "[[layouts.layout]]",
        ".layout[0].name",
        Problem::Missing,
    );
    let rounded = take!(Layouts, &layout("place = { x = 0.33335, y = 1 }"));
    assert_eq!(rounded.layouts[0].place.y, PadAxis::At(1.0));
    let section = rounded.into();
    assert_eq!(round_trip(Platform::Android, &section), section);
    for (rest, path, problem) in [
        ("place.x = 1.1", ".place.x", Problem::OutOfRange),
        ("place.x = nan", ".place.x", Problem::OutOfRange),
        ("place.x = \"middle\"", ".place.x", Problem::NotAllowed),
        (
            "bars.top.widgets = [\"workspaces\"]",
            ".bars.top.widgets",
            Problem::NotAllowed,
        ),
        (
            "bars.left.widgets = [\"logo\"]\nbars.bottom.widgets = [\"logo\"]",
            ".bars.bottom.widgets",
            Problem::Duplicate,
        ),
        (
            "bars.left.widgets = [\"clock\"]",
            ".bars.left.widgets[0]",
            Problem::NotAllowed,
        ),
        (
            "bars.left.width = \"huge\"",
            ".bars.left.width",
            Problem::NotAllowed,
        ),
    ] {
        refused(kind, &layout(rest), &format!(".layout[0]{path}"), problem);
    }
    // A width on a bar without one is an unknown key.
    let read = read(kind, &layout("bars.top.width = \"wide\"")).unwrap();
    assert_eq!(read.dropped.len(), 1);
}

#[test]
fn layouts_are_added_once() {
    let parse = |rest: &[&str]| {
        let body: String = rest
            .iter()
            .enumerate()
            .map(|(i, r)| format!("[[layouts.layout]]\nname = \"{i}\"\n{r}\n"))
            .collect();
        take!(Layouts, &body)
    };
    let received = parse(&[
        "easy = false",
        "place.y = 0.50001",
        "easy = false\npad = true",
        "bars.left = { on = true, width = \"medium\" }",
    ]);
    let existing = parse(&["", "bars.left.on = true"]);
    let plan = received.addition(&existing.layouts);
    let names: Vec<_> = plan.add.iter().map(|l| l.name.as_str()).collect();
    // The second is the default layout, the third repeats the first, and a set width is not the
    // same as no width.
    assert_eq!((names, plan.skipped), (vec!["0", "3"], 2));
    assert_eq!(received.addition([]).add.len(), 3);

    let mut section = Section::from(Layouts {
        layouts: vec![Layout {
            place: PadPlace {
                x: PadAxis::At(f32::NAN),
                y: PadAxis::At(7.0),
            },
            ..existing.layouts[0].clone()
        }],
    });
    assert_eq!(
        section.repair(),
        ["layouts.layout[0].place.x", "layouts.layout[0].place.y"]
    );
    let Section::Layouts(fixed) = section else {
        panic!();
    };
    assert_eq!(fixed.layouts[0].place.x, PadAxis::End);
    assert_eq!(fixed.layouts[0].place.y, PadAxis::At(1.0));
}

fn all_actions(platform: Platform) -> Keybindings {
    Keybindings {
        actions: actions::default_actions(platform),
        desktop: platform
            .is_desktop()
            .then(|| DesktopKeybindings::defaults(platform)),
    }
}

fn write_error(keybindings: Keybindings, platform: Platform) -> (String, Problem) {
    let error = Section::from(keybindings).check(platform).unwrap_err();
    (error.path, error.problem)
}

#[test]
fn unknown_actions_are_not_written() {
    let problem = |name: &str, platform| {
        let mut keybindings = all_actions(platform);
        keybindings.actions.insert(name.to_owned(), tokens(&["f9"]));
        write_error(keybindings, platform).1
    };
    assert_eq!(
        problem("future", Platform::Linux),
        Problem::WouldBeDropped(DropReason::Unknown)
    );
    assert_eq!(
        problem("find", Platform::Android),
        Problem::WouldBeDropped(DropReason::NotOnThisPlatform)
    );
}

#[test]
fn shortcuts_are_written_only_when_complete() {
    for platform in Platform::ALL {
        let section = all_actions(platform).into();
        assert_eq!(round_trip(platform, &section), section);
        for name in ["new_tab", "rename_tab"] {
            let mut keybindings = all_actions(platform);
            keybindings.actions.remove(name);
            let path = format!("keybindings.actions.{name}");
            assert_eq!(
                write_error(keybindings.clone(), platform),
                (path, Problem::Missing)
            );
            // The way an app completes a section.
            keybindings.actions = actions::fill_actions(
                &keybindings.actions,
                &actions::default_actions(platform),
                |_, _| false,
            );
            assert!(Section::from(keybindings).check(platform).is_ok());
        }
    }
    let mut no_desktop = all_actions(Platform::Macos);
    no_desktop.desktop = None;
    let path = "keybindings.number_switch".to_owned();
    assert_eq!(
        write_error(no_desktop, Platform::Macos),
        (path, Problem::Missing)
    );
    let mut foreign = all_actions(Platform::Android);
    foreign.desktop = Some(DesktopKeybindings::defaults(Platform::Linux));
    assert_eq!(
        write_error(foreign, Platform::Android).1,
        Problem::WouldBeDropped(DropReason::NotOnThisPlatform)
    );
}

#[test]
fn flags_take_both_values_and_nothing_else() {
    for (kind, key) in [
        (SectionKind::Accessibility, "reduced_motion"),
        (SectionKind::ModifierHint, "enabled"),
        (SectionKind::ChildGraph, "show_full_tree"),
        (SectionKind::Performance, "targeted_pty_polling"),
    ] {
        let body = |value: &str| format!("[{}]\n{key} = {value}", kind.name());
        let on = read(kind, &body("true")).unwrap().section;
        let off = read(kind, &body("false")).unwrap().section;
        assert_ne!(on, off);
        for section in [on, off] {
            assert_eq!(round_trip(Platform::Linux, &section), section);
        }
        for value in ["1", "0.0", "\"true\"", "[true]", "{}"] {
            refused(kind, &body(value), &format!(".{key}"), wrong("a boolean"));
        }
    }
}

#[test]
fn shares_are_in_range_before_they_become_32_bit() {
    for value in ["1.00000001", "-1e-50", "-1e-60", "2", "-1", "nan", "inf"] {
        let body = format!("[appearance]\nbackground_opacity = {value}");
        let path = ".background_opacity";
        refused(SectionKind::Appearance, &body, path, Problem::OutOfRange);
        for axis in ["x", "y"] {
            let body = format!("[[layouts.layout]]\nname = \"a\"\nplace.{axis} = {value}");
            let path = format!(".layout[0].place.{axis}");
            refused(SectionKind::Layouts, &body, &path, Problem::OutOfRange);
        }
    }
    for value in ["0", "1", "0.0", "-0.0", "1.0", "0.99999999", "1e-50"] {
        let body = format!("[appearance]\nbackground_opacity = {value}");
        assert!(read(SectionKind::Appearance, &body).is_ok(), "{value}");
    }
}

fn input(apps: &[&str]) -> Section {
    let rules = apps.iter().map(|app| TerminalInputRule {
        app: (*app).to_owned(),
        shift_enter_newline: true,
    });
    TerminalInput {
        rules: rules.collect(),
    }
    .into()
}

#[test]
fn application_names_are_normalized_once() {
    for (app, name) in [
        (" C:\\a b\\My App.exe ", "my app"),
        ("dir/Foo.EXE", "foo"),
        ("ÄPP.EXE", "Äpp"),
        ("x/.exe", ".exe"),
        (".exe.exe", ".exe"),
        ("a/ ", ""),
    ] {
        assert_eq!(normalize_app(app), name, "{app:?}");
        assert_eq!(normalize_app(name), name);
        if !name.is_empty() {
            let written = round_trip(Platform::Linux, &input(&[app]));
            assert_eq!(written, input(&[name]));
            let error = input(&[name, app]).check(Platform::Linux).unwrap_err();
            assert_eq!(error.path, "terminal_input.rules[1].app");
            assert_eq!(error.problem, Problem::Duplicate, "{app:?}");
        }
    }
}

#[test]
fn application_names_that_would_change_again_are_dropped() {
    for (app, once) in [
        ("foo.exe.exe", "foo.exe"),
        ("Foo.EXE.Exe", "foo.exe"),
        ("foo.exe.exe.exe", "foo.exe.exe"),
        ("foo .exe", "foo "),
        ("foo.exe .exe", "foo.exe "),
        ("x/ foo", " foo"),
        ("x/ .exe", " "),
    ] {
        assert_eq!(normalize_app(app), once, "{app:?}");
        // The rules around it stay, and it is not a duplicate of them.
        let body = format!(
            "[terminal_input]\nrules = [{{ app = \"foo\", shift_enter_newline = true }},\n\
             {{ app = {app:?}, shift_enter_newline = false }},\n\
             {{ app = \"vim\", shift_enter_newline = true }}]"
        );
        let read = read(SectionKind::TerminalInput, &body).unwrap();
        assert_eq!(read.section, input(&["foo", "vim"]), "{app:?}");
        assert_eq!(
            dropped(&read),
            [(
                "terminal_input.rules[1]",
                ValueKind::TerminalInputRule,
                DropReason::UnstableName
            )]
        );
        let error = input(&["foo", app]).check(Platform::Linux).unwrap_err();
        assert_eq!(error.path, "terminal_input.rules[1]");
        assert_eq!(
            error.problem,
            Problem::WouldBeDropped(DropReason::UnstableName)
        );
    }
    // The rest of a dropped rule still has to have the right types.
    refused(
        SectionKind::TerminalInput,
        "[terminal_input]\nrules = [{ app = \"foo.exe.exe\", shift_enter_newline = 1 }]",
        ".rules[0].shift_enter_newline",
        wrong("a boolean"),
    );
}

/// The time has to grow with the length of the name, not with its square.
#[test]
fn long_application_names_are_handled_quickly() {
    for suffix in [".exe", " .exe", "/.exe", "/ "] {
        let app = format!("foo{}", suffix.repeat(100_000));
        let start = std::time::Instant::now();
        let body = format!(
            "[terminal_input]\nrules = [{{ app = \"{app}\", shift_enter_newline = true }}]"
        );
        let read = read(SectionKind::TerminalInput, &body);
        let checked = input(&[&app]).check(Platform::Linux);
        let took = start.elapsed();
        assert!(took < std::time::Duration::from_secs(1), "{took:?}");
        match suffix {
            ".exe" | " .exe" => {
                assert_eq!(read.unwrap().dropped.len(), 1);
                let problem = Problem::WouldBeDropped(DropReason::UnstableName);
                assert_eq!(checked.unwrap_err().problem, problem);
            }
            "/.exe" => {
                assert_eq!(read.unwrap().section, input(&[".exe"]));
                assert_eq!(checked, Ok(()));
            }
            _ => {
                assert_eq!(read.unwrap_err().problem, Problem::NotAllowed);
                assert_eq!(checked.unwrap_err().problem, Problem::NotAllowed);
            }
        }
    }
}

fn nested_menus(depth: usize) -> Section {
    let run = Entry::Run(RunEntry {
        run: "new_tab".to_owned(),
        name: None,
        icon: None,
    });
    let button = (0..depth).fold(run, |inner, _| {
        Entry::Menu(MenuEntry {
            number: 1,
            items: vec![inner],
            name: None,
            note: None,
            icon: None,
        })
    });
    EasyControls {
        buttons: Some(vec![button]),
        icons: Vec::new(),
    }
    .into()
}

/// Runs in a small stack, so that a check or a drop that goes down every level fails.
#[test]
fn menus_that_are_too_deep_are_refused_before_writing() {
    let thread = std::thread::Builder::new().stack_size(256 * 1024);
    let checked = thread.spawn(check_deep_menus).unwrap().join();
    assert!(checked.is_ok());
}

fn check_deep_menus() {
    assert!(nested_menus(5).check(Platform::Android).is_ok());
    let path = format!("easy_controls.buttons[0]{}", ".items[0]".repeat(5));
    for depth in [6, 5000] {
        let section = nested_menus(depth);
        let error = section.check(Platform::Android).unwrap_err();
        assert_eq!(error.path, path);
        assert_eq!(error.problem, Problem::TooDeep { max: 5 });
        let info = common::info(Platform::Android);
        assert_eq!(
            Document::create(&info, &[section]).unwrap_err(),
            WriteError::Section(error)
        );
    }
    let Section::EasyControls(mut many) = nested_menus(0) else {
        panic!();
    };
    let button = many.buttons.as_ref().unwrap()[0].clone();
    many.buttons = Some(vec![button; 11]);
    let error = Section::EasyControls(many).check(Platform::Android);
    assert_eq!(error.unwrap_err().problem, Problem::TooLong { max: 10 });
}

#[test]
fn defaults_put_in_for_dropped_values_are_reported() {
    let general = read(
        SectionKind::General,
        "[general]\nlink_click_modifier = \"super\"",
    );
    let path = "general.link_click_modifier".to_owned();
    assert!(general.unwrap().defaulted.contains(&path));

    let events =
        "[[keybindings.sub_events]]\ncombo = [\"cmd\"]\nkey = \"cmd\"\naction = \"send_key\"\n";
    let body = "[keybindings.number_switch]\ntab_switch_next_key = \"cmd\"\n\
         tab_switch_prev_key = \"h\"\n\
         workspace_switch_modifier = \"individual\"\nworkspace_switch_next_key = \"cmd\"\n\
         category_switch_slot_keys = [\"cmd\", \"2\", \"\", \"\", \"\", \"\", \"\", \"\", \"\", \"\"]\n"
        .to_owned()
        + &events.repeat(10);
    let read = read(SectionKind::Keybindings, &body).unwrap();
    let count = |key: &str| {
        let path = format!("keybindings.{key}");
        read.defaulted.iter().filter(|p| **p == path).count()
    };
    assert_eq!(count("number_switch.tab_switch_next_key"), 1);
    assert_eq!(count("number_switch.category_switch_slot_keys[0]"), 1);
    assert_eq!(count("sub_events[9].combo"), 1);
    assert_eq!(count("sub_events[9].key"), 1);
    // Given values, and an unknown individual key, which becomes no key instead of the default.
    assert_eq!(count("number_switch.tab_switch_prev_key"), 0);
    assert_eq!(count("number_switch.category_switch_slot_keys[1]"), 0);
    assert_eq!(count("number_switch.workspace_switch_next_key"), 0);
}

#[test]
fn a_missing_individual_key_gets_the_default() {
    // The app knows no key at all, so a default that went through the check would be lost.
    let knows = |_: &KeyToken| false;
    let target = Target {
        knows_key: Some(&knows),
        ..Target::new(Platform::Linux)
    };
    let body = "[keybindings.number_switch]\ntab_switch_modifier = \"individual\"\n\
         workspace_switch_modifier = \"individual\"\nworkspace_switch_next_key = \"f1\"";
    let read = read_with(SectionKind::Keybindings, &target, body).unwrap();
    let Section::Keybindings(k) = &read.section else {
        panic!();
    };
    let switch = &k.desktop.as_ref().unwrap().number_switch;
    assert_eq!(switch.tab.slots, NumberSwitch::default().tab.slots);
    assert_eq!(switch.tab.next, Some("l".parse().unwrap()));
    assert_eq!(switch.tab.prev, Some("h".parse().unwrap()));
    assert_eq!(switch.workspace.next, None);
    let paths: Vec<_> = dropped(&read).iter().map(|d| d.0).collect();
    assert_eq!(
        paths,
        ["keybindings.number_switch.workspace_switch_next_key"]
    );
}
