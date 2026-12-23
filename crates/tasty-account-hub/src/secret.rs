//! Secret strings that are wiped on drop and never printed.

use std::fmt;

use serde::{Deserialize, Deserializer};
use zeroize::Zeroizing;

use crate::error::SetupError;

/// Number of random bytes in a PKCE verifier and in a `state` value.
pub(crate) const RANDOM_BYTES: usize = 32;

/// 32 random bytes from the operating system as 43 characters of unpadded Base64url.
pub(crate) fn random_base64url() -> Result<Zeroizing<String>, SetupError> {
    use base64::Engine as _;
    let mut bytes = Zeroizing::new([0u8; RANDOM_BYTES]);
    getrandom::fill(bytes.as_mut_slice()).map_err(|_| SetupError::Random)?;
    Ok(Zeroizing::new(
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes.as_slice()),
    ))
}

/// Compares two strings without stopping at the first difference.
pub(crate) fn same_secret(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .fold(0u8, |acc, (x, y)| acc | (x ^ y))
            == 0
}

macro_rules! secret_string {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Clone)]
        pub struct $name(Zeroizing<String>);

        impl $name {
            /// Wraps a token the app has kept.
            pub fn new(value: String) -> Self {
                Self(Zeroizing::new(value))
            }

            /// The token itself, for storing it. Do not log it.
            pub fn expose(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(concat!(stringify!($name), "([redacted])"))
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                String::deserialize(deserializer).map(Self::new)
            }
        }
    };
}

secret_string! {
    /// Token that authorizes slot requests for about an hour.
    AccessToken
}
secret_string! {
    /// Token that obtains a new token pair. The Hub replaces it on every use.
    RefreshToken
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_does_not_show_the_token() {
        assert_eq!(
            format!("{:?}", AccessToken::new("hidden".into())),
            "AccessToken([redacted])"
        );
        assert_eq!(
            format!("{:?}", RefreshToken::new("hidden".into())),
            "RefreshToken([redacted])"
        );
    }

    #[test]
    fn random_values_are_43_characters_and_differ() {
        let a = random_base64url().unwrap();
        let b = random_base64url().unwrap();
        assert_eq!(a.len(), 43);
        assert!(
            a.bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
        );
        assert_ne!(*a, *b);
    }

    #[test]
    fn secret_comparison() {
        assert!(same_secret("abc", "abc"));
        assert!(!same_secret("abc", "abd"));
        assert!(!same_secret("abc", "ab"));
    }
}
