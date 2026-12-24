# 크레이트 구성

## 크레이트

| 크레이트 | 경로 | 맡는 것 | 명세 |
|---|---|---|---|
| `tasty-account-doc` | `crates/tasty-account-doc` | 설정 문서 읽기·쓰기, 섹션 타입과 검사, 원문을 보존하는 합치기, 동작 등록부 | [설정 문서](document.md), [섹션](sections.md), [단축키 동작](actions.md) |
| `tasty-account-envelope` | `crates/tasty-account-envelope` | 봉투 만들기·풀기, 데이터 키 잠그기, 복구 키, 계정 키 상태 | [암호화 봉투](envelope.md) |
| `tasty-account-hub` | `crates/tasty-account-hub` | 앱 로그인, 토큰 갱신, 저장 칸 API | [Hub API](hub-api.md) |
| `tasty-account-ffi` | `crates/tasty-account-ffi` | 위 셋의 UniFFI 바인딩 | 이 문서 |

네 크레이트를 모두 구현했다. `crates/tasty-account-ffi/link-test`는 바인딩 생성 검사에만 쓰는 cdylib이고 앱에 실리지 않는다.

## 의존 방향

```text
데스크톱 Tasty ──┬─> tasty-account-doc
                 ├─> tasty-account-envelope
                 └─> tasty-account-hub

Tasty Android ──> tasty-account-ffi ──┬─> tasty-account-doc
                                      ├─> tasty-account-envelope
                                      └─> tasty-account-hub
```

- `doc`, `envelope`, `hub`는 서로 의존하지 않는다.
  - `envelope`는 문서를 바이트로만 다룬다. TOML을 읽지 않는다.
  - `hub`는 칸의 내용과 키 상태를 바이트와 JSON으로 나른다. 봉투를 풀거나 문서를 읽지 않는다.
- `ffi`만 셋에 의존한다. `hub` 의존은 feature `hub`로 끌 수 있다([Android 바인딩](#android-바인딩)). 셋을 이어 쓰는 순서(받기 → 풀기 → 합치기 → 잠그기 → 올리기)는 앱이 정한다.
- tasty 레포와 tasty-android 레포의 크레이트에 의존하지 않는다. 두 앱이 이 레포에 의존하므로 반대로 가면 순환이 된다. `bash scripts/check.sh no-app-deps`가 검사한다.
- 앱 내부 설정과 섹션 사이의 변환은 각 앱에 둔다. 이 레포는 앱의 저장 형식을 모른다.
- 기기의 보안 저장소(OS 키체인, Android Keystore), 화면, 브라우저 열기도 앱이 맡는다. 데스크톱 로그인의 루프백 수신은 `hub`가 맡고, 로그인이 끝난 뒤 브라우저에 보일 페이지의 HTML은 앱이 만든다.

## 의존 크레이트

| 쓰임 | 크레이트 | 판 |
|---|---|---|
| TOML(`doc`) | `toml_edit` | `0.22.27`, 기본 feature 끔, `parse`·`display` |
| HTTP(`hub`) | `reqwest` | `=0.13.4`, 기본 feature 끔, `rustls`·`blocking` |
| 바인딩(`ffi`) | `uniffi` | `=0.32.2`, 기본 feature 끔 |
| 암호(`envelope`) | `chacha20poly1305`, `argon2`, `hkdf`, `hmac` | 0.11, 0.6, 0.13, 0.13. 기본 feature 끔 |
| 해시(`envelope`, `hub`) | `sha2` | 0.11. 기본 feature 끔 |
| 비밀 지우기(`envelope`, `hub`, `ffi`) | `zeroize` | 1.9. 기본 feature 끔 |
| 난수, Base64, JSON(`envelope`, `hub`) | `getrandom`, `base64`, `serde_json` | 0.4, 0.23, 1. 기본 feature 끔 |
| 글자 정규화(`envelope`) | `unicode-normalization` | 0.1. 기본 feature 끔 |
| 요청과 응답 본문(`hub`) | `serde` | 1. 기본 feature와 `derive` |
| 주소와 폼(`hub`) | `url` | 2 |
| 계정 id와 요청 id(`hub`) | `uuid` | 1. 기본 feature 끔 |
| `Retry-After`의 날짜(`hub`) | `httpdate` | 1 |

- `reqwest`는 데스크톱 Tasty와 같은 판이다. 앱에 HTTP 구현이 두 벌 들어가지 않게 하기 위해서다. 판을 올릴 때는 데스크톱과 함께 올린다.
- `hub`의 요청은 호출한 스레드를 막는다. 앱은 화면 스레드에서 부르지 않는다.
- `envelope`의 의존에는 C 빌드가 필요한 것을 넣지 않는다. Android에서도 그대로 빌드하기 위해서다.
- `toml_edit` 0.22는 TOML 1.0만 읽는다. 0.25부터는 TOML 1.1 문법도 받으므로 [설정 문서](document.md)의 형식과 맞지 않는다.
- 고르는 판은 [의존 고정](versioning.md#의존-고정) 규칙을 따른다.

## Android 바인딩

- 앱의 네이티브 라이브러리는 하나다. 앱 크레이트(cdylib)가 `tasty-account-ffi`를 rlib으로 링크한다. [tasty-network](https://github.com/tasty-terminal/tasty-network)의 `tasty-net-ffi`와 같은 방식이다.
- 앱 크레이트의 루트에 `use tasty_account_ffi as _;`를 둔다. 코드에서 직접 부르지 않는 크레이트의 바인딩 심볼이 링크에서 빠지지 않게 한다.
- 네임스페이스는 `tasty_account`다(`uniffi::setup_scaffolding!("tasty_account")`). 같은 라이브러리에 든 다른 바인딩과 겹치지 않는다.
- 한 앱의 모든 UniFFI 크레이트와 코드 생성기는 같은 `uniffi` 판을 쓴다. 판을 올릴 때는 `tasty-net-ffi`, 앱과 함께 올린다.
- 이 크레이트는 프로세스 전역 상태(로거, 비동기 런타임, 패닉 훅)를 설치하지 않는다. 전역 설정은 앱이 한다.
- 인증서 검증은 예외다. `reqwest`의 `rustls` feature는 `rustls-platform-verifier`로 운영체제의 인증서 저장소를 쓴다. Android에서는 이 크레이트의 Kotlin 구성 요소를 앱에 넣고, 첫 HTTPS 요청 전에 앱의 Context로 초기화해야 한다. `ffi`는 초기화 함수를 내보내지 않는다. `jni`에 직접 의존하지 않는다. 앱 크레이트가 `rustls_platform_verifier::android`의 초기화 함수를 직접 부른다. 초기화 상태는 크레이트 판마다 따로 있으므로, 앱의 의존 그래프에서 `reqwest`가 쓰는 것과 같은 `rustls-platform-verifier` 판 하나를 초기화한다. 초기화 없이 인증서를 검증하면 패닉한다. Kotlin에서 예외로 받아 이어 갈 수 있다고 기대하지 않는다.
- 바인딩은 아래 세 크레이트의 타입을 record·enum·오류·객체로 옮긴다. 규칙을 더하지 않고, 섹션 값과 오류의 정보를 JSON이나 문자열로 뭉치지 않는다. 플랫폼은 늘 Android다.
- 데이터 키, 공유 암호, 복구 키, 토큰은 Rust 메모리에 두고 Kotlin에는 객체로 준다. 마지막 참조가 사라지면 지운다. 경계를 넘는 비밀 값은 바이트 배열이다. 데이터 키와 리프레시 토큰의 바이트는 Android Keystore로 잠가 저장할 때만 꺼낸다. UniFFI가 바이트를 옮기는 데 쓰는 버퍼는 지우지 못한다.
- 앱은 `TokenStore`(토큰 저장)와 `AppChecks`(아이콘·키·SVG를 아는지)를 구현한다. 앱이 던진 예외는 오류로 돌아온다. 토큰 저장소의 예기치 않은 예외는 토큰이 들어 있을 수 있어 내용을 옮기지 않는다.
- Cargo feature `hub`는 기본으로 켜져 있다. 끄면(`default-features = false`) Hub 로그인·저장 칸 바인딩과 `TokenStore`가 빠지고, `tasty-account-hub`와 그 HTTP·TLS 의존(`reqwest`, `rustls`, `aws-lc-rs`, `aws-lc-sys` 등)이 빌드에 들어가지 않는다. 문서와 봉투의 바인딩은 켜든 끄든 같다. 위의 인증서 초기화는 `hub`를 켤 때만 필요하다.
- 시간의 길이는 부호 없는 64비트 초로 넘긴다. Hub가 줄 수 있는 값을 모두 담기 위해서다. UniFFI의 `Duration`은 Kotlin에서 2^63초부터 예외를 던져 그 값이 든 오류까지 잃는다.
- 모든 호출은 부른 스레드를 막는다. 화면 스레드에서 부르지 않는다.

## 지원 대상

| 플랫폼 | target |
|---|---|
| 데스크톱 | Linux, macOS, Windows |
| Android | `aarch64-linux-android`, `x86_64-linux-android` |

Android target은 CI가 cross check로 확인한다([CI](../dev-guide/ci.md)).
