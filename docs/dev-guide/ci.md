# CI

워크플로는 `.github/workflows/ci.yml` 하나다. `develop`·`release`·`main` push, 이 세 브랜치를 base로 한 PR, 수동 실행(`workflow_dispatch`)에서 돈다. 검사는 모두 `scripts/check.sh`의 단계라 로컬과 훅에서 같은 명령으로 다시 돌릴 수 있다.

## 잡

| 잡 | 러너 | 단계 |
|---|---|---|
| `fmt` | `ubuntu-latest` | `scripts/check.sh fmt` |
| `clippy-test` | `ubuntu-latest`·`macos-latest`·`windows-latest` (`fail-fast: false`) | `scripts/check.sh lint`, `scripts/check.sh test --no-fail-fast`. `ubuntu-latest`는 이어서 kotlinc 설치(`scripts/install-kotlinc.sh`, 그 전에 `--self-test`)와 `scripts/check.sh ffi-bindgen`(아래 "바인딩 생성 검사") |
| `repo-checks` | `ubuntu-latest` | `scripts/check.sh shell`, `scripts/check.sh no-app-deps` |
| `deny` | `ubuntu-latest` | `scripts/check.sh deny` |
| `mobile-android` | `ubuntu-latest` | Android target 둘 추가, NDK 설치(`scripts/install-ndk.sh`, 그 전에 `--self-test`), `scripts/check.sh mobile-check aarch64-linux-android`, `scripts/check.sh mobile-check x86_64-linux-android`(아래 "모바일 cross check") |

- 러너는 GitHub 호스트 러너다. 잡마다 `timeout-minutes`가 있고 권한은 `contents: read`뿐이다. action은 커밋 sha로 고정한다.
- push와 수동 실행은 브랜치와 커밋마다 다른 concurrency 그룹을 쓴다. 그래서 서로 다른 커밋의 push는 각자 실행이 남는다. 같은 ref·같은 커밋의 push와 수동 실행은 그룹을 함께 쓰므로, 그 그룹에서 대기 중인 앞 실행은 같은 ref·커밋의 새 요청에 밀려 취소될 수 있다.
- PR은 PR마다 그룹 하나를 쓰고, 새 커밋이 오면 앞 커밋의 실행을 취소한다.
- Windows 잡은 Git Bash(`shell: bash`)로 돈다.

## feature `hub`를 끈 빌드

`tasty-account-ffi`의 feature `hub`([크레이트 구성](../spec/crates.md#android-바인딩))를 끈 빌드는 workspace 전체 명령에 잡히지 않으므로 단계마다 따로 본다.

- `lint`는 `cargo clippy -p tasty-account-ffi --no-default-features --all-targets`를, `test`는 `cargo test -p tasty-account-ffi --no-default-features`를 이어서 돌린다. `test`에 특정 시험을 고르는 인자(`--test ports`, 시험 이름 등)를 주면 고른 시험만 돌리고 끈 빌드의 시험은 돌리지 않는다. CI가 주는 `--no-fail-fast`에서는 둘 다 돈다.
- `ffi-bindgen`과 `mobile-check`도 끈 빌드를 본다(아래 두 절).

## 의존 검사

- `no-app-deps`는 `cargo metadata`를 읽어 앱 레포를 가리키는 git 의존과 이 workspace 밖을 가리키는 path 의존이 없는지 본다. 앱 레포는 저장소 이름이 `tasty`나 `tasty-android`인지로 판정한다. 호스트와 소유자는 가리지 않고 로컬 저장소(`git+file`)도 같다. 위반을 알릴 때는 주소의 사용자 정보와 쿼리를 빼고 호스트와 저장소 경로만 보인다. 판정 전에 고정 사례로 자체 시험을 돈다. 규칙은 [크레이트 구성](../spec/crates.md#의존-방향)에 있다.
- `deny`는 `deny.toml`로 라이선스, 금지 의존, 출처를 본다. 보안 공지(advisories)는 보지 않는다. 커밋과 무관하게 새 공지로 실패할 수 있기 때문이다. cargo-deny는 잡에 적은 고정 판을 받아 SHA-256을 대조한다.

## 바인딩 생성 검사

`scripts/check.sh ffi-bindgen`은 판정 자체 시험 뒤 `scripts/check-ffi-bindgen.sh`를 돌린다. 앱이 하는 것과 같이 `tasty-account-ffi`를 rlib으로 링크한 시험용 cdylib(`crates/tasty-account-ffi/link-test`)을 만들고, 그 라이브러리 하나에서 고정 판 생성기로 Kotlin을 만든다. 생성물은 커밋하지 않는다.

- 두 네임스페이스의 Kotlin 파일, 패키지 이름, 불러올 라이브러리 이름, 앱이 구현하는 콜백의 선언을 본다.
- 라이브러리의 동적 심벌 표에 두 크레이트의 export가 정의되어 있는지 본다.
- 생성된 Kotlin을 컴파일한다. 이름이 Kotlin의 내장 이름과 부딪치면 여기서 실패한다. 생성 코드가 `java.lang.ref.Cleaner`를 쓰므로 Java 9 이상이 필요하다.
- 컴파일한 Kotlin을 JVM에서 실행한다. `link-test/kotlin/LongWaits.kt`가 로컬 HTTP 서버를 상대로 칸을 저장하고, Hub가 준 대기 시간이 2^63초를 넘어도 오류와 다음 단계가 Kotlin에 닿는지 본다. 계정의 표시 이름이 `toString()`에 나오지 않는지도 본다.
- 같은 검사를 feature `hub`를 끈 빌드로도 한다. `scripts/check-ffi-bindgen.sh`의 `HUB_TYPES`에 적은 Hub 타입의 export나 `TokenStore` 선언이 남아 있으면 실패한다. 두 빌드의 export 목록도 견주어, 켠 빌드에만 있는 export가 모두 `HUB_TYPES`의 타입 것이고 끈 빌드에만 있는 export는 없는지 본다. 그래서 Hub 타입을 더하면 `HUB_TYPES`에도 더해야 한다. 시험 프로그램은 Hub를 쓰므로 생성된 Kotlin의 컴파일까지만 본다.
- 컴파일러는 Kotlin 2.4.21, JNA는 5.19.1이다. `scripts/install-kotlinc.sh`가 받아 고정한 해시와 대조한다. 컴파일러는 GitHub 릴리스의 SHA-256을, JNA jar는 Maven Central의 SHA-1과 같은 jar를 받아 잰 SHA-256을 쓴다. 판은 [tasty-network](https://github.com/tasty-terminal/tasty-network)와 같고 함께 올린다.
- 로컬에서는 `bash scripts/install-kotlinc.sh`를 한 번 돌린 뒤 부른다. 다른 자리에 설치했으면 `FFI_KOTLIN_HOME`으로 그 폴더를 준다.

## 모바일 cross check

`mobile-android` 잡이 target마다 `scripts/check.sh mobile-check <target>`을 부른다. 단계는 `cargo check --locked --target <target> -p tasty-account-ffi --lib`를 돌린다. Tasty Android가 싣는 크레이트가 `tasty-account-ffi`이므로 그 의존까지 함께 검사된다. 의존의 빌드 스크립트도 돌므로 `aws-lc-sys`의 C 코드는 NDK로 실제로 컴파일된다.

- 그 전에 feature `hub`를 끈 빌드를 본다. `cargo tree -e normal`로 끈 의존 그래프에 `tasty-account-hub`, `reqwest`, `rustls`, `aws-lc-rs`, `aws-lc-sys`, `ring`이 없는지 보고, `--no-default-features`로 같은 `cargo check`를 돌린다. `ring`을 뺀 나머지가 켠 그래프에는 있는지도 함께 보아, 이름이 바뀌어 검사가 헛도는 일을 막는다. 끈 빌드에는 C 코드가 없어 NDK가 없어도 돈다.
- target은 `aarch64-linux-android`와 `x86_64-linux-android`이고 API 수준은 29다.
- target의 std(`rustup target add`)나 NDK(`ANDROID_NDK_ROOT` 또는 `ANDROID_NDK_HOME`)가 없으면 그 target을 건너뛰고 `mobile-check: target 없음 — 건너뛴 target: …` 한 줄을 남긴다. 로컬에서는 종료 코드 0이다. 잡은 `MOBILE_CHECK_REQUIRE=1`을 주므로 건너뛰기가 실패다.
- NDK의 `toolchains/llvm/prebuilt/<호스트>/bin/` 아래 `<target>29-clang`을 `CC_<target>`·`CARGO_TARGET_<TARGET>_LINKER`로, `llvm-ar`을 `AR_<target>`으로 준다. 쓴 NDK 경로와 `Pkg.Revision`, 세 변수의 값을 로그에 남긴다.

### NDK 판

`scripts/install-ndk.sh`가 NDK r30(`Pkg.Revision` 30.0.16248370, Linux x86_64 아카이브)을 받아 잡의 임시 폴더에 푼다. 러너 이미지에 들어 있는 NDK는 이미지가 바뀔 때 함께 바뀌므로 쓰지 않는다.

- 판과 스크립트는 [tasty-network](https://github.com/tasty-terminal/tasty-network)와 같다. 두 레포의 크레이트가 같은 앱에 실리므로 판을 함께 올린다.
- 대조: Google SDK 저장소 목록(`https://dl.google.com/android/repository/repository2-3.xml`)에 실린 아카이브의 SHA-1과, 같은 아카이브를 받아 잰 SHA-256을 스크립트에 고정한다. 하나라도 다르면 설치가 실패한다.
- 자체 시험: `bash scripts/install-ndk.sh --self-test`가 가짜 아카이브로 설치 판정을 보고, 잡이 설치 전에 돌린다.

## 툴체인

잡마다 `scripts/install-toolchain.sh`가 `rust-toolchain.toml`의 채널을 rustfmt·clippy와 함께 설치한다. `RUSTUP_AUTO_INSTALL=0`이라 그 밖의 툴체인을 몰래 받지 않는다.
