//! Runs the test vectors of the envelope (docs/spec/envelope.md) through the bindings. The README next
//! to the files describes them.

use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};
use tasty_account_envelope as core;

use crate::*;

macro_rules! load {
    ($name:literal) => {
        serde_json::from_str::<Value>(include_str!(concat!(
            "../../tasty-account-envelope/tests/vectors/",
            $name
        )))
        .unwrap()
    };
}

/// The cases of a list. An empty list would pass without testing anything.
fn cases<'a>(file: &'a Value, pointer: &str) -> &'a [Value] {
    let list = file.pointer(pointer).unwrap().as_array().unwrap();
    assert!(!list.is_empty(), "no cases in {pointer}");
    list
}

fn text(case: &Value, key: &str) -> String {
    case[key].as_str().unwrap().to_owned()
}

fn unhex(case: &Value, key: &str) -> Vec<u8> {
    let digits = text(case, key);
    assert!(digits.len().is_multiple_of(2));
    (0..digits.len() / 2)
        .map(|i| u8::from_str_radix(&digits[2 * i..2 * i + 2], 16).unwrap())
        .collect()
}

fn error_name(error: &EnvelopeFailure) -> &'static str {
    use EnvelopeFailure as F;
    match error {
        F::Truncated => "truncated",
        F::UnknownMagic => "unknown_magic",
        F::UnsupportedEnvelopeVersion { .. } => "unsupported_envelope_version",
        F::SlotModeMismatch { .. } => "slot_mode_mismatch",
        F::AuthenticationFailed => "authentication_failed",
        F::KdfParamsOutOfRange => "kdf_params_out_of_range",
        F::InvalidKeyState { .. } => "invalid_key_state",
        F::UnsupportedKeyStateVersion { .. } => "unsupported_key_state_version",
        F::UnknownMode => "unknown_mode",
        F::UnsupportedKdf => "unsupported_kdf",
        F::CounterOutOfRange => "counter_out_of_range",
        F::InvalidRecoveryKey { problem } => match problem {
            RecoveryKeyProblem::Length => "length",
            RecoveryKeyProblem::UnknownCharacter => "unknown_character",
            RecoveryKeyProblem::FirstCharacter => "first_character",
            RecoveryKeyProblem::Checksum => "checksum",
            RecoveryKeyProblem::Other => panic!("no name for {error:?}"),
        },
        other => panic!("no name for {other:?}"),
    }
}

fn slot_input(case: &Value) -> (SlotKey, SlotContext) {
    let key = match text(case, "mode").as_str() {
        "encrypted" => SlotKey::Encrypted {
            key: DataKey::from_bytes(unhex(case, "data_key")).unwrap(),
        },
        "plain" => SlotKey::Plain,
        other => panic!("unknown mode {other}"),
    };
    let context = SlotContext {
        account_id: text(case, "account_id"),
        slot: case["slot"].as_u64().unwrap().try_into().unwrap(),
        key_epoch: case["key_epoch"].as_u64().unwrap(),
        generation: case["generation"].as_u64().unwrap(),
    };
    (key, context)
}

#[test]
fn slot() {
    let file = load!("slot.json");
    for case in cases(&file, "/valid") {
        let (key, context) = slot_input(case);
        let document = unhex(case, "document");
        let opened = open_slot(key.clone(), context.clone(), unhex(case, "bytes"));
        assert_eq!(opened, Ok(document.clone()), "{case}");
        // The nonce is new every time, so the sealed bytes are compared by opening them.
        let sealed = seal_slot(key.clone(), context.clone(), document.clone()).unwrap();
        assert_eq!(sealed.len(), unhex(case, "bytes").len());
        assert_eq!(open_slot(key, context, sealed), Ok(document), "{case}");
    }
    for case in cases(&file, "/invalid") {
        let (key, context) = slot_input(case);
        let error = open_slot(key, context, unhex(case, "bytes")).unwrap_err();
        assert_eq!(error_name(&error), text(case, "error"), "{case}");
    }
}

#[test]
fn key_state() {
    let file = load!("key_state.json");
    for case in cases(&file, "/valid") {
        let json = &case["key_state"];
        let state = KeyState::parse(json.to_string()).unwrap();
        assert_eq!(state.mode().to_string(), text(json, "mode"));
        assert_eq!(Some(state.key_epoch()), json["key_epoch"].as_u64());
        let written: Value = serde_json::from_str(&state.json()).unwrap();
        for (key, value) in written.as_object().unwrap() {
            assert_eq!(value, &json[key], "{case}");
        }
    }
    for case in cases(&file, "/invalid") {
        let error = KeyState::parse(case["key_state"].to_string()).unwrap_err();
        assert_eq!(error_name(&error), text(case, "error"), "{case}");
    }
}

/// A key state with the lock of the case. The other lock and, for a recovery key, the Argon2id
/// parameters are valid but meaningless.
fn state_with(case: &Value, lock: &str) -> Arc<KeyState> {
    let base64 = |key: &str| STANDARD.encode(unhex(case, key));
    let filler = json!({ "nonce": STANDARD.encode([0; 24]), "ct": STANDARD.encode([0; 48]) });
    let mut kdf = json!({
        "alg": "argon2id", "version": 19, "m_kib": 65536, "t": 3, "p": 1,
        "salt": STANDARD.encode([0; 16]),
    });
    if lock == "password_wrap" {
        for key in ["m_kib", "t", "p"] {
            kdf[key] = case[key].clone();
        }
        kdf["salt"] = base64("salt").into();
    }
    let mut state = json!({
        "v": 1, "mode": "encrypted", "key_epoch": case["key_epoch"],
        "kdf": kdf, "password_wrap": filler, "recovery_wrap": filler,
    });
    state[lock] = json!({ "nonce": base64("nonce"), "ct": base64("ct") });
    KeyState::parse(state.to_string()).unwrap()
}

/// Runs the cases of both lists, in which a key state is unlocked.
fn check_lock(
    file: &Value,
    list: &str,
    unlock: impl Fn(&Value) -> Result<Arc<DataKey>, EnvelopeFailure>,
) {
    for case in cases(file, &format!("{list}/valid")) {
        let key = unlock(case).unwrap();
        assert_eq!(key.export_bytes(), unhex(case, "data_key"), "{case}");
    }
    for case in cases(file, &format!("{list}/invalid")) {
        let error = unlock(case).unwrap_err();
        assert_eq!(error_name(&error), text(case, "error"), "{case}");
    }
}

#[test]
fn password() {
    let file = load!("password.json");
    let typed = |case: &Value| SharePassword::from_utf8(unhex(case, "password")).unwrap();
    check_lock(&file, "", |case| {
        state_with(case, "password_wrap")
            .unlock_with_password(text(case, "account_id"), typed(case))
    });
    for case in cases(&file, "/new_password") {
        let accepted = typed(case).check_new().is_ok();
        assert_eq!(Some(accepted), case["accepted"].as_bool(), "{case}");
    }
}

#[test]
fn recovery_key() {
    let file = load!("recovery.json");
    let parse = |case: &Value| RecoveryKey::parse(text(case, "text").into_bytes());
    // The bindings take a recovery key as text only.
    let from_bytes = |case: &Value| {
        let bytes: [u8; 16] = unhex(case, "recovery_key").try_into().unwrap();
        RecoveryKey::wrap(core::RecoveryKey::from_bytes(&bytes))
    };
    check_lock(&file, "/wrap", |case| {
        let key = RecoveryKey::parse(from_bytes(case).notation()).unwrap();
        state_with(case, "recovery_wrap").unlock_with_recovery_key(text(case, "account_id"), key)
    });
    for case in cases(&file, "/notation") {
        let written = text(case, "text").into_bytes();
        assert_eq!(from_bytes(case).notation(), written, "{case}");
        assert_eq!(parse(case).unwrap().notation(), written, "{case}");
    }
    for case in cases(&file, "/typed") {
        let expected = from_bytes(case).notation();
        assert_eq!(parse(case).unwrap().notation(), expected, "{case}");
    }
    for case in cases(&file, "/refused") {
        let error = parse(case).unwrap_err();
        assert_eq!(error_name(&error), text(case, "error"), "{case}");
    }
}
