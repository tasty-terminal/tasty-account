# 섹션

[설정 문서](document.md)의 최상위 섹션마다 담는 값을 정한다. 이 문서에 없는 앱 설정은 내보내지 않고, 가져올 때도 건드리지 않는다.

## 섹션 목록

| 섹션 | 읽는 플랫폼 | schema | 담는 것 |
|---|---|---|---|
| [`language`](#language) | 공통 | 1 | 화면 언어 |
| [`keybindings`](#keybindings) | 공통 | 1 | 단축키 |
| [`general`](#general) | 데스크톱 | 1 | 복원, 닫기, 휠, 마우스 등 일반 동작 |
| [`terminal_input`](#terminal_input) | 데스크톱 | 1 | 앱별 키 입력 규칙 |
| [`appearance`](#appearance) | 데스크톱 | 1 | 배율, 탭, 글꼴 |
| [`theme`](#theme) | 데스크톱 | 1 | 지금 화면의 색 전체 |
| [`notification`](#notification) | 데스크톱 | 1 | 알림 |
| [`accessibility`](#accessibility) | 데스크톱 | 1 | 동작 줄이기 |
| [`overlay`](#overlay) | 데스크톱 | 1 | 토스트 표시 시간 |
| [`modifier_hint`](#modifier_hint) | 데스크톱 | 1 | 수식키 안내 |
| [`remote_attach`](#remote_attach) | 데스크톱 | 1 | 원격 연결 시간 제한 |
| [`bars`](#bars) | 데스크톱 | 1 | 메인 창의 바 배치 |
| [`task_pipeline`](#task_pipeline) | 데스크톱 | 1 | 작업 보고 크기 |
| [`anomaly_detection`](#anomaly_detection) | 데스크톱 | 1 | 이상 감지 알림 |
| [`child_graph`](#child_graph) | 데스크톱 | 1 | 자식 그래프 표시 |
| [`performance`](#performance) | 데스크톱 | 1 | 터미널 출력 처리 방식 |
| [`plugin_settings`](#plugin_settings) | 데스크톱 | 1 | 플러그인 설정 값 |
| [`easy_controls`](#easy_controls) | Android | 1 | 손쉬운 조작 버튼 |
| [`key_remote`](#key_remote) | Android | 1 | 키 리모컨 |
| [`layouts`](#layouts) | Android | 1 | 활성 레이아웃 |

"공통"은 데스크톱(Linux·macOS·Windows)과 Android가 모두 읽는 섹션이다.

## 공통 규칙

- 키 표에서 "선택"이라고 적지 않은 키는 내보낼 때 모두 쓴다. 섹션은 그 시점의 전체 상태이기 때문이다. 읽을 때 키가 없으면 표의 기본값을 쓴다. "필수"라고 적은 키는 없으면 오류다.
- "선택" 키는 값이 없을 때 쓰지 않는다. 없다는 것이 뜻을 가진다.
- 범위 밖 값이 든 문서를 만들지 않는다. 앱 내부 값이 범위를 벗어나 있을 때의 처리는 [내보낼 때 범위 밖 값](#내보낼-때-범위-밖-값)에 있다.
- 정수는 64비트 부호 있는 정수다. 실수는 유한한 값만 쓴다(`nan`·`inf`는 범위 밖). 실수 자리에 TOML 정수가 있으면 같은 값의 실수로 읽는다. 이 문서의 실수는 `plugin_settings`를 빼고 모두 앱에서 32비트다. 원래 값과 32비트로 바꾼 값이 모두 유한하고 범위 안이어야 한다. 예: `1e100`은 범위 밖이다.
- 출처의 이름은 앱의 내부 설정 이름이다. 따로 적지 않은 데스크톱 섹션은 데스크톱의 같은 이름 섹션, 같은 키에서 온다. Android 섹션은 섹션마다 출처를 적는다.
- 구성이 바뀌어 옛 앱이 잘못 읽게 되면 그 섹션의 `schema`를 올린다. [모르는 값](#읽을-수-없음-판정)으로 버려도 되는 추가는 올리지 않는다.

### 읽을 수 없음 판정

아래 가운데 하나라도 맞으면 섹션 전체가 "읽을 수 없음"이다. 앱은 이유를 보이고 고를 수 없게 한다.

- 이름이 [섹션 목록](#섹션-목록)에 없다.
- `schema`가 이 앱이 아는 판보다 크거나 1보다 작다.
- 값의 타입이 표와 다르다.
- 수가 범위를 벗어났거나, 정해진 문자열 목록에 없는 문자열이다. 표에 따로 적은 예외는 뺀다.
- 필수 키가 없거나, 섹션에 적은 개수·깊이·참조·중복 규칙을 어겼다.

아래는 오류가 아니다. 그 값만 버리고 나머지를 가져온다. 버린 값은 섹션에 없는 것으로 본다.

- 이 플랫폼에 없는 값: 다른 플랫폼에만 있는 동작, 이 OS에 없는 수식키.
- 모르는 값: 이 문서에 없는 키, [등록부](actions.md#등록부)에 없는 동작 이름, 앱에 없는 아이콘 이름.
- 한 가지로 정해지지 않는 앱 이름을 쓴 [`terminal_input`](#terminal_input) 규칙.

앱은 가져오기 전에 버리는 값이 있음을 알린다. 저장 칸에 덮어쓸 때는 고르지 않은 섹션에서 아무것도 버리지 않는다([저장 칸에 덮어쓰기](document.md#저장-칸에-덮어쓰기)).

### 내보낼 때 범위 밖 값

사용자가 설정 파일을 직접 고친 경우처럼 앱 내부 값이 범위를 벗어나 있을 수 있다. 유한하지 않은 실수(`nan`, `inf`)를 먼저 처리하고, 그다음 남은 유한한 값에 아래 표를 적용한다.

유한하지 않은 실수는 그 키의 기본값으로 바꾼다. 선택 키면 쓰지 않는다. `nan`에는 가까운 끝값이 없으므로 끝값으로 맞추지 않는다.

| 값 | 처리 |
|---|---|
| `general.screenshot_history`, `appearance.background_opacity`, `layouts`의 `place` | 가까운 끝값 |
| 0보다 커야 하는 실수(`wheel_line_scroll`, `tab_width`, 글자 크기, 줄 높이) | 기본값. 선택 키면 쓰지 않는다 |
| `remote_attach`, `task_pipeline`, `anomaly_detection` | 하나라도 벗어나면 섹션 전체를 기본값으로. 데스크톱이 설정을 읽을 때와 같다 |
| 정해진 문자열 목록에 없는 문자열 | 그 키의 기본값. 모르는 값을 남긴다고 적은 키는 그대로 쓴다 |
| `bars` | 데스크톱이 실제로 배치하는 결과 |
| 그 밖(개수·깊이·참조·중복 규칙, 크기 상한, 등록부에 없는 이름) | 고쳐 쓰지 않는다. 그 섹션을 내보내지 않고 이유를 알린다 |

`plugin_settings`의 유한하지 않은 실수는 기본값을 알 수 없으므로 그 키를 쓰지 않는다. 기본값이나 끝값으로 바꿔 쓴 것이 있으면 내보내기 전에 알린다. 앱의 설정 자체는 바꾸지 않는다.

### 적용 방식

| 섹션 | 가져올 때 |
|---|---|
| `theme` | 내용이 같은 테마가 있으면 고르고, 없으면 새 테마를 만들어 고른다([`theme`](#theme)) |
| `layouts` | 예비 레이아웃에 더한다. 지금 레이아웃을 바꾸지 않는다([`layouts`](#layouts)) |
| 나머지 | 앱의 같은 설정을 덮어쓴다 |

이 차이는 앱에 적용할 때만 있다. 저장 칸에 덮어쓰기로 저장할 때는 `layouts`를 포함한 모든 섹션을 통째로 바꾼다.

### 사용자 SVG

`easy_controls`와 `key_remote`는 자기 섹션이 참조하는 사용자 SVG를 `icons` 목록에 함께 담는다.

| 키 | 타입 | 뜻 |
|---|---|---|
| `id` | string, 필수 | 섹션 안에서 쓰는 참조 이름. 1~64자의 영문자·숫자·`-`·`_`·`.` |
| `colored` | bool, 기본 `false` | `true`이면 파일의 색으로, `false`이면 테마 색으로 그린다 |
| `svg` | string, 필수 | SVG 원문. UTF-8로 262,144바이트(256 KiB) 이하 |

- 섹션에서 참조하지 않는 SVG는 담지 않는다. 읽을 때 참조하지 않는 항목이 있으면 버린다.
- `id`가 겹치거나, 참조한 `id`가 목록에 없으면 읽을 수 없는 섹션이다. 두 섹션의 `id`는 서로 관계가 없다.
- `id`는 문서 안에서만 쓴다. 가져오는 앱은 SVG마다 새 UUID로 파일 이름을 붙이고 참조를 바꾼다. 이미 있는 SVG 파일을 덮어쓰지 않는다.
- 두 섹션 가운데 하나만 가져오면 고르지 않은 쪽의 설정과 그 설정이 쓰는 SVG는 그대로 남는다. 앱은 가져온 섹션과 남은 설정의 참조를 합쳐 쓰는 SVG를 정한다.
- 가져오기가 모두 커밋된 뒤에만, 합친 참조에 없는 SVG 파일을 지운다.
- 앱은 `svg`를 사용자가 파일로 추가할 때와 같은 검사에 넣는다. 통과하지 못하면 읽을 수 없는 섹션이다.

## 공통 섹션

### language

| 키 | 타입 | 뜻 | 데스크톱 출처 | Android 출처 |
|---|---|---|---|---|
| `code` | string, 선택 | 언어 코드(예: `en`, `ko`, `ja`, `zh-Hans`). 비어 있지 않다 | `general.language` | 언어 설정. 기기 언어를 따르면 쓰지 않는다 |

- `code`가 없으면 기기 언어를 따른다는 뜻이다. 기기 언어를 따르는 기능이 없는 데스크톱은 `en`을 쓴다.
- 앱에 없는 언어 코드는 오류가 아니다. 데스크톱은 값을 남기고 언어팩을 찾지 못했다고 보인다. Android는 기기 언어를 쓴다.

```toml
[language]
code = "ko"
```

### keybindings

하위 테이블 여섯 개로 이뤄진다. Android는 `actions`만 읽고 나머지는 버린다.

| 하위 테이블 | 읽는 플랫폼 | 데스크톱 출처 |
|---|---|---|
| `actions` | 공통 | `keybindings.<동작 이름>` |
| `number_switch` | 데스크톱 | `keybindings`의 같은 이름 키 |
| `modifiers` | 데스크톱 | `keybindings.explorer_drag_flip_modifier` |
| `mac` | 데스크톱(macOS에서만 적용) | `general.mac_alt_key` |
| `sub_events` | 데스크톱 | `keybindings`의 sub event 열 개 |
| `plugin_commands` | 데스크톱 | `plugins.toml`의 플러그인 명령 단축키 |

단축키만 옮기는 기능은 이 섹션 하나만 골라 내보내고 가져오는 것으로 대신한다(2026-12-23 결정). 앱에 있던 단축키 번들 내보내기·가져오기는 이것으로 바뀌고, 옛 번들 파일은 읽지 않는다.

스크립트에 붙인 단축키(`keybindings.script_bindings`)는 내보내지 않는다. 그 기기에만 있는 스크립트를 가리키기 때문이다.

#### keybindings.actions

Android 출처는 `Keybindings`이고 동작 이름은 `AppAction.id`다.

키는 [등록부](actions.md#등록부)의 동작 이름이고 값은 [키 토큰](actions.md#키-토큰) 문자열의 목록이다. 앱은 자기 플랫폼에서 단축키를 둘 수 있는 동작을 모두 쓴다. 하나라도 빠진 섹션은 쓰지 않는다. 앱이 빠진 동작을 먼저 채운다. 키를 두지 않은 동작은 `[]`로 쓴다. 섹션에 없는 동작을 앱 기본값으로 채울 때는 [겹치는 키](actions.md#겹치는-키) 규칙을 따른다.

#### keybindings.number_switch

번호로 탭·워크스페이스·카테고리를 바꾸는 키다.

| 키 | 타입 | 기본값 |
|---|---|---|
| `tab_switch_modifier` | string | `"ctrl"` |
| `workspace_switch_modifier` | string | `"alt"` |
| `category_switch_modifier` | string | `"ctrl+shift"` |
| `tab_switch_slot_keys` | string 10개 | `1`~`9`, `0` |
| `workspace_switch_slot_keys` | string 9개 | `1`~`9` |
| `category_switch_slot_keys` | string 10개 | `1`~`9`, `0` |
| `tab_switch_next_key`, `tab_switch_prev_key` | string | `"l"`, `"h"` |
| `workspace_switch_next_key`, `workspace_switch_prev_key` | string | `"j"`, `"k"` |
| `category_switch_next_key`, `category_switch_prev_key` | string | `"j"`, `"k"` |

- 수식키 값은 `ctrl`·`alt`·`extra`·`shift`를 `+`로 이은 조합이거나 `"individual"`이다.
- 조합이면 슬롯·다음·이전 값은 수식키가 없는 키 이름 하나다. `"individual"`이면 그 축의 값은 저마다 수식키까지 든 키 토큰이다.
- 빈 문자열은 그 자리에 키가 없다는 뜻이다.
- 모르는 키 이름이 든 값은 버린다. 조합이면 그 자리는 표의 기본값이 되고, `"individual"`이면 키가 없는 자리가 된다. `"individual"`에서 기본값을 쓰면 수식키 없는 `1` 같은 키가 단축키가 되어 글자 입력을 가로채기 때문이다(2026-12-23 결정).
- 슬롯 목록의 길이가 표와 다르면 읽을 수 없는 섹션이다.

#### keybindings.modifiers

| 키 | 타입 | 뜻 |
|---|---|---|
| `explorer_drag_flip` | string | 탐색기에서 끌어 놓을 때 이동과 복사를 바꾸는 수식키. `ctrl`·`alt`·`extra`·`shift`의 조합. 기본값은 macOS `"extra"`, 그 밖 `"ctrl"` |

#### keybindings.mac

| 키 | 타입 | 뜻 |
|---|---|---|
| `alt_key` | string | macOS에서 토큰 `alt`가 뜻하는 키. `command` 또는 `option`. 기본 `"command"` |

#### keybindings.sub_events

순서가 있는 테이블 배열이고 항목은 정확히 열 개다. 첫 항목이 sub event 1이다.

| 키 | 타입 | 뜻 |
|---|---|---|
| `combo` | string 목록 | 실행할 키 토큰. 기본 `[]` |
| `action` | string | `send_key`, `next_tab`, `prev_tab`. 기본 `"send_key"` |
| `key` | string | `send_key`일 때 보낼 키 토큰. 정하지 않았으면 `""`. 기본 `""` |

`sub_events`가 통째로 없으면 열 개 모두 앱 기본값이다.

#### keybindings.plugin_commands

`[keybindings.plugin_commands."<플러그인 id>"."<명령 id>"]` 테이블 하나가 명령 하나다. 사용자가 바꾼 명령만 쓴다.

| `mode` | 함께 쓰는 키 | 뜻 |
|---|---|---|
| `"key"` | `value`: string 목록, 필수 | 이 키 토큰을 쓴다 |
| `"inherit"` | `source`: 동작 이름, 필수 | 그 동작의 단축키를 따른다 |
| `"none"` | 없음 | 단축키를 두지 않는다 |

받는 기기에 없는 플러그인의 값도 저장한다. 나중에 플러그인을 설치하면 쓰인다.

```toml
[keybindings.actions]
new_workspace = ["alt+n"]
open_port_scanner = []

[keybindings.number_switch]
tab_switch_modifier = "ctrl"
tab_switch_slot_keys = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "0"]

[keybindings.modifiers]
explorer_drag_flip = "ctrl"

[keybindings.mac]
alt_key = "command"

[keybindings.plugin_commands."example.viewer"."reload"]
mode = "key"
value = ["ctrl+r"]

[keybindings.plugin_commands."example.viewer"."close"]
mode = "inherit"
source = "close_surface"
```

## 데스크톱 섹션

### general

| 키 | 타입·범위 | 기본값 | 뜻 |
|---|---|---|---|
| `scrollback_lines` | 정수, 0 이상 | `10000` | 메모리에 두는 스크롤백 줄 수 |
| `confirm_close_running` | bool | `true` | 실행 중인 프로세스가 있는 화면을 닫을 때 확인 |
| `click_to_move_cursor` | bool | `true` | 클릭으로 셸 커서 이동 |
| `inherit_cwd` | bool | `true` | 새 화면이 작업 폴더를 물려받음 |
| `close_behavior` | `ask`·`minimize`·`quit` | `"ask"` | 마지막 창을 닫을 때 동작 |
| `restore_layout` | bool | `true` | 다시 시작할 때 레이아웃 복원 |
| `restore_surface_content` | bool | `true` | 복원할 때 스크롤백도 복원 |
| `wheel_line_scroll` | 실수, 0보다 큼 | `50.0` | 휠 한 칸의 스크롤 거리(논리 px) |
| `screenshot_history` | 정수, 0~100 | `10` | 붙여넣은 스크린샷 기록 개수 |
| `link_click_modifier` | `ctrl`·`alt`·`super`·`none` | `"ctrl"` | 링크 클릭에 필요한 수식키 |
| `reverse_screen_enabled` | bool | `true` | 화면 반전(DECSCNM) 표시 |
| `bell_notification` | bool | `false` | 벨을 받으면 알림 |
| `bell_sound` | bool | `true` | 보고 있는 터미널의 벨 소리 |
| `mouse_capture_hint` | bool | `true` | 마우스를 쓰는 앱에서 우회 방법 안내 |
| `mouse_capture_blacklist` | string 목록 | `[]` | 마우스 버튼을 넘기지 않을 프로세스 이름 |
| `mouse_capture_banner_blacklist` | string 목록 | `[]` | 안내만 숨길 프로세스 이름 |
| `workspace_categories_enabled` | bool | `false` | 워크스페이스 카테고리 사용 |
| `workspace_switch_crosses_category` | bool | `false` | 워크스페이스 이동이 카테고리 경계를 넘음 |
| `explorer_refresh_file_details` | bool | `false` | 탐색기가 외부 변경을 볼 때 세부 정보까지 비교 |
| `explorer_props_time_format` | string | `"minutes"` | 속성의 시각 형식. `minutes`·`seconds`·`seconds_offset`. 모르는 값은 남기고 `minutes`로 보인다 |
| `option_as_meta` | bool | `false` | Option+문자를 Meta로 보냄. macOS만 쓰고 적용한다 |
| `alt_display_style` | `alt`·`cmd`·`symbol` | `"alt"` | macOS에서 alt 표시 방법 |
| `option_display_style` | `option`·`symbol` | `"option"` | macOS에서 Option 표시 방법 |
| `shift_display_style` | `shift`·`symbol` | `"shift"` | Shift 표시 방법 |

- `link_click_modifier = "super"`는 macOS에만 있는 값이다. 다른 OS는 버린다.
- 데스크톱 `general`의 다음 값은 내보내지 않는다.

| 값 | 이유 |
|---|---|
| `shell`, `startup_command` | 그 기기의 실행 파일과 명령이다 |
| `allow_clipboard_read` | 보안상 꺼 두는 값이 가져오기만으로 켜지면 안 된다 |
| `explorer_view_mode` | 사용자가 정한 설정이 아니라 마지막 상태다 |
| `language` | [`language`](#language) 섹션에 있다 |
| `mac_alt_key` | [`keybindings.mac`](#keybindingsmac)에 있다 |

### terminal_input

`[[terminal_input.rules]]` 항목 하나가 앱 하나의 규칙이다. 없으면 규칙이 없는 것이다.

| 키 | 타입 | 뜻 |
|---|---|---|
| `app` | string, 필수 | 실행 파일 이름. 경로와 `.exe`를 떼고 소문자로 쓴다. 비어 있거나 제어 문자가 들면 안 된다 |
| `shift_enter_newline` | bool, 필수 | 그 앱에 Shift+Enter를 줄바꿈(LF)으로 보낸다 |

`app`은 읽을 때 다음 순서로 한 번 맞춘다. 데스크톱의 규칙과 같다.

1. 앞뒤 공백을 떼고, 마지막 `/`나 `\`까지의 경로를 뗀다.
2. ASCII 대문자만 소문자로 바꾼다. 그 밖의 글자는 그대로 둔다.
3. 끝의 `.exe`를 한 번만 뗀다. 이름이 `.exe`뿐이면 그대로 둔다.

맞춘 이름을 다시 맞췄을 때 달라지면 받아들이지 않는다. `.exe`나 앞뒤 공백이 남은 이름이다. 예: `foo.exe.exe`는 `foo.exe`가 되고 `foo .exe`는 끝에 공백이 남는다. 어느 앱의 규칙인지 한 가지로 정해지지 않기 때문이다(2026-12-23 결정). 읽을 때는 그 규칙만 버리고, 이런 이름이 든 섹션은 쓰지 않는다. 받아들인 이름은 다시 맞춰도 같다.

맞춘 `app`이 두 번 나오면 읽을 수 없는 섹션이다. 플러그인이 처음 넣은 기본 규칙의 기록(`initialized_defaults`)은 그 기기의 설치 이력이라 내보내지 않는다.

### appearance

| 키 | 타입·범위 | 기본값 | 뜻 |
|---|---|---|---|
| `background_opacity` | 실수, 0~1 | `1.0` | 배경 불투명도 |
| `ligatures` | bool | `true` | 글꼴 합자 |
| `ui_scale` | `small`·`medium`·`large` | `"medium"` | 화면 배율 |
| `active_tab_indicator` | `underline`·`fill`·`dot` | `"underline"` | 활성 탭 표시 |
| `tab_width` | 실수, 0보다 큼 | `150.0` | 탭 너비 |
| `tab_font_size` | 실수, 0보다 큼 | `11.0` | 탭 글자 크기 |
| `default_font` | 글꼴 테이블 | 아래 | 기본 글꼴 |
| `terminal_font` | 글꼴 테이블 | 비어 있음 | 터미널 글꼴 |
| `plugin_font_overrides.<kind>` | 글꼴 테이블 | 비어 있음 | 화면 종류별 글꼴. `<kind>`는 `markdown`·`explorer` 같은 화면 종류 id |

글꼴 테이블:

| 키 | 타입·범위 | `default_font` 기본값 | 뜻 |
|---|---|---|---|
| `font_family` | string | `""`(앱 기본 글꼴) | 글꼴 이름. 받는 기기에 없으면 앱 기본 글꼴로 보이고 값은 남는다 |
| `font_size` | 실수, 0보다 큼 | `14.0` | 글자 크기 |
| `line_height` | 실수, 0보다 큼 | `1.0` | 줄 높이 배율 |
| `font_scale_mode` | `auto`·`fixed` | `"auto"` | 화면 배율을 따를지 |

`terminal_font`와 `plugin_font_overrides.<kind>`에서는 네 키가 모두 선택이다. 없는 키는 `default_font`의 값을 따른다.

글꼴 파일 경로(`custom_font_path`)는 그 기기의 경로라 내보내지 않는다. 테마는 [`theme`](#theme) 섹션에 있다.

### theme

지금 화면의 색을 빠짐없이 채운 테마 하나다. 데스크톱은 테마 파일의 색에 사용자가 고친 색을 얹은 결과를 쓴다. 테마 id는 넣지 않는다. id는 앱 안에서 테마를 구별하는 값일 뿐이기 때문이다.

| 키 | 타입 | 뜻 |
|---|---|---|
| `label` | string, 필수 | 화면에 보이는 테마 이름. 비어 있지 않다 |
| `is_light` | bool, 필수 | 밝은 테마인지 |
| `colors.<색 이름>` | 색, 필수 | 아래 47개. `search_match_active_fg`만 선택 |
| `surfaces.<kind>` | 테이블 | 화면 종류별 색. `focused_bg`, `focused_fg`, `unfocused_bg`, `unfocused_fg` 네 개가 모두 필수 |

색 이름:

| 묶음 | 이름 |
|---|---|
| 바탕 | `crust` `mantle` `base` `surface0` `surface1` `surface2` `overlay0` `overlay1` `overlay2` |
| 글자 | `text` `subtext1` `subtext0` `placeholder` |
| 강조 | `blue` `green` `red` `yellow` `peach` `mauve` `teal` `sky` `lavender` `flamingo` `pink` `maroon` `rosewater` |
| 터미널 | `selection_bg` `vi_cursor_bg` `search_match_bg` `search_match_active_bg` `search_match_active_fg` |
| ANSI | `ansi_black` `ansi_red` `ansi_green` `ansi_yellow` `ansi_blue` `ansi_magenta` `ansi_cyan` `ansi_white` |
| ANSI 밝은 색 | `ansi_bright_black` `ansi_bright_red` `ansi_bright_green` `ansi_bright_yellow` `ansi_bright_blue` `ansi_bright_magenta` `ansi_bright_cyan` `ansi_bright_white` |

색 표기: 소문자 `#rrggbb`로 쓴다. 불투명하지 않은 색은 `#rrggbbaa`로 쓴다. 검색 일치 배경처럼 투명도가 있는 색이 있기 때문이다. 읽을 때는 대문자와 `#rgb`도 받고, 알파가 `ff`인 `#rrggbbaa`는 `#rrggbb`와 같게 본다.

가져올 때:

1. 색을 위 표기로 정규화한다.
2. 받는 기기의 테마 가운데 내용이 같은 것이 있으면 그것을 고른다.
3. 없으면 새 id로 테마 파일을 만들고 고른다. 이미 있는 테마 파일을 덮어쓰지 않는다.
4. 사용자가 고친 색은 비운다.

내용이 같다는 것은 `is_light`, 모든 `colors`, 모든 `surfaces`가 같다는 뜻이다. `search_match_active_fg`는 양쪽에 모두 없거나 같은 값이어야 한다. `label`은 판정에서 뺀다. 화면 배율과 동작 줄이기는 테마가 아니므로 보지 않는다.

```toml
[theme]
label = "Mocha"
is_light = false

[theme.colors]
base = "#1e1e2e"
search_match_bg = "#f9e2af4d"

[theme.surfaces.terminal]
focused_bg = "#1e1e2e"
focused_fg = "#cdd6f4"
unfocused_bg = "#181825"
unfocused_fg = "#a6adc8"
```

이 예는 `colors`를 두 개만 적었다. 실제 문서에는 모두 있어야 한다.

### notification

| 키 | 타입·범위 | 기본값 | 뜻 |
|---|---|---|---|
| `enabled` | bool | `true` | 알림 사용 |
| `sound` | bool | `false` | 알림 소리 |
| `coalesce_ms` | 정수, 0 이상 | `500` | 이 시간(ms) 안의 알림을 하나로 모음 |

### accessibility

| 키 | 타입 | 기본값 | 뜻 |
|---|---|---|---|
| `reduced_motion` | bool | `false` | 움직임 줄이기 |

### overlay

| 키 | 타입·범위 | 기본값 | 뜻 |
|---|---|---|---|
| `toast_duration_ms` | 정수, 0 이상 | `2000` | 토스트를 보이는 시간(ms) |

### modifier_hint

| 키 | 타입 | 기본값 | 뜻 |
|---|---|---|---|
| `enabled` | bool | `true` | 수식키를 누르고 있을 때 단축키 안내 |

### remote_attach

| 키 | 타입·범위 | 기본값 | 뜻 |
|---|---|---|---|
| `heartbeat_timeout_secs` | 정수, 10~600 | `30` | 응답이 없을 때 끊김으로 보는 시간(초) |
| `reconnect_timeout_secs` | 정수, 0~3600 | `300` | 자동으로 다시 연결을 시도하는 시간(초) |

### bars

메인 창 네 변의 바와 위젯 배치다.

| 키 | 타입·범위 | 기본값 | 뜻 |
|---|---|---|---|
| `next_toolbar` | 정수, 1~2147483648 | `2` | 새 도구 모음에 줄 번호. 이미 있는 도구 모음 번호보다 커야 한다. 2147483648은 번호를 다 썼다는 뜻이다 |
| `left`, `right` | 테이블 | 아래 | 사이드바. `on`(bool), `width`(`narrow`·`medium`·`wide`), `widgets` |
| `top`, `bottom` | 테이블 | 꺼짐, 빈 목록 | 상단바·하단바. `on`(bool), `widgets` |
| `corners.top_left` | `top`·`left` | `"left"` | 모서리를 차지하는 변 |
| `corners.top_right` | `top`·`right` | `"right"` | 같음 |
| `corners.bottom_left` | `bottom`·`left` | `"left"` | 같음 |
| `corners.bottom_right` | `bottom`·`right` | `"right"` | 같음 |
| `toolbars."<번호>"` | string 목록 | `"1" = ["tools", "plugins", "settings"]` | 도구 모음의 항목 id. 번호는 앞에 0이 없는 1~2147483647의 10진수 |

위젯 항목:

| 키 | 타입·범위 | 뜻 |
|---|---|---|
| `kind` | `logo`·`workspaces`·`notifications`·`toolbar`, 필수 | 위젯 종류 |
| `length` | 정수 1~8192 또는 `"fill"`, 필수 | 길이(논리 px). `"fill"`은 사이드바의 `workspaces`만 쓴다 |
| `n` | 정수, 1~2147483647 | 도구 모음 번호. `toolbar`에만 있고 필수 |

- `workspaces`는 `left`와 `right`에만 둔다.
- `logo`·`workspaces`·`notifications`는 네 변을 통틀어 한 번만 나온다. 같은 번호의 `toolbar`도 한 번만 나온다.
- 앱이 아는 항목 id는 `tools`, `plugins`, `settings`, `collapse`다. 모르는 항목 id는 오류가 아니며 그대로 남긴다. 한 도구 모음에 같은 id가 두 번 나오면 읽을 수 없는 섹션이다.
- `left`의 기본값은 켜짐, `medium`, 위젯 `logo` 40, `workspaces` `"fill"`, `notifications` 60, `toolbar` 1번 92다. `right`의 기본값은 꺼짐, `medium`, 빈 목록이다.

```toml
[bars]
next_toolbar = 2

[bars.left]
on = true
width = "medium"
widgets = [
  { kind = "logo", length = 40 },
  { kind = "workspaces", length = "fill" },
  { kind = "toolbar", n = 1, length = 92 },
]

[bars.corners]
top_left = "left"

[bars.toolbars]
"1" = ["tools", "plugins", "settings"]
```

### task_pipeline

| 키 | 타입·범위 | 기본값 | 뜻 |
|---|---|---|---|
| `report_append_bytes` | 정수, 64~65536 | `1024` | 작업 보고에 덧붙이는 기록 하나의 상한(바이트) |
| `report_block_bytes` | 정수, 128~131072 | `16384` | 보고 블록 하나의 텍스트 합 상한(바이트). `report_append_bytes`보다 커야 한다 |

### anomaly_detection

| 키 | 타입·범위 | 기본값 | 뜻 |
|---|---|---|---|
| `rss_surge_notify` | bool | `true` | 메모리 급증 알림 |
| `rss_surge_samples` | 정수, 3~20 | `5` | 급증을 판단하는 표본 수 |
| `rss_surge_min_mib` | 정수, 0~65536 | `256` | 알릴 최소 증가량(MiB) |
| `slow_loop_notify` | bool | `false` | 느린 루프 알림 |
| `slow_loop_window_secs` | 정수, 30~3600 | `300` | 느린 루프를 세는 시간(초) |
| `slow_loop_threshold` | 정수, 2~10000 | `20` | 알릴 횟수 |
| `call_burst_notify` | bool | `true` | 호출 급증 알림 |
| `call_burst_window_secs` | 정수, 1~600 | `60` | 호출을 세는 시간(초) |
| `call_burst_threshold` | 정수, 10~100000 | `1000` | 알릴 횟수 |

### child_graph

| 키 | 타입 | 기본값 | 뜻 |
|---|---|---|---|
| `show_full_tree` | bool | `false` | 전체 트리를 기본으로 표시 |

### performance

| 키 | 타입 | 기본값 | 뜻 |
|---|---|---|---|
| `targeted_pty_polling` | bool | `true` | 새 출력이 있는 터미널만 처리 |

데스크톱 `performance`의 나머지 값은 기기 사양에 맞춘 값이라 내보내지 않는다.

### plugin_settings

`[plugin_settings."<플러그인 id>"]` 테이블 하나가 플러그인 하나다. 키는 플러그인이 정한 설정 이름이고 값은 bool, 정수, 실수, 문자열 가운데 하나다. 배열과 테이블은 쓰지 않는다. 실수는 정수와 구별되게 소수점을 붙여 쓰고, 읽을 때도 정수와 실수를 나눠 남긴다.

받는 기기에 없는 플러그인의 값도 저장한다. 값이 플러그인의 정의에 맞는지는 플러그인을 쓸 때 데스크톱이 판단한다.

플러그인 설치 상태는 내보내지 않는다. `plugins.toml`의 `disabled.ids`(끈 플러그인)와 `removed_builtins.ids`(지운 내장 플러그인)가 여기에 든다. 기기마다 설치된 플러그인이 다르기 때문이다.

## Android 섹션

### easy_controls

손쉬운 조작 바의 버튼이다. 바를 보일지는 [`layouts`](#layouts)에 있다. Android 출처는 `EasyControls.buttons`와 `EasyControls.icons`다.

| 키 | 타입 | 뜻 |
|---|---|---|
| `buttons` | 항목 목록 | 왼쪽부터 놓는 버튼. 최대 10개. 없으면 앱의 첫 버튼 구성(`EasyControls.FIRST`)이고, `[]`는 버튼이 없는 바다 |
| `icons` | [사용자 SVG](#사용자-svg) 목록 | 버튼이 쓰는 SVG |

항목은 실행 항목이거나 메뉴 항목이다. `run`과 `items` 가운데 정확히 하나가 있어야 한다.

| 키 | 타입 | 어느 항목 | 뜻 |
|---|---|---|---|
| `run` | string | 실행 | [등록부](actions.md#등록부)의 동작 이름. Android가 실행할 수 있는 동작만 쓴다 |
| `items` | 항목 목록 | 메뉴 | 메뉴 안의 항목. 비어 있을 수 있다 |
| `number` | 정수, 1~2147483647 | 메뉴, 필수 | 이름이 없는 메뉴의 번호(`Custom 3`의 3) |
| `note` | 문구, 선택 | 메뉴 | 메뉴 위에 보이는 설명. 없으면 설명이 없다 |
| `name` | 문구, 선택 | 둘 다 | 보이는 이름. 없으면 실행 항목은 동작 이름, 메뉴는 `Custom <number>` |
| `icon` | 아이콘, 선택 | 둘 다 | 그림. 지금 앱은 버튼에만 그린다 |

- 문구는 셋 중 하나다: 사용자가 쓴 문자열, 앱이 준 문구 `{ given = "<id>" }`, 동작의 이름 `{ action = "<동작 이름>" }`. 뒤의 둘은 화면 언어로 보인다.
- `given`의 id는 `group.workspace`, `group.pane`, `group.tab`, `group.surface`, `confirm_close`, `confirm`, `cancel`이다.
- 아이콘은 앱 아이콘 `{ tasty = "<이름>" }` 또는 사용자 SVG `{ user = "<icons의 id>" }`다.
- 버튼의 메뉴가 깊이 1이고 최대 깊이는 5다. 깊이 5 메뉴에는 실행 항목만 둔다. 더 깊으면 읽을 수 없는 섹션이다.
- 모르는 동작을 실행하는 항목은 그 항목만 버린다. 모르는 `given` id나 동작 이름을 쓴 문구, 모르는 앱 아이콘은 없는 것으로 본다.

```toml
[[easy_controls.buttons]]
number = 1
name = "작업"
icon = { user = "a" }
items = [
  { run = "new_tab" },
  { number = 2, name = { action = "close_pane" }, note = { given = "confirm_close" }, items = [
    { run = "close_pane", name = { given = "confirm" } },
    { run = "close_menu", name = { given = "cancel" } },
  ] },
]

[[easy_controls.buttons]]
run = "toggle_key_remote"
icon = { tasty = "keyboard" }

[[easy_controls.icons]]
id = "a"
colored = false
svg = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M4 4h16v16H4z"/></svg>'
```

### key_remote

키 리모컨의 격자와 키다. 리모컨을 보일지와 놓는 자리는 [`layouts`](#layouts)에 있다. Android 출처는 `FloatingKeys`의 `rows`, `cols`, `keys`와, 칸이 쓰는 `EasyControls.icons`다.

| 키 | 타입·범위 | 뜻 |
|---|---|---|
| `rows` | 정수 1~5, 필수 | 줄 수 |
| `cols` | 정수 1~6, 필수 | 칸 수 |
| `keys` | 칸 목록, 필수 | 왼쪽 위부터 읽는 순서로 정확히 `rows × cols`개 |
| `icons` | [사용자 SVG](#사용자-svg) 목록 | 칸이 쓰는 SVG |

- 칸은 `key`([키 토큰](actions.md#키-토큰), 필수)와 `icon`([`easy_controls`](#easy_controls)와 같은 아이콘, 선택)을 가진다. 빈 칸은 빈 테이블 `{}`이다.
- 앱이 모르는 키 토큰의 칸은 빈 칸이 된다.

```toml
[key_remote]
rows = 1
cols = 3
keys = [{ key = "escape" }, {}, { key = "ctrl+c", icon = { tasty = "stop" } }]
```

### layouts

Android의 활성 레이아웃이다. `[[layouts.layout]]` 항목 하나가 레이아웃 하나이고 최대 5개다.

- Android 출처는 `SizeSetup`이다. `bars`는 `SizeSetup.bays`(접힘 `collapsed`는 뺀다), `easy`·`list`·`pad`·`place`는 같은 이름의 값이다. `name`은 활성 레이아웃의 이름이다.
- 활성 레이아웃은 화면 크기에 따라 실제로 쓰는 레이아웃이다. 예비 레이아웃은 보관만 하는 레이아웃이며 내보내지 않는다.
- 화면 크기, 크기마다 어느 레이아웃을 쓰는지, 바를 접었는지는 그 기기의 상태라 내보내지 않는다.

| 키 | 타입·범위 | 기본값 | 뜻 |
|---|---|---|---|
| `name` | string | 필수 | 레이아웃 이름 |
| `bars.<변>.on` | bool | `false` | 바를 켬. `<변>`은 `left`·`right`·`top`·`bottom` |
| `bars.<변>.width` | `narrow`·`medium`·`wide`, 선택 | 없음 | 바 너비. `left`와 `right`에만 있다. 없으면 창 너비에 맞춰 앱이 정한다 |
| `bars.<변>.widgets` | `logo`·`workspaces`·`buttons`의 목록 | `[]` | 바에 놓는 위젯 순서 |
| `easy` | bool | `true` | 손쉬운 조작 바를 보임 |
| `list` | bool | `false` | 목록을 보임 |
| `pad` | bool | `true` | 키 리모컨을 보임 |
| `place.x`, `place.y` | `"start"`·`"end"` 또는 실수 0~1 | `"end"`, `0.5` | 키 리모컨의 자리. `start`는 왼쪽·위, `end`는 오른쪽·아래, 실수는 움직일 수 있는 길이에서의 비율. 소수점 아래 넷째 자리까지 쓴다 |

위젯 하나는 레이아웃 안에서 한 번만 나온다. `workspaces`는 `left`와 `right`에만 둔다. 어기면 읽을 수 없는 섹션이다.

가져올 때:

1. 활성 레이아웃을 바꾸지 않는다.
2. 받은 레이아웃마다 활성·예비 레이아웃과 앞서 더한 레이아웃 가운데 내용이 같은 것이 있으면 건너뛴다.
3. 나머지를 예비 레이아웃에 더한다.
4. 앱은 가져오기 전에 더할 개수와 건너뛸 개수를 보인다.

예비 레이아웃의 개수에는 상한이 없다. 100개 이상이면 앱이 레이아웃 설정에서 경고한다. 경고가 있어도 가져오기를 막지 않는다.

내용이 같다는 것은 `name`을 뺀 모든 값이 같다는 뜻이다. 없는 키는 기본값으로 채우고 비교한다. 없는 `width`는 없는 것끼리만 같다. 위젯은 순서까지 같아야 한다. `place`의 실수는 소수점 아래 넷째 자리로 반올림해 비교한다.

```toml
[[layouts.layout]]
name = "세로 화면"
easy = true
list = false
pad = true
place = { x = "end", y = 0.5 }

[layouts.layout.bars.left]
on = true
width = "narrow"
widgets = ["logo", "workspaces"]

[layouts.layout.bars.bottom]
on = true
widgets = ["buttons"]
```
