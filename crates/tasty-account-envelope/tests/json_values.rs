//! Reading of JSON in a build that contains the other crates of the workspace.

use tasty_account_envelope::KeyState;

/// With its `raw_value` feature, `serde_json` replaces such an object by the JSON in the string.
/// Cargo turns a feature on for every crate as soon as one crate asks for it.
#[test]
fn a_key_state_inside_a_string_is_refused() {
    let plain = r#"{"v":1,"mode":"plain","key_epoch":1}"#;
    assert!(KeyState::from_json(plain).is_ok());
    let hidden =
        r#"{"$serde_json::private::RawValue":"{\"v\":1,\"mode\":\"plain\",\"key_epoch\":1}"}"#;
    assert!(KeyState::from_json(hidden).is_err());
}
