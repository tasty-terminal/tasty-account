//! Reading and writing of message bodies.

use std::fmt;
use std::marker::PhantomData;

use serde::de::value::MapAccessDeserializer;
use serde::de::{Deserialize, DeserializeOwned, Deserializer, IgnoredAny, MapAccess, Visitor};
use url::form_urlencoded::byte_serialize;
use zeroize::Zeroizing;

use crate::json::has_special_key;

/// A value that is read from a JSON object only.
///
/// Derived structs also accept an array with the fields in order, which no response of the API is.
pub(crate) struct Object<T>(pub(crate) T);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Object<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ObjectVisitor<T>(PhantomData<T>);

        impl<'de, T: Deserialize<'de>> Visitor<'de> for ObjectVisitor<T> {
            type Value = Object<T>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an object")
            }

            fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
                T::deserialize(MapAccessDeserializer::new(map)).map(Object)
            }
        }

        deserializer.deserialize_map(ObjectVisitor(PhantomData))
    }
}

/// Parses a body that has to be one JSON object. Refuses objects that `serde_json` could replace by
/// something else, so a `Value` in `T` is always that of the text.
pub(crate) fn parse_object<T: DeserializeOwned>(body: &[u8]) -> Option<T> {
    if has_special_key(body) {
        return None;
    }
    serde_json::from_slice::<Object<T>>(body)
        .ok()
        .map(|object| object.0)
}

/// The text of one member of a JSON object, exactly as it was sent.
///
/// The `raw_value` feature of `serde_json` would give the same, but it also changes how every crate
/// in the build reads a `Value` (see [`has_special_key`]).
pub(crate) fn member_text<'a>(object: &'a [u8], name: &str) -> Option<&'a [u8]> {
    let mut rest = after(object, b'{')?;
    loop {
        let (key, _, tail) = next_value::<String>(rest)?;
        let (_, text, tail) = next_value::<IgnoredAny>(after(tail, b':')?)?;
        if key == name {
            return Some(text);
        }
        rest = after(tail, b',')?;
    }
}

/// Reads one JSON value. Returns it, its text and what follows it.
fn next_value<T: DeserializeOwned>(input: &[u8]) -> Option<(T, &[u8], &[u8])> {
    let input = input.trim_ascii_start();
    let mut values = serde_json::Deserializer::from_slice(input).into_iter::<T>();
    let value = values.next()?.ok()?;
    let (text, tail) = input.split_at_checked(values.byte_offset())?;
    Some((value, text, tail))
}

/// What follows `mark`, which has to be the next character.
fn after(input: &[u8], mark: u8) -> Option<&[u8]> {
    input.trim_ascii_start().strip_prefix(&[mark])
}

/// Joins strings in one allocation, so that no outgrown buffer with a secret is left behind.
pub(crate) fn concat_secret(parts: &[&str]) -> Zeroizing<String> {
    let mut text = Zeroizing::new(String::with_capacity(parts.iter().map(|p| p.len()).sum()));
    for part in parts {
        text.push_str(part);
    }
    text
}

/// Encodes `application/x-www-form-urlencoded` in one allocation.
pub(crate) fn encode_form(pairs: &[(&str, &str)]) -> Zeroizing<String> {
    let mut parts = Vec::new();
    for (name, value) in pairs {
        if !parts.is_empty() {
            parts.push("&");
        }
        parts.extend(byte_serialize(name.as_bytes()));
        parts.push("=");
        parts.extend(byte_serialize(value.as_bytes()));
    }
    concat_secret(&parts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn form_is_encoded_in_one_allocation() {
        let pairs = [("a", "x y&z=+/%"), ("b", ""), ("이름", "값")];
        let form = encode_form(&pairs);
        assert_eq!(form.capacity(), form.len());
        assert_eq!(
            *form,
            url::form_urlencoded::Serializer::new(String::new())
                .extend_pairs(pairs)
                .finish()
        );
    }

    #[test]
    fn member_text_is_the_text_as_sent() {
        let object =
            br#" { "a" : [1, {"b": "}"}], "x,\"b" :1,"\u0062": { "c" : "\u0061" } , "d":null}"#;
        let read = |name| member_text(object, name).map(|t| std::str::from_utf8(t).unwrap());
        assert_eq!(read("a"), Some(r#"[1, {"b": "}"}]"#));
        assert_eq!(read("x,\"b"), Some("1"));
        assert_eq!(read("b"), Some(r#"{ "c" : "\u0061" }"#));
        assert_eq!(read("d"), Some("null"));
        assert_eq!(read("c"), None);
        assert_eq!(member_text(b"[1]", "a"), None);
        assert_eq!(member_text(b"{}", "a"), None);
    }

    #[test]
    fn only_objects_without_repeated_fields_are_read() {
        #[derive(serde::Deserialize)]
        struct Wire {
            a: u8,
        }
        let read = |text: &str| parse_object::<Wire>(text.as_bytes()).map(|w| w.a);
        assert_eq!(read(r#"{"a":1,"b":2}"#), Some(1));
        assert_eq!(read("[1]"), None);
        assert_eq!(read(r#"{"a":1,"a":1}"#), None);
    }
}
