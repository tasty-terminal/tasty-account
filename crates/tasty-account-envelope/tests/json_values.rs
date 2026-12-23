//! Reading of JSON in a build where another crate turns on the `raw_value` feature of `serde_json`.
//! The dev-dependencies turn it on here.
//!
//! With the feature, `serde_json` replaces an object with a certain key by the JSON in the string.

use serde_json::{Value, json};
use tasty_account_envelope::{
    AccountId, AccountSnapshot, CommitCheck, Error, Generation, KeyChange, KeyState, NewMode,
    OsRandom, Password, SlotNumber, SlotSnapshot, first_write,
};

const KEY: &str = "$serde_json::private::RawValue";

/// The object that `serde_json` takes for `value`.
fn hidden(value: &Value) -> Value {
    json!({ KEY: value.to_string() })
}

fn change(mode: NewMode<'_>) -> KeyChange {
    let empty = SlotSnapshot {
        generation: Generation::new(0).unwrap(),
        payload: None,
    };
    let account = AccountSnapshot {
        account_id: AccountId::from_bytes([7; 16]),
        key_state: None,
        slots: [empty; 3],
    };
    first_write(&account, mode, SlotNumber::One, b"a = 1\n", &mut OsRandom).unwrap()
}

fn encrypted() -> KeyChange {
    change(NewMode::Encrypted(&Password::new("correct horse")))
}

fn refused(state: &Value) -> bool {
    KeyState::from_json(&state.to_string()) == Err(Error::InvalidKeyState("key_state"))
}

#[test]
fn the_feature_is_on_in_this_build() {
    let read: Value = serde_json::from_str(&hidden(&json!([1])).to_string()).unwrap();
    assert_eq!(read, json!([1]));
}

#[test]
fn a_key_state_inside_a_string_is_refused() {
    let plain = r#"{"v":1,"mode":"plain","key_epoch":1}"#;
    assert!(KeyState::from_json(plain).is_ok());
    let hidden =
        r#"{"$serde_json::private::RawValue":"{\"v\":1,\"mode\":\"plain\",\"key_epoch\":1}"}"#;
    assert!(KeyState::from_json(hidden).is_err());
    let escaped = hidden.replace('$', "\\u0024");
    assert!(KeyState::from_json(&escaped).is_err());
}

#[test]
fn values_inside_a_string_are_refused_at_any_depth() {
    let sent = encrypted().key_state;
    let good: Value = serde_json::from_str(&sent.to_json()).unwrap();
    for pointer in [
        "",
        "/v",
        "/mode",
        "/key_epoch",
        "/kdf",
        "/kdf/salt",
        "/password_wrap",
        "/password_wrap/ct",
        "/recovery_wrap",
        "/recovery_wrap/nonce",
    ] {
        let mut state = good.clone();
        let value = state.pointer_mut(pointer).unwrap();
        *value = hidden(value);
        assert!(refused(&state), "{pointer}");
    }
    // Also where the value would be ignored, and where the key is not the first one.
    for unknown in [
        hidden(&json!(1)),
        json!([0, [hidden(&json!(1))]]),
        json!({ "a": [{ "b": hidden(&json!(1)) }] }),
        json!({ "#": 1, KEY: "1" }),
    ] {
        let mut state = good.clone();
        state["unknown"] = unknown;
        assert!(refused(&state), "{state}");
    }
}

/// The key of the `arbitrary_precision` feature, which is off here.
#[test]
fn numbers_inside_a_string_are_refused_at_any_depth() {
    let number = json!({ "$serde_json::private::Number": "1" });
    let change = encrypted();
    let good: Value = serde_json::from_str(&change.key_state.to_json()).unwrap();
    let mut states = vec![number.clone()];
    for pointer in ["/v", "/key_epoch", "/kdf/t", "/password_wrap"] {
        let mut state = good.clone();
        *state.pointer_mut(pointer).unwrap() = number.clone();
        states.push(state);
    }
    let mut unknown = good.clone();
    unknown["unknown"] = json!([0, { "a": [number] }]);
    states.push(unknown);
    for state in states {
        assert!(refused(&state), "{state}");
        assert_eq!(
            change.check_commit(Some(&state.to_string()), [None; 3]),
            Err(Error::InvalidKeyState("key_state")),
            "{state}"
        );
    }
}

#[test]
fn ordinary_values_are_read() {
    let sent = encrypted().key_state;
    let mut state: Value = serde_json::from_str(&sent.to_json()).unwrap();
    state["unknown"] = json!([KEY, { "a": [hidden(&json!(1)).to_string(), null, 1.5] }]);
    assert_eq!(KeyState::from_json(&state.to_string()), Ok(sent));
}

#[test]
fn a_commit_is_compared_with_the_text_as_sent() {
    for change in [encrypted(), change(NewMode::Plain)] {
        let payloads = change.slots.each_ref().map(|slot| slot.payload.as_deref());
        let check = |state: &Value| change.check_commit(Some(&state.to_string()), payloads);
        let good: Value = serde_json::from_str(&change.key_state.to_json()).unwrap();
        assert_eq!(check(&good), Ok(CommitCheck::Committed));
        // A key this crate does not know is part of the value.
        let mut more = good.clone();
        more["unknown"] = json!(1);
        assert_eq!(check(&more), Ok(CommitCheck::NotCommitted));

        let mut inner = good.clone();
        inner["mode"] = hidden(&good["mode"]);
        for state in [hidden(&good), inner] {
            assert_eq!(
                check(&state),
                Err(Error::InvalidKeyState("key_state")),
                "{state}"
            );
        }
    }
}
