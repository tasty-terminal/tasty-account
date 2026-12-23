# tasty-account

[Tasty](https://github.com/tasty-terminal/tasty)의 계정·설정 공유 라이브러리 레포다. 공개 레포다.

## 역할

- 설정 문서 형식(TOML 하나, 플랫폼 공통)과 섹션별 내보내기 정의의 정본이다. 데스크톱 Tasty와 Tasty Android는 앱 내부 설정을 이 정의로 바꿔 내보내고 가져온다.
- 공유 암호로 잠그는 암호화 봉투와 복구 키를 맡는다.
- Tasty Hub에 앱으로 로그인하고 계정의 저장 칸을 읽고 쓰는 클라이언트를 맡는다.
- Tasty Android에는 UniFFI 바인딩으로 같은 코드를 준다.
- 명세의 정본은 [명세](docs/spec/index.md)다. 크레이트 이름·경로·의존 방향은 [크레이트 구성](docs/spec/crates.md)을 따른다.

## 의존 규칙

- tasty 레포와 tasty-android 레포의 크레이트에 의존하지 않는다. `bash scripts/check.sh no-app-deps`가 검사하고 CI도 돌린다.
- Hub 서버 소스는 비공개다. 이 레포에는 앱이 부르는 API 계약만 둔다. 서버 구현 내용을 적지 않는다.

## 빌드·검사

검사 명령은 `scripts/check.sh` 하나다. git 훅과 CI가 같은 단계를 부른다. 인자 없이 돌리면 전체 검사(`all`)이고, 단계 이름을 주면 그 단계만 돈다. 단계 목록은 `bash scripts/check.sh help`다. `Cargo.lock`은 커밋한다. 의존을 해석하는 cargo 명령은 `--locked`로 돌린다.

## 버전·태그

- 모든 크레이트가 workspace 버전 하나를 쓰고 crates.io에 올리지 않는다(`publish = false`).
- 태그는 `v<semver>`이고 `main`의 버전 커밋에만 붙인다. 버전 커밋을 먼저 push하고 그 커밋의 CI가 모두 success인 것을 본 뒤에 태그를 push한다.
- 규칙의 정본은 [버전·호환](docs/spec/versioning.md)이다.

## Git 규칙

- 커밋 형식과 단위는 tasty의 [커밋 컨벤션](https://github.com/tasty-terminal/tasty/blob/develop/docs/dev-guide/commit-convention.md)을 따른다.
- 브랜치는 git-flow(`develop`·`release`·`main`)다. [브랜치](docs/dev-guide/branching.md)를 본다.
- 새 clone에서 `bash scripts/dev-setup.sh`를 한 번 실행해 훅을 켠다. 훅별 검사는 [Git 훅](docs/dev-guide/git-hooks.md), CI 잡은 [CI](docs/dev-guide/ci.md)에 있다.
- `--no-verify`를 쓰지 않는다. `core.hooksPath`를 바꾸는 등 훅을 끄는 다른 방법도 같다. 훅이 막으면 우회하지 말고 고치거나 보고한다.
- 에이전트가 쓰는 로컬 설정·작업 폴더(`.gitignore`가 제외한다)는 git에 넣지 않는다. 로컬 경로와 로컬 작업 문서를 이 레포에 적지 않는다.
