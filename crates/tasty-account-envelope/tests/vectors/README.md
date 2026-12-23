# 시험 벡터

[암호화 봉투](../../../../docs/spec/envelope.md) 명세의 정상 사례와 오류 사례다. 이 형식을 읽거나 쓰는 구현은 언어와 상관없이 같은 파일을 통과해야 한다.

| 파일 | 다루는 것 |
|---|---|
| `slot.json` | 저장 칸의 두 형식(`TSE1`, `TSP1`), 인증 데이터(AAD) 항목을 하나씩 바꾼 실패, 잘린 바이트, 모드와 맞지 않는 형식 |
| `password.json` | 공유 암호로 잠근 데이터 키, 암호 정규화, 새 암호의 최소 길이, Argon2id 허용 범위의 양 끝 |
| `recovery.json` | 복구 키로 잠근 데이터 키, 복구 키 표기와 입력 |
| `key_state.json` | 계정 키 상태 JSON, Argon2id 허용 범위의 양 끝과 바로 밖 |

크기 상한(문서 4 MiB, 칸, 키 상태)은 파일이 커지므로 벡터에 없다. `tests/changes.rs`가 시험한다.

## 공통 표기

- 파일은 UTF-8 JSON이다. 바이트는 소문자 16진수 글자다. `key_state.json`의 `key_state` 안만 명세대로 Base64다.
- `name`은 사례를 설명하는 글이다. 시험은 이 값에 기대지 않는다. 이 레포의 시험만 `parameters of a new lock` 사례를 이름으로 찾는다.
- `account_id`는 UUID 글자, `slot`·`key_epoch`·`generation`은 정수다. 정수는 2^53 − 1까지 나온다.
- 모든 nonce, salt, 키는 고정한 값이다. 실제로는 저장할 때마다 새로 만든다.
- `error`가 있는 사례는 그 이유로 실패해야 한다. 이름은 아래 표에 있다.

## slot.json

`valid`와 `invalid`에 칸 하나씩 있다. `mode`는 계정의 모드, `data_key`는 데이터 키(평문 모드면 `null`), `bytes`는 칸의 바이트다.

- `valid`: `bytes`를 풀면 `document`다. `document`를 `nonce`로 잠그면 `bytes`다. `aad`는 인증 데이터로, 구현을 맞춰 볼 때 쓴다. 평문 모드에는 `nonce`와 `aad`가 없다.
- `invalid`: `bytes`를 풀면 `error`다.

## password.json

- `valid`: `password`(정규화하기 전의 UTF-8 바이트)와 `m_kib`·`t`·`p`·`salt`로 만든 키가 `wrapping_key`이고, 그 키로 `ct`를 풀면 `data_key`다. 암호는 편집기가 정규화하지 못하도록 16진수로 적었다.
- `invalid`: 같은 방법으로 풀면 `error`다.
- `new_password`: 새로 정하는 암호로 받을 수 있는지가 `accepted`다.

허용 범위 양 끝의 값은 가장 작은 값끼리, 가장 큰 값끼리 묶어 한 번씩만 계산한다. 가장 큰 값은 메모리 256 MiB를 쓴다. 값 하나씩의 판정은 `key_state.json`에 있다.

## recovery.json

- `wrap.valid`·`wrap.invalid`: `password.json`과 같은 뜻이고 `recovery_key`(16바이트)로 푼다.
- `notation`: `recovery_key`를 글자로 쓰면 `text`이고, `text`를 읽으면 `recovery_key`다.
- `typed`: `text`를 읽으면 `recovery_key`다. 표기와 다르게 입력해도 받아야 하는 것이다.
- `refused`: `text`를 읽으면 `error`다.

## key_state.json

- `valid`: `key_state`를 읽을 수 있다. 모르는 키는 무시한다. 잠긴 키는 형식만 맞는 값이라 풀리지 않는다.
- `invalid`: `key_state`를 읽으면 `error`다. 키를 계산하기 전에 거절해야 한다.

## 오류 이름

| `error` | 뜻 |
|---|---|
| `truncated` | 머리나 태그보다 짧다 |
| `unknown_magic` | 모르는 magic |
| `unsupported_envelope_version` | 모르는 봉투 판 |
| `slot_mode_mismatch` | 계정의 모드와 다른 형식의 칸 |
| `authentication_failed` | 태그 불일치 |
| `kdf_params_out_of_range` | 허용 범위 밖의 Argon2id 값 |
| `invalid_key_state` | 키 상태가 JSON 객체가 아니거나, 값이 없거나, 타입·길이·Base64가 틀렸다 |
| `unsupported_key_state_version` | 모르는 키 상태 판 |
| `unknown_mode` | 모르는 모드 |
| `unsupported_kdf` | 모르는 알고리즘이나 Argon2 판 |
| `counter_out_of_range` | 범위 밖의 키 세대 |
| `length` | 복구 키의 글자 수가 27이 아니다 |
| `unknown_character` | 복구 키에 쓸 수 없는 글자, 또는 검사 문자 자리에만 쓰는 글자 |
| `first_character` | 복구 키의 첫 글자가 `7`보다 크다 |
| `checksum` | 복구 키의 검사 문자가 맞지 않는다 |

## 벡터 만들기

파일은 `generate.rs`가 만든다. 크레이트의 함수를 부르지 않고 명세와 암호 크레이트로 바이트를 직접 만든다. 일반 시험은 파일을 읽기만 하고, `generate.rs`의 결과와 다르면 실패한다.

사례를 더할 때만 파일을 다시 쓴다. 이 시험은 `#[ignore]`라 이름을 주고 `--ignored`를 붙여야 돈다.

```sh
cargo test --locked -p tasty-account-envelope --test vectors -- --ignored write_the_files
```

형식의 판을 올리지 않는 한 이미 있는 사례의 값은 바꾸지 않는다. 암호 크레이트를 올릴 때도 같다.
