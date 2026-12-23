#!/usr/bin/env bash
# 이 workspace가 앱 레포(tasty·tasty-android)의 크레이트에 의존하지 않는지 cargo metadata로 본다.
# 위반: source가 앱 레포를 가리키는 git 의존. 앱 레포는 저장소 이름(tasty, tasty-android)으로 판정하고
#       호스트와 소유자는 가리지 않는다. 로컬 저장소(git+file)도 같다.
#       source가 없고(path 의존) manifest_path가 이 workspace 루트 밖인 패키지.
# 이 workspace 안의 path 의존과 workspace 멤버는 위반이 아니다.
#
# 사용: bash scripts/check-no-app-deps.sh
#       bash scripts/check-no-app-deps.sh --metadata <파일>   cargo metadata 출력 JSON 파일로 판정한다
#       bash scripts/check-no-app-deps.sh --self-test         판정 함수를 고정 사례로 시험한다
# 종료 코드: 통과 0, 위반(또는 자체 시험 실패) 1, 판정 불가(도구 없음·metadata 실패·패키지 0개) 2.

set -euo pipefail
# cd가 CDPATH로 폴더를 찾으면 다른 폴더로 갈 수 있고 그 경로를 stdout에 찍는다($(cd … && pwd)의 값은
# 두 줄이 된다). 이 스크립트의 cd는 모두 주어진 경로 그대로 간다.
unset CDPATH

cd "$(dirname "$0")/.."

PY=""
for c in python3 python; do
    if command -v "$c" >/dev/null 2>&1; then PY="$c"; break; fi
done
[ -n "$PY" ] || { echo "[no-app-deps] 판정 불가: python3가 PATH에 없다." >&2; exit 2; }

TMP="$(mktemp -d)"
trap 'rm -rf "${TMP:?}"' EXIT

MODE=check
case "${1:-}" in
    --self-test)
        MODE=self-test
        ;;
    --metadata)
        [ -f "${2:-}" ] || { echo "[no-app-deps] 판정 불가: metadata 파일이 없다: ${2:-}" >&2; exit 2; }
        cp "$2" "$TMP/metadata.json"
        ;;
    "")
        # 선택 의존과 모든 target의 의존이 들어가도록 --all-features, --filter-platform 없이 읽는다.
        cargo metadata --format-version 1 --locked --all-features > "$TMP/metadata.json" || {
            echo "[no-app-deps] 판정 불가: cargo metadata가 실패했다." >&2
            exit 2
        }
        ;;
    *)
        echo "[no-app-deps] 모르는 인자: $*" >&2
        exit 2
        ;;
esac

"$PY" - "$MODE" "$TMP" <<'PY'
import json
import os
import re
import sys
import tempfile
from urllib.parse import unquote, urlsplit

# 의존하면 안 되는 앱 레포 이름(소문자).
APP_REPOS = {"tasty", "tasty-android"}


def repo_of_git_source(src):
    """git 출처 문자열에서 (호스트, 저장소 경로)를 꺼낸다. 소문자, 양끝 '/' 없이.
    사용자 정보·포트·쿼리·조각은 버린다. file 주소의 호스트는 빈 문자열이다. IPv6 호스트는 대괄호로 감싼다.
    호스트를 읽을 수 없으면 호스트가 None이고, git 출처로 읽을 수 없으면 둘 다 None이다.
    마지막 조각이 '.git'이면(저장소 안의 폴더를 가리키는 주소) 그 앞이 저장소 이름이다. 아니면 .git 접미사만 뗀다."""
    url = src[len("git+"):] if src.startswith("git+") else src
    url = re.split(r"[?#]", url, maxsplit=1)[0]
    if re.match(r"^[A-Za-z][A-Za-z0-9+.-]*://", url):
        try:
            u = urlsplit(url)
            host, path = u.hostname or "", u.path
            if ":" in host:
                host = f"[{host}]"
        except ValueError:
            # 대괄호가 맞지 않는 주소 등. 저장소 이름만 쓸 수 있다.
            host, path = None, url.split("://", 1)[1].partition("/")[2]
    else:
        # scp 꼴: [user@]host:path. IPv6 호스트는 [::1]:path처럼 대괄호로 쓴다.
        m = re.match(r"^(?:[^@/]*@)?(\[[^\]/]*\]|[^/:]+):(.*)$", url)
        if not m:
            return None, None
        host, path = m.group(1), m.group(2)
    parts = [p for p in re.split(r"[/\\]", unquote(path).lower()) if p]
    if len(parts) > 1 and parts[-1] == ".git":
        parts.pop()
    elif parts and parts[-1].endswith(".git"):
        parts[-1] = parts[-1][: -len(".git")]
    return host if host is None else host.lower(), "/".join(parts)


def is_app_git(src):
    """저장소 이름(경로의 마지막 조각)이 앱 레포 이름이면 앱 레포다. 호스트와 소유자는 가리지 않는다."""
    _, path = repo_of_git_source(src)
    return path is not None and path.split("/")[-1] in APP_REPOS


def shown_git_source(src):
    """출력에 쓸 git 출처. 주소에 인증 정보가 들 수 있으므로 호스트와 저장소 경로만 남긴다."""
    host, path = repo_of_git_source(src)
    if host is None or "@" in f"{host}{path}":
        # 형식이 어긋난 주소라 인증 정보가 어디까지인지 모른다. 저장소 이름만 남긴다.
        return path.split("/")[-1]
    return f"{host or '로컬'}/{path}"


def norm(p):
    return os.path.normcase(os.path.realpath(p))


def inside_root(root, manifest_path):
    manifest_dir = norm(os.path.dirname(manifest_path))
    try:
        return os.path.commonpath([root, manifest_dir]) == root
    except ValueError:
        # Windows에서 드라이브가 다르면 공통 경로가 없다. 그러면 workspace 밖이다.
        return False


def judge(meta):
    """(위반 목록, 요약 문자열). 패키지가 0개면 None."""
    root = norm(meta["workspace_root"])
    packages = meta.get("packages", [])
    if not packages:
        return None
    violations = []
    git_deps = path_inside = 0
    for pkg in packages:
        src = pkg.get("source")
        if src is None:
            if inside_root(root, pkg["manifest_path"]):
                path_inside += 1
            else:
                violations.append(f"path 의존이 workspace 밖이다: {pkg['name']} {pkg['version']} ({pkg['manifest_path']})")
        elif src.startswith("git+"):
            git_deps += 1
            if is_app_git(src):
                violations.append(f"앱 레포의 git 의존이다: {pkg['name']} {pkg['version']} ({shown_git_source(src)})")
    summary = (f"패키지 {len(packages)}개 · workspace 안 path {path_inside}개 · git {git_deps}개 · "
               f"위반 {len(violations)}개 (루트 {meta['workspace_root']})")
    return violations, summary


def self_test(tmp):
    app = [
        "git+https://github.com/tasty-terminal/tasty",
        "git+https://github.com/tasty-terminal/tasty.git",
        "git+https://github.com/tasty-terminal/tasty/",
        "git+https://github.com/tasty-terminal/tasty.git?rev=0123abc#0123abcdef",
        "git+https://GitHub.com/Tasty-Terminal/Tasty.GIT",
        "git+https://user:token@github.com/tasty-terminal/tasty",
        "git+https://www.github.com/tasty-terminal/tasty",
        "git+ssh://git@github.com/tasty-terminal/tasty.git",
        "git+ssh://git@github.com:22/tasty-terminal/tasty",
        "git+ssh://git@ssh.github.com:443/tasty-terminal/tasty.git",
        "git+ssh://git@SSH.GitHub.com:443/Tasty-Terminal/Tasty",
        "git@github.com:tasty-terminal/tasty",
        "git@github.com:tasty-terminal/tasty.git",
        "git+git@github.com:tasty-terminal/Tasty.git",
        "git+https://github.com/example-owner/tasty",
        "git+https://GitHub.com/Example-Owner/Tasty.git/",
        "git+ssh://git@ssh.github.com:443/example-owner/tasty.git",
        "git@github.com:example-owner/tasty.git",
        "git+https://github.com/tasty-terminal/tasty-android",
        "git+https://github.com/tasty-terminal/tasty-android.git?rev=0123abc#0123abcdef",
        "git+ssh://git@ssh.github.com:443/Tasty-Terminal/Tasty-Android.git",
        "git@github.com:example-owner/tasty-android.git",
        "git+https://example.com/tasty-terminal/tasty",
        "git+https://example.com/tasty-terminal/tasty-android",
        "git+https://example.com/tasty.git",
        "git+https://github.com.example.com/example-owner/tasty",
        "git+https://github.com/tasty-terminal/extra/tasty",
        "git+https://github.com/example-owner/tasty/.git",
        "git+ssh://git@ssh.github.com:443/example-owner/tasty/.git",
        "git+file:///srv/repos/tasty",
        "git+file:///srv/repos/tasty.git?branch=develop#0123abcdef",
        "git+file:///srv/repos/tasty-android/",
        "git+file:///srv/repos/tasty/.git",
        "git+file:///C:/repos/Tasty",
        "git+file://localhost/srv/repos/tasty",
        "git+file:///srv/repos/%74asty",
    ]
    not_app = [
        "git+https://github.com/tasty-terminal/tasty-network",
        "git+https://github.com/tasty-terminal/tasty-network.git#abc",
        "git+ssh://git@ssh.github.com:443/tasty-terminal/tasty-network.git",
        "git@github.com:tasty-terminal/tasty-official-plugins.git",
        "git+https://github.com/tasty-terminal/tasty-page",
        "git+https://github.com/tasty-terminal/tastyx",
        "git+https://github.com/tasty-terminal/tasty-android-x",
        "git+https://github.com/example-owner/tasty-network",
        "git+https://github.com/example-owner/tastyx",
        "git+https://github.com/tasty-terminal/tasty/extra",
        "git+https://github.com/example-owner/tasty/extra",
        "git+https://github.com/example-owner/my-tasty",
        "git+https://example.com/tasty/other",
        "git+https://github.com/example-owner/other?branch=tasty",
        "git+file:///srv/tasty/other",
        "git+file:///srv/repos/tasty-network/.git",
        "git+file:///srv/repos/tasty-account",
        "git+https://[::1]/tasty/other",
        "git+ssh://git@[2001:db8::1]:22/org/tasty-network.git",
    ]
    failed = 0
    for src in app:
        if not is_app_git(src):
            print(f"  ✘ 앱 레포로 판정해야 한다: {src}", file=sys.stderr)
            failed += 1
    for src in not_app:
        if is_app_git(src):
            print(f"  ✘ 앱 레포가 아니라고 판정해야 한다: {src}", file=sys.stderr)
            failed += 1

    # 출력에 인증 정보와 쿼리가 남지 않는지 본다.
    shown = [
        ("git+https://user:s3cret@github.com/tasty-terminal/tasty.git?token=s3cret#0123abc", "github.com/tasty-terminal/tasty"),
        ("git+ssh://s3cret@example.com:22/a/tasty", "example.com/a/tasty"),
        ("s3cret@example.com:a/tasty.git", "example.com/a/tasty"),
        ("git+file:///srv/repos/tasty?token=s3cret", "로컬/srv/repos/tasty"),
        ("git+https://user:s3cret/x@example.com/a/tasty", "tasty"),
        ("git+https://[::1]/org/tasty.git", "[::1]/org/tasty"),
        ("git+https://user:s3cret@[2001:db8::1]:8443/org/tasty.git?token=s3cret", "[2001:db8::1]/org/tasty"),
        ("git+ssh://s3cret@[2001:DB8::1]:22/org/tasty-android", "[2001:db8::1]/org/tasty-android"),
        ("s3cret@[::1]:org/tasty.git", "[::1]/org/tasty"),
        ("git+https://user:s3cret@[::1/org/tasty.git", "tasty"),
    ]
    for src, want in shown:
        violations, _ = judge({"workspace_root": tmp, "packages": [
            {"name": "x", "version": "0.1.0", "source": src if src.startswith("git+") else "git+" + src, "manifest_path": "/x"}]})
        if len(violations) != 1 or not violations[0].endswith(f"({want})") or "s3cret" in violations[0]:
            print(f"  ✘ 출력이 다르다. 기대: {want}", file=sys.stderr)
            failed += 1

    root = os.path.join(tmp, "ws")
    for d in ("ws/crates/a", "ws-evil/b", "outside/c"):
        os.makedirs(os.path.join(tmp, d))
    try:
        os.symlink(os.path.join(tmp, "outside"), os.path.join(root, "link"))
        has_link = True
    except (OSError, NotImplementedError):
        # Windows에서 권한이 없으면 링크를 만들 수 없다. 그 사례만 뺀다.
        has_link = False

    def pkg(name, manifest, source=None):
        return {"name": name, "version": "0.1.0", "source": source, "manifest_path": manifest}

    member = pkg("member", os.path.join(root, "crates/a/Cargo.toml"))
    reg = pkg("serde", "/registry/serde/Cargo.toml", "registry+https://github.com/rust-lang/crates.io-index")
    cases = [
        ("멤버와 레지스트리만", [member, reg], 0),
        ("앱 레포 git", [member, pkg("tasty-ipc", "/git/x/Cargo.toml", app[8])], 1),
        ("tasty-network git", [member, pkg("tasty-net-x", "/git/y/Cargo.toml", not_app[0])], 0),
        ("workspace 밖 path", [member, pkg("c", os.path.join(tmp, "outside/c/Cargo.toml"))], 1),
        ("이름 앞부분만 같은 형제 폴더", [member, pkg("b", os.path.join(tmp, "ws-evil/b/Cargo.toml"))], 1),
    ]
    if has_link:
        cases.append(("workspace 안 링크로 밖을 가리키는 path", [member, pkg("c", os.path.join(root, "link/c/Cargo.toml"))], 1))
    for title, packages, want in cases:
        violations, _ = judge({"workspace_root": root, "packages": packages})
        if len(violations) != want:
            print(f"  ✘ {title}: 위반 {len(violations)}개, 기대 {want}개", file=sys.stderr)
            failed += 1
    if judge({"workspace_root": root, "packages": []}) is not None:
        print("  ✘ 패키지 0개는 판정 불가여야 한다", file=sys.stderr)
        failed += 1

    total = len(app) + len(not_app) + len(shown) + len(cases) + 1
    if failed:
        print(f"[no-app-deps] 자체 시험 실패 — 사례 {total}개 중 {failed}개", file=sys.stderr)
        sys.exit(1)
    print(f"[no-app-deps] 자체 시험 통과 — 사례 {total}개 (앱 레포 URL {len(app)} · 다른 URL {len(not_app)} · 출력 {len(shown)} · metadata {len(cases) + 1})")


mode, tmp = sys.argv[1], sys.argv[2]
if mode == "self-test":
    self_test(tmp)
    sys.exit(0)

with open(os.path.join(tmp, "metadata.json"), encoding="utf-8") as f:
    result = judge(json.load(f))
if result is None:
    print("[no-app-deps] 판정 불가: cargo metadata에 패키지가 0개다.", file=sys.stderr)
    sys.exit(2)
violations, summary = result
if violations:
    for v in violations:
        print(f"  {v}", file=sys.stderr)
    print(f"[no-app-deps] 위반 — {summary}", file=sys.stderr)
    print("  앱 레포의 크레이트에는 경로·git 어느 방식으로도 의존하지 않는다(docs/dev-guide/ci.md \"의존 검사\").", file=sys.stderr)
    sys.exit(1)
print(f"[no-app-deps] 통과 — {summary}")
PY
