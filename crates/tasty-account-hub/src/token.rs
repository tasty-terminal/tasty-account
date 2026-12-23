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
/// The Hub sees and keeps this name in plain text, also when the slots are encrypted. Tell the user
/// and let them leave it out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceName(String);

impl DeviceName {
    /// Checks the length, counted in Unicode code points.
    pub fn new(name: impl Into<String>) -> Result<Self, InvalidInput> {
        let name = name.into();
        if (1..=64).contains(&name.chars().count()) {
            Ok(Self(name))
        } else {
            Err(InvalidInput::DeviceName)
        }
    }

    /// The name.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
