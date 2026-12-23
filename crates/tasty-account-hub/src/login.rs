//! Authorization requests with PKCE and the check of their callbacks.

use std::fmt;
use std::time::{Duration, Instant};

use base64::Engine as _;
use sha2::{Digest as _, Sha256};
use url::form_urlencoded;
use zeroize::Zeroizing;

use crate::error::SetupError;
use crate::hub_url::HubUrl;
use crate::secret::{random_base64url, same_secret};
use crate::wire::{concat_secret, encode_form};

/// A login attempt ends this long after it started.
const LOGIN_LIFETIME: Duration = Duration::from_secs(10 * 60);
const ANDROID_REDIRECT_URI: &str = "io.github.tasty-terminal.tasty:/hub-auth";
/// Path of the desktop callback.
pub(crate) const DESKTOP_CALLBACK_PATH: &str = "/callback";
/// Parameters that the authorization response adds to the redirect URI.
const RESPONSE_PARAMETERS: [&str; 5] = ["code", "state", "error", "error_description", "error_uri"];

/// The app that logs in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AppClient {
    /// Tasty on Linux, macOS and Windows.
    Desktop,
    /// Tasty Android.
    Android,
}

impl AppClient {
    /// The `client_id` value.
    pub fn client_id(self) -> &'static str {
        match self {
            Self::Desktop => "tasty-desktop",
            Self::Android => "tasty-android",
        }
    }
}

/// An approved login, ready for [`HubClient::exchange_code`](crate::HubClient::exchange_code).
///
/// The code works once, for 60 seconds, and only at the Hub where the login started.
pub struct LoginGrant {
    pub(crate) hub: HubUrl,
    pub(crate) app: AppClient,
    pub(crate) code: Zeroizing<String>,
    pub(crate) verifier: Zeroizing<String>,
    pub(crate) redirect_uri: String,
}

impl fmt::Debug for LoginGrant {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LoginGrant")
            .field("hub", &self.hub)
            .field("app", &self.app)
            .field("redirect_uri", &self.redirect_uri)
            .finish_non_exhaustive()
    }
}

/// The error the Hub sent to the redirect URI instead of a code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorizationRefusal {
    /// The `error` value, such as `access_denied`.
    pub error: String,
    /// The `error_description` value. Text for people that may change.
    pub description: Option<String>,
}

impl AuthorizationRefusal {
    /// Whether the user declined, or gave up because the account has no room for another app.
    pub fn is_access_denied(&self) -> bool {
        self.error == "access_denied"
    }
}

/// Result of checking one callback URI.
#[derive(Debug)]
#[non_exhaustive]
pub enum CallbackOutcome {
    /// The user approved. The attempt is over.
    Approved(LoginGrant),
    /// The Hub answered with an error. The attempt is over.
    Refused(AuthorizationRefusal),
    /// The URI does not answer this attempt. Drop it and keep waiting.
    Ignored,
    /// The attempt ended earlier: it already got its answer or 10 minutes have passed.
    Ended,
}

/// One login attempt with its own PKCE verifier and `state`.
///
/// Android uses this type directly; the desktop uses [`DesktopLogin`](crate::DesktopLogin). Start a
/// new attempt for every login and drop the previous one.
pub struct LoginAttempt {
    hub: HubUrl,
    app: AppClient,
    redirect_uri: String,
    authorize_url: Zeroizing<String>,
    deadline: Instant,
    /// Taken when the attempt ends.
    secrets: Option<AttemptSecrets>,
}

struct AttemptSecrets {
    verifier: Zeroizing<String>,
    state: Zeroizing<String>,
}

impl fmt::Debug for LoginAttempt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LoginAttempt")
            .field("hub", &self.hub)
            .field("app", &self.app)
            .field("redirect_uri", &self.redirect_uri)
            .finish_non_exhaustive()
    }
}

impl LoginAttempt {
    /// Starts an attempt of Tasty Android, which receives the callback through its private URI
    /// scheme.
    pub fn android(hub: &HubUrl) -> Result<Self, SetupError> {
        Self::start(hub, AppClient::Android, ANDROID_REDIRECT_URI.to_owned())
    }

    pub(crate) fn desktop(hub: &HubUrl, port: u16) -> Result<Self, SetupError> {
        Self::start(
            hub,
            AppClient::Desktop,
            format!("http://127.0.0.1:{port}{DESKTOP_CALLBACK_PATH}"),
        )
    }

    fn start(hub: &HubUrl, app: AppClient, redirect_uri: String) -> Result<Self, SetupError> {
        let verifier = random_base64url()?;
        let state = random_base64url()?;
        let query = encode_form(&[
            ("response_type", "code"),
            ("client_id", app.client_id()),
            ("redirect_uri", &redirect_uri),
            ("code_challenge", &code_challenge(&verifier)),
            ("code_challenge_method", "S256"),
            ("state", &state),
        ]);
        Ok(Self {
            hub: hub.clone(),
            app,
            redirect_uri,
            authorize_url: concat_secret(&[
                &hub.endpoint("/api/v1/app-auth/authorize"),
                "?",
                &query,
            ]),
            deadline: Instant::now() + LOGIN_LIFETIME,
            secrets: Some(AttemptSecrets { verifier, state }),
        })
    }

    /// The address to open in the system browser.
    pub fn authorize_url(&self) -> &str {
        &self.authorize_url
    }

    /// Whether the attempt can no longer succeed.
    pub fn is_ended(&self) -> bool {
        self.secrets.is_none() || Instant::now() >= self.deadline
    }

    #[cfg(test)]
    pub(crate) fn expire(&mut self) {
        self.deadline = Instant::now();
    }

    /// Checks a URI that arrived at the redirect address.
    ///
    /// The URI without the response parameters has to equal the redirect URI, and `state` has to be
    /// the value of this attempt. The first URI that passes ends the attempt.
    pub fn check_callback(&mut self, uri: &str) -> CallbackOutcome {
        if self.is_ended() {
            self.secrets = None;
            return CallbackOutcome::Ended;
        }
        let Some(response) = AuthorizationResponse::parse(uri, &self.redirect_uri) else {
            return CallbackOutcome::Ignored;
        };
        match self.secrets.take() {
            Some(secrets) if same_secret(&response.state, &secrets.state) => {
                match response.result {
                    Ok(code) => CallbackOutcome::Approved(LoginGrant {
                        hub: self.hub.clone(),
                        app: self.app,
                        code,
                        verifier: secrets.verifier,
                        redirect_uri: self.redirect_uri.clone(),
                    }),
                    Err(refusal) => CallbackOutcome::Refused(refusal),
                }
            }
            other => {
                self.secrets = other;
                CallbackOutcome::Ignored
            }
        }
    }
}

struct AuthorizationResponse {
    state: Zeroizing<String>,
    result: Result<Zeroizing<String>, AuthorizationRefusal>,
}

impl AuthorizationResponse {
    /// `None` if the rest of the URI is not `redirect_uri` or the parameters are not one response.
    fn parse(uri: &str, redirect_uri: &str) -> Option<Self> {
        let (base, query) = uri.split_once('?')?;
        // The redirect URIs have no query or fragment, so nothing but response parameters may
        // follow.
        if base != redirect_uri || query.contains('#') {
            return None;
        }
        let mut values: [Option<Zeroizing<String>>; 5] = Default::default();
        for pair in query.split('&') {
            let (name, value) = form_urlencoded::parse(pair.as_bytes()).next()?;
            let index = RESPONSE_PARAMETERS.iter().position(|p| *p == name)?;
            let slot = values.get_mut(index)?;
            // A response parameter must not appear twice (RFC 6749 3.1).
            if slot.is_some() {
                return None;
            }
            *slot = Some(Zeroizing::new(value.into_owned()));
        }
        let [code, state, error, description, _error_uri] = values;
        let result = match (code, error) {
            (Some(code), None) if !code.is_empty() => Ok(code),
            (None, Some(error)) if !error.is_empty() => Err(AuthorizationRefusal {
                error: error.to_string(),
                description: description.map(|d| d.to_string()),
            }),
            _ => return None,
        };
        Some(Self {
            state: state?,
            result,
        })
    }
}

/// PKCE S256: unpadded Base64url of the SHA-256 of the verifier characters.
fn code_challenge(verifier: &str) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn attempt() -> (LoginAttempt, String) {
        let hub = HubUrl::parse("https://hub.example.test").unwrap();
        let attempt = LoginAttempt::android(&hub).unwrap();
        let state = attempt.secrets.as_ref().unwrap().state.to_string();
        (attempt, state)
    }

    #[test]
    fn challenge_matches_rfc_7636_appendix_b() {
        assert_eq!(
            code_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn authorize_url_has_the_required_parameters() {
        let (attempt, state) = attempt();
        let url = url::Url::parse(attempt.authorize_url()).unwrap();
        assert_eq!(url.path(), "/api/v1/app-auth/authorize");
        let query: HashMap<_, _> = url.query_pairs().into_owned().collect();
        let verifier = &attempt.secrets.as_ref().unwrap().verifier;
        assert_eq!(verifier.len(), 43);
        let expected = [
            ("response_type", "code".to_owned()),
            ("client_id", "tasty-android".to_owned()),
            ("redirect_uri", ANDROID_REDIRECT_URI.to_owned()),
            ("code_challenge", code_challenge(verifier)),
            ("code_challenge_method", "S256".to_owned()),
            ("state", state),
        ];
        assert_eq!(query.len(), expected.len());
        for (name, value) in expected {
            assert_eq!(query[name], value, "{name}");
        }
    }

    #[test]
    fn attempts_do_not_share_secrets() {
        let (a, state_a) = attempt();
        let (b, state_b) = attempt();
        assert_ne!(state_a, state_b);
        assert_ne!(
            *a.secrets.as_ref().unwrap().verifier,
            *b.secrets.as_ref().unwrap().verifier
        );
    }

    #[test]
    fn approval_is_accepted_once() {
        let (mut attempt, state) = attempt();
        let uri = format!("{ANDROID_REDIRECT_URI}?code=a%2Bb&state={state}");
        match attempt.check_callback(&uri) {
            CallbackOutcome::Approved(grant) => {
                assert_eq!(*grant.code, "a+b");
                assert_eq!(grant.redirect_uri, ANDROID_REDIRECT_URI);
                assert!(!format!("{grant:?}").contains("a+b"));
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(
            attempt.check_callback(&uri),
            CallbackOutcome::Ended
        ));
    }

    #[test]
    fn refusal_ends_the_attempt() {
        let (mut attempt, state) = attempt();
        let uri = format!(
            "{ANDROID_REDIRECT_URI}?error=access_denied&error_description=no+thanks&state={state}"
        );
        match attempt.check_callback(&uri) {
            CallbackOutcome::Refused(refusal) => {
                assert!(refusal.is_access_denied());
                assert_eq!(refusal.description.as_deref(), Some("no thanks"));
            }
            other => panic!("{other:?}"),
        }
        assert!(attempt.is_ended());
    }

    #[test]
    fn foreign_callbacks_are_ignored_and_the_attempt_goes_on() {
        let (mut attempt, s) = attempt();
        let r = ANDROID_REDIRECT_URI;
        for uri in [
            format!("{r}?code=c&state=wrong"),
            format!("{r}?code=c"),
            format!("{r}?state={s}"),
            format!("{r}?code=&state={s}"),
            format!("{r}?code=c&error=access_denied&state={s}"),
            format!("{r}?code=c&code=d&state={s}"),
            format!("{r}?code=c&state={s}&state={s}"),
            format!("{r}?code=c&state={s}&extra=1"),
            format!("{r}?code=c&state={s}#fragment"),
            format!("{r}/?code=c&state={s}"),
            format!("{r}2?code=c&state={s}"),
            format!("io.github.tasty-terminal.tasty://hub-auth?code=c&state={s}"),
            format!("http://127.0.0.1:1/callback?code=c&state={s}"),
            r.to_owned(),
            String::new(),
        ] {
            assert!(
                matches!(attempt.check_callback(&uri), CallbackOutcome::Ignored),
                "{uri}"
            );
        }
        assert!(matches!(
            attempt.check_callback(&format!("{r}?state={s}&code=c")),
            CallbackOutcome::Approved(_)
        ));
    }

    #[test]
    fn an_attempt_expires() {
        let (mut attempt, state) = attempt();
        attempt.expire();
        let uri = format!("{ANDROID_REDIRECT_URI}?code=c&state={state}");
        assert!(matches!(
            attempt.check_callback(&uri),
            CallbackOutcome::Ended
        ));
        assert!(attempt.secrets.is_none());
    }

    #[test]
    fn debug_does_not_show_state_or_verifier() {
        let (attempt, state) = attempt();
        let text = format!("{attempt:?}");
        assert!(!text.contains(&state));
        assert!(!text.contains(attempt.secrets.as_ref().unwrap().verifier.as_str()));
    }
}
