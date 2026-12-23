//! A check of JSON text that `serde_json` cannot make by itself.

/// The keys with which `serde_json` marks an object that stands for something else.
///
/// With its `raw_value` feature, `serde_json` replaces an object that starts with the first key by
/// the JSON inside the string that follows. With `arbitrary_precision`, it replaces an object that
/// starts with the second key by the number inside the string. Cargo turns a feature on for every
/// crate of a build as soon as one crate asks for it.
const SPECIAL_KEYS: [&str; 2] = [
    "$serde_json::private::RawValue",
    "$serde_json::private::Number",
];

/// Whether an object at any depth of `json` has one of the special keys, also when it is written
/// with escapes.
///
/// The answer does not depend on the features of `serde_json`. It is only right for valid JSON, so
/// the text still has to be parsed.
pub(crate) fn has_special_key(json: &[u8]) -> bool {
    let mut rest = json;
    while let Some((string, tail)) = next_string(rest) {
        // In valid JSON a string before a colon is a key, and every other string is a value.
        let is_key = tail.trim_ascii_start().starts_with(b":");
        if is_key
            && serde_json::from_slice::<String>(string)
                .is_ok_and(|key| SPECIAL_KEYS.contains(&key.as_str()))
        {
            return true;
        }
        rest = tail;
    }
    false
}

/// The next string with its quotes, and what follows it. `rest` has to start outside of a string.
fn next_string(rest: &[u8]) -> Option<(&[u8], &[u8])> {
    let start = rest.iter().position(|byte| *byte == b'"')?;
    let (_, string) = rest.split_at_checked(start)?;
    let mut escaped = false;
    let end = string.iter().skip(1).position(|byte| {
        let closes = *byte == b'"' && !escaped;
        escaped = *byte == b'\\' && !escaped;
        closes
    })?;
    // `end` counts from behind the opening quote.
    string.split_at_checked(end + 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keys_are_found_at_any_depth() {
        for json in [
            r#"{"$serde_json::private::RawValue":"1"}"#,
            r#"{"a":{"$serde_json::private::RawValue":"1"}}"#,
            r#"[0,[{"a":[{"$serde_json::private::RawValue":"1"}]}]]"#,
            r#"{"a":"\\","b":"\"","$serde_json::private::RawValue":1}"#,
            "{\"$serde_json::private::RawValue\" \r\n\t: \"1\"}",
            r#"{"\u0024serde_json\u003a:private::RawV\u0061lue":"1"}"#,
        ] {
            assert!(has_special_key(json.as_bytes()), "{json}");
            let number = json.replace("RawV\\u0061lue", "Numb\\u0065r");
            let number = number.replace("RawValue", "Number");
            assert_ne!(number, json);
            assert!(has_special_key(number.as_bytes()), "{number}");
        }
    }

    #[test]
    fn other_text_is_not_a_special_key() {
        for json in [
            "",
            "null",
            "{}",
            r#""$serde_json::private::RawValue""#,
            r#"{"a":"$serde_json::private::RawValue","b":["$serde_json::private::RawValue"]}"#,
            r#"{"a":"{\"$serde_json::private::RawValue\":\"1\"}"}"#,
            r#"{"$serde_json::private::RawValue2":1,"\\u0024serde_json::private::RawValue":1}"#,
            r#"{"a\\":1,"":"\\\""}"#,
            // Not JSON. The parser refuses these.
            r#"{"$serde_json::private::RawValue"#,
            r#"{"a\"#,
        ] {
            assert!(!has_special_key(json.as_bytes()), "{json}");
            let number = json.replace("RawValue", "Number");
            assert!(!has_special_key(number.as_bytes()), "{number}");
        }
    }
}
