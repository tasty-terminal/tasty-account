#!/usr/bin/env bash
# 이 레포의 검사 진입점. git 훅과 CI가 모두 이 스크립트의 단계를 부른다.
#
#   scripts/check.sh [all]          fmt + shell + no-app-deps + lint + test
#   scripts/check.sh fmt            cargo fmt --all --check
#   scripts/check.sh lint           cargo clippy (workspace, 모든 target, -D warnings). 이어서 feature hub를 끈
#                                   tasty-account-ffi도 본다
#   scripts/check.sh test [ARGS]    cargo test --workspace. ARGS는 cargo test에 그대로 넘긴다. 이어서 feature hub를 끈
#                                   tasty-account-ffi도 같은 ARGS로 시험한다. ARGS에 시험을 고르는 등 --no-fail-fast,
#                                   --no-run, --release, -q(--quiet), -v(--verbose) 밖의 것이 있으면 앞 명령만
#                                   돌린다
#   scripts/check.sh check          cargo check --workspace --all-targets
#   scripts/check.sh shell          판정 자체 시험 뒤 추적된 셸 자산 전체의 shellcheck와 ASCII 밖 글자 앞 $이름 검사
#                                   (scripts/check-shell-assets.sh)
#   scripts/check.sh no-app-deps    판정 자체 시험 뒤 tasty·tasty-android 레포 크레이트 의존 없음
#                                   (scripts/check-no-app-deps.sh, python3 필요)
#   scripts/check.sh deny           cargo deny의 licenses·bans·sources (deny.toml). cargo-deny가 필요하고 all에 없다
#   scripts/check.sh ffi-bindgen    판정 자체 시험 뒤 tasty-account-ffi의 Kotlin 바인딩 생성·심벌·컴파일·실행 검사.
#                                   feature hub를 끈 빌드도 본다(실행 제외)
#                                   (scripts/check-ffi-bindgen.sh). python3, nm, java 9 이상, 고정 판 kotlinc
#                                   (scripts/install-kotlinc.sh)가 필요하고 all에 없다. Linux·macOS에서만 돈다
#   scripts/check.sh mobile-check <target>…
#                                   target마다 tasty-account-ffi와 그 의존을 cargo check --lib한다. 먼저 feature hub를
#                                   끈 의존 그래프에 Hub의 HTTP·TLS 크레이트가 없는지 보고 끈 채로도 check한다.
#                                   target: aarch64-linux-android, x86_64-linux-android. target의 std나 NDK가 없으면
#                                   건너뛰고 한 줄로 알린다(MOBILE_CHECK_REQUIRE=1이면 실패). ANDROID_NDK_ROOT(또는
#                                   ANDROID_NDK_HOME)의 NDK를 쓴다. feature hub를 끈 검사는 NDK 없이도 돈다.
#                                   all에 없다
#   scripts/check.sh help           이 목록
#
# 의존을 해석하는 cargo 명령(clippy·test·check·metadata·deny)은 --locked라 Cargo.lock을 바꾸지 않는다.
# cargo fmt는 의존을 해석하지 않아 --locked가 없다.
# Linux·macOS의 bash와 Windows의 Git Bash에서 돈다.
# fmt·lint·test·check·all은 이 clone에서 .githooks가 돌지 않으면 stderr에 경고한다.
set -euo pipefail
# cd가 CDPATH로 폴더를 찾으면 다른 폴더로 갈 수 있고 그 경로를 stdout에 찍는다($(cd … && pwd)의 값은
# 두 줄이 된다). 이 스크립트의 cd는 모두 주어진 경로 그대로 간다.
unset CDPATH

cd "$(dirname "$0")/.."

run() {
    echo "+ $*" >&2
    "$@"
}

cmd_fmt() { run cargo fmt --all --check; }
# --workspace는 tasty-account-ffi를 기본 feature(hub)로만 빌드하므로 끈 빌드를 따로 본다.
cmd_lint() {
    run cargo clippy --workspace --all-targets --locked -- -D warnings
    run cargo clippy -p tasty-account-ffi --no-default-features --all-targets --locked -- -D warnings
}
# 인자가 시험을 고르면(--test 이름, 이름 거르기, -p 등) 그 시험이 tasty-account-ffi에 없을 수 있으므로
# workspace 명령만 돌린다. 시험 범위를 바꾸지 않는다고 아는 인자만 있을 때 끈 빌드도 돌린다.
cmd_test() {
    local a
    run cargo test --workspace --locked "$@"
    for a in "$@"; do
        case "$a" in
            --no-fail-fast | --no-run | --release | -q | --quiet | -v | --verbose) ;;
            *)
                echo "test: 인자 ${a}가 있어 feature hub를 끈 tasty-account-ffi의 시험은 돌리지 않는다" >&2
                return 0
                ;;
        esac
    done
    run cargo test -p tasty-account-ffi --no-default-features --locked "$@"
}
cmd_check() { run cargo check --workspace --all-targets --locked; }
cmd_shell() {
    run bash scripts/check-shell-assets.sh --self-test
    run bash scripts/check-shell-assets.sh
}
cmd_no_app_deps() {
    run bash scripts/check-no-app-deps.sh --self-test
    run bash scripts/check-no-app-deps.sh
}
# advisories는 커밋과 무관하게 새 공지로 실패하므로 여기서 보지 않는다(docs/dev-guide/ci.md).
cmd_deny() { run cargo deny --locked --workspace check licenses bans sources; }

# 바인딩 생성 검사(docs/dev-guide/ci.md "바인딩 생성 검사").
cmd_ffi_bindgen() {
    run bash scripts/check-ffi-bindgen.sh --self-test
    run bash scripts/check-ffi-bindgen.sh
}

# 모바일 cross check(docs/dev-guide/ci.md "모바일 cross check").
MOBILE_TARGETS=(aarch64-linux-android x86_64-linux-android)
MOBILE_ANDROID_API=29
MOBILE_CRATE=tasty-account-ffi
# target의 std가 지금 툴체인에 있으면 0.
mobile_target_installed() {
    local sysroot
    sysroot=$(rustc --print sysroot) || return 1
    [[ -d "$sysroot/lib/rustlib/$1/lib" ]]
}
# Android target의 C 컴파일러·아카이버·링커를 NDK로 맞춘다.
mobile_android_env() {
    local t=$1 ndk=$2 host bin ext="" var
    case "$(uname -s)" in
        Linux) host=linux-x86_64 ;;
        Darwin) host=darwin-x86_64 ;;
        MINGW* | MSYS* | CYGWIN*) host=windows-x86_64 ext=.cmd ;;
        *) echo "mobile-check: NDK 호스트를 모르는 OS다: $(uname -s)" >&2; return 1 ;;
    esac
    bin="$ndk/toolchains/llvm/prebuilt/$host/bin"
    if [[ ! -e "$bin/$t$MOBILE_ANDROID_API-clang$ext" || ! -e "$bin/llvm-ar" && ! -e "$bin/llvm-ar.exe" ]]; then
        echo "mobile-check: NDK($ndk)에 $t$MOBILE_ANDROID_API-clang${ext}·llvm-ar가 없다" >&2
        return 1
    fi
    var=${t//-/_}
    local cc="$bin/$t$MOBILE_ANDROID_API-clang$ext" up
    up=$(tr '[:lower:]' '[:upper:]' <<<"$var")
    export "CC_$var=$cc" "AR_$var=$bin/llvm-ar" "CARGO_TARGET_${up}_LINKER=$cc"
    echo "mobile-check: NDK $ndk (Pkg.Revision $(sed -n 's/^Pkg\.Revision *= *//p' "$ndk/source.properties" 2>/dev/null | tr -d '\r'))," \
        "CC_$var=$cc AR_$var=$bin/llvm-ar CARGO_TARGET_${up}_LINKER=$cc" >&2
}
# feature hub를 끈 의존 그래프에 없어야 하고 켠 그래프에는 모두 있어야 하는 크레이트. 켠 쪽을 함께 보는
# 것은 이름이 바뀌어 아무것도 찾지 못하는 검사가 통과하지 않게 하기 위해서다.
HUB_ONLY_CRATES=(tasty-account-hub reqwest rustls aws-lc-rs aws-lc-sys)
# 켠 그래프에도 없지만 끈 그래프에 들어오면 안 되는 크레이트.
HUB_OFF_FORBIDDEN=(ring)
# target $1의 두 그래프를 견준다. 통과 0, 실패 1.
mobile_hub_graph() {
    local t=$1 on off c n_on n_off failed=0
    on=$(run cargo tree --locked -e normal --prefix none --target "$t" -p "$MOBILE_CRATE") || return 1
    off=$(run cargo tree --locked -e normal --prefix none --target "$t" -p "$MOBILE_CRATE" --no-default-features) || return 1
    for c in "${HUB_ONLY_CRATES[@]}" "${HUB_OFF_FORBIDDEN[@]}"; do
        n_on=$(grep -c "^$c v" <<<"$on" || true)
        n_off=$(grep -c "^$c v" <<<"$off" || true)
        echo "mobile-check: $t $c: hub 켬 ${n_on}줄, 끔 ${n_off}줄" >&2
        if [[ $n_off -ne 0 ]]; then
            echo "mobile-check: feature hub를 끈 의존 그래프에 ${c}가 있다" >&2
            failed=1
        fi
        if [[ $n_on -eq 0 && " ${HUB_ONLY_CRATES[*]} " == *" $c "* ]]; then
            echo "mobile-check: feature hub를 켠 의존 그래프에 ${c}가 없다(HUB_ONLY_CRATES를 고친다)" >&2
            failed=1
        fi
    done
    return "$failed"
}
# target 하나. 돌렸으면 그 결과를 돌려주고, 건너뛰면 부른 쪽의 skipped에 이유를 넣고 0을 돌려준다.
mobile_check_one() {
    local t=$1 ndk
    mobile_hub_graph "$t" || return 1
    if ! mobile_target_installed "$t"; then
        skipped+=("$t(rustup target add $t)")
        return 0
    fi
    # 끈 그래프에는 C를 빌드하는 의존이 없어 NDK 없이 돈다.
    run cargo check --locked --target "$t" -p "$MOBILE_CRATE" --no-default-features --lib || return 1
    ndk=${ANDROID_NDK_ROOT:-${ANDROID_NDK_HOME:-}}
    if [[ -z "$ndk" || ! -d "$ndk" ]]; then
        skipped+=("$t(NDK 없음: ANDROID_NDK_ROOT)")
        return 0
    fi
    (mobile_android_env "$t" "$ndk" && run cargo check --locked --target "$t" -p "$MOBILE_CRATE" --lib)
}
cmd_mobile_check() {
    local t k skipped=() failed=0 known
    if [[ $# -eq 0 ]]; then
        echo "사용: scripts/check.sh mobile-check <target>… (target: ${MOBILE_TARGETS[*]})" >&2
        return 2
    fi
    for t in "$@"; do
        known=0
        for k in "${MOBILE_TARGETS[@]}"; do [[ "$k" == "$t" ]] && known=1; done
        if [[ $known -eq 0 ]]; then
            echo "mobile-check: 모바일 target이 아니다: $t (target: ${MOBILE_TARGETS[*]})" >&2
            return 2
        fi
    done
    for t in "$@"; do
        mobile_check_one "$t" || failed=1
    done
    if [[ ${#skipped[@]} -gt 0 ]]; then
        echo "mobile-check: target 없음 — 건너뛴 target: ${skipped[*]}" >&2
        if [[ "${MOBILE_CHECK_REQUIRE:-}" == 1 ]]; then
            echo "mobile-check: MOBILE_CHECK_REQUIRE=1이라 건너뛰기를 실패로 본다" >&2
            failed=1
        fi
    fi
    return "$failed"
}

# 이 트리의 .githooks가 여기서 돌지 않으면 stderr에 경고한다. 실패하지 않고 종료 코드도 바꾸지 않는다.
# CI checkout에는 훅이 없고 소스 묶음에는 git이 없으므로 둘 다 조용히 지나간다.
warn_hooks() {
    local top hp got want
    [[ "${GITHUB_ACTIONS:-}" == "true" ]] && return 0
    git rev-parse --is-inside-work-tree >/dev/null 2>&1 || return 0
    top=$(git rev-parse --show-toplevel 2>/dev/null) || return 0
    hp=$(git config --path --get core.hooksPath 2>/dev/null) || hp=""
    if [[ -z "$hp" ]]; then
        echo "경고: 이 clone에 core.hooksPath가 없어 .githooks의 커밋·merge·push 검사가 돌지 않는다." \
            "bash scripts/dev-setup.sh를 한 번 실행한다(clone의 모든 worktree가 이 설정을 함께 쓴다)." >&2
        return 0
    fi
    # Windows 드라이브 경로(C:/... 또는 C:\...)도 절대 경로다.
    if ! [[ "$hp" == /* || "$hp" =~ ^[A-Za-z]:[/\\] ]]; then
        hp="$top/$hp"
    fi
    if ! got=$(cd "$hp" 2>/dev/null && pwd -P); then
        echo "경고: core.hooksPath가 없는 폴더($hp)를 가리켜 git 훅이 돌지 않는다. bash scripts/dev-setup.sh를 실행한다." >&2
        return 0
    fi
    want=$(cd "$top/.githooks" 2>/dev/null && pwd -P) || want=""
    if [[ "$got" != "$want" ]]; then
        echo "경고: git 훅을 이 트리의 .githooks가 아니라 ${got}에서 읽는다. bash scripts/dev-setup.sh를 실행한다." >&2
    fi
    return 0
}

sub="${1:-all}"
[[ $# -gt 0 ]] && shift

case "$sub" in
    # || 목록 안에서는 함수 안의 errexit가 꺼지므로 경고 출력 실패가 실행을 멈추지 않는다.
    all | fmt | lint | test | check) (warn_hooks) || true ;;
esac

case "$sub" in
    all)
        cmd_fmt
        cmd_shell
        cmd_no_app_deps
        cmd_lint
        cmd_test
        ;;
    fmt) cmd_fmt ;;
    lint) cmd_lint ;;
    test) cmd_test "$@" ;;
    check) cmd_check ;;
    shell) cmd_shell ;;
    no-app-deps) cmd_no_app_deps ;;
    deny) cmd_deny ;;
    ffi-bindgen) cmd_ffi_bindgen ;;
    mobile-check) cmd_mobile_check "$@" ;;
    -h | --help | help)
        # 맨 위 주석 묶음(첫 줄의 shebang 다음부터 주석이 아닌 첫 줄 앞까지)을 찍는다.
        sed -n '2,/^[^#]/{/^#/s/^# \{0,1\}//p;}' "$0"
        ;;
    *)
        echo "모르는 단계: $sub (scripts/check.sh help)" >&2
        exit 2
        ;;
esac
