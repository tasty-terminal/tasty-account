use std::time::Duration;

use serde_json::{Value, json as value};
use tasty_account_hub::{
    AccessToken, AccountProfile, ApiError, InvalidInput, KeyStateChange, LoginProvider,
    MAX_COUNTER, MAX_DISPLAY_NAME_CHARS, MAX_KEY_STATE_BYTES, MAX_PAYLOAD_BYTES, NextStep,
    ProblemCode, SlotId, SlotReplacement, SlotSave, TransientKind, Uuid,
};

use crate::server::{ACCOUNT, Reply, TestServer, access, json, problem, rate_limited};

pub fn account() -> Uuid {
    Uuid::parse_str(ACCOUNT).unwrap()
}

fn slot(n: u8) -> SlotId {
    SlotId::new(n).unwrap()
}

pub fn overview(key_state: Value, generations: [u64; 3], empty: [bool; 3]) -> Value {
    let slots: Vec<Value> = (0..3)
        .map(|i| {
            value!({
                "slot": i + 1, "generation": generations[i], "empty": empty[i],
                "saved_at": if empty[i] { Value::Null } else { value!("2026-12-23T09:30:00Z") },
                "size": if empty[i] { 0 } else { 20480 }
            })
        })
        .collect();
    value!({
        "account_id": ACCOUNT, "account": { "display_name": "mina", "login_provider": "github" },
        "account_revision": 6, "key_state": key_state, "slots": slots
    })
}

pub fn plain(epoch: u64) -> Value {
    value!({ "v": 1, "mode": "plain", "key_epoch": epoch })
}

pub fn change(key_state: Value) -> KeyStateChange {
    let replacement = |expected_generation, payload| SlotReplacement {
        expected_generation,
        payload,
    };
    KeyStateChange::new(
        account(),
        6,
        key_state,
        [
            replacement(5, Some(b"one".to_vec())),
            replacement(2, None),
            replacement(1, None),
        ],
    )
    .unwrap()
}

pub fn commit(epoch: u64) -> Value {
    value!({ "account_revision": 7, "key_epoch": epoch, "slots": [
        { "slot": 1, "generation": 6 }, { "slot": 2, "generation": 3 }, { "slot": 3, "generation": 2 }
    ] })
}

fn is_unreadable<T: std::fmt::Debug>(result: Result<T, ApiError>) -> bool {
    matches!(result, Err(ApiError::Transient(t)) if t.kind == TransientKind::Unreadable)
}

#[test]
fn overview_is_read_with_the_bearer_token() {
    let state = value!({ "v": 1, "mode": "plain", "key_epoch": 1, "unknown": [1, null] });
    let server = TestServer::script(vec![
        json(200, overview(state.clone(), [5, 2, 1], [false, true, true])),
        json(200, overview(Value::Null, [0, 0, 0], [true, true, true])),
    ]);
    let used = server.client().overview(&access()).unwrap();
    assert_eq!(used.account_id.to_string(), ACCOUNT);
    assert_eq!(used.account_revision, 6);
    assert_eq!(used.key_epoch(), 1);
    assert_eq!(used.key_state, Some(state));
    assert_eq!(used.slot(slot(1)).generation, 5);
    assert_eq!(used.slot(slot(1)).size, 20480);
    assert!(used.slot(slot(3)).empty);
    let unused = server.client().overview(&access()).unwrap();
    assert_eq!((unused.key_state.as_ref(), unused.key_epoch()), (None, 0));

    let request = &server.requests()[0];
    assert_eq!(request.line(), "GET /api/v1/me/settings");
    assert_eq!(request.header("authorization"), Some("Bearer access-1"));
}

#[test]
fn incomplete_overviews_are_not_accepted() {
    let good = overview(plain(1), [5, 2, 1], [false, true, true]);
    let mut without_key_state = good.clone();
    without_key_state
        .as_object_mut()
        .unwrap()
        .remove("key_state");
    let mut two_slots = good.clone();
    two_slots["slots"].as_array_mut().unwrap().pop();
    let mut same_slot = good.clone();
    same_slot["slots"][1]["slot"] = value!(1);
    let mut huge = good.clone();
    huge["slots"][0]["generation"] = value!(MAX_COUNTER + 1);
    let no_epoch = overview(value!({ "v": 1 }), [5, 2, 1], [false, true, true]);
    let array = value!([ACCOUNT, 6, plain(1), good["slots"]]);
    let mut array_slot = good.clone();
    array_slot["slots"][1] = value!([2, 2, true, null, 0]);
    let mut empty_with_size = good.clone();
    empty_with_size["slots"][1]["size"] = value!(1);
    let mut empty_with_time = good.clone();
    empty_with_time["slots"][1]["saved_at"] = value!("2026-12-23T09:30:00Z");
    let mut full_without_size = good.clone();
    full_without_size["slots"][0]["size"] = value!(0);
    let mut full_without_time = good.clone();
    full_without_time["slots"][0]["saved_at"] = Value::Null;
    let mut too_large = good.clone();
    too_large["slots"][0]["size"] = value!(MAX_PAYLOAD_BYTES + 1);
    let unused_but_changed = overview(Value::Null, [1, 0, 0], [true, true, true]);
    let unused_but_full = overview(Value::Null, [0, 0, 0], [false, true, true]);
    let used_but_unchanged = overview(plain(1), [5, 0, 1], [false, true, true]);
    let mut state = plain(1);
    state["x"] = value!("a".repeat(MAX_KEY_STATE_BYTES));
    let large_state = overview(state, [5, 2, 1], [false, true, true]);
    for body in [
        without_key_state,
        two_slots,
        same_slot,
        huge,
        no_epoch,
        array,
        array_slot,
        empty_with_size,
        empty_with_time,
        full_without_size,
        full_without_time,
        too_large,
        unused_but_changed,
        unused_but_full,
        used_but_unchanged,
        large_state,
    ] {
        let server = TestServer::script(vec![json(200, &body)]);
        assert!(is_unreadable(server.client().overview(&access())), "{body}");
    }
}

/// The profile in the answer to an overview with this text as the `account` field.
fn read_account(account: &str) -> Result<AccountProfile, ApiError> {
    let mut body = overview(plain(1), [5, 2, 1], [false, true, true]);
    body["account"] = value!("ACCOUNT");
    let body = body.to_string().replace("\"ACCOUNT\"", account);
    let server = TestServer::script(vec![json(200, body)]);
    let overview = server.client().overview(&access())?;
    Ok(overview.account)
}

fn read_name(name: &str) -> Option<String> {
    let account = value!({ "display_name": name, "login_provider": "github" });
    read_account(&account.to_string()).unwrap().display_name
}

#[test]
fn the_account_has_a_name_and_a_login_service() {
    for (text, provider) in [
        ("github", LoginProvider::Github),
        ("google", LoginProvider::Google),
        ("naver", LoginProvider::Naver),
        // A service this version does not know is not an error.
        ("example", LoginProvider::Other),
        ("GitHub", LoginProvider::Other),
        ("", LoginProvider::Other),
    ] {
        let account = value!({ "display_name": "미나 Kim", "login_provider": text, "new": 1 });
        let expected = AccountProfile {
            display_name: Some("미나 Kim".into()),
            login_provider: provider,
        };
        assert_eq!(read_account(&account.to_string()), Ok(expected), "{text}");
    }
}

#[test]
fn an_account_with_absent_or_wrong_fields_is_not_accepted() {
    let mut without_account = overview(plain(1), [5, 2, 1], [false, true, true]);
    without_account.as_object_mut().unwrap().remove("account");
    let server = TestServer::script(vec![json(200, without_account)]);
    assert!(is_unreadable(server.client().overview(&access())));
    for account in [
        "null",
        r#""mina""#,
        r#"["mina","github"]"#,
        "{}",
        r#"{"display_name":"mina"}"#,
        r#"{"login_provider":"github"}"#,
        r#"{"display_name":null,"login_provider":"github"}"#,
        r#"{"display_name":1,"login_provider":"github"}"#,
        r#"{"display_name":[109,105],"login_provider":"github"}"#,
        r#"{"display_name":{},"login_provider":"github"}"#,
        r#"{"display_name":"mina","login_provider":null}"#,
        r#"{"display_name":"mina","login_provider":1}"#,
        r#"{"display_name":"mina","login_provider":["github"]}"#,
    ] {
        assert!(is_unreadable(read_account(account)), "{account}");
    }
}

#[test]
fn a_display_name_is_one_line_of_plain_text() {
    for (name, shown) in [
        ("a\r\nb", "a b"),
        ("a\tb \u{2028}c\u{2029}d\u{85}e", "a b c d e"),
        ("a\0b\u{1b}[31mc\u{7f}\u{9f}", "ab[31mc"),
        (" \n\u{3000}mina\u{a0}\t", "mina"),
        ("\u{202e} mina \u{202c}", "mina"),
        // Spaces inside, joiners and right-to-left letters belong to the name.
        ("山田\u{3000}太郎", "山田\u{3000}太郎"),
        ("👩\u{200d}💻", "👩\u{200d}💻"),
        ("\u{200f}מינה", "מינה"),
    ] {
        assert_eq!(read_name(name).as_deref(), Some(shown), "{name:?}");
    }
    for c in "\u{61c}\u{200e}\u{200f}\u{202a}\u{202b}\u{202c}\u{202d}\u{202e}\u{2066}\u{2067}\u{2068}\u{2069}"
        .chars()
    {
        assert_eq!(read_name(&format!("a{c}b")).as_deref(), Some("ab"), "{c:?}");
    }
}

#[test]
fn a_long_display_name_is_cut() {
    let longest = "가".repeat(MAX_DISPLAY_NAME_CHARS);
    assert_eq!(read_name(&longest).as_ref(), Some(&longest));
    assert_eq!(read_name(&format!("{longest}나")).as_ref(), Some(&longest));
    // Characters that are left out do not count, and the cut leaves no space at the end.
    assert_eq!(read_name(&format!("\u{202e}\n{longest}")), Some(longest));
    let before_space = "a".repeat(MAX_DISPLAY_NAME_CHARS - 1);
    let name = format!("{before_space} b");
    assert_eq!(read_name(&name), Some(before_space));
}

#[test]
fn a_display_name_with_nothing_to_show_is_none() {
    for name in [
        "",
        " ",
        "\u{3000}",
        "\r\n\t",
        "\u{202e}\u{2069}",
        "\0 \u{200f}\n",
    ] {
        assert_eq!(read_name(name), None, "{name:?}");
    }
}

/// JSON can write half of a surrogate pair, which is no character.
#[test]
fn a_display_name_with_an_unpaired_surrogate_is_read() {
    let account = r#"{"display_name":"a\ud83d b","login_provider":"github"}"#;
    let name = read_account(account).unwrap().display_name.unwrap();
    assert!(
        name.starts_with("a\u{fffd}") && name.ends_with(" b"),
        "{name}"
    );
    let account = r#"{"display_name":"\ud83d\ude00","login_provider":"github"}"#;
    let name = read_account(account).unwrap().display_name;
    assert_eq!(name.as_deref(), Some("😀"));
}

#[test]
fn debug_does_not_show_the_display_name() {
    let body = overview(plain(1), [5, 2, 1], [false, true, true]);
    let server = TestServer::script(vec![json(200, body)]);
    let overview = server.client().overview(&access()).unwrap();
    assert_eq!(overview.account.display_name.as_deref(), Some("mina"));
    for text in [format!("{overview:?}"), format!("{overview:#?}")] {
        assert!(text.contains("Github"), "{text}");
        assert!(!text.contains("mina"), "{text}");
    }
}

#[test]
fn slot_is_read() {
    let empty =
        value!({ "slot": 2, "generation": 3, "key_epoch": 1, "saved_at": null, "payload": null });
    let mut absent = empty.clone();
    absent.as_object_mut().unwrap().remove("payload");
    let mut unpadded = empty.clone();
    unpadded["payload"] = value!("AA");
    let server = TestServer::script(vec![
        json(
            200,
            value!({ "slot": 1, "generation": 5, "key_epoch": 1,
                     "saved_at": "2026-12-23T09:30:00Z", "payload": "AP/+" }),
        ),
        json(200, &empty),
        json(200, &empty),
        json(200, absent),
        json(200, unpadded),
    ]);
    let client = server.client();
    let full = client.read_slot(&access(), slot(1)).unwrap();
    assert_eq!(full.payload.as_deref(), Some(&[0, 0xff, 0xfe][..]));
    assert_eq!((full.generation, full.key_epoch), (5, 1));
    let read = client.read_slot(&access(), slot(2)).unwrap();
    assert_eq!((read.payload, read.saved_at), (None, None));
    // The answer for another slot, an absent payload and bad Base64 are not an empty slot.
    assert!(is_unreadable(client.read_slot(&access(), slot(1))));
    assert!(is_unreadable(client.read_slot(&access(), slot(2))));
    assert!(is_unreadable(client.read_slot(&access(), slot(2))));
    assert_eq!(server.lines()[1], "GET /api/v1/me/settings/slots/2");
}

#[test]
fn key_state_limit_counts_the_bytes_as_sent() {
    let state = |filler: &str| format!(r#"{{"v":1, "mode":"plain","key_epoch":1{filler}}}"#);
    let spaces = |total: usize| state(&" ".repeat(total - state("").len()));
    // Six bytes on the wire for each character.
    let escapes = |total: usize| {
        let room = total - state(r#","x":"""#).len();
        let text = "\\u0061".repeat(room / 6) + &"a".repeat(room % 6);
        state(&format!(r#","x":"{text}""#))
    };
    let fill: [&dyn Fn(usize) -> String; 2] = [&spaces, &escapes];
    for fill in fill {
        for (size, accepted) in [
            (MAX_KEY_STATE_BYTES, true),
            (MAX_KEY_STATE_BYTES + 1, false),
        ] {
            let text = fill(size);
            assert_eq!(text.len(), size);
            let body = overview(value!("KEY-STATE"), [5, 2, 1], [false, true, true])
                .to_string()
                .replace("\"KEY-STATE\"", &text);
            let server = TestServer::script(vec![json(200, body)]);
            let result = server.client().overview(&access());
            assert_eq!(result.is_ok(), accepted, "{size}");
            match result {
                Ok(overview) => assert_eq!(overview.key_epoch(), 1),
                result => assert!(is_unreadable(result)),
            }
        }
    }
}

#[test]
fn a_key_state_inside_a_string_is_not_accepted() {
    let hidden = value!({ "$serde_json::private::RawValue": plain(1).to_string() });
    let used = |state| json(200, overview(state, [5, 2, 1], [false, true, true]));
    let server = TestServer::script(vec![used(hidden), used(plain(1))]);
    assert!(is_unreadable(server.client().overview(&access())));
    let accepted = server.client().overview(&access()).unwrap();
    assert_eq!(accepted.key_state, Some(plain(1)));
}

/// The dev-dependencies turn on the `raw_value` feature of `serde_json`, as another crate of an app
/// may do. `serde_json` then takes such an object for the value in the string.
#[test]
fn values_inside_a_string_are_not_accepted_at_any_depth() {
    const KEY: &str = "$serde_json::private::RawValue";
    let hidden = |value: &Value| value!({ KEY: value.to_string() });
    let read: Value = serde_json::from_str(&hidden(&value!([1])).to_string()).unwrap();
    assert_eq!(read, value!([1]), "the feature is on");

    let mut good = overview(plain(1), [5, 2, 1], [false, true, true]);
    good["key_state"]["password_wrap"] = value!({ "nonce": "AAAA" });
    good["key_state"]["unknown"] = value!([KEY, { "a": [hidden(&value!(1)).to_string(), 1.5] }]);
    good["unknown"] = value!([{ "a": [1] }]);
    let mut bodies = Vec::new();
    for pointer in [
        "",
        "/account_revision",
        "/key_state",
        "/key_state/key_epoch",
        "/key_state/password_wrap",
        "/key_state/password_wrap/nonce",
        "/key_state/unknown/1",
        "/key_state/unknown/1/a/1",
        "/slots/1",
        "/unknown/0/a/0",
    ] {
        let mut body = good.clone();
        let value = body.pointer_mut(pointer).unwrap();
        *value = hidden(value);
        bodies.push(body.to_string());
    }
    // Written with an escape, and not as the first key.
    bodies.push(bodies[4].replace('$', "\\u0024"));
    let mut second = good.clone();
    second["key_state"]["password_wrap"] = value!({ "#": 1, KEY: "1" });
    bodies.push(second.to_string());
    for body in bodies {
        let server = TestServer::script(vec![json(200, &body)]);
        assert!(is_unreadable(server.client().overview(&access())), "{body}");
    }

    let server = TestServer::script(vec![json(200, &good)]);
    let accepted = server.client().overview(&access()).unwrap();
    assert_eq!(accepted.key_state.as_ref(), Some(&good["key_state"]));
}

/// The key of the `arbitrary_precision` feature of `serde_json`, which is off here.
#[test]
fn numbers_inside_a_string_are_not_accepted_at_any_depth() {
    let number = value!({ "$serde_json::private::Number": "1" });
    let mut good = overview(plain(1), [5, 2, 1], [false, true, true]);
    good["key_state"]["unknown"] = value!([0, { "a": [1] }]);
    good["unknown"] = value!([1]);
    let server = TestServer::script(vec![json(200, &good)]);
    assert!(server.client().overview(&access()).is_ok());
    for pointer in [
        "",
        "/account_revision",
        "/key_state",
        "/key_state/key_epoch",
        "/key_state/unknown/1/a/0",
        "/slots/1/size",
        "/unknown/0",
    ] {
        let mut body = good.clone();
        *body.pointer_mut(pointer).unwrap() = number.clone();
        let server = TestServer::script(vec![json(200, &body)]);
        assert!(is_unreadable(server.client().overview(&access())), "{body}");
    }
}

#[test]
fn a_key_state_the_parser_cannot_read_is_not_accepted() {
    let with = |unknown: &str| {
        overview(value!("KEY-STATE"), [5, 2, 1], [false, true, true])
            .to_string()
            .replace(
                "\"KEY-STATE\"",
                &format!(r#"{{"v":1,"mode":"plain","key_epoch":1,"x":{unknown}}}"#),
            )
    };
    // The response and the key state are two levels themselves.
    let nested = |levels: usize| "[".repeat(levels - 2) + &"]".repeat(levels - 2);
    for (unknown, accepted) in [
        (nested(127), true),
        (nested(128), false),
        (r#""\ud83d\ude00""#.to_owned(), true),
        (r#""\ud83d""#.to_owned(), false),
        (r#""\ude00""#.to_owned(), false),
        (r#"{"\ud83d":1}"#.to_owned(), false),
    ] {
        let server = TestServer::script(vec![json(200, with(&unknown))]);
        let result = server.client().overview(&access());
        assert_eq!(result.is_ok(), accepted, "{unknown}");
        assert!(accepted || is_unreadable(result), "{unknown}");
    }
}

#[test]
fn contradictory_slots_are_not_accepted() {
    let time = "2026-12-23T09:30:00Z";
    let server = TestServer::script(
        [
            value!({ "slot": 1, "generation": 5, "key_epoch": 1, "saved_at": null, "payload": "AP/+" }),
            value!({ "slot": 1, "generation": 5, "key_epoch": 1, "saved_at": time, "payload": null }),
            value!({ "slot": 1, "generation": 0, "key_epoch": 1, "saved_at": null, "payload": null }),
            value!({ "slot": 1, "generation": 1, "key_epoch": 0, "saved_at": null, "payload": null }),
            value!([1, 5, 1, time, "AP/+"]),
        ]
        .map(|body| json(200, body))
        .into(),
    );
    for _ in 0..5 {
        assert!(is_unreadable(server.client().read_slot(&access(), slot(1))));
    }
    assert_eq!(server.lines().len(), 5);
}

#[test]
fn array_responses_are_not_a_success() {
    let server = TestServer::script(vec![json(200, "[6]"), json(200, "[6]")]);
    let save = SlotSave::new(account(), slot(1), 5, 1, vec![1]).unwrap();
    assert!(is_unreadable(server.client().save_slot(&access(), &save)));
    assert!(is_unreadable(server.client().clear_slot(
        &access(),
        slot(1),
        5
    )));
}

#[test]
fn commit_has_to_raise_the_account_revision() {
    for (revision, accepted) in [(0, false), (6, false), (7, true), (9, true)] {
        let mut body = commit(2);
        body["account_revision"] = value!(revision);
        let server = TestServer::script(vec![json(200, body)]);
        let result = server
            .client()
            .replace_key_state(&access(), &change(plain(2)));
        assert_eq!(result.is_ok(), accepted, "{revision}");
        assert!(accepted || is_unreadable(result));
    }
}

#[test]
fn largest_slot_round_trips() {
    use base64::Engine as _;
    let payload = vec![7u8; MAX_PAYLOAD_BYTES];
    let text = base64::engine::general_purpose::STANDARD.encode(&payload);
    let server = TestServer::script(vec![
        json(200, value!({ "generation": 1 })),
        json(
            200,
            value!({ "slot": 1, "generation": 1, "key_epoch": 1, "saved_at": "x", "payload": text }),
        ),
    ]);
    let save = SlotSave::new(account(), slot(1), 0, 1, payload.clone()).unwrap();
    assert_eq!(server.client().save_slot(&access(), &save), Ok(1));
    let read = server.client().read_slot(&access(), slot(1)).unwrap();
    assert!(read.payload == Some(payload));
}

#[test]
fn save_and_clear_send_the_expected_generation() {
    let server = TestServer::script(vec![
        json(200, value!({ "generation": 6 })),
        json(200, value!({ "generation": 7 })),
        json(200, value!({ "generation": 9 })),
    ]);
    let client = server.client();
    let save = SlotSave::new(account(), slot(1), 5, 1, vec![0, 0xff, 0xfe]).unwrap();
    assert_eq!(client.save_slot(&access(), &save), Ok(6));
    assert_eq!(client.clear_slot(&access(), slot(1), 6), Ok(7));
    // A new generation is always the expected one + 1.
    assert!(is_unreadable(client.clear_slot(&access(), slot(1), 7)));

    let requests = server.requests();
    assert_eq!(requests[0].line(), "PUT /api/v1/me/settings/slots/1");
    assert_eq!(requests[0].header("if-match"), Some("\"5\""));
    assert_eq!(requests[0].header("content-type"), Some("application/json"));
    assert_eq!(
        requests[0].json(),
        value!({ "payload": "AP/+", "key_epoch": 1, "request_id": save.request_id().to_string() })
    );
    assert_eq!(save.request_id().get_version_num(), 4);
    assert_eq!(requests[1].line(), "DELETE /api/v1/me/settings/slots/1");
    assert_eq!(requests[1].header("if-match"), Some("\"6\""));
    assert!(requests[1].body.is_empty());
}

#[test]
fn key_state_change_sends_all_slots() {
    let server = TestServer::script(vec![json(200, commit(2)), json(200, commit(3))]);
    let change = change(plain(2));
    let result = server.client().replace_key_state(&access(), &change);
    assert_eq!(result.unwrap().generations, [6, 3, 2]);
    assert!(is_unreadable(
        server.client().replace_key_state(&access(), &change)
    ));
    let request = &server.requests()[0];
    assert_eq!(request.line(), "PUT /api/v1/me/settings/key-state");
    assert_eq!(request.header("if-match"), None);
    assert_eq!(
        request.json(),
        value!({
            "expected_account_revision": 6,
            "key_state": plain(2),
            "slots": [
                { "slot": 1, "expected_generation": 5, "payload": "b25l" },
                { "slot": 2, "expected_generation": 2, "payload": null },
                { "slot": 3, "expected_generation": 1, "payload": null }
            ],
            "request_id": change.request_id().to_string()
        })
    );
}

#[test]
fn problems_are_typed_with_the_next_step() {
    use NextStep::{DoNotRetry, ReadAgain, RefreshToken};
    for (status, code, next) in [
        (400, "invalid_request", DoNotRetry),
        (400, "invalid_if_match", DoNotRetry),
        (401, "unauthorized", RefreshToken),
        (403, "forbidden", DoNotRetry),
        (404, "not_found", DoNotRetry),
        (409, "key_epoch_mismatch", ReadAgain),
        (409, "account_revision_mismatch", ReadAgain),
        (409, "slot_generation_mismatch", ReadAgain),
        (409, "request_id_reused", DoNotRetry),
        (412, "slot_generation_mismatch", ReadAgain),
        (413, "payload_too_large", DoNotRetry),
        (428, "if_match_required", DoNotRetry),
        // The status decides for a code this version does not know.
        (409, "brand_new", ReadAgain),
        (401, "brand_new", RefreshToken),
    ] {
        let server = TestServer::script(vec![problem(status, code)]);
        let error = server.client().overview(&access()).unwrap_err();
        assert_eq!(error.next_step(), next, "{status} {code}");
        match error {
            ApiError::Refused(p) => {
                assert_eq!(p.status, status);
                let parsed = p.code.unwrap();
                assert_eq!(parsed.as_str(), code);
                assert_eq!(matches!(parsed, ProblemCode::Other(_)), code == "brand_new");
                assert_eq!(p.title.as_deref(), Some("T"));
            }
            other => panic!("{other:?}"),
        }
    }
}

#[test]
fn an_unsupported_media_type_needs_no_code() {
    let bodies = ["", "Unsupported Media Type", r#"{"status":415}"#];
    let server = TestServer::script(bodies.map(|body| json(415, body)).into());
    let save = SlotSave::new(account(), slot(1), 5, 1, vec![1]).unwrap();
    for _ in bodies {
        let error = server.client().save_slot(&access(), &save).unwrap_err();
        assert_eq!(error.next_step(), NextStep::DoNotRetry);
        let ApiError::Refused(p) = error else {
            panic!("{error:?}");
        };
        assert_eq!((p.status, p.code), (415, None));
    }
}

#[test]
fn the_type_of_a_problem_does_not_matter() {
    let mut body = serde_json::json!({ "status": 409, "code": "request_id_reused" });
    let mut errors = Vec::new();
    for kind in [
        None,
        Some("about:blank".into()),
        Some("https://hub.example.test/problems/key-epoch-mismatch".into()),
        Some(serde_json::json!(7)),
    ] {
        if let Some(kind) = kind {
            body["type"] = kind;
        }
        let server = TestServer::script(vec![json(409, &body)]);
        errors.push(server.client().overview(&access()).unwrap_err());
    }
    for error in errors {
        assert_eq!(error.next_step(), NextStep::DoNotRetry);
        let ApiError::Refused(p) = error else {
            panic!("{error:?}");
        };
        assert_eq!(p.code, Some(ProblemCode::RequestIdReused));
    }
}

#[test]
fn overload_and_lost_responses_are_transient() {
    let server = TestServer::script(vec![
        Reply::Send {
            status: 429,
            headers: vec![("Retry-After", "12".into())],
            body: String::new(),
        },
        problem(503, "x"),
        Reply::Drop,
        json(204, ""),
    ]);
    let client = server.client();
    let next = || client.overview(&access()).unwrap_err().next_step();
    let after = Some(Duration::from_secs(12));
    assert_eq!(next(), NextStep::RetryLater { after });
    let confirm = NextStep::ConfirmOutcome { after: None };
    assert_eq!([next(), next(), next()], [confirm; 3]);
}

#[test]
fn a_rate_limit_needs_no_readable_body() {
    let (replies, waits): (Vec<_>, Vec<_>) = rate_limited().into_iter().unzip();
    let server = TestServer::script(replies);
    let client = server.client();
    for after in waits {
        let error = client.overview(&access()).unwrap_err();
        assert_eq!(error.next_step(), NextStep::RetryLater { after });
        let ApiError::Transient(t) = error else {
            panic!("{error:?}");
        };
        assert_eq!((t.kind, t.status), (TransientKind::RateLimited, Some(429)));
        assert_eq!(t.retry_after, after);
    }
}

#[test]
fn redirects_are_not_followed() {
    let target = TestServer::script(vec![json(200, "{}")]);
    let location = target.url().to_owned();
    let server = TestServer::new(move |_, _| Reply::Send {
        status: 307,
        headers: vec![("Location", location.clone())],
        body: String::new(),
    });
    match server.client().overview(&access()) {
        Err(ApiError::Transient(t)) => {
            assert_eq!((t.kind, t.status), (TransientKind::Unreadable, Some(307)));
            assert!(t.outcome_unknown());
        }
        other => panic!("{other:?}"),
    }
    assert_eq!((server.lines().len(), target.lines().len()), (1, 0));
}

#[test]
fn values_out_of_range_are_not_sent() {
    let server = TestServer::script(vec![]);
    let client = server.client();
    let save = |generation, epoch, payload| {
        client.save_slot(
            &access(),
            &SlotSave::new(account(), slot(1), generation, epoch, payload).unwrap(),
        )
    };
    fn input<T>(e: InvalidInput) -> Result<T, ApiError> {
        Err(ApiError::Input(e))
    }
    assert_eq!(save(0, 1, vec![]), input(InvalidInput::EmptyPayload));
    assert_eq!(
        save(0, 1, vec![0; MAX_PAYLOAD_BYTES + 1]),
        input(InvalidInput::PayloadTooLarge)
    );
    assert_eq!(save(MAX_COUNTER, 1, vec![0]), input(InvalidInput::Counter));
    assert_eq!(
        save(0, MAX_COUNTER + 1, vec![0]),
        input(InvalidInput::Counter)
    );
    let replace = |state| {
        client
            .replace_key_state(&access(), &change(state))
            .map(drop)
    };
    assert_eq!(replace(plain(0)), input(InvalidInput::KeyState));
    assert_eq!(replace(Value::Null), input(InvalidInput::KeyState));
    assert_eq!(
        replace(value!({ "key_epoch": 2, "x": "a".repeat(MAX_KEY_STATE_BYTES) })),
        input(InvalidInput::KeyStateTooLarge)
    );
    assert_eq!(
        client.overview(&AccessToken::new("a\nb".into())).map(drop),
        input(InvalidInput::AccessToken)
    );
    assert_eq!(SlotId::new(0), Err(InvalidInput::Slot));
    assert_eq!(SlotId::new(4), Err(InvalidInput::Slot));
    assert_eq!(server.lines().len(), 0);
}

#[test]
fn debug_does_not_show_contents() {
    let save = SlotSave::new(account(), slot(1), 0, 1, b"secret".to_vec()).unwrap();
    assert!(format!("{save:?}").contains("payload_len: 6"));
    let state = value!({ "key_epoch": 2, "password_wrap": { "ct": "wrapped" } });
    assert!(!format!("{:?}", change(state)).contains("wrapped"));
}
