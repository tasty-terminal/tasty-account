//! The registry of shortcut actions (docs/spec/actions.md) and how missing shortcuts are filled in.

use std::collections::BTreeMap;

use crate::platform::Platform;
use crate::token::KeyToken;

/// How Android uses an action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AndroidUse {
    /// It takes shortcuts, and the easy controls can run it.
    Keys,
    /// Only the easy controls can run it.
    EasyControlsOnly,
    /// Android does not have it.
    No,
}

/// One action of the registry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Action {
    /// The name used in documents.
    pub name: &'static str,
    /// What it does, as the specification words it (Korean).
    pub meaning: &'static str,
    /// The default key tokens on desktop.
    pub desktop_keys: &'static [&'static str],
    /// Whether desktop has it.
    pub desktop: bool,
    /// How Android uses it.
    pub android: AndroidUse,
    /// The default key tokens on Android.
    pub android_keys: &'static [&'static str],
}

impl Action {
    /// Whether the platform can put a shortcut on this action.
    pub fn takes_keys(&self, platform: Platform) -> bool {
        if platform.is_desktop() {
            self.desktop
        } else {
            self.android == AndroidUse::Keys
        }
    }

    /// Whether the Android easy controls can run this action.
    pub fn runs_from_easy_controls(&self) -> bool {
        self.android != AndroidUse::No
    }

    /// The default key tokens on the platform.
    pub fn default_keys(&self, platform: Platform) -> &'static [&'static str] {
        if platform.is_desktop() {
            self.desktop_keys
        } else {
            self.android_keys
        }
    }
}

/// The action of this name.
pub fn find(name: &str) -> Option<&'static Action> {
    ACTIONS.iter().find(|a| a.name == name)
}

/// The default shortcuts of every action that takes shortcuts on the platform.
pub fn default_actions(platform: Platform) -> BTreeMap<String, Vec<KeyToken>> {
    ACTIONS
        .iter()
        .filter(|a| a.takes_keys(platform))
        .map(|a| {
            let keys = a.default_keys(platform).iter();
            (a.name.to_owned(), keys.flat_map(|k| k.parse()).collect())
        })
        .collect()
}

/// Fills the actions missing from `section` with `defaults`.
///
/// A default token that a section entry already uses for another action is left out, unless
/// `may_share` says that the two actions (the filled one first) can have the same keys. Entries of
/// the section are never changed. Pass [`default_actions`] or the app's own defaults.
pub fn fill_actions(
    section: &BTreeMap<String, Vec<KeyToken>>,
    defaults: &BTreeMap<String, Vec<KeyToken>>,
    may_share: impl Fn(&str, &str) -> bool,
) -> BTreeMap<String, Vec<KeyToken>> {
    let mut filled = section.clone();
    for (name, tokens) in defaults {
        if section.contains_key(name) {
            continue;
        }
        let free = tokens.iter().filter(|token| {
            !section.iter().any(|(other, used)| {
                used.iter().any(|t| t.same_keys(token)) && !may_share(name, other)
            })
        });
        filled.insert(name.clone(), free.cloned().collect());
    }
    filled
}

const fn action(
    name: &'static str,
    meaning: &'static str,
    desktop_keys: &'static [&'static str],
    desktop: bool,
    android: AndroidUse,
    android_keys: &'static [&'static str],
) -> Action {
    Action {
        name,
        meaning,
        desktop_keys,
        desktop,
        android,
        android_keys,
    }
}

/// Every action, in the order of the specification.
#[rustfmt::skip]
pub const ACTIONS: &[Action] = &[
    action("new_workspace", "새 워크스페이스를 만든다", &["alt+n"], true, AndroidUse::Keys, &["alt+n"]),
    action("new_tab", "새 탭을 연다", &["alt+t"], true, AndroidUse::Keys, &["alt+t"]),
    action("split_pane_vertical", "페인을 좌우로 나눈다", &["alt+e"], true, AndroidUse::Keys, &["alt+e"]),
    action("split_pane_horizontal", "페인을 위아래로 나눈다", &["alt+shift+e"], true, AndroidUse::Keys, &["alt+shift+e"]),
    action("split_surface_vertical", "서피스를 좌우로 나눈다", &["alt+d"], true, AndroidUse::Keys, &["alt+d"]),
    action("split_surface_horizontal", "서피스를 위아래로 나눈다", &["alt+shift+d"], true, AndroidUse::Keys, &["alt+shift+d"]),
    action("toggle_settings", "설정을 열거나 닫는다", &["ctrl+,"], true, AndroidUse::No, &[]),
    action("toggle_notifications", "알림 목록을 열거나 닫는다", &["ctrl+shift+i"], true, AndroidUse::No, &[]),
    action("toggle_child_graph", "자식 그래프를 열거나 닫는다", &["alt+g"], true, AndroidUse::No, &[]),
    action("toggle_workflow_list", "workflow 목록을 열거나 닫는다", &["alt+y"], true, AndroidUse::No, &[]),
    action("open_port_scanner", "포트 스캐너를 연다", &[], true, AndroidUse::No, &[]),
    action("open_remote_tool", "원격 도구를 연다", &[], true, AndroidUse::No, &[]),
    action("open_preset_window", "프리셋을 만들고 고치는 창을 연다", &[], true, AndroidUse::No, &[]),
    action("open_tutorial", "튜토리얼 주제 목록을 연다", &[], true, AndroidUse::No, &[]),
    action("open_file_picker", "파일 피커를 연다", &[], true, AndroidUse::No, &[]),
    action("close_pane", "페인을 닫는다", &["ctrl+shift+w"], true, AndroidUse::Keys, &["ctrl+shift+w"]),
    action("close_surface", "서피스를 닫는다", &["alt+w"], true, AndroidUse::Keys, &["alt+w"]),
    action("close_workspace", "워크스페이스를 닫는다", &["alt+shift+w"], true, AndroidUse::Keys, &["alt+shift+w"]),
    action("focus_pane_next", "다음 페인으로 포커스를 옮긴다", &["ctrl+]"], true, AndroidUse::No, &[]),
    action("focus_pane_prev", "이전 페인으로 포커스를 옮긴다", &["ctrl+["], true, AndroidUse::No, &[]),
    action("focus_surface_next", "다음 서피스로 포커스를 옮긴다", &["alt+]"], true, AndroidUse::No, &[]),
    action("focus_surface_prev", "이전 서피스로 포커스를 옮긴다", &["alt+["], true, AndroidUse::No, &[]),
    action("fullscreen_stage_exit", "전체화면 무대를 끝낸다. 무대가 있을 때만 쓴다", &["escape"], true, AndroidUse::No, &[]),
    action("code_area_apply", "여러 줄 코드 입력칸의 내용을 확정한다. 그 칸에 포커스가 있을 때만 쓴다", &["ctrl+enter", "alt+enter"], true, AndroidUse::No, &[]),
    action("code_area_cancel", "여러 줄 코드 입력칸의 편집을 취소한다. 그 칸에 포커스가 있을 때만 쓴다", &["escape"], true, AndroidUse::No, &[]),
    action("explorer_cursor_up", "탐색기의 현재 항목을 위로 옮기고 그 항목만 고른다", &["up"], true, AndroidUse::No, &[]),
    action("explorer_cursor_down", "탐색기의 현재 항목을 아래로 옮기고 그 항목만 고른다", &["down"], true, AndroidUse::No, &[]),
    action("explorer_cursor_left", "탐색기의 현재 항목을 왼쪽으로 옮기고 그 항목만 고른다", &["left"], true, AndroidUse::No, &[]),
    action("explorer_cursor_right", "탐색기의 현재 항목을 오른쪽으로 옮기고 그 항목만 고른다", &["right"], true, AndroidUse::No, &[]),
    action("explorer_cursor_home", "탐색기의 현재 항목을 맨 앞으로 옮기고 그 항목만 고른다", &["home"], true, AndroidUse::No, &[]),
    action("explorer_cursor_end", "탐색기의 현재 항목을 맨 끝으로 옮기고 그 항목만 고른다", &["end"], true, AndroidUse::No, &[]),
    action("explorer_cursor_page_up", "탐색기의 현재 항목을 한 화면 위로 옮기고 그 항목만 고른다", &["pageup"], true, AndroidUse::No, &[]),
    action("explorer_cursor_page_down", "탐색기의 현재 항목을 한 화면 아래로 옮기고 그 항목만 고른다", &["pagedown"], true, AndroidUse::No, &[]),
    action("explorer_extend_up", "탐색기의 현재 항목을 위로 옮기며 선택을 넓힌다", &["shift+up"], true, AndroidUse::No, &[]),
    action("explorer_extend_down", "탐색기의 현재 항목을 아래로 옮기며 선택을 넓힌다", &["shift+down"], true, AndroidUse::No, &[]),
    action("explorer_extend_left", "탐색기의 현재 항목을 왼쪽으로 옮기며 선택을 넓힌다", &["shift+left"], true, AndroidUse::No, &[]),
    action("explorer_extend_right", "탐색기의 현재 항목을 오른쪽으로 옮기며 선택을 넓힌다", &["shift+right"], true, AndroidUse::No, &[]),
    action("explorer_extend_home", "탐색기의 현재 항목을 맨 앞으로 옮기며 선택을 넓힌다", &["shift+home"], true, AndroidUse::No, &[]),
    action("explorer_extend_end", "탐색기의 현재 항목을 맨 끝으로 옮기며 선택을 넓힌다", &["shift+end"], true, AndroidUse::No, &[]),
    action("explorer_extend_page_up", "탐색기의 현재 항목을 한 화면 위로 옮기며 선택을 넓힌다", &["shift+pageup"], true, AndroidUse::No, &[]),
    action("explorer_extend_page_down", "탐색기의 현재 항목을 한 화면 아래로 옮기며 선택을 넓힌다", &["shift+pagedown"], true, AndroidUse::No, &[]),
    action("explorer_open", "탐색기에서 하나만 고른 항목을 연다", &["enter"], true, AndroidUse::No, &[]),
    action("explorer_clear_selection", "탐색기의 선택을 모두 푼다", &["escape"], true, AndroidUse::No, &[]),
    action("toggle_left_sidebar", "켜진 왼쪽 사이드바를 접거나 다시 연다", &["ctrl+shift+b"], true, AndroidUse::Keys, &[]),
    action("toggle_right_sidebar", "켜진 오른쪽 사이드바를 접거나 다시 연다", &[], true, AndroidUse::Keys, &[]),
    action("toggle_top_bar", "켜진 상단바를 접거나 다시 연다", &[], true, AndroidUse::Keys, &[]),
    action("toggle_bottom_bar", "켜진 하단바를 접거나 다시 연다", &[], true, AndroidUse::Keys, &[]),
    action("toggle_categories_collapsed", "워크스페이스 카테고리를 모두 접거나 편다", &[], true, AndroidUse::No, &[]),
    action("restore_closed", "가장 최근에 닫은 서피스·탭·워크스페이스를 다시 연다", &["ctrl+shift+t"], true, AndroidUse::No, &[]),
    action("quit", "앱을 끝낸다. `general.close_behavior`를 따른다", &[], true, AndroidUse::No, &[]),
    action("quit_immediate", "묻지 않고 모두 닫고 끝낸다", &[], true, AndroidUse::No, &[]),
    action("quit_minimize", "백그라운드로 최소화한다", &[], true, AndroidUse::No, &[]),
    action("open_explorer", "탐색기 탭을 연다", &[], true, AndroidUse::No, &[]),
    action("convert_surface", "서피스 종류를 바꾸는 목록을 연다", &["alt+'"], true, AndroidUse::No, &[]),
    action("convert_to_explorer", "서피스를 탐색기로 바꾼다", &[], true, AndroidUse::No, &[]),
    action("new_window", "새 창을 연다", &["alt+shift+n"], true, AndroidUse::No, &[]),
    action("pop_out_workspace", "워크스페이스를 디스플레이 윈도우로 꺼낸다", &[], true, AndroidUse::No, &[]),
    action("move_workspace", "옮길 워크스페이스로 표시한다", &[], true, AndroidUse::No, &[]),
    action("move_workspace_here", "표시한 워크스페이스를 지금 워크스페이스 자리로 옮긴다", &[], true, AndroidUse::No, &[]),
    action("new_display_window", "새 디스플레이 윈도우를 연다", &[], true, AndroidUse::No, &[]),
    action("display_windows", "디스플레이 윈도우 목록을 연다", &[], true, AndroidUse::No, &[]),
    action("close_active", "가까운 것부터 탭, 페인, 워크스페이스 순서로 닫는다. Android는 탭을 닫는다", &["ctrl+w"], true, AndroidUse::Keys, &["ctrl+w"]),
    action("next_tab", "같은 페인의 다음 탭으로 간다", &[], true, AndroidUse::No, &[]),
    action("prev_tab", "같은 페인의 이전 탭으로 간다", &[], true, AndroidUse::No, &[]),
    action("screenshot_to_clipboard", "화면을 캡처하고 파일 경로를 클립보드에 넣는다", &["ctrl+alt+s"], true, AndroidUse::No, &[]),
    action("screenshot_queue_start", "연속 캡처를 시작한다", &[], true, AndroidUse::No, &[]),
    action("screenshot_queue_paste_one", "대기열의 다음 스크린샷을 붙여넣는다", &[], true, AndroidUse::No, &[]),
    action("screenshot_queue_paste_all", "대기열의 모든 스크린샷을 붙여넣는다", &[], true, AndroidUse::No, &[]),
    action("find", "찾기를 연다", &["ctrl+f", "alt+f"], true, AndroidUse::No, &[]),
    action("copy", "선택한 것을 복사한다", &["ctrl+c", "alt+c", "ctrl+shift+c"], true, AndroidUse::No, &[]),
    action("copy_path", "탐색기에서 고른 파일의 경로를 글자로 복사한다", &["alt+shift+c"], true, AndroidUse::No, &[]),
    action("cut", "선택한 것을 잘라낸다", &["ctrl+x", "alt+x"], true, AndroidUse::No, &[]),
    action("select_all", "모두 고른다", &["ctrl+a", "alt+a"], true, AndroidUse::No, &[]),
    action("refresh", "포커스된 서피스에 새로고침을 요청한다", &["f5"], true, AndroidUse::No, &[]),
    action("viewer_next", "보고 있는 파일 자리에 같은 폴더의 다음 파일을 연다", &["alt+shift+right"], true, AndroidUse::No, &[]),
    action("viewer_prev", "보고 있는 파일 자리에 같은 폴더의 이전 파일을 연다", &["alt+shift+left"], true, AndroidUse::No, &[]),
    action("explorer_refresh", "탐색기 목록을 다시 읽는다", &["f5"], true, AndroidUse::No, &[]),
    action("explorer_go_up", "탐색기에서 상위 폴더로 간다", &["alt+up"], true, AndroidUse::No, &[]),
    action("explorer_back", "탐색기의 이동 기록에서 뒤로 간다", &["alt+left"], true, AndroidUse::No, &[]),
    action("explorer_forward", "탐색기의 이동 기록에서 앞으로 간다", &["alt+right"], true, AndroidUse::No, &[]),
    action("explorer_focus_address", "탐색기나 HTML 뷰어의 주소 입력칸으로 포커스를 옮긴다", &["alt+l"], true, AndroidUse::No, &[]),
    action("explorer_toggle_preview", "탐색기의 미리보기를 보이거나 숨긴다", &[], true, AndroidUse::No, &[]),
    action("explorer_toggle_hidden", "탐색기의 숨김 파일을 보이거나 숨긴다", &["ctrl+shift+.", "alt+shift+."], true, AndroidUse::No, &[]),
    action("explorer_properties", "탐색기에서 고른 항목이나 지금 폴더의 속성을 연다", &[], true, AndroidUse::No, &[]),
    action("explorer_new_folder", "탐색기에 새 폴더를 만든다", &["f7"], true, AndroidUse::No, &[]),
    action("explorer_new_file", "탐색기에 빈 파일을 만든다", &["shift+f4"], true, AndroidUse::No, &[]),
    action("explorer_rename", "탐색기에서 고른 항목의 이름을 바꾼다", &["f2"], true, AndroidUse::No, &[]),
    action("explorer_trash", "탐색기에서 고른 항목을 휴지통으로 옮긴다", &["delete", "alt+backspace"], true, AndroidUse::No, &[]),
    action("explorer_undo", "탐색기의 마지막 복사나 이동을 되돌린다", &["ctrl+z", "alt+z"], true, AndroidUse::No, &[]),
    action("explorer_redo", "탐색기에서 되돌린 복사나 이동을 다시 한다", &["ctrl+shift+z", "ctrl+y", "alt+shift+z"], true, AndroidUse::No, &[]),
    action("paste", "포커스된 곳에 붙여넣는다", &["ctrl+v", "alt+v", "ctrl+shift+v"], true, AndroidUse::No, &[]),
    action("page_undo", "웹 화면이나 HTML 주소 입력칸의 마지막 글자 편집을 되돌린다", &["ctrl+z", "alt+z"], true, AndroidUse::No, &[]),
    action("page_redo", "웹 화면이나 HTML 주소 입력칸에서 되돌린 편집을 다시 한다", &["ctrl+shift+z", "ctrl+y", "alt+shift+z"], true, AndroidUse::No, &[]),
    action("zoom_in", "글자를 키운다", &["ctrl+=", "ctrl++", "alt+=", "alt++"], true, AndroidUse::No, &[]),
    action("zoom_out", "글자를 줄인다", &["ctrl+-", "alt+-"], true, AndroidUse::No, &[]),
    action("zoom_reset", "글자 크기를 처음 값으로 되돌린다", &["ctrl+0", "alt+0"], true, AndroidUse::No, &[]),
    action("rename_tab", "탭 이름을 바꾼다", &["f2"], true, AndroidUse::Keys, &["f2"]),
    action("rename_workspace", "워크스페이스 이름을 바꾼다", &["f3"], true, AndroidUse::No, &[]),
    action("rename_workspace_subtitle", "워크스페이스 부제를 바꾼다", &["f4"], true, AndroidUse::No, &[]),
    action("toggle_command_palette", "명령 팔레트를 열거나 닫는다", &["ctrl+shift+p", "alt+shift+p"], true, AndroidUse::No, &[]),
    action("apply_workspace_preset", "워크스페이스 프리셋을 고르는 목록을 연다", &[], true, AndroidUse::No, &[]),
    action("apply_tab_preset", "탭 프리셋을 고르는 목록을 연다", &[], true, AndroidUse::No, &[]),
    action("apply_pane_preset", "페인 프리셋을 고르는 목록을 연다", &[], true, AndroidUse::No, &[]),
    action("enter_copy_mode", "터미널의 키보드 복사 모드로 들어간다", &["ctrl+shift+space"], true, AndroidUse::No, &[]),
    action("minimize_window", "창을 최소화한다", &[], true, AndroidUse::No, &[]),
    action("maximize_window", "창을 최대화하거나 되돌린다", &[], true, AndroidUse::No, &[]),
    action("close_window", "창을 닫는다", &[], true, AndroidUse::No, &[]),
    action("toggle_key_remote", "키 리모컨을 보이거나 숨긴다", &[], false, AndroidUse::EasyControlsOnly, &[]),
    action("close_menu", "손쉬운 조작 메뉴를 닫는다", &[], false, AndroidUse::EasyControlsOnly, &[]),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens(list: &[&str]) -> Vec<KeyToken> {
        list.iter().map(|t| t.parse().unwrap()).collect()
    }

    #[test]
    fn names_are_unique_and_defaults_are_tokens() {
        assert_eq!(ACTIONS.len(), 109);
        for (i, a) in ACTIONS.iter().enumerate() {
            assert!(ACTIONS[..i].iter().all(|b| b.name != a.name), "{}", a.name);
            for key in a.desktop_keys.iter().chain(a.android_keys) {
                assert_eq!(key.parse::<KeyToken>().unwrap().to_string(), *key);
            }
        }
        assert_eq!(default_actions(Platform::Linux).len(), 107);
        assert_eq!(default_actions(Platform::Android).len(), 15);
    }

    #[test]
    fn a_default_gives_way_to_a_section_entry() {
        let section = BTreeMap::from([("new_tab".to_owned(), tokens(&["ctrl+f", "ctrl+minus"]))]);
        let filled = fill_actions(&section, &default_actions(Platform::Linux), |_, _| false);
        assert_eq!(filled["new_tab"], section["new_tab"]);
        assert_eq!(filled["find"], tokens(&["alt+f"]));
        // The other spelling of the same key.
        assert_eq!(filled["zoom_out"], tokens(&["alt+-"]));
        // Defaults do not push each other out.
        assert_eq!(filled["rename_tab"], filled["explorer_rename"]);
        assert_eq!(filled.len(), 107);
    }

    #[test]
    fn a_pair_that_may_share_keeps_its_keys() {
        let section = BTreeMap::from([("new_tab".to_owned(), tokens(&["ctrl+f"]))]);
        let filled = fill_actions(&section, &default_actions(Platform::Linux), |a, b| {
            (a, b) == ("find", "new_tab")
        });
        assert_eq!(filled["find"], tokens(&["ctrl+f", "alt+f"]));
    }

    #[test]
    fn an_explicit_empty_list_stays_empty() {
        let section = BTreeMap::from([("find".to_owned(), Vec::new())]);
        let filled = fill_actions(&section, &default_actions(Platform::Linux), |_, _| false);
        assert!(filled["find"].is_empty());
    }
}
