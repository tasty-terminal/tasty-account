# 단축키 동작

`keybindings` 섹션의 `[keybindings.actions]`와 Android `easy_controls` 섹션의 실행 항목(`run`)이 쓰는 동작 이름 등록부다. 이름은 데스크톱 Tasty의 동작 이름을 정본으로 한다(2026-12-23 결정). 한 플랫폼에만 있는 동작도 같은 등록부에 같은 규칙(소문자와 밑줄)으로 둔다.

크레이트에서는 `tasty_account_doc::actions::ACTIONS`가 이 표의 정본 사본이고, 이 문서와 같은지 시험이 본다.

## 키 토큰

- 단축키 값은 키 토큰 문자열의 목록이다. 토큰은 수식키와 키 이름을 `+`로 잇는다. 수식키는 `ctrl`, `alt`, `extra`, `shift` 순서로 쓰고 모두 소문자다(예: `alt+shift+w`).
- `alt`는 위치 축이다. macOS에서는 `keybindings.mac.alt_key`에 따라 Command 또는 Option이 된다. `extra`는 나머지 하나(macOS의 Option 또는 Command, 그 밖의 OS의 Super)다.
- 키 이름은 `escape`, `tab`, `space`, `enter`, `backspace`, `delete`, `insert`, `home`, `end`, `pageup`, `pagedown`, `up`, `down`, `left`, `right`, `minus`, `f1`~`f24`이거나, 공백과 제어 문자가 아닌 글자 하나다. 글자가 `+`이면 `ctrl++`처럼 쓴다.
- `shift+shift`, `ctrl+ctrl`, `alt+alt`는 수식키를 두 번 누르는 표기다. 데스크톱만 읽고, 데스크톱이 두 번 누르기를 지원하는 동작에서만 실행된다.
- 목록이 비어 있으면(`[]`) 그 동작에 키를 두지 않는다는 뜻이다. 키가 없는 것과 다르다. 섹션에 동작이 없으면 앱 기본값을 쓴다.
- 이 플랫폼이 모르는 동작 이름은 가져올 때 버린다. 이 플랫폼이 모르는 키 이름·수식키가 든 토큰은 그 토큰만 버린다. 비어 있지 않던 목록에서 토큰을 모두 버렸으면 빈 목록으로 보지 않고, 그 동작이 섹션에 없는 것으로 보아 앱 기본값을 쓴다.
- 동작을 등록부에 더하는 것은 섹션의 `schema`를 올리지 않는다. 옛 앱은 모르는 이름으로 보고 버린다.

## 겹치는 키

섹션에 없는 동작은 앱 기본값으로 채운다. 이때 기본값의 키가 섹션에 적힌 다른 동작의 키와 겹칠 수 있다.

- 기본값으로 채운 동작의 토큰이 섹션에 적힌 토큰과 같으면 기본값 쪽에서 그 토큰을 뺀다. 섹션에 적힌 값은 바꾸지 않는다. 예: 섹션에 `new_tab = ["ctrl+f"]`가 있고 `find`가 없으면, `find`의 기본값 `ctrl+f`·`alt+f`에서 `ctrl+f`를 뺀다.
- 토큰은 수식키 순서와 대소문자, 키 이름의 다른 표기를 맞춘 뒤 비교한다.
- 함께 써도 되는 동작의 짝(예: 쓰는 화면이 서로 다른 동작)은 앱이 정한다. 그런 짝은 겹쳐도 빼지 않는다.
- 섹션에 적힌 동작끼리 겹치면 가져오기는 그대로 받는다. 앱이 자기 설정 화면의 충돌 규칙대로 다룬다.

## 등록부

기본 키는 데스크톱의 Tasty 프리셋이다. Android의 기본 키가 이와 다르면 Android 칸에 적는다. 나머지 Android 동작은 데스크톱과 같다. 값의 타입은 모두 키 토큰 목록이다.

이름의 `vertical`은 세로 선으로 나눠 좌우로 놓는다는 뜻이고, `horizontal`은 가로 선으로 나눠 위아래로 놓는다는 뜻이다.

| 이름 | 뜻 | 기본 키(데스크톱) | 데스크톱 | Android |
|---|---|---|---|---|
| `new_workspace` | 새 워크스페이스를 만든다 | `alt+n` | 예 | 예 |
| `new_tab` | 새 탭을 연다 | `alt+t` | 예 | 예 |
| `split_pane_vertical` | 페인을 좌우로 나눈다 | `alt+e` | 예 | 예 |
| `split_pane_horizontal` | 페인을 위아래로 나눈다 | `alt+shift+e` | 예 | 예 |
| `split_surface_vertical` | 서피스를 좌우로 나눈다 | `alt+d` | 예 | 예 |
| `split_surface_horizontal` | 서피스를 위아래로 나눈다 | `alt+shift+d` | 예 | 예 |
| `toggle_settings` | 설정을 열거나 닫는다 | `ctrl+,` | 예 | 아니요 |
| `toggle_notifications` | 알림 목록을 열거나 닫는다 | `ctrl+shift+i` | 예 | 아니요 |
| `toggle_child_graph` | 자식 그래프를 열거나 닫는다 | `alt+g` | 예 | 아니요 |
| `toggle_workflow_list` | workflow 목록을 열거나 닫는다 | `alt+y` | 예 | 아니요 |
| `open_port_scanner` | 포트 스캐너를 연다 | 없음 | 예 | 아니요 |
| `open_remote_tool` | 원격 도구를 연다 | 없음 | 예 | 아니요 |
| `open_preset_window` | 프리셋을 만들고 고치는 창을 연다 | 없음 | 예 | 아니요 |
| `open_tutorial` | 튜토리얼 주제 목록을 연다 | 없음 | 예 | 아니요 |
| `open_file_picker` | 파일 피커를 연다 | 없음 | 예 | 아니요 |
| `close_pane` | 페인을 닫는다 | `ctrl+shift+w` | 예 | 예 |
| `close_surface` | 서피스를 닫는다 | `alt+w` | 예 | 예 |
| `close_workspace` | 워크스페이스를 닫는다 | `alt+shift+w` | 예 | 예 |
| `focus_pane_next` | 다음 페인으로 포커스를 옮긴다 | `ctrl+]` | 예 | 아니요 |
| `focus_pane_prev` | 이전 페인으로 포커스를 옮긴다 | `ctrl+[` | 예 | 아니요 |
| `focus_surface_next` | 다음 서피스로 포커스를 옮긴다 | `alt+]` | 예 | 아니요 |
| `focus_surface_prev` | 이전 서피스로 포커스를 옮긴다 | `alt+[` | 예 | 아니요 |
| `fullscreen_stage_exit` | 전체화면 무대를 끝낸다. 무대가 있을 때만 쓴다 | `escape` | 예 | 아니요 |
| `code_area_apply` | 여러 줄 코드 입력칸의 내용을 확정한다. 그 칸에 포커스가 있을 때만 쓴다 | `ctrl+enter`, `alt+enter` | 예 | 아니요 |
| `code_area_cancel` | 여러 줄 코드 입력칸의 편집을 취소한다. 그 칸에 포커스가 있을 때만 쓴다 | `escape` | 예 | 아니요 |
| `explorer_cursor_up` | 탐색기의 현재 항목을 위로 옮기고 그 항목만 고른다 | `up` | 예 | 아니요 |
| `explorer_cursor_down` | 탐색기의 현재 항목을 아래로 옮기고 그 항목만 고른다 | `down` | 예 | 아니요 |
| `explorer_cursor_left` | 탐색기의 현재 항목을 왼쪽으로 옮기고 그 항목만 고른다 | `left` | 예 | 아니요 |
| `explorer_cursor_right` | 탐색기의 현재 항목을 오른쪽으로 옮기고 그 항목만 고른다 | `right` | 예 | 아니요 |
| `explorer_cursor_home` | 탐색기의 현재 항목을 맨 앞으로 옮기고 그 항목만 고른다 | `home` | 예 | 아니요 |
| `explorer_cursor_end` | 탐색기의 현재 항목을 맨 끝으로 옮기고 그 항목만 고른다 | `end` | 예 | 아니요 |
| `explorer_cursor_page_up` | 탐색기의 현재 항목을 한 화면 위로 옮기고 그 항목만 고른다 | `pageup` | 예 | 아니요 |
| `explorer_cursor_page_down` | 탐색기의 현재 항목을 한 화면 아래로 옮기고 그 항목만 고른다 | `pagedown` | 예 | 아니요 |
| `explorer_extend_up` | 탐색기의 현재 항목을 위로 옮기며 선택을 넓힌다 | `shift+up` | 예 | 아니요 |
| `explorer_extend_down` | 탐색기의 현재 항목을 아래로 옮기며 선택을 넓힌다 | `shift+down` | 예 | 아니요 |
| `explorer_extend_left` | 탐색기의 현재 항목을 왼쪽으로 옮기며 선택을 넓힌다 | `shift+left` | 예 | 아니요 |
| `explorer_extend_right` | 탐색기의 현재 항목을 오른쪽으로 옮기며 선택을 넓힌다 | `shift+right` | 예 | 아니요 |
| `explorer_extend_home` | 탐색기의 현재 항목을 맨 앞으로 옮기며 선택을 넓힌다 | `shift+home` | 예 | 아니요 |
| `explorer_extend_end` | 탐색기의 현재 항목을 맨 끝으로 옮기며 선택을 넓힌다 | `shift+end` | 예 | 아니요 |
| `explorer_extend_page_up` | 탐색기의 현재 항목을 한 화면 위로 옮기며 선택을 넓힌다 | `shift+pageup` | 예 | 아니요 |
| `explorer_extend_page_down` | 탐색기의 현재 항목을 한 화면 아래로 옮기며 선택을 넓힌다 | `shift+pagedown` | 예 | 아니요 |
| `explorer_open` | 탐색기에서 하나만 고른 항목을 연다 | `enter` | 예 | 아니요 |
| `explorer_clear_selection` | 탐색기의 선택을 모두 푼다 | `escape` | 예 | 아니요 |
| `toggle_left_sidebar` | 켜진 왼쪽 사이드바를 접거나 다시 연다 | `ctrl+shift+b` | 예 | 예. 기본 키 없음 |
| `toggle_right_sidebar` | 켜진 오른쪽 사이드바를 접거나 다시 연다 | 없음 | 예 | 예 |
| `toggle_top_bar` | 켜진 상단바를 접거나 다시 연다 | 없음 | 예 | 예 |
| `toggle_bottom_bar` | 켜진 하단바를 접거나 다시 연다 | 없음 | 예 | 예 |
| `toggle_categories_collapsed` | 워크스페이스 카테고리를 모두 접거나 편다 | 없음 | 예 | 아니요 |
| `restore_closed` | 가장 최근에 닫은 서피스·탭·워크스페이스를 다시 연다 | `ctrl+shift+t` | 예 | 아니요 |
| `quit` | 앱을 끝낸다. `general.close_behavior`를 따른다 | 없음 | 예 | 아니요 |
| `quit_immediate` | 묻지 않고 모두 닫고 끝낸다 | 없음 | 예 | 아니요 |
| `quit_minimize` | 백그라운드로 최소화한다 | 없음 | 예 | 아니요 |
| `open_explorer` | 탐색기 탭을 연다 | 없음 | 예 | 아니요 |
| `convert_surface` | 서피스 종류를 바꾸는 목록을 연다 | `alt+'` | 예 | 아니요 |
| `convert_to_explorer` | 서피스를 탐색기로 바꾼다 | 없음 | 예 | 아니요 |
| `new_window` | 새 창을 연다 | `alt+shift+n` | 예 | 아니요 |
| `pop_out_workspace` | 워크스페이스를 디스플레이 윈도우로 꺼낸다 | 없음 | 예 | 아니요 |
| `move_workspace` | 옮길 워크스페이스로 표시한다 | 없음 | 예 | 아니요 |
| `move_workspace_here` | 표시한 워크스페이스를 지금 워크스페이스 자리로 옮긴다 | 없음 | 예 | 아니요 |
| `new_display_window` | 새 디스플레이 윈도우를 연다 | 없음 | 예 | 아니요 |
| `display_windows` | 디스플레이 윈도우 목록을 연다 | 없음 | 예 | 아니요 |
| `close_active` | 가까운 것부터 탭, 페인, 워크스페이스 순서로 닫는다. Android는 탭을 닫는다 | `ctrl+w` | 예 | 예 |
| `next_tab` | 같은 페인의 다음 탭으로 간다 | 없음 | 예 | 아니요 |
| `prev_tab` | 같은 페인의 이전 탭으로 간다 | 없음 | 예 | 아니요 |
| `screenshot_to_clipboard` | 화면을 캡처하고 파일 경로를 클립보드에 넣는다 | `ctrl+alt+s` | 예 | 아니요 |
| `screenshot_queue_start` | 연속 캡처를 시작한다 | 없음 | 예 | 아니요 |
| `screenshot_queue_paste_one` | 대기열의 다음 스크린샷을 붙여넣는다 | 없음 | 예 | 아니요 |
| `screenshot_queue_paste_all` | 대기열의 모든 스크린샷을 붙여넣는다 | 없음 | 예 | 아니요 |
| `find` | 찾기를 연다 | `ctrl+f`, `alt+f` | 예 | 아니요 |
| `copy` | 선택한 것을 복사한다 | `ctrl+c`, `alt+c`, `ctrl+shift+c` | 예 | 아니요 |
| `copy_path` | 탐색기에서 고른 파일의 경로를 글자로 복사한다 | `alt+shift+c` | 예 | 아니요 |
| `cut` | 선택한 것을 잘라낸다 | `ctrl+x`, `alt+x` | 예 | 아니요 |
| `select_all` | 모두 고른다 | `ctrl+a`, `alt+a` | 예 | 아니요 |
| `refresh` | 포커스된 서피스에 새로고침을 요청한다 | `f5` | 예 | 아니요 |
| `viewer_next` | 보고 있는 파일 자리에 같은 폴더의 다음 파일을 연다 | `alt+shift+right` | 예 | 아니요 |
| `viewer_prev` | 보고 있는 파일 자리에 같은 폴더의 이전 파일을 연다 | `alt+shift+left` | 예 | 아니요 |
| `explorer_refresh` | 탐색기 목록을 다시 읽는다 | `f5` | 예 | 아니요 |
| `explorer_go_up` | 탐색기에서 상위 폴더로 간다 | `alt+up` | 예 | 아니요 |
| `explorer_back` | 탐색기의 이동 기록에서 뒤로 간다 | `alt+left` | 예 | 아니요 |
| `explorer_forward` | 탐색기의 이동 기록에서 앞으로 간다 | `alt+right` | 예 | 아니요 |
| `explorer_focus_address` | 탐색기나 HTML 뷰어의 주소 입력칸으로 포커스를 옮긴다 | `alt+l` | 예 | 아니요 |
| `explorer_toggle_preview` | 탐색기의 미리보기를 보이거나 숨긴다 | 없음 | 예 | 아니요 |
| `explorer_toggle_hidden` | 탐색기의 숨김 파일을 보이거나 숨긴다 | `ctrl+shift+.`, `alt+shift+.` | 예 | 아니요 |
| `explorer_properties` | 탐색기에서 고른 항목이나 지금 폴더의 속성을 연다 | 없음 | 예 | 아니요 |
| `explorer_new_folder` | 탐색기에 새 폴더를 만든다 | `f7` | 예 | 아니요 |
| `explorer_new_file` | 탐색기에 빈 파일을 만든다 | `shift+f4` | 예 | 아니요 |
| `explorer_rename` | 탐색기에서 고른 항목의 이름을 바꾼다 | `f2` | 예 | 아니요 |
| `explorer_trash` | 탐색기에서 고른 항목을 휴지통으로 옮긴다 | `delete`, `alt+backspace` | 예 | 아니요 |
| `explorer_undo` | 탐색기의 마지막 복사나 이동을 되돌린다 | `ctrl+z`, `alt+z` | 예 | 아니요 |
| `explorer_redo` | 탐색기에서 되돌린 복사나 이동을 다시 한다 | `ctrl+shift+z`, `ctrl+y`, `alt+shift+z` | 예 | 아니요 |
| `paste` | 포커스된 곳에 붙여넣는다 | `ctrl+v`, `alt+v`, `ctrl+shift+v` | 예 | 아니요 |
| `page_undo` | 웹 화면이나 HTML 주소 입력칸의 마지막 글자 편집을 되돌린다 | `ctrl+z`, `alt+z` | 예 | 아니요 |
| `page_redo` | 웹 화면이나 HTML 주소 입력칸에서 되돌린 편집을 다시 한다 | `ctrl+shift+z`, `ctrl+y`, `alt+shift+z` | 예 | 아니요 |
| `zoom_in` | 글자를 키운다 | `ctrl+=`, `ctrl++`, `alt+=`, `alt++` | 예 | 아니요 |
| `zoom_out` | 글자를 줄인다 | `ctrl+-`, `alt+-` | 예 | 아니요 |
| `zoom_reset` | 글자 크기를 처음 값으로 되돌린다 | `ctrl+0`, `alt+0` | 예 | 아니요 |
| `rename_tab` | 탭 이름을 바꾼다 | `f2` | 예 | 예 |
| `rename_workspace` | 워크스페이스 이름을 바꾼다 | `f3` | 예 | 아니요 |
| `rename_workspace_subtitle` | 워크스페이스 부제를 바꾼다 | `f4` | 예 | 아니요 |
| `toggle_command_palette` | 명령 팔레트를 열거나 닫는다 | `ctrl+shift+p`, `alt+shift+p` | 예 | 아니요 |
| `apply_workspace_preset` | 워크스페이스 프리셋을 고르는 목록을 연다 | 없음 | 예 | 아니요 |
| `apply_tab_preset` | 탭 프리셋을 고르는 목록을 연다 | 없음 | 예 | 아니요 |
| `apply_pane_preset` | 페인 프리셋을 고르는 목록을 연다 | 없음 | 예 | 아니요 |
| `enter_copy_mode` | 터미널의 키보드 복사 모드로 들어간다 | `ctrl+shift+space` | 예 | 아니요 |
| `minimize_window` | 창을 최소화한다 | 없음 | 예 | 아니요 |
| `maximize_window` | 창을 최대화하거나 되돌린다 | 없음 | 예 | 아니요 |
| `close_window` | 창을 닫는다 | 없음 | 예 | 아니요 |
| `toggle_key_remote` | 키 리모컨을 보이거나 숨긴다 | 없음 | 아니요 | 손쉬운 조작에서만 |
| `close_menu` | 손쉬운 조작 메뉴를 닫는다 | 없음 | 아니요 | 손쉬운 조작에서만 |

- "데스크톱"·"Android" 칸이 "예"이면 그 플랫폼이 그 동작에 단축키를 둘 수 있다. "손쉬운 조작에서만"은 단축키를 둘 수 없고 손쉬운 조작 버튼의 실행 항목으로만 쓴다.
- Android 손쉬운 조작의 실행 항목은 Android 칸이 "예" 또는 "손쉬운 조작에서만"인 동작만 쓸 수 있다.
