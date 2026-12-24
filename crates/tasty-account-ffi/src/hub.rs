//! Login at a Hub (docs/spec/hub-api.md), as Android does it.

use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tasty_account_hub as core;
use zeroize::Zeroizing;

use crate::hub_error::{HubSetupFailure, TokenFailure};

/// Talks to one Hub. Holds no tokens. Make one for each Hub address and keep it: it shares its
/// connections.
///
/// Every request blocks the calling thread. Do not call from the UI thread. Before the
/// first HTTPS request, the app's own native crate has to initialize the one version of
/// `rustls-platform-verifier` that `reqwest` uses in the app's dependency graph, with the app's
/// `Context`. Without it, checking a certificate panics.
#[derive(Debug, uniffi::Object)]
pub struct HubClient {
    pub(crate) client: core::HubClient,
}

#[uniffi::export]
impl HubClient {
    /// Checks the address and builds a client. Only HTTPS is accepted, and plain HTTP to a loopback
    /// address for development.
    #[uniffi::constructor]
    pub fn new(address: String) -> Result<Arc<Self>, HubSetupFailure> {
        let client = core::HubClient::new(core::HubUrl::parse(&address)?)?;
        Ok(Arc::new(Self { client }))
    }

    /// The normalized address. Use it to keep the values of different Hubs apart.
    pub fn address(&self) -> String {
        self.client.hub().as_str().to_owned()
    }

    /// Starts a login attempt. Start a new one for every login and drop the previous one.
    pub fn start_login(&self) -> Result<Arc<HubLogin>, HubSetupFailure> {
        let attempt = core::LoginAttempt::android(self.client.hub())?;
        Ok(Arc::new(HubLogin {
            attempt: Mutex::new(attempt),
        }))
    }

    /// Exchanges an approved login for tokens. Works once, within 60 seconds of the approval.
    ///
    /// The Hub shows the device name in its list of connected apps and keeps it in plain text.
    /// Pass one only if the user agreed. A name that breaks the rules of the Hub is refused with
    /// `TokenFailure.Input` before anything is sent, and the grant can be used again. The name in a
    /// settings document has fewer rules, so it may be refused here. If the Hub refuses the name
    /// itself (`OAuthCode.InvalidRequest`), the grant can be used again as well.
    pub fn exchange_code(
        &self,
        grant: Arc<LoginGrant>,
        device_name: Option<String>,
    ) -> Result<Arc<TokenSet>, TokenFailure> {
        let name = device_name.map(core::DeviceName::new).transpose()?;
        let tokens = self.client.exchange_code(&grant.grant, name.as_ref())?;
        Ok(TokenSet::wrap(tokens))
    }

    /// Disconnects the app from the account, for tokens that never got into a session: when
    /// `HubSession.start` could not store them. Otherwise use `HubSession.logout`.
    pub fn revoke(&self, tokens: Arc<TokenSet>) -> Result<(), TokenFailure> {
        let token = tokens.tokens.refresh_token.expose();
        Ok(self.client.revoke(core::AppClient::Android, token)?)
    }
}

/// One login attempt. It lives in memory only and ends after 10 minutes: when the app's process
/// ends while the browser is open, the login has to be started again.
#[derive(Debug, uniffi::Object)]
pub struct HubLogin {
    attempt: Mutex<core::LoginAttempt>,
}

#[uniffi::export]
impl HubLogin {
    /// The address to open in the system browser. Do not log it.
    pub fn authorize_url(&self) -> String {
        self.lock().authorize_url().to_owned()
    }

    /// Whether the attempt can no longer succeed.
    pub fn is_ended(&self) -> bool {
        self.lock().is_ended()
    }

    /// Checks a URI that arrived through the private scheme of the app: the full text of the
    /// intent's data. Any app can send one, so the result may be `Ignored`. Do not log the URI.
    pub fn check_callback(&self, uri: String) -> LoginCallback {
        let uri = Zeroizing::new(uri);
        match self.lock().check_callback(&uri) {
            core::CallbackOutcome::Approved(grant) => LoginCallback::Approved {
                grant: Arc::new(LoginGrant { grant }),
            },
            core::CallbackOutcome::Refused(refusal) => LoginCallback::Refused {
                access_denied: refusal.is_access_denied(),
                error: refusal.error,
                description: refusal.description,
            },
            core::CallbackOutcome::Ended => LoginCallback::Ended,
            // Also what a later version may add: the attempt ends by its time limit at the latest.
            _ => LoginCallback::Ignored,
        }
    }
}

impl HubLogin {
    fn lock(&self) -> MutexGuard<'_, core::LoginAttempt> {
        self.attempt.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Result of checking one callback URI.
#[derive(Debug, uniffi::Enum)]
pub enum LoginCallback {
    /// The user approved. The attempt is over.
    Approved {
        /// What `HubClient.exchange_code` takes.
        grant: Arc<LoginGrant>,
    },
    /// The Hub answered with an error. The attempt is over.
    Refused {
        /// The `error` value, such as `access_denied`.
        error: String,
        /// The `error_description` value. Text for people that may change.
        description: Option<String>,
        /// Whether the user declined, or gave up because the account has no room for another app.
        access_denied: bool,
    },
    /// The URI does not answer this attempt. Drop it and keep waiting.
    Ignored,
    /// The attempt ended earlier: it already got its answer or 10 minutes have passed.
    Ended,
}

/// An approved login. The code inside stays in Rust memory.
#[derive(Debug, uniffi::Object)]
pub struct LoginGrant {
    grant: core::LoginGrant,
}

/// The tokens of one login. They stay in Rust memory; only the refresh token can be taken out, to
/// store it. The access token is short-lived and not stored: a restored session gets a new one.
#[derive(uniffi::Object)]
pub struct TokenSet {
    pub(crate) tokens: core::TokenSet,
}

#[uniffi::export]
impl TokenSet {
    /// The refresh token as UTF-8 bytes, for the secure storage of the device only. Overwrite the
    /// array as soon as it is stored, and never log it.
    pub fn refresh_token(&self) -> Vec<u8> {
        self.tokens.refresh_token.expose().as_bytes().to_vec()
    }

    /// The account the tokens belong to (a UUID). Store it with the refresh token.
    pub fn account_id(&self) -> String {
        self.tokens.account_id.to_string()
    }

    /// The lifetime of the access token when the response arrived, in seconds. Any `u64` is
    /// possible, so do not add it to a time without checking.
    pub fn expires_in_seconds(&self) -> u64 {
        self.tokens.expires_in.as_secs()
    }

    /// The granted scopes, separated by spaces.
    pub fn scope(&self) -> String {
        self.tokens.scope.clone()
    }
}

impl TokenSet {
    pub(crate) fn wrap(tokens: core::TokenSet) -> Arc<Self> {
        Arc::new(Self { tokens })
    }
}

impl fmt::Debug for TokenSet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.tokens.fmt(f)
    }
}
