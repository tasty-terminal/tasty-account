#!/usr/bin/env bash
# 바인딩 생성 검사와 rlib 링크 시험(docs/dev-guide/ci.md "바인딩 생성 검사").
# 시험용 cdylib(crates/tasty-account-ffi/link-test)은 자기 UniFFI export 하나와 tasty-account-ffi를 rlib으로
# 함께 싣는다. 그 라이브러리 하나를 입력으로 고정판 생성기를 라이브러리 모드로 돌려 Kotlin을 임시 폴더에
# 만들고 아래를 본다. 생성물은 버리고 커밋하지 않는다.
#   - 두 네임스페이스(tasty_account, tasty_link_test)의 Kotlin 파일이 모두 생긴다
#   - tasty_account의 Kotlin 패키지는 crates/tasty-account-ffi/uniffi.toml의 값(uniffi/tasty_account 폴더)이다
#   - 두 Kotlin 파일이 모두 입력 라이브러리 이름(tasty_account_ffi_link_test)을 싣는다(cdylib_name 없음)
#   - tasty_account의 Kotlin 파일이 앱이 구현하는 TokenStore와 AppChecks를 선언한다(콜백마다 선언 줄 하나)
#   - 라이브러리의 동적 심벌 표에 두 크레이트의 export가 정의되어 있다. nm으로 정의된 동적 심벌만 읽고
#     (Linux nm -D --defined-only, macOS nm -gU), 이름이 접두(uniffi_tasty_account_ffi_fn_,
#     uniffi_tasty_account_ffi_link_test_fn_)와 소문자·숫자·밑줄로만 된 함수 심벌(T)을 센다. 이름 일부만 맞는
#     줄과 미정의 참조(U)는 세지 않는다. 모듈마다 정해 둔 심벌이 꼭 있어야 한다. nm이 없거나 이 OS의 심벌 표를
#     읽을 줄 모르면 실패한다(건너뛰지 않는다)
#   - 생성 코드가 실제로 컴파일된다. 두 Kotlin 파일을 고정 판 kotlinc로 JNA jar 하나만 classpath에 두고
#     컴파일한다. 컴파일러와 jar는 scripts/install-kotlinc.sh가 놓은 폴더(FFI_KOTLIN_HOME,
#     없으면 그 스크립트의 --dest)에서 찾고, 없거나 java가 없으면 건너뛰지 않고 실패한다. 생성 코드가
#     java.lang.ref.Cleaner를 쓰므로 java는 9 이상이어야 한다
#   - 생성 코드가 돈다. crates/tasty-account-ffi/link-test/kotlin/LongWaits.kt를 함께 컴파일해 입력 라이브러리와
#     로컬 HTTP 서버로 실행한다. Hub가 준 대기 시간이 2^63초를 넘어도 오류와 다음 단계가 Kotlin에 닿아야 한다.
#     계정의 표시 이름은 toString()에 나오지 않아야 한다
# 먼저 feature hub를 끈 빌드로 같은 검사를 한다. 이때는 문서·봉투의 export와 AppChecks만 있어야 하고 Hub의
# export와 TokenStore가 있으면 실패한다. Hub의 export는 HUB_TYPES의 타입 이름으로 가린다. 두 빌드의 export를 견주어
# 켠 빌드에만 있는 export가 모두 이 목록에 드는지도 보므로, Hub 타입을 더하고 목록에 빠뜨리면 실패한다. 시험 프로그램은 Hub를 쓰므로 생성 Kotlin의 컴파일까지만 본다.
#
# 사용: bash scripts/check-ffi-bindgen.sh               빌드·생성·판정·Kotlin 컴파일·실행
#       bash scripts/check-ffi-bindgen.sh --self-test   판정 함수를 가짜 생성 폴더로 시험한다
# 종료 코드: 통과 0, 실패 1(nm·kotlinc·java 없음 포함), 판정 불가(python3 없음) 2.

set -euo pipefail
# cd가 CDPATH로 폴더를 찾으면 다른 폴더로 갈 수 있고 그 경로를 stdout에 찍는다. 이 스크립트의 cd는 주어진
# 경로 그대로 간다.
unset CDPATH

cd "$(dirname "$0")/.."

TAG="[ffi-bindgen]"
LIB_NAME=tasty_account_ffi_link_test
ACCOUNT_KT=uniffi/tasty_account/tasty_account.kt
APP_KT=uniffi/tasty_link_test/tasty_link_test.kt
KOTLIN_TEST=crates/tasty-account-ffi/link-test/kotlin/LongWaits.kt

ACCOUNT_PREFIX=uniffi_tasty_account_ffi_fn_
APP_PREFIX=uniffi_tasty_account_ffi_link_test_fn_
APP_REQUIRED=${APP_PREFIX}func_link_test_text_len

# feature hub를 켤 때만 있는 타입의 심벌 이름(소문자).
HUB_TYPES=(
    hubclient hublogin logingrant tokenset
    hubsession hubkeystate keystaterequest slotsave
    tokenstore tokenstoreerror hubsetupfailure tokenfailure sessionfailure
    accountprofile
)
# export 이름을 한 줄씩 읽어 타입 $1(여럿이면 |로 나눈다)의 것만 찍는다. 하나도 없어도 0.
exports_of_types() {
    grep -E "^${ACCOUNT_PREFIX}(clone|free|init_callback_vtable|constructor|method)_($1)(_|\$)" || true
}
hub_types_pattern() { (IFS='|'; echo "${HUB_TYPES[*]}"); }

# 판정 기준을 feature hub를 켠 빌드(on)나 끈 빌드(off)로 정한다.
#   CALLBACKS          앱이 구현하는 콜백 가운데 tasty_account Kotlin 파일에 선언 줄이 꼭 있어야 하는 것
#   ACCOUNT_REQUIRED   꼭 있어야 하는 tasty_account_ffi의 export: 문서·봉투 입구 하나씩, 켠 빌드는 Hub 입구와
#                      세션 생성자도
#   HUB                끈 빌드(off)에는 Hub의 export와 TokenStore 선언이 없어야 한다
set_hub() {
    HUB=$1
    CALLBACKS=(AppChecks)
    ACCOUNT_REQUIRED=(
        "${ACCOUNT_PREFIX}constructor_settingsdocument_parse"
        "${ACCOUNT_PREFIX}func_seal_slot"
    )
    if [[ "$HUB" == on ]]; then
        CALLBACKS+=(TokenStore)
        ACCOUNT_REQUIRED+=(
            "${ACCOUNT_PREFIX}constructor_hubclient_new"
            "${ACCOUNT_PREFIX}constructor_hubsession_restore"
        )
    fi
}
set_hub on

run() {
    echo "+ $*" >&2
    "$@"
}

# 임시 경로 정리. 만든 경로는 곧바로 CLEANUP_PATHS에 넣고 EXIT trap이 지운다(정상·실패·중단 모두).
# INT·TERM·HUP·PIPE trap은 bash가 전경 자식(생성기·kotlinc)이 끝난 뒤에 처리하므로, 자식이 생성 폴더에 다
# 쓴 뒤 128+n으로 끝난다. 경로를 만들어 목록에 넣는 동안(등록 구간) 온 신호는 기록만 하고 구간을 닫을 때
# 끝낸다. 진입할 때 이미 무시 중인 신호는 bash가 다시 잡지 못한다.
# PIPE는 출력을 받는 쪽이 먼저 사라진 뒤(연결 끊김 등) bash가 자식이 신호로 끝났다는 줄을 쓰다가 받는다.
# 잡지 않으면 bash가 EXIT trap을 돌지 않고 끝난다.
CLEANUP_PATHS=()
REG_OPEN=0
REG_SIG=0
cleanup() {
    local p
    for p in ${CLEANUP_PATHS[@]+"${CLEANUP_PATHS[@]}"}; do
        rm -rf -- "${p:?}" || :
    done
}
on_signal() {
    if [[ $REG_OPEN -eq 1 ]]; then
        REG_SIG=$1
        return 0
    fi
    exit $((128 + $1))
}
reg_close() {
    REG_OPEN=0
    if [[ $REG_SIG -ne 0 ]]; then exit $((128 + REG_SIG)); fi
}
# mktemp 인자로 경로 하나를 만들어 정리 목록에 넣고 MADE에 둔다. 만들지 못하면 1. 명령 치환의 서브셸은 세
# 신호를 무시로 바꾼 뒤 mktemp를 부르므로, 신호가 프로세스 그룹 전체에 와도 mktemp는 만든 경로를 끝까지 낸다.
make_temp() {
    local rc=0
    REG_OPEN=1
    MADE=$(trap '' INT TERM HUP; mktemp "$@") || rc=$?
    if [[ $rc -eq 0 && -n "$MADE" ]]; then CLEANUP_PATHS+=("$MADE"); else rc=1; fi
    reg_close
    return "$rc"
}

# 생성 폴더 $1 판정. 통과 0, 실패 1. 실패마다 한 줄을 stderr에 찍는다.
verdict() {
    local out=$1 failed=0 f
    for f in "$ACCOUNT_KT" "$APP_KT"; do
        if [[ ! -s "$out/$f" ]]; then
            echo "${TAG} 실패: 생성물 없음: ${f}" >&2
            failed=1
        fi
    done
    for f in "$ACCOUNT_KT" "$APP_KT"; do
        [[ -s "$out/$f" ]] || continue
        if ! grep -q "\"${LIB_NAME}\"" "$out/$f"; then
            echo "${TAG} 실패: ${f}가 입력 라이브러리 이름 ${LIB_NAME}을 싣지 않는다" >&2
            failed=1
        fi
    done
    if [[ -s "$out/$ACCOUNT_KT" ]] && ! grep -q '^package uniffi\.tasty_account$' "$out/$ACCOUNT_KT"; then
        echo "${TAG} 실패: ${ACCOUNT_KT}의 package 줄이 uniffi.tasty_account이 아니다" >&2
        failed=1
    fi
    local callback
    for callback in "${CALLBACKS[@]}"; do
        if [[ -s "$out/$ACCOUNT_KT" ]] && ! grep -q "^public interface ${callback} {\$" "$out/$ACCOUNT_KT"; then
            echo "${TAG} 실패: ${ACCOUNT_KT}에 ${callback} 콜백 선언(public interface ${callback} {)이 없다" >&2
            failed=1
        fi
    done
    if [[ "$HUB" == off && -s "$out/$ACCOUNT_KT" ]] && grep -q '^public interface TokenStore {$' "$out/$ACCOUNT_KT"; then
        echo "${TAG} 실패: hub를 끈 ${ACCOUNT_KT}에 TokenStore 선언이 있다" >&2
        failed=1
    fi
    return "$failed"
}

# 정의된 동적 심벌 목록(nm 출력) 파일 $1에서 접두 $2의 함수 export 이름을 한 줄씩 찍는다. $3은 심벌 이름
# 앞에 붙는 글자(Mach-O는 _, ELF는 빈 값)다. 줄은 "주소 형 이름" 세 칸이어야 하고 형은 T(정의된 전역 함수)다.
exports_of() {
    local file=$1 prefix=$2 lead=$3
    awk -v want="^${lead}${prefix}[a-z0-9_]+\$" -v lead="$lead" '
        NF == 3 && $2 == "T" && $3 ~ want { print substr($3, length(lead) + 1) }
    ' "$file"
}

# 켠 빌드의 export 목록 $1과 끈 빌드의 목록 $2를 견준다. 통과 0, 실패 1.
#   - 켠 빌드에만 있는 export는 모두 HUB_TYPES의 것이다
#   - HUB_TYPES의 타입마다 켠 빌드에 export가 있다(이름이 바뀌어 헛도는 항목이 없다)
#   - 끈 빌드에만 있는 export는 없다
hub_diff_verdict() {
    local on off only_on only_off unknown t failed=0
    on=$(LC_ALL=C sort -u <<<"$1")
    off=$(LC_ALL=C sort -u <<<"$2")
    only_on=$(LC_ALL=C comm -23 <(echo "$on") <(echo "$off"))
    only_off=$(LC_ALL=C comm -13 <(echo "$on") <(echo "$off"))
    unknown=$(LC_ALL=C comm -23 <(echo "$only_on") <(exports_of_types "$(hub_types_pattern)" <<<"$only_on"))
    echo "${TAG} hub를 켠 빌드에만 있는 export: $(grep -c . <<<"$only_on" || true)개" >&2
    if [[ -n "$unknown" ]]; then
        echo "${TAG} 실패: 켠 빌드에만 있는데 HUB_TYPES에 없는 export:" "$unknown" >&2
        failed=1
    fi
    if [[ -n "$only_off" ]]; then
        echo "${TAG} 실패: 끈 빌드에만 있는 export:" "$only_off" >&2
        failed=1
    fi
    for t in "${HUB_TYPES[@]}"; do
        if [[ -z "$(exports_of_types "$t" <<<"$on")" ]]; then
            echo "${TAG} 실패: HUB_TYPES의 ${t}가 켠 빌드의 export에 없다" >&2
            failed=1
        fi
    done
    return "$failed"
}

# nm 출력 파일 $1의 판정. 통과 0, 실패 1. 실패 줄과 센 수를 stderr에 찍는다. tasty_account_ffi의 export 목록을
# EXPORTS에 남긴다.
EXPORTS=""
symbols_verdict() {
    local file=$1 lead=$2 account app failed=0 want hub_exports
    account=$(exports_of "$file" "$ACCOUNT_PREFIX" "$lead")
    EXPORTS=$account
    app=$(exports_of "$file" "$APP_PREFIX" "$lead")
    echo "${TAG} 정의된 export: tasty_account_ffi $(grep -c . <<<"$account" || true)개," \
        "tasty_account_ffi_link_test $(grep -c . <<<"$app" || true)개" >&2
    for want in "${ACCOUNT_REQUIRED[@]}"; do
        if ! grep -qx "$want" <<<"$account"; then
            echo "${TAG} 실패: 정의된 export에 ${want}가 없다" >&2
            failed=1
        fi
    done
    if ! grep -qx "$APP_REQUIRED" <<<"$app"; then
        echo "${TAG} 실패: 정의된 export에 ${APP_REQUIRED}가 없다" >&2
        failed=1
    fi
    if [[ "$HUB" == off ]]; then
        hub_exports=$(exports_of_types "$(hub_types_pattern)" <<<"$account")
        if [[ -n "$hub_exports" ]]; then
            echo "${TAG} 실패: hub를 끈 라이브러리에 Hub export가 있다:" "$hub_exports" >&2
            failed=1
        fi
    fi
    return "$failed"
}

# 라이브러리 $1의 정의된 동적 심벌 판정. 통과 0, 실패 1.
symbols() {
    local lib=$1 list lead rc=0
    if ! command -v nm >/dev/null 2>&1; then
        echo "${TAG} 실패: nm이 PATH에 없다(binutils가 필요하다)" >&2
        return 1
    fi
    # 이 함수는 if ! 안에서 불려 errexit가 꺼지므로 만들기·지우기 실패를 직접 받는다. 지우지 못한 파일은 정리
    # 목록에 남아 EXIT trap이 다시 지운다.
    if ! make_temp "${TMPDIR:-/tmp}/ffi-bindgen-nm.XXXXXX"; then
        echo "${TAG} 실패: 심벌 표를 읽을 임시 파일을 만들지 못했다" >&2
        return 1
    fi
    list=$MADE
    case "$(uname -s)" in
        Darwin) lead=_; nm -gU "$lib" >"$list" 2>/dev/null || rc=1 ;;
        Linux) lead=""; nm -D --defined-only "$lib" >"$list" 2>/dev/null || rc=1 ;;
        *)
            echo "${TAG} 실패: 이 OS($(uname -s))의 동적 심벌 표는 읽지 않는다" >&2
            rm -f "${list:?}" || echo "${TAG} 실패: 임시 파일 ${list}을 지우지 못했다" >&2
            return 1
            ;;
    esac
    if [[ $rc -ne 0 ]]; then
        echo "${TAG} 실패: nm이 ${lib}를 읽지 못했다" >&2
    elif ! symbols_verdict "$list" "$lead"; then
        rc=1
    fi
    if ! rm -f "${list:?}"; then
        echo "${TAG} 실패: 임시 파일 ${list}을 지우지 못했다" >&2
        rc=1
    fi
    return "$rc"
}

self_test() {
    local tmp failed=0 name want got
    if ! make_temp -d "${TMPDIR:-/tmp}/ffi-bindgen-test.XXXXXX"; then
        echo "${TAG} 자체 시험 실패: 임시 폴더를 만들지 못했다" >&2
        return 1
    fi
    tmp=$MADE
    # 이름|기대(0 통과, 1 실패)|만들 파일(;로 나눈다, 파일:내용)|feature hub(빈 값은 on)
    local good_account="package uniffi.tasty_account
public interface TokenStore {
public interface AppChecks {
return \"${LIB_NAME}\""
    local cases=(
        "모두 있다|0|account;app"
        "TokenStore 선언이 없다|1|accountnostore;app"
        "AppChecks 선언이 없다|1|accountnochecks;app"
        "TokenStore가 다른 선언 안의 이름뿐|1|accountnested;app"
        "앱 Kotlin이 없다|1|account"
        "hub 끔: TokenStore 선언이 없다|0|accountnostore;app|off"
        "hub 끔: TokenStore 선언이 있다|1|account;app|off"
        "hub 끔: AppChecks 선언이 없다|1|accountnone;app|off"
        "tasty_account Kotlin이 없다|1|app"
        "다른 라이브러리 이름|1|accountother;app"
        "다른 패키지|1|accountpkg;app"
    )
    local c files part dir hub
    for c in "${cases[@]}"; do
        IFS='|' read -r name want files hub <<<"$c"
        set_hub "${hub:-on}"
        dir="$tmp/case"
        rm -rf "${dir:?}"
        mkdir -p "$dir/uniffi/tasty_account" "$dir/uniffi/tasty_link_test"
        IFS=';' read -r -a parts <<<"$files"
        for part in "${parts[@]}"; do
            case "$part" in
                account) printf '%s\n' "$good_account" >"$dir/$ACCOUNT_KT" ;;
                accountnostore)
                    printf 'package uniffi.tasty_account\npublic interface AppChecks {\nreturn "%s"\n' \
                        "$LIB_NAME" >"$dir/$ACCOUNT_KT"
                    ;;
                accountnochecks)
                    printf 'package uniffi.tasty_account\npublic interface TokenStore {\nreturn "%s"\n' \
                        "$LIB_NAME" >"$dir/$ACCOUNT_KT"
                    ;;
                accountnone)
                    printf 'package uniffi.tasty_account\nreturn "%s"\n' "$LIB_NAME" >"$dir/$ACCOUNT_KT"
                    ;;
                accountnested)
                    printf 'package uniffi.tasty_account\nclass TokenStoreImpl : TokenStore {\n%s\nreturn "%s"\n' \
                        'public interface AppChecks {' "$LIB_NAME" >"$dir/$ACCOUNT_KT"
                    ;;
                accountother)
                    printf 'package uniffi.tasty_account\npublic interface TokenStore {\n%s\nreturn "uniffi_tasty_account"\n' \
                        'public interface AppChecks {' >"$dir/$ACCOUNT_KT"
                    ;;
                accountpkg)
                    printf 'package com.example\npublic interface TokenStore {\n%s\nreturn "%s"\n' \
                        'public interface AppChecks {' "$LIB_NAME" >"$dir/$ACCOUNT_KT"
                    ;;
                app) printf 'package uniffi.tasty_link_test\nreturn "%s"\n' "$LIB_NAME" >"$dir/$APP_KT" ;;
            esac
        done
        got=0
        verdict "$dir" 2>/dev/null || got=1
        if [[ "$got" == "$want" ]]; then
            echo "${TAG} 자체 시험 통과: ${name}" >&2
        else
            echo "${TAG} 자체 시험 실패: ${name} (기대 ${want}, 결과 ${got})" >&2
            failed=1
        fi
    done
    # 심벌 판정: 이름|기대|lead|nm 줄(;로 나눈다)|feature hub(빈 값은 on)
    set_hub on
    local account_ok="" account_mach="" account_no_session="" sym
    for sym in "${ACCOUNT_REQUIRED[@]}"; do
        account_ok+="0000000000001000 T ${sym};"
        account_mach+="0000000000001000 T _${sym};"
        [[ "$sym" == *hubsession_restore ]] || account_no_session+="0000000000001000 T ${sym};"
    done
    local app_ok="0000000000002000 T ${APP_REQUIRED}" account_off=""
    set_hub off
    for sym in "${ACCOUNT_REQUIRED[@]}"; do account_off+="0000000000001000 T ${sym};"; done
    local sym_cases=(
        "정해 둔 export가 모두 정의되어 있다|0||${account_ok}${app_ok}"
        "Mach-O 이름 앞 밑줄|0|_|${account_mach}0000000000002000 T _${APP_REQUIRED}"
        "세션 생성자가 없다|1||${account_no_session}${app_ok}"
        "시험 cdylib export가 미정의 참조뿐|1||${account_ok}                 U ${APP_REQUIRED}"
        "hub 끔: 문서·봉투 export만|0||${account_off}${app_ok}|off"
        "hub 켬: 문서·봉투 export만|1||${account_off}${app_ok}"
        "hub 끔: Hub export가 있다|1||${account_ok}${app_ok}|off"
        "이름 일부만 맞는다|1||${account_ok}0000000000002000 T x${APP_REQUIRED}"
        "뒤에 다른 글자가 붙는다|1||${account_ok}0000000000002000 T ${APP_REQUIRED}.cold"
        "지역 심벌(t)|1||${account_ok}0000000000002000 t ${APP_REQUIRED}"
        "정해 둔 심벌 없이 다른 export만|1||0000000000001000 T ${ACCOUNT_PREFIX}func_other;${app_ok}"
    )
    # 끈 빌드의 표에 Hub 타입의 심벌이 하나만 들어도 실패해야 한다. on_list는 아래 견주기 시험의 켠 빌드다.
    local off_list on_list
    off_list=$(printf '%s\n' "${ACCOUNT_REQUIRED[@]}")
    on_list=$off_list
    for sym in "${HUB_TYPES[@]}"; do
        sym_cases+=("hub 끔: ${sym}의 심벌 하나|1||${account_off}0000000000001000 T ${ACCOUNT_PREFIX}method_${sym}_x;${app_ok}|off")
        on_list+=$'\n'"${ACCOUNT_PREFIX}method_${sym}_x"
    done
    for sym in clone_hubclient free_hubclient init_callback_vtable_tokenstore; do
        sym_cases+=("hub 끔: ${sym} 하나|1||${account_off}0000000000001000 T ${ACCOUNT_PREFIX}${sym};${app_ok}|off")
    done
    # 같은 꼴이어도 Hub 타입의 것이 아니면 끈 빌드에 있어도 된다.
    for sym in free_settingsdocument init_callback_vtable_appchecks; do
        sym_cases+=("hub 끔: ${sym} 하나|0||${account_off}0000000000001000 T ${ACCOUNT_PREFIX}${sym};${app_ok}|off")
    done
    local lead lines
    for c in "${sym_cases[@]}"; do
        IFS='|' read -r name want lead lines hub <<<"$c"
        set_hub "${hub:-on}"
        tr ';' '\n' <<<"$lines" >"$tmp/nm.txt"
        got=0
        symbols_verdict "$tmp/nm.txt" "$lead" 2>/dev/null || got=1
        if [[ "$got" == "$want" ]]; then
            echo "${TAG} 자체 시험 통과: 심벌: ${name}" >&2
        else
            echo "${TAG} 자체 시험 실패: 심벌: ${name} (기대 ${want}, 결과 ${got})" >&2
            failed=1
        fi
    done
    # 두 빌드 견주기: 이름|기대|켠 빌드에 더할 심벌|끈 빌드에 더할 심벌|켠 빌드에서 뺄 타입
    local diff_cases=(
        "Hub 타입의 export만 다르다|0|||"
        "목록에 없는 export가 켠 빌드에만 있다|1|method_newhubtype_x||"
        "끈 빌드에만 있는 export|1||func_other|"
        "목록의 타입이 켠 빌드에 없다|1|||tokenset"
    )
    local add_on add_off drop a b
    for c in "${diff_cases[@]}"; do
        IFS='|' read -r name want add_on add_off drop <<<"$c"
        a=$on_list b=$off_list got=0
        if [[ -n "$add_on" ]]; then a+=$'\n'"${ACCOUNT_PREFIX}${add_on}"; fi
        if [[ -n "$add_off" ]]; then b+=$'\n'"${ACCOUNT_PREFIX}${add_off}"; fi
        if [[ -n "$drop" ]]; then a=$(grep -v "_${drop}_" <<<"$a"); fi
        hub_diff_verdict "$a" "$b" 2>/dev/null || got=1
        if [[ "$got" == "$want" ]]; then
            echo "${TAG} 자체 시험 통과: 견주기: ${name}" >&2
        else
            echo "${TAG} 자체 시험 실패: 견주기: ${name} (기대 ${want}, 결과 ${got})" >&2
            failed=1
        fi
    done
    rm -rf "${tmp:?}"
    return "$failed"
}

# 생성 폴더 $1의 두 Kotlin 파일을 시험 프로그램과 함께 컴파일하고 라이브러리 $2로 실행한다. hub를 끈 빌드는
# 시험 프로그램 없이 컴파일만 한다. 통과 0, 실패 1.
kotlin_run() {
    local out=$1 lib=$2 home kotlinc java=java sources
    sources=("$out/$ACCOUNT_KT" "$out/$APP_KT")
    if [[ "$HUB" == on ]]; then sources+=("$KOTLIN_TEST"); fi
    home=${FFI_KOTLIN_HOME:-$(bash scripts/install-kotlinc.sh --dest)}
    kotlinc="$home/kotlinc/bin/kotlinc"
    if [[ ! -x "$kotlinc" || ! -f "$home/jna.jar" ]]; then
        echo "${TAG} 실패: ${home}에 kotlinc나 jna.jar가 없다(bash scripts/install-kotlinc.sh로 놓는다," \
            "다른 자리면 FFI_KOTLIN_HOME)" >&2
        return 1
    fi
    if [[ -z "${JAVA_HOME:-}" ]] && ! command -v java >/dev/null 2>&1; then
        echo "${TAG} 실패: java가 PATH에 없고 JAVA_HOME도 없다(kotlinc가 JVM에서 돈다)" >&2
        return 1
    fi
    # -nowarn: 생성 코드의 경고는 판정에 쓰지 않는다. 오류는 그대로 찍힌다.
    if ! run "$kotlinc" -nowarn -cp "$home/jna.jar" -d "$out/kotlin-classes" "${sources[@]}"; then
        echo "${TAG} 실패: 생성 Kotlin이 컴파일되지 않는다" >&2
        return 1
    fi
    echo "${TAG} 생성 Kotlin 두 파일이 컴파일됐다(hub ${HUB})" >&2
    if [[ "$HUB" == off ]]; then return 0; fi
    if [[ -n "${JAVA_HOME:-}" ]]; then java="$JAVA_HOME/bin/java"; fi
    if ! run "$java" "-Djna.library.path=$(dirname "$lib")" \
        -cp "$out/kotlin-classes:$home/jna.jar:$home/kotlinc/lib/kotlin-stdlib.jar" LongWaitsKt; then
        echo "${TAG} 실패: 생성 Kotlin을 쓰는 시험 프로그램(${KOTLIN_TEST})이 실패했다" >&2
        return 1
    fi
    echo "${TAG} 생성 Kotlin을 쓰는 시험 프로그램이 통과했다" >&2
}

trap cleanup EXIT
trap 'on_signal 1' HUP
trap 'on_signal 2' INT
trap 'on_signal 15' TERM
trap 'on_signal 13' PIPE

if [[ "${1:-}" == --self-test ]]; then
    self_test
    exit $?
fi
[[ $# -eq 0 ]] || { echo "${TAG} 모르는 인자: $*" >&2; exit 2; }

PY=""
for c in python3 python; do
    if command -v "$c" >/dev/null 2>&1; then PY="$c"; break; fi
done
[[ -n "$PY" ]] || { echo "${TAG} 판정 불가: python3가 PATH에 없다." >&2; exit 2; }

target_dir=$(cargo metadata --locked --format-version 1 --no-deps |
    "$PY" -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')
case "$(uname -s)" in
    Darwin) lib="$target_dir/debug/lib${LIB_NAME}.dylib"; exe="" ;;
    MINGW* | MSYS* | CYGWIN*) lib="$target_dir/debug/${LIB_NAME}.dll"; exe=.exe ;;
    *) lib="$target_dir/debug/lib${LIB_NAME}.so"; exe="" ;;
esac

# feature hub를 켠 빌드(on)나 끈 빌드(off) 하나를 만들고 판정한다. 통과 0, 실패 1.
# if 안에서 불려 errexit가 꺼지므로 단계마다 실패를 직접 받는다.
check_build() {
    local out rc=0 build=(cargo build --locked -p tasty-account-ffi-link-test --lib --bin uniffi-bindgen)
    set_hub "$1"
    if [[ "$HUB" == off ]]; then build+=(--no-default-features); fi
    run "${build[@]}" || return 1
    make_temp -d "${TMPDIR:-/tmp}/ffi-bindgen.XXXXXX" || return 1
    out=$MADE
    # --no-format: 생성기가 ktlint 같은 다른 프로그램을 부르지 않게 한다.
    # 생성기는 라이브러리 모드에서 크레이트의 uniffi.toml을 찾으려고 안에서 cargo metadata를 --locked 없이 부른다.
    # 바로 앞의 cargo build --locked가 의존 해석을 Cargo.lock 그대로 맞춰 두므로 그 호출이 Cargo.lock을 바꾸지 않는다.
    run "$target_dir/debug/uniffi-bindgen$exe" generate --language kotlin --no-format \
        --out-dir "$out" "$lib" || rc=1
    if [[ $rc -eq 0 ]]; then
        verdict "$out" || rc=1
    fi
    if [[ $rc -eq 0 ]]; then
        kotlin_run "$out" "$lib" || rc=1
    fi
    if ! symbols "$lib"; then
        echo "${TAG} 실패: 라이브러리의 동적 심벌 표가 기대와 다르다(hub ${HUB})" >&2
        rc=1
    fi
    rm -rf "${out:?}" || rc=1
    return "$rc"
}

# 켠 빌드를 뒤에 두어 target 폴더에 기본 빌드가 남게 한다.
rc=0
off_exports=""
for hub in off on; do
    EXPORTS=""
    if check_build "$hub"; then
        echo "${TAG} 통과(hub ${hub}): ${LIB_NAME} 하나에서 tasty_account·tasty_link_test의 Kotlin이 생겼고 컴파일된다" >&2
    else
        echo "${TAG} 실패(hub ${hub})" >&2
        rc=1
    fi
    if [[ "$hub" == off ]]; then off_exports=$EXPORTS; fi
done
# 한 빌드라도 실패했으면 목록이 없을 수 있고 이미 실패다.
if [[ $rc -eq 0 ]]; then
    hub_diff_verdict "$EXPORTS" "$off_exports" || rc=1
fi
exit "$rc"
