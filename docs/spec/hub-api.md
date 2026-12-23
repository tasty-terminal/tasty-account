# Hub API

앱이 Tasty Hub에 로그인하고 저장 칸을 읽고 쓰는 계약이다. 앱과 서버가 함께 지킨다.

## 공통

- 주소는 Hub 주소(예: `https://hub.example.test`) 뒤에 아래 경로를 붙인 것이다. HTTPS만 쓴다. 개발용으로 루프백 주소의 HTTP만 예외다. `http://localhost`도 받되 앱은 이 이름을 루프백 주소로만 연결한다.
- 요청과 응답 본문은 따로 적지 않으면 UTF-8 JSON이고, 필드 이름은 snake_case다. 모르는 응답 필드는 무시한다.
- JSON 객체의 키로 `"$serde_json::private::RawValue"`와 `"$serde_json::private::Number"`를 쓰지 않는다. 앱의 구현 라이브러리가 그 객체를 다른 값으로 바꿔 읽을 수 있는 특수 키다. `key_state` 안을 포함해 응답의 어느 깊이에서든 이 키 중 하나가 있으면 앱은 읽을 수 없는 응답으로 다룬다.
- 앱 토큰으로 부른 응답에서는 값이 `null`인 필드도 빼지 않고 보낸다. `key_state`나 `payload` 필드가 없으면 앱은 `null`로 보지 않고 읽을 수 없는 응답으로 다룬다.
- 바이트는 채움이 있는 표준 Base64다. 시각은 RFC 3339 UTC다. UUID는 소문자 하이픈 표기다.
- 앱은 `Authorization: Bearer <access_token>`으로 부른다. Bearer가 있는 요청은 토큰으로만 판단한다. 토큰이 틀려도 쿠키 인증으로 넘어가지 않는다.
- 앱은 리다이렉트를 따라가며 토큰을 다른 주소로 보내지 않는다.

### 누가 무엇을 부를 수 있나

| 요청 | 앱 토큰 | 웹 세션 |
|---|---|---|
| 저장 칸 목록 조회 | 예 | 예. 키 상태는 빼고 준다 |
| 키 상태 조회 | 예 | 아니요 |
| 칸 내용 읽기 | 예 | 아니요 |
| 칸 저장, 키 상태 바꾸기 | 예 | 아니요 |
| 칸 비우기 | 예 | 예 |
| 연결된 앱 목록, 연결 끊기 | 아니요 | 예 |

앱 토큰은 저장 칸 API만 쓸 수 있다(scope `settings-slots`). Hub에 게시하는 제작자 권한은 없다.

## 앱 로그인

OAuth 2.0 인가 코드와 PKCE(S256)를 쓰는 공개 클라이언트다. 시스템 브라우저로 로그인한다(RFC 8252). client secret은 없다.

| `client_id` | 리다이렉트 주소 |
|---|---|
| `tasty-desktop` | `http://127.0.0.1:<임의 포트>/callback` |
| `tasty-android` | `io.github.tasty-terminal.tasty:/hub-auth` |

- 데스크톱은 브라우저를 열기 전에 `127.0.0.1`에만 포트를 연다. 서버는 포트만 자유롭게 두고 나머지는 정확히 비교한다(RFC 8252 7.3).
- Android는 사설 URI 스킴을 쓴다(RFC 8252 7.1). 스킴은 앱 id `io.github.tasty_terminal.tasty`를 따르되, 스킴에 쓸 수 없는 `_`를 `-`로 바꾼 것이다.
- App Link 대신 사설 스킴을 쓰는 이유는 Hub 주소와 앱 서명 인증서에 상관없이 동작하기 때문이다. 다른 앱이 같은 스킴을 등록해 인가 코드를 가로채도 `code_verifier`가 없어 토큰으로 바꿀 수 없다. 다른 앱이 로그인을 직접 시작하는 것은 [막지 못한다](threat-model.md#막지-않는-것).

### 인가 요청

`GET /api/v1/app-auth/authorize`를 브라우저로 연다.

| 쿼리 | 값 |
|---|---|
| `response_type` | `code`. 필수 |
| `client_id` | 위 표의 값 |
| `redirect_uri` | 위 표의 주소 |
| `code_challenge` | `code_verifier` 글자(ASCII)의 SHA-256을 채움 없는 Base64url로 쓴 것 |
| `code_challenge_method` | `S256`. 다른 값은 받지 않는다 |
| `state` | 앱이 만든 무작위 값. 32바이트 이상을 채움 없는 Base64url로 쓴 43자 이상 512자 이하다. 서버는 이 범위를 벗어난 값을 거절한다 |

`code_verifier`는 로그인을 시도할 때마다 새로 만든다. 무작위 32바이트를 채움 없는 Base64url로 쓴 43자다. `state`도 시도마다 새로 만든다. 둘 다 토큰을 받거나 시도가 끝나면 버린다.

1. 로그인하지 않았으면 Hub 웹 로그인을 거쳐 돌아온다. 인가 거래는 그 브라우저 세션에 묶이고 10분 뒤 만료된다.
2. 앱 연결 승인 화면이 나온다. 이미 로그인한 상태여도 승인은 건너뛰지 않는다. 화면은 앱에서 로그인을 직접 시작하지 않았으면 승인하지 말라는 안내를 보여야 한다.
3. 승인하면 `redirect_uri?code=<코드>&state=<state>`로 이동한다.
4. 거부하면 `redirect_uri?error=access_denied&state=<state>`로 이동한다.

- `client_id`나 `redirect_uri`가 틀리면 리다이렉트하지 않고 브라우저에 오류를 보인다. 그 밖의 잘못된 요청은 `error`를 붙여 돌려보낸다(RFC 6749 4.1.2.1).
- 앱은 콜백에서 응답 인자(`code`, `state`, `error`, `error_description`, `error_uri`)를 뺀 URI 전체가 요청에 쓴 `redirect_uri`와 같은지, `state`가 자기가 만든 값과 같은지 확인한다. 하나라도 다르면 버리고 계속 기다린다. 한 번 받은 뒤의 콜백은 무시한다.
- 새 로그인을 시작하면 앞선 로그인 시도는 취소한다. 사용자가 취소하거나 10분이 지나면 수신을 닫는다.

### 토큰 받기

`POST /api/v1/app-auth/token`. 본문은 `application/x-www-form-urlencoded`다.

| `grant_type` | 함께 보내는 값 |
|---|---|
| `authorization_code` | `code`, `redirect_uri`, `client_id`, `code_verifier`, `device_name`(선택) |
| `refresh_token` | `refresh_token`, `client_id` |

```json
{
  "access_token": "<토큰>",
  "token_type": "Bearer",
  "expires_in": 3600,
  "refresh_token": "<토큰>",
  "scope": "settings-slots",
  "account_id": "00112233-4455-6677-8899-aabbccddeeff"
}
```

- 토큰의 내용은 앱에 뜻이 없다. 앱은 해석하지 않는다.
- `scope`는 공백으로 구분한 목록이고 `settings-slots`가 있어야 한다. 없거나 비어 있으면 앱은 읽을 수 없는 응답으로 다루고 토큰을 저장하지 않는다.
- 갱신 응답이나 목록 조회의 `account_id`가 로그인한 계정과 다르면 앱은 그 응답을 받아들이지 않는다.
- 인가 코드는 한 번만 쓸 수 있고 60초 뒤 만료된다.
- 인가 코드는 인가 요청의 `client_id`, `redirect_uri`, `code_challenge`에 묶인다. 교환할 때 보낸 `client_id`와 `redirect_uri`가 인가 요청과 정확히 같고 `code_verifier`가 `code_challenge`와 맞아야 한다. 아니면 `invalid_grant`다.
- 토큰을 담은 응답에는 `Cache-Control: no-store`와 `Pragma: no-cache`가 있다. 앱도 응답을 캐시하거나 로그에 남기지 않는다.
- access token은 1시간, refresh token은 마지막으로 쓴 때부터 90일 동안 쓰지 않으면 만료된다.
- `device_name`은 연결된 앱 목록에 보일 이름이다. [이름 규칙](#연결-이름의-규칙)을 지켜야 한다. 암호화 모드에서도 Hub가 평문으로 보고 보관한다. 설정 문서 안의 `device_name`과는 다른 값이다. 앱은 이 이름이 Hub에 보인다는 것을 알리고, 보내지 않을 수 있게 한다.
- 계정 하나에 연결할 수 있는 앱은 20개다. 가득 찼으면 승인 화면이 승인을 막고 끊을 연결을 고르게 한다. 사용자가 그만두면 앱은 `error=access_denied`를 받는다.
- 승인한 뒤 토큰을 받기 전에 다른 연결로 20개가 찼으면 토큰 요청은 `invalid_grant`다.

### 연결 이름의 규칙

토큰을 받을 때 보내는 `device_name`은 아래를 모두 지켜야 한다. 앱과 서버가 같은 규칙으로 검사하고, 어긋난 이름을 고쳐서 받지 않는다.

- 1자 이상 64자 이하다. 글자 수는 유니코드 코드 포인트로 센다.
- 아래 글자가 어디에도 없다.

| 글자 | 코드 포인트 |
|---|---|
| 제어 문자(Cc) | U+0000~U+001F, U+007F~U+009F |
| 줄·문단 구분 문자(Zl, Zp) | U+2028, U+2029 |
| 글자 방향을 바꾸는 문자 | U+061C, U+200E, U+200F, U+202A~U+202E, U+2066~U+2069 |

- 첫 글자와 마지막 글자가 공백이 아니다. 공백만 있는 이름도 거절한다. 공백은 유니코드 분류 Zs의 글자다: U+0020, U+00A0, U+1680, U+2000~U+200A, U+202F, U+205F, U+3000. 이름 가운데의 공백은 괜찮다.

앱은 보내기 전에 검사해 어긋난 이름은 보내지 않는다. 서버는 어긋난 이름이 오면 토큰을 주지 않고 400과 [OAuth 오류](#토큰-요청의-오류) `invalid_request`를 준다. 이름을 보내지 않은 요청은 오류가 아니다. 값이 빈 `device_name=`도 오류가 아니라 이름을 보내지 않은 것으로 다룬다(RFC 6749 3.2). 앱은 빈 값을 보내지 않고, 이름이 없으면 `device_name`을 뺀다.

설정 문서 안의 `device_name`에는 이 글자·공백 규칙이 없다([머리 섹션](document.md#머리-섹션)). 문서의 이름을 연결 이름으로 쓰려면 이 규칙으로 다시 검사한다.

### 토큰 갱신

- refresh token은 쓸 때마다 새것으로 바뀐다(회전). 앱은 받은 새 쌍을 저장한 뒤에 쓴다.
- 회전한 뒤 60초 안에 바로 앞의 refresh token이 다시 오면 서버는 그 회전에서 만든 토큰 쌍을 그대로 돌려준다. 다시 회전하지 않는다. 응답을 받지 못한 앱이 다시 시도할 수 있게 하는 여유이고, 응답의 순서가 바뀌어도 결과가 같다. `expires_in`은 그때 남은 시간이다.
- 60초가 지난 뒤 바로 앞의 토큰이 오거나, 그보다 더 옛 토큰이 오면 유출로 보고 그 로그인에서 나온 토큰을 모두 폐기한다. 앱은 다시 로그인해야 한다.
- 앱은 갱신을 한 번에 하나만 한다. 여러 요청이 동시에 401을 받아도 갱신은 한 번이고 나머지는 그 결과를 쓴다.

### 토큰 보관

- 앱은 refresh token을 데이터 키와 같은 기기 보관소에 둔다. 저장 방법과 지우는 때는 [비밀 보관](envelope.md#비밀-보관)에 있다.
- access token은 메모리에만 두어도 된다. 저장하면 refresh token과 같은 곳에 둔다.
- 로그인 토큰은 키 세대와 상관없다. 암호를 바꿔도 다시 로그인하지 않는다.

### 토큰 폐기

`POST /api/v1/app-auth/revoke`. 본문은 `application/x-www-form-urlencoded`이고 `token`과 `client_id`를 보낸다.

- access token과 refresh token 어느 쪽을 보내도 그 연결 전체를 끊는다.
- 이미 폐기됐거나 모르는 토큰이어도 200이다(RFC 7009).
- 앱은 로그아웃할 때 부른다. OAuth 오류나 일시 실패로 폐기하지 못해도 기기의 토큰은 지운다. 이때 연결이 Hub에 남을 수 있으므로, Hub 웹의 연결된 앱 목록에서 끊을 수 있다고 알린다.

### 토큰 요청의 오류

토큰 받기·갱신·폐기는 쿠키를 읽지 않고 CSRF 검사 대상이 아니다. 실패는 둘로 나눈다.

**OAuth 오류**: 서버가 요청을 판단해 거절한 것이다. 상태는 400이고 본문은 RFC 6749 5.2의 형식이다. Problem Details를 쓰지 않는다.

```json
{ "error": "invalid_grant" }
```

| `error` | 뜻 | 앱이 할 일 |
|---|---|---|
| `invalid_request` | 값이 빠졌거나 형식이 틀렸다. `device_name`이 [이름 규칙](#연결-이름의-규칙)에 어긋난 때도 이 값이다 | 앱의 잘못이다. 다시 시도하지 않는다 |
| `invalid_client` | 모르는 `client_id` | 같음 |
| `invalid_grant` | 코드나 refresh token이 틀렸거나, 만료됐거나, 폐기됐거나, PKCE가 맞지 않거나, 연결 수가 가득 찼다 | 기기의 토큰을 지우고 다시 로그인을 안내한다 |
| `unsupported_grant_type` | 모르는 `grant_type` | 앱의 잘못이다. 다시 시도하지 않는다 |

**일시 실패**: 429, 5xx, 연결 실패, 위 형식으로 읽을 수 없는 응답이다. 토큰이 틀렸다는 뜻이 아니다. 앱은 토큰을 남기고 나중에 다시 시도한다. `Retry-After`가 있으면 따르되, 갱신을 미루는 시간은 1시간까지로 한다.

갱신에 실패했을 때 앱이 기기의 토큰을 지우는 것은 `invalid_grant`를 받았을 때뿐이다. 로그아웃은 예외다. 폐기 요청이 어떻게 실패하든 기기의 토큰을 지운다.

## 저장 칸

계정마다 칸 세 개가 있다. 번호는 1, 2, 3이다. 플랫폼과 묶이지 않고 이전 저장본은 보관하지 않는다. 계정을 지우면 칸과 키 상태도 지워진다.

| 값 | 뜻 |
|---|---|
| `generation` | 칸 세대. 처음 0이고, 저장하거나 비울 때마다 1씩 오른다. 비워도 0으로 돌아가지 않는다 |
| `key_epoch` | 키 세대. [계정 키 상태](envelope.md#계정-키-상태)의 값이다. 키 상태가 없으면 0으로 센다 |
| `account_revision` | 계정 리비전. 처음 0이고, 칸이나 키 상태가 바뀔 때마다 오른다 |

키 상태가 없는 계정의 세 칸은 모두 세대 0의 빈 칸이다. 첫 저장이 세 칸의 세대를 함께 올리므로, 키 상태가 있는 계정의 칸은 비어 있어도 세대가 1 이상이다.

새 세대는 늘 기대 세대 + 1이다. 성공 응답의 세대가 이와 다르면 앱은 성공으로 보지 않고 읽을 수 없는 응답으로 다룬다. 앱은 이 값을 미리 계산해 [봉투](envelope.md#저장-칸-암호문)의 인증 데이터에 넣는다.

### 목록 조회

`GET /api/v1/me/settings`

```json
{
  "account_id": "00112233-4455-6677-8899-aabbccddeeff",
  "account_revision": 6,
  "key_state": { "v": 1, "mode": "plain", "key_epoch": 1 },
  "slots": [
    { "slot": 1, "generation": 5, "empty": false, "saved_at": "2026-12-23T09:30:00Z", "size": 20480 },
    { "slot": 2, "generation": 2, "empty": true, "saved_at": null, "size": 0 },
    { "slot": 3, "generation": 1, "empty": true, "saved_at": null, "size": 0 }
  ]
}
```

- 이 예는 앱 토큰으로 부른 응답이다. 웹 세션으로 부르면 `key_state` 필드가 없다. 목록을 보이는 데 KDF 값과 잠긴 데이터 키가 필요 없기 때문이다. 나머지 필드는 같다.
- 저장 칸을 쓴 적이 없으면 `key_state`는 `null`이고 세 칸은 모두 세대 0의 빈 칸이다.
- `slots`에는 늘 세 칸이 번호 순서로 있다. `size`는 Base64로 바꾸기 전의 바이트 수다. `saved_at`은 서버 시각이다.
- 칸 이름, 섹션 목록, 저장한 기기는 여기에 없다. 칸 내용을 받아 풀어야 알 수 있다.

### 칸 읽기

`GET /api/v1/me/settings/slots/{slot}`

```json
{
  "slot": 1,
  "generation": 5,
  "key_epoch": 1,
  "saved_at": "2026-12-23T09:30:00Z",
  "payload": "<base64>"
}
```

- 응답의 `ETag`는 세대를 큰따옴표로 감싼 값이다(`"5"`).
- 빈 칸이면 `payload`와 `saved_at`이 `null`이다. `key_epoch`는 지금 계정의 키 세대다.
- `payload`를 푼 바이트가 [봉투](envelope.md)다.

### 칸 저장

`PUT /api/v1/me/settings/slots/{slot}`, 헤더 `If-Match: "<기대 세대>"`

```json
{ "payload": "<base64>", "key_epoch": 1, "request_id": "7d1c2f0e-8a35-4c53-9a77-0d5b6a1e2f34" }
```

응답은 200 `{ "generation": 6 }`이다.

- `key_epoch`는 지금 계정의 키 세대와 같아야 한다. 키 상태가 없는 계정에는 이 요청으로 저장할 수 없다. `key_epoch`로 0을 보내도 409 `key_epoch_mismatch`다. 첫 저장은 [키 상태 바꾸기](#키-상태-바꾸기)로 한다.
- 새로 저장과 덮어쓰기는 서버에 같은 요청이다. 덮어쓰기는 앱이 칸을 받아 [합친 뒤](document.md#저장-칸에-덮어쓰기) 올린다.
- 서버는 키 세대를 칸 세대보다 먼저 검사한다. 키 세대와 칸 세대가 모두 다르면 409 `key_epoch_mismatch`다. 앱은 409와 412 어느 쪽을 받아도 다시 조회한다.
- 키 세대는 맞고 칸 세대가 맞지 않으면(412) 앱은 칸을 다시 읽는다. 자기가 보낸 바이트와 같으면 앞선 요청이 성공한 것이다. 다르면 다른 기기가 먼저 저장한 것이므로 사용자에게 다시 확인받는다. 스스로 다시 올리지 않는다.
  - 새로 저장: 최신 칸의 내용을 다시 보여 주고 바꿀지 확인받는다. 합치지 않는다.
  - 덮어쓰기: 최신 칸에 고른 섹션을 다시 합치고 확인받는다.

### 칸 비우기

`DELETE /api/v1/me/settings/slots/{slot}`, 헤더 `If-Match: "<기대 세대>"`

응답은 200 `{ "generation": 7 }`이다. 칸이 비고 세대가 1 오른다.

키 상태가 없는 계정에는 비울 칸이 없으므로 409 `key_epoch_mismatch`이고 세대가 오르지 않는다. 키 상태가 있으면 이미 빈 칸도 비울 수 있고 세대가 오른다.

이 요청에는 `request_id`가 없다. 412를 받으면 목록을 다시 조회한다. 칸이 비어 있고 세대가 기대 세대 + 1이면, 다시 보낸 요청이 아니어도 성공한 것으로 본다.

### 키 상태 바꾸기

`PUT /api/v1/me/settings/key-state`. 키 상태와 세 칸을 한 번에 바꾼다. 처음 쓰기, 암호 켜기·끄기·바꾸기, 복구 키 다시 만들기, 처음부터 다시 시작이 모두 이 요청이다([키 상태를 바꾸는 일](envelope.md#키-상태를-바꾸는-일)).

위 목록 예의 상태(평문 모드)에서 암호를 켜는 요청이다. 1번 칸은 새 데이터 키로 암호화해 올리고, 비어 있던 두 칸은 그대로 비운다.

```json
{
  "expected_account_revision": 6,
  "key_state": {
    "v": 1,
    "mode": "encrypted",
    "key_epoch": 2,
    "kdf": { "alg": "argon2id", "version": 19, "m_kib": 65536, "t": 3, "p": 1, "salt": "<base64>" },
    "password_wrap": { "nonce": "<base64>", "ct": "<base64>" },
    "recovery_wrap": { "nonce": "<base64>", "ct": "<base64>" }
  },
  "slots": [
    { "slot": 1, "expected_generation": 5, "payload": "<base64>" },
    { "slot": 2, "expected_generation": 2, "payload": null },
    { "slot": 3, "expected_generation": 1, "payload": null }
  ],
  "request_id": "2b0e6f6c-54b1-4d0c-8f4e-6d5f0c1a9b77"
}
```

응답:

```json
{
  "account_revision": 7,
  "key_epoch": 2,
  "slots": [
    { "slot": 1, "generation": 6 },
    { "slot": 2, "generation": 3 },
    { "slot": 3, "generation": 2 }
  ]
}
```

- `slots`에는 세 칸이 모두 있어야 한다. `payload`가 `null`이면 그 칸을 비운다. 내용이 있던 칸도 비워지므로 앱은 남길 칸을 반드시 채워 보낸다.
- 세 칸 모두 새 세대가 기대 세대 + 1이다. 비어 있던 칸도 오른다.
- `key_state.key_epoch`는 지금 키 세대 + 1이어야 한다. 키 상태가 없던 계정은 1이다.
- 하나라도 어긋나면 409이고 서버는 아무것도 바꾸지 않는다. 칸 세대가 어긋난 경우도 이 요청에서는 409다.
- 응답을 받지 못했거나 409를 받았으면 키 상태와 칸을 다시 읽는다. 자기가 보낸 것과 [대조해](envelope.md#커밋-확인) 같을 때만 성공으로 본다. 다르면 최신 상태로 처음부터 다시 한다. 세대 번호가 같은 것만으로는 성공이 아니다.

### 요청 id

- 저장할 때마다 새 UUID를 `request_id`로 만든다. 응답을 받지 못해 같은 내용을 다시 보낼 때만 같은 값을 쓴다.
- 서버는 성공한 요청의 `request_id`를 최소 24시간 기억한다. 계정, 경로, 조건(`If-Match`), 본문이 모두 같으면 세대를 보기 전에 앞선 응답을 그대로 돌려준다. 하나라도 다르면 409 `request_id_reused`다.
- 기억하는 기간이 지난 재시도는 새 요청으로 검사받는다. 앱은 다시 읽어 앞선 요청이 성공했는지 확인한다.
  - 칸 저장의 412: 칸의 바이트가 자기가 보낸 것과 같으면 성공이다.
  - 칸 저장의 409 `key_epoch_mismatch`: 그 사이 키 상태가 바뀌어 칸이 다시 만들어졌으므로 바이트로 확인할 수 없다. 최신 칸을 보여 주고 다시 확인받는다.
  - 키 상태 바꾸기의 409: 모드마다 기준이 다르다. [커밋 확인](envelope.md#커밋-확인)을 따른다.

### 크기

| 대상 | 상한 |
|---|---|
| 칸 하나의 `payload`(Base64로 바꾸기 전) | 4,198,400바이트. 문서 4 MiB + 봉투 머리 4 KiB |
| `key_state` JSON | 16,384바이트(16 KiB) |

넘으면 413이다. 키 상태를 바꾸는 요청은 `payload` 셋을 담으므로 본문이 약 16 MiB까지 커질 수 있다.

## 연결된 앱

Hub 웹이 세션으로 부른다. 앱 토큰으로는 부를 수 없다.

`GET /api/v1/me/app-tokens`

```json
{
  "app_tokens": [
    {
      "id": "c0a8f1d2-3b4c-4d5e-8f60-718293a4b5c6",
      "client_id": "tasty-desktop",
      "device_name": "작업용 노트북",
      "created_at": "2026-12-20T02:11:00Z",
      "last_used_at": "2026-12-23T09:30:00Z"
    }
  ]
}
```

`DELETE /api/v1/me/app-tokens/{id}`는 그 연결의 토큰을 모두 폐기하고 204를 준다. `device_name`은 보내지 않았으면 `null`이다. 기기에 있는 데이터 키는 이 요청으로 지워지지 않는다.

## 오류

[토큰 요청](#토큰-요청의-오류)을 뺀 API의 오류는 Problem Details(RFC 9457, `application/problem+json`)다. 앱은 `code`로 구분한다. `title`과 `detail`은 사람이 읽는 글이라 바뀔 수 있다.

```json
{
  "type": "about:blank",
  "title": "The slot has changed",
  "status": 412,
  "code": "slot_generation_mismatch"
}
```

`type`은 늘 `about:blank`이고 오류 종류를 나타내지 않는다(RFC 9457 4.2.1). 앱은 `type`을 읽지 않는다.

| 상태 | `code` | 뜻 | 나오는 곳 |
|---|---|---|---|
| 400 | `invalid_request` | 본문이나 값의 형식이 틀렸다 | 모두 |
| 400 | `invalid_if_match` | `If-Match`가 큰따옴표로 감싼 세대 하나가 아니다 | 칸 저장, 칸 비우기 |
| 401 | `unauthorized` | 토큰이 없거나 틀렸거나 만료됐다 | 모두 |
| 403 | `forbidden` | 이 인증으로는 부를 수 없는 요청이다 | 모두 |
| 404 | `not_found` | 칸 번호나 연결 id가 없다 | 칸, 연결된 앱 |
| 409 | `key_epoch_mismatch` | 칸 저장: 보낸 키 세대가 지금 세대와 다르다. 키 상태 바꾸기: 보낸 키 세대가 지금 + 1이 아니다 | 칸 저장, 키 상태 바꾸기 |
| 409 | `key_epoch_mismatch` | 키 상태가 없는 계정이다. 키 상태 바꾸기에는 해당하지 않는다. 키 상태가 없으면 첫 세대 1을 받는다 | 칸 저장, 칸 비우기 |
| 409 | `account_revision_mismatch` | 계정 리비전이 맞지 않는다 | 키 상태 바꾸기 |
| 409 | `slot_generation_mismatch` | 칸 세대가 맞지 않는다 | 키 상태 바꾸기 |
| 409 | `request_id_reused` | 같은 `request_id`로 다른 요청을 보냈다 | 칸 저장, 키 상태 바꾸기 |
| 412 | `slot_generation_mismatch` | 칸 세대가 맞지 않는다 | 칸 저장, 칸 비우기 |
| 413 | `payload_too_large` | 크기 상한을 넘었다 | 칸 저장, 키 상태 바꾸기 |
| 428 | `if_match_required` | `If-Match`가 없다 | 칸 저장, 칸 비우기 |
| 429 | `rate_limited` | 요청이 너무 많다. `Retry-After`를 따른다 | 모두 |

- 401을 받으면 앱은 토큰을 한 번 갱신하고 한 번만 다시 보낸다.
- `key_epoch_mismatch`를 받으면 앱은 목록을 다시 조회하고 결과에 따라 나눈다.
  - 키 세대가 올랐다: 다른 기기가 키 상태를 바꾼 것이다. 암호화 모드에서는 암호를 다시 묻는다. 암호화 모드였다가 평문 모드가 됐으면 [묻지 않고 받아들인다](envelope.md#암호가-꺼졌을-때).
  - 키 상태가 없고, 이 기기가 그 계정의 키 상태를 본 적이 없다: 칸 저장이었으면 첫 저장으로 다시 한다.
  - 키 상태가 없는데 이 기기가 본 적이 있다: 첫 저장으로 다루지 않는다. [되돌림 알아채기](envelope.md#되돌림-알아채기)를 따른다.
  - 칸 비우기였다: 어느 경우든 목록만 새로 보인다. 저장으로 넘어가지 않는다.
- 앱이 모르는 `code`는 상태 코드로 판단한다.
- 429는 요청이 API에 닿기 전에 서버 앞단이 줄 수도 있다. 이때는 본문이 없거나, Problem Details가 아니거나, `code`가 없을 수 있다. 앱은 본문을 보지 않고 상태 429만으로 요청 수 제한으로 다룬다. 기다릴 시간은 `Retry-After`로 정하고, 이 헤더도 없을 수 있다. [토큰 요청](#토큰-요청의-오류)의 429도 같다.
