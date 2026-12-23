//! Runs the test vectors in this directory against the crate. README.md describes the files.

mod generate;

use std::path::{Path, PathBuf};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use generate::hex;
use serde_json::{Value, json};
use tasty_account_envelope::{
    AccountId, DataKey, Error, Generation, KeyEpoch, KeyState, Mode, Password, RandomError,
    RandomSource, RecoveryKey, RecoveryKeyError, SlotContext, SlotKey, SlotNumber, open_slot,
    seal_slot,
};

/// Hands out fixed bytes in order.
struct Fixed(Vec<u8>);

impl RandomSource for Fixed {
    fn fill(&mut self, buf: &mut [u8]) -> Result<(), RandomError> {
        if buf.len() > self.0.len() {
            return Err(RandomError);
        }
        let rest = self.0.split_off(buf.len());
        buf.copy_from_slice(&self.0);
        self.0 = rest;
        Ok(())
    }
}

fn path(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/vectors")
        .join(name)
}

fn load(name: &str) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path(name)).unwrap()).unwrap()
}

/// The cases of a list. An empty list would pass without testing anything.
fn cases<'a>(file: &'a Value, pointer: &str) -> &'a [Value] {
    let list = file.pointer(pointer).unwrap().as_array().unwrap();
    assert!(!list.is_empty(), "no cases in {pointer}");
    list
}

fn text<'a>(case: &'a Value, key: &str) -> &'a str {
    case[key]
        .as_str()
        .unwrap_or_else(|| panic!("no {key} in {case}"))
}

fn number(case: &Value, key: &str) -> u64 {
    case[key].as_u64().unwrap()
}

fn unhex(case: &Value, key: &str) -> Vec<u8> {
    let digits = text(case, key);
    assert!(digits.len().is_multiple_of(2));
    (0..digits.len() / 2)
        .map(|i| u8::from_str_radix(&digits[2 * i..2 * i + 2], 16).unwrap())
        .collect()
}

fn array<const N: usize>(case: &Value, key: &str) -> [u8; N] {
    unhex(case, key).try_into().unwrap()
}

fn error_name(error: &Error) -> &'static str {
    match error {
        Error::Truncated => "truncated",
        Error::UnknownMagic => "unknown_magic",
        Error::UnsupportedEnvelopeVersion(_) => "unsupported_envelope_version",
        Error::SlotModeMismatch { .. } => "slot_mode_mismatch",
        Error::AuthenticationFailed => "authentication_failed",
        Error::KdfParamsOutOfRange => "kdf_params_out_of_range",
        Error::InvalidKeyState(_) => "invalid_key_state",
        Error::UnsupportedKeyStateVersion(_) => "unsupported_key_state_version",
        Error::UnknownMode => "unknown_mode",
        Error::UnsupportedKdf => "unsupported_kdf",
        Error::CounterOutOfRange => "counter_out_of_range",
        other => panic!("no name for {other:?}"),
    }
}

#[test]
fn the_files_are_what_the_generator_makes() {
    for (name, generated) in generate::all() {
        assert!(load(name) == generated, "{name} differs");
    }
}

/// Writes the files. Only for new cases: existing vectors must not change unless the format does.
#[test]
#[ignore = "overwrites the vector files"]
fn write_the_files() {
    for (name, generated) in generate::all() {
        let text = serde_json::to_string_pretty(&generated).unwrap() + "\n";
        std::fs::write(path(name), text).unwrap();
    }
}

fn slot_context(case: &Value) -> SlotContext {
    SlotContext {
        account_id: text(case, "account_id").parse().unwrap(),
        slot: SlotNumber::try_from(number(case, "slot") as u8).unwrap(),
        key_epoch: KeyEpoch::new(number(case, "key_epoch")).unwrap(),
        generation: Generation::new(number(case, "generation")).unwrap(),
    }
}

fn with_slot_key<T>(case: &Value, f: impl FnOnce(SlotKey<'_>) -> T) -> T {
    match text(case, "mode") {
        "encrypted" => f(SlotKey::Encrypted(&DataKey::from_bytes(&array(
            case, "data_key",
        )))),
        "plain" => f(SlotKey::Plain),
        other => panic!("unknown mode {other}"),
    }
}

#[test]
fn slot() {
    let file = load("slot.json");
    for case in cases(&file, "/valid") {
        let context = slot_context(case);
        let bytes = unhex(case, "bytes");
        let document = unhex(case, "document");
        let mut random = Fixed(match case.get("nonce") {
            Some(_) => unhex(case, "nonce"),
            None => Vec::new(),
        });
        with_slot_key(case, |key| {
            assert_eq!(
                open_slot(key, &context, &bytes).as_ref(),
                Ok(&document),
                "{case}"
            );
            let sealed = seal_slot(key, &context, &document, &mut random);
            assert_eq!(sealed, Ok(bytes), "{case}");
        });
        assert!(random.0.is_empty());
    }
    for case in cases(&file, "/invalid") {
        let opened = with_slot_key(case, |key| {
            open_slot(key, &slot_context(case), &unhex(case, "bytes"))
        });
        assert_eq!(
            error_name(&opened.unwrap_err()),
            text(case, "error"),
            "{case}"
        );
    }
}

fn wrap_json(case: &Value) -> Value {
    json!({
        "nonce": STANDARD.encode(unhex(case, "nonce")),
        "ct": STANDARD.encode(unhex(case, "ct")),
    })
}

/// A key state with the lock of the case. The other lock and, without one in the case, the
/// Argon2id parameters are filled with valid but meaningless values.
fn state_with(case: &Value, lock: &str) -> KeyState {
    let filler = json!({ "nonce": STANDARD.encode([0; 24]), "ct": STANDARD.encode([0; 48]) });
    let kdf = if lock == "password_wrap" {
        json!({
            "alg": "argon2id", "version": 19,
            "m_kib": case["m_kib"], "t": case["t"], "p": case["p"],
            "salt": STANDARD.encode(unhex(case, "salt")),
        })
    } else {
        json!({
            "alg": "argon2id", "version": 19, "m_kib": 65536, "t": 3, "p": 1,
            "salt": STANDARD.encode([0; 16]),
        })
    };
    let mut state = json!({
        "v": 1, "mode": "encrypted", "key_epoch": case["key_epoch"],
        "kdf": kdf, "password_wrap": filler, "recovery_wrap": filler,
    });
    state[lock] = wrap_json(case);
    KeyState::from_json(&state.to_string()).unwrap()
}

fn unlock_with_password(case: &Value) -> Result<String, Error> {
    let account: AccountId = text(case, "account_id").parse().unwrap();
    let password = String::from_utf8(unhex(case, "password")).unwrap();
    state_with(case, "password_wrap")
        .unlock_with_password(&account, &Password::new(&password))
        .map(|key| hex(key.as_bytes()))
}

#[test]
fn password_lock() {
    let file = load("password.json");
    for case in cases(&file, "/valid") {
        let unlocked = unlock_with_password(case);
        assert_eq!(unlocked.as_deref(), Ok(text(case, "data_key")), "{case}");
    }
    for case in cases(&file, "/invalid") {
        let error = unlock_with_password(case).unwrap_err();
        assert_eq!(error_name(&error), text(case, "error"), "{case}");
    }
}

#[test]
fn new_password_length() {
    for case in cases(&load("password.json"), "/new_password") {
        let password = String::from_utf8(unhex(case, "password")).unwrap();
        let accepted = Password::new(&password).check_new().is_ok();
        assert_eq!(accepted, case["accepted"].as_bool().unwrap(), "{case}");
    }
}

fn unlock_with_recovery_key(case: &Value) -> Result<String, Error> {
    let account: AccountId = text(case, "account_id").parse().unwrap();
    let key = RecoveryKey::from_bytes(&array(case, "recovery_key"));
    state_with(case, "recovery_wrap")
        .unlock_with_recovery_key(&account, &key)
        .map(|key| hex(key.as_bytes()))
}

#[test]
fn recovery_key_lock() {
    let file = load("recovery.json");
    for case in cases(&file, "/wrap/valid") {
        let unlocked = unlock_with_recovery_key(case);
        assert_eq!(unlocked.as_deref(), Ok(text(case, "data_key")), "{case}");
    }
    for case in cases(&file, "/wrap/invalid") {
        let error = unlock_with_recovery_key(case).unwrap_err();
        assert_eq!(error_name(&error), text(case, "error"), "{case}");
    }
}

#[test]
fn recovery_key_notation() {
    let file = load("recovery.json");
    let parse = |case: &Value| RecoveryKey::parse(text(case, "text"));
    for case in cases(&file, "/notation") {
        let key = RecoveryKey::from_bytes(&array(case, "recovery_key"));
        assert_eq!(key.to_text().as_str(), text(case, "text"));
        assert_eq!(parse(case).unwrap().as_bytes(), key.as_bytes(), "{case}");
    }
    for case in cases(&file, "/typed") {
        let key = parse(case).unwrap_or_else(|e| panic!("{e} in {case}"));
        assert_eq!(hex(key.as_bytes()), text(case, "recovery_key"), "{case}");
    }
    for case in cases(&file, "/refused") {
        let error = match parse(case).unwrap_err() {
            RecoveryKeyError::Length => "length",
            RecoveryKeyError::UnknownCharacter => "unknown_character",
            RecoveryKeyError::FirstCharacter => "first_character",
            RecoveryKeyError::Checksum => "checksum",
            other => panic!("no name for {other:?}"),
        };
        assert_eq!(error, text(case, "error"), "{case}");
    }
}

#[test]
fn key_state() {
    let file = load("key_state.json");
    for case in cases(&file, "/valid") {
        let json = &case["key_state"];
        let state = KeyState::from_json(&json.to_string()).unwrap();
        assert_eq!(state.mode().as_str(), text(json, "mode"));
        assert_eq!(state.key_epoch().get(), number(json, "key_epoch"));
        let written: Value = serde_json::from_str(&state.to_json()).unwrap();
        // What is written has every known key with the same value, and nothing else.
        let mut known = json.clone();
        let map = known.as_object_mut().unwrap();
        map.remove("later");
        if state.mode() == Mode::Plain {
            map.remove("kdf");
        }
        assert_eq!(written, known);
    }
    for case in cases(&file, "/invalid") {
        let error = KeyState::from_json(&case["key_state"].to_string()).unwrap_err();
        assert_eq!(error_name(&error), text(case, "error"), "{case}");
    }
}

/// The locks this crate makes with the fixed random values equal the vectors.
#[test]
fn new_locks_match_the_vectors() {
    use tasty_account_envelope::{
        AccountSnapshot, SlotSnapshot, change_password, renew_recovery_key,
    };

    let passwords = load("password.json");
    let recovery = load("recovery.json");
    let password = cases(&passwords, "/valid")
        .iter()
        .find(|case| text(case, "name") == "parameters of a new lock")
        .unwrap();
    let recovery = &cases(&recovery, "/wrap/valid")[0];
    assert_eq!(password["data_key"], recovery["data_key"]);
    let random = || {
        Fixed(
            [
                unhex(password, "data_key"),
                unhex(recovery, "recovery_key"),
                unhex(password, "salt"),
                unhex(password, "nonce"),
                unhex(recovery, "nonce"),
            ]
            .concat(),
        )
    };
    let typed = String::from_utf8(unhex(password, "password")).unwrap();
    let typed = Password::new(&typed);
    let account_id: AccountId = text(password, "account_id").parse().unwrap();
    let empty = SlotSnapshot {
        generation: Generation::new(1).unwrap(),
        payload: None,
    };

    // Epoch 2 with a lock of its own, so that the change makes epoch 3 of the vectors.
    let first = tasty_account_envelope::start_over(
        account_id,
        KeyEpoch::FIRST,
        [Generation::ZERO; 3],
        tasty_account_envelope::NewMode::Encrypted(&typed),
        &mut tasty_account_envelope::OsRandom,
    )
    .unwrap();
    let account = AccountSnapshot {
        account_id,
        key_state: Some(&first.key_state),
        slots: [empty; 3],
    };
    let old_key = first.keys.unwrap().data_key;
    for change in [
        change_password(&account, &old_key, &typed, &mut random()).unwrap(),
        renew_recovery_key(&account, &typed, &mut random()).unwrap(),
    ] {
        let state: Value = serde_json::from_str(&change.key_state.to_json()).unwrap();
        assert_eq!(state["key_epoch"], 3);
        assert_eq!(state["password_wrap"], wrap_json(password));
        assert_eq!(state["recovery_wrap"], wrap_json(recovery));
        assert_eq!(
            state["kdf"]["salt"],
            json!(STANDARD.encode(unhex(password, "salt")))
        );
    }
}
