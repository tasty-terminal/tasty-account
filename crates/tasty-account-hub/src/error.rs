//! Errors of the requests, sorted by what the app does next.

use std::fmt;
use std::time::Duration;

use serde::Deserialize;

use crate::wire::parse_object;

/// The client or a login could not be set up.
#[derive(Debug)]
#[non_exhaustive]
pub enum SetupError {
    /// The operating system gave no random bytes.
    Random,
    /// The HTTP client could not be built, for example because TLS is not available.
    Http(String),
    /// The loopback port of a desktop login could not be opened.
    Listen(std::io::Error),
}

impl fmt::Display for SetupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Random => f.write_str("the operating system gave no random bytes"),
            Self::Http(reason) => write!(f, "the HTTP client could not be built: {reason}"),
            Self::Listen(error) => write!(f, "the loopback port could not be opened: {error}"),
        }
    }
}

impl std::error::Error for SetupError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Listen(error) => Some(error),
            _ => None,
        }
    }
}

/// A value the crate refuses before it sends anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum InvalidInput {
    /// The device name is empty or longer than 64 characters.
    DeviceName,
    /// The device name contains a control character, a line or paragraph separator, or a character
    /// that changes the text direction.
    DeviceNameCharacter,
    /// The device name starts or ends with a space, or has only spaces.
    DeviceNameSpace,
    /// The slot number is not 1, 2 or 3.
    Slot,
    /// A generation, key epoch or revision is above 2^53 - 1, or has no successor in that range.
    Counter,
    /// The slot payload has no bytes.
    EmptyPayload,
    /// The slot payload is larger than [`MAX_PAYLOAD_BYTES`](crate::MAX_PAYLOAD_BYTES).
    PayloadTooLarge,
    /// The key state is larger than [`MAX_KEY_STATE_BYTES`](crate::MAX_KEY_STATE_BYTES).
    KeyStateTooLarge,
    /// The key state is not an object with a `key_epoch` of 1 or more.
    KeyState,
    /// The access token contains characters that an HTTP header cannot carry.
    AccessToken,
    /// The save or the change was made for another account than the one of the session. Drop it.
    OtherAccount,
}

impl fmt::Display for InvalidInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::DeviceName => "the device name must have 1 to 64 characters",
            Self::DeviceNameCharacter => {
                "the device name must not contain control, line break or text direction characters"
            }
            Self::DeviceNameSpace => "the device name must not start or end with a space",
            Self::Slot => "the slot number must be 1, 2 or 3",
            Self::Counter => "a generation, key epoch or revision is out of range",
            Self::EmptyPayload => "the slot payload is empty",
            Self::PayloadTooLarge => "the slot payload is too large",
            Self::KeyStateTooLarge => "the key state is too large",
            Self::KeyState => "the key state has no valid key epoch",
            Self::AccessToken => "the access token is malformed",
            Self::OtherAccount => "the request was made for another account",
        })
    }
}

impl std::error::Error for InvalidInput {}

/// A failure that says nothing about the token or the request. Try again later.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transient {
    /// What happened.
    pub kind: TransientKind,
    /// HTTP status, if a response arrived.
    pub status: Option<u16>,
    /// How long the Hub asked to wait (`Retry-After`).
    pub retry_after: Option<Duration>,
    /// Whether an earlier sending of the same refresh token got no usable response, in this call or
    /// in an earlier one of the same session. The Hub may have carried that one out, whatever
    /// `kind` says about the last one. Slot requests report this as
    /// [`SessionError::Unconfirmed`](crate::SessionError::Unconfirmed).
    ///
    /// The session remembers this in memory only, see
    /// [`Session::restore`](crate::Session::restore): false after a restart of the app does not
    /// mean that the Hub kept the refresh token.
    pub earlier_outcome_unknown: bool,
}

/// Kinds of [`Transient`] failures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum TransientKind {
    /// No connection to the Hub. The request was not sent.
    NotConnected,
    /// The request was sent but the response did not arrive.
    ResponseLost,
    /// The Hub refused because of too many requests (429).
    RateLimited,
    /// The Hub or a proxy failed (5xx).
    Server,
    /// The response does not have the form the API defines.
    Unreadable,
}

impl Transient {
    pub(crate) fn new(kind: TransientKind) -> Self {
        Self {
            kind,
            status: None,
            retry_after: None,
            earlier_outcome_unknown: false,
        }
    }

    pub(crate) fn unreadable(status: u16) -> Self {
        Self {
            status: Some(status),
            ..Self::new(TransientKind::Unreadable)
        }
    }

    /// Whether the Hub may have carried out the request even though it failed for the app.
    pub fn outcome_unknown(&self) -> bool {
        self.earlier_outcome_unknown
            || matches!(
                self.kind,
                TransientKind::ResponseLost | TransientKind::Server | TransientKind::Unreadable
            )
    }
}

impl fmt::Display for Transient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self.kind {
            TransientKind::NotConnected => "could not connect to the Hub",
            TransientKind::ResponseLost => "the response of the Hub did not arrive",
            TransientKind::RateLimited => "too many requests to the Hub",
            TransientKind::Server => "the Hub failed",
            TransientKind::Unreadable => "the response of the Hub could not be read",
        })?;
        match self.status {
            Some(status) => write!(f, " (HTTP {status})"),
            None => Ok(()),
        }
    }
}

impl std::error::Error for Transient {}

/// Failure of a token request (code exchange, refresh, revocation).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum TokenError {
    /// The Hub judged the request and refused it.
    OAuth(OAuthError),
    /// Nothing is known about the token. Keep it and try again later.
    Transient(Transient),
    /// The login was started at another Hub than the one of the client. Nothing was sent.
    WrongHub,
}

impl TokenError {
    /// Whether the code or refresh token is no longer valid. This is the only failure of a refresh
    /// after which the app deletes its tokens and asks for a new login.
    pub fn is_invalid_grant(&self) -> bool {
        matches!(self, Self::OAuth(e) if e.code == OAuthErrorCode::InvalidGrant)
    }
}

impl fmt::Display for TokenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OAuth(e) => e.fmt(f),
            Self::Transient(e) => e.fmt(f),
            Self::WrongHub => f.write_str("the login belongs to another Hub"),
        }
    }
}

impl std::error::Error for TokenError {}

/// Error response of the token endpoints (RFC 6749 5.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OAuthError {
    /// The `error` value.
    pub code: OAuthErrorCode,
    /// The `error_description` value. Text for people that may change.
    pub description: Option<String>,
}

impl fmt::Display for OAuthError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the Hub refused the token request: {}", self.code)
    }
}

impl std::error::Error for OAuthError {}

macro_rules! string_code {
    ($(#[$doc:meta])* $name:ident { $($(#[$vdoc:meta])* $variant:ident = $text:literal,)+ }) => {
        $(#[$doc])*
        #[derive(Debug, Clone, PartialEq, Eq)]
        #[non_exhaustive]
        pub enum $name {
            $($(#[$vdoc])* $variant,)+
            /// A value this version does not know.
            Other(String),
        }

        impl $name {
            /// The value on the wire.
            pub fn as_str(&self) -> &str {
                match self {
                    $(Self::$variant => $text,)+
                    Self::Other(text) => text,
                }
            }
        }

        impl From<String> for $name {
            fn from(text: String) -> Self {
                match text.as_str() {
                    $($text => Self::$variant,)+
                    _ => Self::Other(text),
                }
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(self.as_str())
            }
        }
    };
}

string_code! {
    /// `error` values of the token endpoints.
    OAuthErrorCode {
        /// A value is missing or malformed. A mistake of the app; do not send the same request
        /// again. A device name the Hub refuses does not use up the code of a login.
        InvalidRequest = "invalid_request",
        /// The `client_id` is unknown. A mistake of the app; do not retry.
        InvalidClient = "invalid_client",
        /// The code or refresh token is wrong, expired or revoked, PKCE does not match, or the
        /// account has no room for another app. Log in again.
        InvalidGrant = "invalid_grant",
        /// The `grant_type` is unknown. A mistake of the app; do not retry.
        UnsupportedGrantType = "unsupported_grant_type",
    }
}

string_code! {
    /// `code` values of the slot API.
    ProblemCode {
        /// The body or a value is malformed.
        InvalidRequest = "invalid_request",
        /// `If-Match` is not one quoted generation.
        InvalidIfMatch = "invalid_if_match",
        /// The access token is missing, wrong or expired.
        Unauthorized = "unauthorized",
        /// This token may not make this request.
        Forbidden = "forbidden",
        /// There is no such slot.
        NotFound = "not_found",
        /// The key epoch does not fit, or the account has no key state.
        KeyEpochMismatch = "key_epoch_mismatch",
        /// The account revision does not fit.
        AccountRevisionMismatch = "account_revision_mismatch",
        /// The slot generation does not fit.
        SlotGenerationMismatch = "slot_generation_mismatch",
        /// The request id was used for a different request.
        RequestIdReused = "request_id_reused",
        /// A size limit is exceeded.
        PayloadTooLarge = "payload_too_large",
        /// `If-Match` is missing.
        IfMatchRequired = "if_match_required",
        /// Too many requests.
        RateLimited = "rate_limited",
    }
}

/// Failure of a slot request.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ApiError {
    /// The crate refused a value. Nothing was sent.
    Input(InvalidInput),
    /// The Hub refused this request, and this request changed nothing. That says nothing about an
    /// earlier sending of the same request whose response was lost.
    Refused(ApiProblem),
    /// Too many requests, a failed Hub, no connection or an unreadable response.
    Transient(Transient),
}

/// What to do after an [`ApiError`] or a [`SessionError`](crate::SessionError).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum NextStep {
    /// Ask the user to log in again.
    LogIn,
    /// Refresh the token once and send the request once more (401).
    RefreshToken,
    /// Read the overview or the slot again and decide with the result (409, 412).
    ReadAgain,
    /// Make the request again later. This call changed nothing in the slots or the key state.
    RetryLater {
        /// How long the Hub asked to wait.
        after: Option<Duration>,
    },
    /// The token refresh failed, but the Hub may already have replaced the refresh token. Make any
    /// request of the session again as soon as `after` allows; the session then sends the same
    /// refresh token first.
    ///
    /// The slot request of this call was not carried out: it was not sent, or it was refused with
    /// 401. If this is the step of the cause of an
    /// [`Unconfirmed`](crate::SessionError::Unconfirmed) write, an earlier sending may have been.
    RefreshAgain {
        /// What is left of the 60 seconds in which the Hub accepts the old refresh token. Later the
        /// Hub takes the old token for a leak and ends the login.
        ///
        /// The Hub counts from the moment it replaced the token, which the app does not know. This
        /// is an estimate on the clock of the app that counts from the first refresh without a
        /// known outcome, so part of the time has passed when the error arrives. The clock may
        /// stand still while the device sleeps. At zero the time is probably over; the next request
        /// then may end with a new login.
        within: Duration,
        /// How long the Hub asked to wait. The session sends no refresh before that, also if it is
        /// longer than `within`. A new login may be necessary then.
        after: Option<Duration>,
    },
    /// The Hub may have carried out the request. Send the same request with the same request id, or
    /// read again and compare with what was sent.
    ConfirmOutcome {
        /// How long the Hub asked to wait.
        after: Option<Duration>,
    },
    /// Sending the same request again does not help.
    DoNotRetry,
}

impl ApiError {
    /// What the API rules tell the app to do next.
    pub fn next_step(&self) -> NextStep {
        match self {
            Self::Input(_) => NextStep::DoNotRetry,
            Self::Refused(problem) => match (problem.status, &problem.code) {
                (401, _) => NextStep::RefreshToken,
                (409, Some(ProblemCode::RequestIdReused)) => NextStep::DoNotRetry,
                (409 | 412, _) => NextStep::ReadAgain,
                _ => NextStep::DoNotRetry,
            },
            Self::Transient(t) if t.outcome_unknown() => NextStep::ConfirmOutcome {
                after: t.retry_after,
            },
            Self::Transient(t) => NextStep::RetryLater {
                after: t.retry_after,
            },
        }
    }

    pub(crate) fn status(&self) -> Option<u16> {
        match self {
            Self::Refused(problem) => Some(problem.status),
            _ => None,
        }
    }
}

impl From<InvalidInput> for ApiError {
    fn from(e: InvalidInput) -> Self {
        Self::Input(e)
    }
}

impl From<Transient> for ApiError {
    fn from(e: Transient) -> Self {
        Self::Transient(e)
    }
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Input(e) => e.fmt(f),
            Self::Refused(e) => e.fmt(f),
            Self::Transient(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for ApiError {}

/// Error response of the slot API (Problem Details, RFC 9457).
///
/// The `type` of the response is always `about:blank` and is not read; `code` tells the errors apart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiProblem {
    /// HTTP status. Decides when `code` is missing or unknown.
    pub status: u16,
    /// The `code` value. `None` if the body is not a problem document with a code.
    pub code: Option<ProblemCode>,
    /// The `title` value. Text for people that may change.
    pub title: Option<String>,
    /// The `detail` value. Text for people that may change.
    pub detail: Option<String>,
}

impl ApiProblem {
    pub(crate) fn from_body(status: u16, body: &[u8]) -> Self {
        #[derive(Deserialize, Default)]
        struct Wire {
            code: Option<String>,
            title: Option<String>,
            detail: Option<String>,
        }
        let wire: Wire = parse_object(body).unwrap_or_default();
        Self {
            status,
            code: wire.code.map(ProblemCode::from),
            title: wire.title,
            detail: wire.detail,
        }
    }
}

impl fmt::Display for ApiProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the Hub refused the request (HTTP {}", self.status)?;
        match &self.code {
            Some(code) => write!(f, ", {code})"),
            None => f.write_str(")"),
        }
    }
}

impl std::error::Error for ApiProblem {}
