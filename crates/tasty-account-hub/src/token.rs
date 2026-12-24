//! Token pairs and the name an app gives to its connection.

use std::time::Duration;

use serde::Deserialize;
use uuid::Uuid;

use crate::api::parse_uuid;
use crate::error::InvalidInput;
use crate::secret::{AccessToken, RefreshToken};
use crate::wire::parse_object;

/// Scope that the slot requests need.
const REQUIRED_SCOPE: &str = "settings-slots";

/// Tokens of one login, as the Hub returned them.
///
/// Store the refresh token in the secure storage of the device before using either token.
#[derive(Debug, Clone)]
pub struct TokenSet {
    /// Authorizes slot requests.
    pub access_token: AccessToken,
    /// Obtains the next pair.
    pub refresh_token: RefreshToken,
    /// Remaining lifetime of the access token when the response arrived.
    pub expires_in: Duration,
    /// Granted scopes, separated by spaces. Contains `settings-slots`.
    pub scope: String,
    /// Account the tokens belong to.
    pub account_id: Uuid,
}

impl TokenSet {
    pub(crate) fn from_body(body: &[u8]) -> Option<Self> {
        #[derive(Deserialize)]
        struct Wire {
            access_token: AccessToken,
            token_type: String,
            expires_in: u64,
            refresh_token: RefreshToken,
            scope: String,
            account_id: String,
        }
        let wire: Wire = parse_object(body)?;
        if !wire.token_type.eq_ignore_ascii_case("bearer")
            || wire.access_token.expose().is_empty()
            || wire.refresh_token.expose().is_empty()
            || !wire.scope.split(' ').any(|scope| scope == REQUIRED_SCOPE)
        {
            return None;
        }
        Some(Self {
            access_token: wire.access_token,
            refresh_token: wire.refresh_token,
            expires_in: Duration::from_secs(wire.expires_in),
            scope: wire.scope,
            account_id: parse_uuid(&wire.account_id)?,
        })
    }
}

/// Name shown for this device in the list of connected apps, 1 to 64 characters.
///
/// It must not contain control characters, line or paragraph separators or characters that change
/// the text direction, and must not start or end with a space. The Hub refuses the same names.
///
/// The Hub sees and keeps this name in plain text, also when the slots are encrypted. Tell the user
/// and let them leave it out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceName(String);

impl DeviceName {
    /// Checks the length, counted in Unicode code points, then the characters, then the spaces at
    /// both ends. The name is not changed: trim what the user typed before.
    pub fn new(name: impl Into<String>) -> Result<Self, InvalidInput> {
        let name = name.into();
        if !(1..=64).contains(&name.chars().count()) {
            return Err(InvalidInput::DeviceName);
        }
        if name.chars().any(is_refused) {
            return Err(InvalidInput::DeviceNameCharacter);
        }
        // Without the characters above, the white space of Unicode is the category Zs.
        if name.starts_with(char::is_whitespace) || name.ends_with(char::is_whitespace) {
            return Err(InvalidInput::DeviceNameSpace);
        }
        Ok(Self(name))
    }

    /// The name.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Characters that could break or reorder a line of text, such as an entry in the list of connected
/// apps: controls (Cc), line and paragraph separators (Zl, Zp) and the characters that change the text
/// direction.
pub(crate) fn is_refused(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{2028}'
                | '\u{2029}'
                | '\u{61c}'
                | '\u{200e}'
                | '\u{200f}'
                | '\u{202a}'..='\u{202e}'
                | '\u{2066}'..='\u{2069}'
        )
}
