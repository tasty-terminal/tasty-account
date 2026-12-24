//! The errors of the Hub requests. They have the variants of the errors of `tasty-account-hub`,
//! and their texts are the same sentences.

use std::fmt;

use tasty_account_hub as core;

use crate::wait_seconds;

/// Why an address is not usable as a Hub address.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum HubUrlProblem {
    /// It is not an absolute URL with a host.
    Malformed,
    /// It uses neither HTTPS nor HTTP to a loopback address.
    NotSecure,
    /// It contains a user name, a password, a query or a fragment.
    ExtraParts,
    /// Another problem.
    Other,
}

impl From<core::HubUrlError> for HubUrlProblem {
    fn from(error: core::HubUrlError) -> Self {
        use core::HubUrlError as E;
        match error {
            E::Malformed => Self::Malformed,
            E::NotSecure => Self::NotSecure,
            E::ExtraParts => Self::ExtraParts,
            _ => Self::Other,
        }
    }
}

impl fmt::Display for HubUrlProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Malformed => "the Hub address is not a valid URL",
            Self::NotSecure => "the Hub address must use HTTPS",
            Self::ExtraParts => {
                "the Hub address must not contain credentials, a query or a fragment"
            }
            Self::Other => "the Hub address is not usable",
        })
    }
}

/// A value that is refused before anything is sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum HubInputProblem {
    /// The device name is empty or longer than `Limits.device_name_chars`.
    DeviceName,
    /// The device name contains a control character, a line or paragraph separator, or a character
    /// that changes the text direction.
    DeviceNameCharacter,
    /// The device name starts or ends with a space, or has only spaces.
    DeviceNameSpace,
    /// The slot number is not 1, 2 or 3.
    Slot,
    /// A generation, key epoch or revision is out of range.
    Counter,
    /// The slot payload has no bytes.
    EmptyPayload,
    /// The slot payload is too large.
    PayloadTooLarge,
    /// The key state is too large.
    KeyStateTooLarge,
    /// The key state is not an object with a valid key epoch.
    KeyState,
    /// The access token is malformed.
    AccessToken,
    /// The save or the change was made for another account than the one of the session. Drop it.
    OtherAccount,
    /// The account id is not a UUID.
    AccountId,
    /// The stored refresh token is empty or not UTF-8.
    RefreshToken,
    /// Another problem.
    Other,
}

impl From<core::InvalidInput> for HubInputProblem {
    fn from(problem: core::InvalidInput) -> Self {
        use core::InvalidInput as I;
        match problem {
            I::DeviceName => Self::DeviceName,
            I::DeviceNameCharacter => Self::DeviceNameCharacter,
            I::DeviceNameSpace => Self::DeviceNameSpace,
            I::Slot => Self::Slot,
            I::Counter => Self::Counter,
            I::EmptyPayload => Self::EmptyPayload,
            I::PayloadTooLarge => Self::PayloadTooLarge,
            I::KeyStateTooLarge => Self::KeyStateTooLarge,
            I::KeyState => Self::KeyState,
            I::AccessToken => Self::AccessToken,
            I::OtherAccount => Self::OtherAccount,
            _ => Self::Other,
        }
    }
}

impl fmt::Display for HubInputProblem {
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
            Self::AccountId => "the account id is not a UUID",
            Self::RefreshToken => "the refresh token is malformed",
            Self::Other => "a value is not valid",
        })
    }
}

/// A client, a login, a session or a request could not be set up. Nothing was sent.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Error)]
#[uniffi::export(Display)]
pub enum HubSetupFailure {
    /// The Hub address is not usable.
    Address {
        /// What is wrong with it.
        problem: HubUrlProblem,
    },
    /// A value is not valid.
    Input {
        /// What is wrong.
        problem: HubInputProblem,
    },
    /// The operating system gave no random bytes.
    Random,
    /// The HTTP client could not be built.
    Http {
        /// The reason.
        detail: String,
    },
    /// Another failure.
    Other {
        /// Its text.
        detail: String,
    },
}

impl From<core::SetupError> for HubSetupFailure {
    fn from(error: core::SetupError) -> Self {
        use core::SetupError as E;
        match error {
            E::Random => Self::Random,
            E::Http(detail) => Self::Http { detail },
            other => Self::Other {
                detail: other.to_string(),
            },
        }
    }
}

impl From<core::HubUrlError> for HubSetupFailure {
    fn from(error: core::HubUrlError) -> Self {
        Self::Address {
            problem: error.into(),
        }
    }
}

impl From<core::InvalidInput> for HubSetupFailure {
    fn from(problem: core::InvalidInput) -> Self {
        HubInputProblem::from(problem).into()
    }
}

impl From<HubInputProblem> for HubSetupFailure {
    fn from(problem: HubInputProblem) -> Self {
        Self::Input { problem }
    }
}

impl fmt::Display for HubSetupFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Address { problem } => problem.fmt(f),
            Self::Input { problem } => problem.fmt(f),
            Self::Random => f.write_str("the operating system gave no random bytes"),
            Self::Http { detail } => write!(f, "the HTTP client could not be built: {detail}"),
            Self::Other { detail } => f.write_str(detail),
        }
    }
}

impl std::error::Error for HubSetupFailure {}

/// Kinds of [`TransientFailure`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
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
    /// Another kind.
    Other,
}

impl From<core::TransientKind> for TransientKind {
    fn from(kind: core::TransientKind) -> Self {
        use core::TransientKind as K;
        match kind {
            K::NotConnected => Self::NotConnected,
            K::ResponseLost => Self::ResponseLost,
            K::RateLimited => Self::RateLimited,
            K::Server => Self::Server,
            K::Unreadable => Self::Unreadable,
            _ => Self::Other,
        }
    }
}

/// A failure that says nothing about the token or the request. Try again later.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct TransientFailure {
    /// What happened.
    pub kind: TransientKind,
    /// HTTP status, if a response arrived.
    pub status: Option<u16>,
    /// How long the Hub asked to wait, in seconds. Any `u64` is possible.
    pub retry_after_seconds: Option<u64>,
    /// Whether an earlier sending of the same refresh token got no usable response, whatever
    /// `kind` says about the last one. The session remembers this in memory only: false after a
    /// restart of the app does not mean that the Hub kept the refresh token.
    pub earlier_outcome_unknown: bool,
    /// Whether the Hub may have carried out the request even though it failed for the app.
    pub outcome_unknown: bool,
}

impl From<core::Transient> for TransientFailure {
    fn from(failure: core::Transient) -> Self {
        Self {
            outcome_unknown: failure.outcome_unknown(),
            kind: failure.kind.into(),
            status: failure.status,
            retry_after_seconds: failure.retry_after.map(wait_seconds),
            earlier_outcome_unknown: failure.earlier_outcome_unknown,
        }
    }
}

impl fmt::Display for TransientFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self.kind {
            TransientKind::NotConnected => "could not connect to the Hub",
            TransientKind::ResponseLost => "the response of the Hub did not arrive",
            TransientKind::RateLimited => "too many requests to the Hub",
            TransientKind::Server => "the Hub failed",
            TransientKind::Unreadable => "the response of the Hub could not be read",
            TransientKind::Other => "the request to the Hub failed",
        })?;
        match self.status {
            Some(status) => write!(f, " (HTTP {status})"),
            None => Ok(()),
        }
    }
}

/// `error` values of the token endpoints.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum OAuthCode {
    /// A value is missing or malformed. A mistake of the app; do not send the same request again.
    /// A device name the Hub refuses does not use up the code of a login.
    InvalidRequest,
    /// The client is unknown. A mistake of the app; do not retry.
    InvalidClient,
    /// The code or refresh token is wrong, expired or revoked, or the account has no room for
    /// another app. Log in again.
    InvalidGrant,
    /// The grant type is unknown. A mistake of the app; do not retry.
    UnsupportedGrantType,
    /// A value this version does not know.
    Other {
        /// The value.
        code: String,
    },
}

impl From<core::OAuthErrorCode> for OAuthCode {
    fn from(code: core::OAuthErrorCode) -> Self {
        use core::OAuthErrorCode as C;
        match code {
            C::InvalidRequest => Self::InvalidRequest,
            C::InvalidClient => Self::InvalidClient,
            C::InvalidGrant => Self::InvalidGrant,
            C::UnsupportedGrantType => Self::UnsupportedGrantType,
            other => Self::Other {
                code: other.as_str().to_owned(),
            },
        }
    }
}

impl fmt::Display for OAuthCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use core::OAuthErrorCode as C;
        f.write_str(match self {
            Self::InvalidRequest => C::InvalidRequest.as_str(),
            Self::InvalidClient => C::InvalidClient.as_str(),
            Self::InvalidGrant => C::InvalidGrant.as_str(),
            Self::UnsupportedGrantType => C::UnsupportedGrantType.as_str(),
            Self::Other { code } => code,
        })
    }
}

/// Failure of a token request: code exchange, refresh or revocation.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Error)]
#[uniffi::export(Display)]
pub enum TokenFailure {
    /// The Hub judged the request and refused it.
    OAuth {
        /// The `error` value.
        code: OAuthCode,
        /// The `error_description` value. Text for people that may change.
        description: Option<String>,
    },
    /// Nothing is known about the token. Keep it and try again later.
    Transient {
        /// What happened.
        failure: TransientFailure,
    },
    /// The login was started at another Hub than the one of the client. Nothing was sent.
    WrongHub,
    /// A value is not valid. Nothing was sent.
    Input {
        /// What is wrong.
        problem: HubInputProblem,
    },
    /// Another failure.
    Other {
        /// Its text.
        detail: String,
    },
}

#[uniffi::export]
impl TokenFailure {
    /// Whether the code or refresh token is no longer valid. After a code exchange: start a new
    /// login.
    pub fn is_invalid_grant(&self) -> bool {
        matches!(
            self,
            Self::OAuth {
                code: OAuthCode::InvalidGrant,
                ..
            }
        )
    }
}

impl From<core::TokenError> for TokenFailure {
    fn from(error: core::TokenError) -> Self {
        use core::TokenError as E;
        match error {
            E::OAuth(error) => Self::OAuth {
                code: error.code.into(),
                description: error.description,
            },
            E::Transient(failure) => Self::Transient {
                failure: failure.into(),
            },
            E::WrongHub => Self::WrongHub,
            other => Self::Other {
                detail: other.to_string(),
            },
        }
    }
}

impl From<core::InvalidInput> for TokenFailure {
    fn from(problem: core::InvalidInput) -> Self {
        Self::Input {
            problem: problem.into(),
        }
    }
}

impl fmt::Display for TokenFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OAuth { code, .. } => write!(f, "the Hub refused the token request: {code}"),
            Self::Transient { failure } => failure.fmt(f),
            Self::WrongHub => f.write_str("the login belongs to another Hub"),
            Self::Input { problem } => problem.fmt(f),
            Self::Other { detail } => f.write_str(detail),
        }
    }
}

impl std::error::Error for TokenFailure {}

/// `code` values of the slot API.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ProblemCode {
    /// The body or a value is malformed.
    InvalidRequest,
    /// `If-Match` is not one quoted generation.
    InvalidIfMatch,
    /// The access token is missing, wrong or expired.
    Unauthorized,
    /// This token may not make this request.
    Forbidden,
    /// There is no such slot.
    NotFound,
    /// The key epoch does not fit, or the account has no key state.
    KeyEpochMismatch,
    /// The account revision does not fit.
    AccountRevisionMismatch,
    /// The slot generation does not fit.
    SlotGenerationMismatch,
    /// The request id was used for a different request.
    RequestIdReused,
    /// A size limit is exceeded.
    PayloadTooLarge,
    /// `If-Match` is missing.
    IfMatchRequired,
    /// Too many requests.
    RateLimited,
    /// A value this version does not know.
    Other {
        /// The value.
        code: String,
    },
}

impl From<core::ProblemCode> for ProblemCode {
    fn from(code: core::ProblemCode) -> Self {
        use core::ProblemCode as C;
        match code {
            C::InvalidRequest => Self::InvalidRequest,
            C::InvalidIfMatch => Self::InvalidIfMatch,
            C::Unauthorized => Self::Unauthorized,
            C::Forbidden => Self::Forbidden,
            C::NotFound => Self::NotFound,
            C::KeyEpochMismatch => Self::KeyEpochMismatch,
            C::AccountRevisionMismatch => Self::AccountRevisionMismatch,
            C::SlotGenerationMismatch => Self::SlotGenerationMismatch,
            C::RequestIdReused => Self::RequestIdReused,
            C::PayloadTooLarge => Self::PayloadTooLarge,
            C::IfMatchRequired => Self::IfMatchRequired,
            C::RateLimited => Self::RateLimited,
            other => Self::Other {
                code: other.as_str().to_owned(),
            },
        }
    }
}

impl fmt::Display for ProblemCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use core::ProblemCode as C;
        f.write_str(match self {
            Self::InvalidRequest => C::InvalidRequest.as_str(),
            Self::InvalidIfMatch => C::InvalidIfMatch.as_str(),
            Self::Unauthorized => C::Unauthorized.as_str(),
            Self::Forbidden => C::Forbidden.as_str(),
            Self::NotFound => C::NotFound.as_str(),
            Self::KeyEpochMismatch => C::KeyEpochMismatch.as_str(),
            Self::AccountRevisionMismatch => C::AccountRevisionMismatch.as_str(),
            Self::SlotGenerationMismatch => C::SlotGenerationMismatch.as_str(),
            Self::RequestIdReused => C::RequestIdReused.as_str(),
            Self::PayloadTooLarge => C::PayloadTooLarge.as_str(),
            Self::IfMatchRequired => C::IfMatchRequired.as_str(),
            Self::RateLimited => C::RateLimited.as_str(),
            Self::Other { code } => code,
        })
    }
}

/// Failure of a slot request.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ApiFailure {
    /// A value was refused. Nothing was sent.
    Input {
        /// What is wrong.
        problem: HubInputProblem,
    },
    /// The Hub refused this request, and this request changed nothing.
    Refused {
        /// HTTP status. Decides when `code` is missing or unknown.
        status: u16,
        /// The `code` value, if the response has one.
        code: Option<ProblemCode>,
        /// The `title` value. Text for people that may change.
        title: Option<String>,
        /// The `detail` value. Text for people that may change.
        detail: Option<String>,
    },
    /// Too many requests, a failed Hub, no connection or an unreadable response.
    Transient {
        /// What happened.
        failure: TransientFailure,
    },
    /// Another failure.
    Other {
        /// Its text.
        detail: String,
    },
}

impl From<core::ApiError> for ApiFailure {
    fn from(error: core::ApiError) -> Self {
        use core::ApiError as E;
        match error {
            E::Input(problem) => Self::Input {
                problem: problem.into(),
            },
            E::Refused(problem) => Self::Refused {
                status: problem.status,
                code: problem.code.map(Into::into),
                title: problem.title,
                detail: problem.detail,
            },
            E::Transient(failure) => Self::Transient {
                failure: failure.into(),
            },
            other => Self::Other {
                detail: other.to_string(),
            },
        }
    }
}

impl fmt::Display for ApiFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Input { problem } => problem.fmt(f),
            Self::Refused { status, code, .. } => {
                write!(f, "the Hub refused the request (HTTP {status}")?;
                match code {
                    Some(code) => write!(f, ", {code})"),
                    None => f.write_str(")"),
                }
            }
            Self::Transient { failure } => failure.fmt(f),
            Self::Other { detail } => f.write_str(detail),
        }
    }
}

/// What to do after a [`SessionFailure`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum NextStep {
    /// Ask the user to log in again.
    LogIn,
    /// Refresh the token once and send the request once more. The session does this itself.
    RefreshToken,
    /// Read the overview or the slot again and decide with the result.
    ReadAgain,
    /// Make the request again later. This call changed nothing in the slots or the key state.
    RetryLater {
        /// How long the Hub asked to wait, in seconds. Any `u64` is possible.
        after_seconds: Option<u64>,
    },
    /// The token refresh failed, but the Hub may already have replaced the refresh token. Make any
    /// request of the session again as soon as `after_seconds` allows; the session then sends the
    /// same refresh token first.
    ///
    /// The slot request of this call was not carried out: it was not sent, or it was refused with
    /// 401. If this is the step of the `failure` of an `Unconfirmed` write, an earlier sending may
    /// have been: keep what belongs to the write, such as new keys.
    RefreshAgain {
        /// What is left of the 60 seconds in which the Hub accepts the old refresh token, in whole
        /// seconds. This is an estimate; at zero the next request may end with a new login.
        within_seconds: u64,
        /// How long the Hub asked to wait, in seconds. The session sends no refresh before that.
        after_seconds: Option<u64>,
    },
    /// The Hub may have carried out the request. Call again with the same request object, or read
    /// again and compare with what was sent.
    ConfirmOutcome {
        /// How long the Hub asked to wait, in seconds. Any `u64` is possible.
        after_seconds: Option<u64>,
    },
    /// Sending the same request again does not help.
    DoNotRetry,
    /// A step this version does not know. Tell the user about the failure.
    Unknown,
}

impl From<core::NextStep> for NextStep {
    fn from(step: core::NextStep) -> Self {
        use core::NextStep as S;
        match step {
            S::LogIn => Self::LogIn,
            S::RefreshToken => Self::RefreshToken,
            S::ReadAgain => Self::ReadAgain,
            S::RetryLater { after } => Self::RetryLater {
                after_seconds: after.map(wait_seconds),
            },
            S::RefreshAgain { within, after } => Self::RefreshAgain {
                within_seconds: within.as_secs(),
                after_seconds: after.map(wait_seconds),
            },
            S::ConfirmOutcome { after } => Self::ConfirmOutcome {
                after_seconds: after.map(wait_seconds),
            },
            S::DoNotRetry => Self::DoNotRetry,
            _ => Self::Unknown,
        }
    }
}

/// How the Hub answered a write that ended as [`SessionFailure::Unconfirmed`].
///
/// This is for what the app tells the user. Whatever the kind is, the write may be in effect: a
/// conflict can also come from an earlier call with the same request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum UnconfirmedKind {
    /// A sending of this call got no usable response: none arrived, it was unreadable, or the Hub
    /// failed (5xx).
    ///
    /// This is also the kind if the first response was lost and the repetition was refused, with a
    /// conflict or for another reason. The refusal says nothing about the first sending, which may
    /// have been carried out.
    NoResponse,
    /// The Hub refused the only sending because the slot generation did not fit (412), and the
    /// account could not be read again.
    SlotConflict,
    /// The Hub refused the only sending with a conflict of the account (409), and the account could
    /// not be read again. For a slot that is another key epoch. For a change of the key state it is
    /// another key epoch, account revision or slot generation, or a request id that was used before
    /// (`request_id_reused`), so it does not prove that the account changed.
    AccountConflict,
    /// `HubSession.confirm_key_state` could not read the account. It sends no write, so it does not
    /// know how the write was answered. The kind of the error of the write itself still holds.
    NotRead,
    /// Another kind.
    Other,
}

impl From<core::UnconfirmedKind> for UnconfirmedKind {
    fn from(kind: core::UnconfirmedKind) -> Self {
        use core::UnconfirmedKind as K;
        match kind {
            K::NoResponse => Self::NoResponse,
            K::SlotConflict => Self::SlotConflict,
            K::AccountConflict => Self::AccountConflict,
            K::NotRead => Self::NotRead,
            _ => Self::Other,
        }
    }
}

/// Failure of a session request. [`SessionFailure::next_step`] tells what the app does next; every
/// variant carries it as `next`.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Error)]
#[uniffi::export(Display)]
pub enum SessionFailure {
    /// There is no valid login. Ask the user to log in again. Data keys stay valid.
    LoginRequired {
        /// Why the token store could not delete the tokens, if this call had it delete them and it
        /// could not. Delete them then.
        clear_failure: Option<String>,
        /// See [`SessionFailure::next_step`].
        next: NextStep,
    },
    /// New tokens arrived but could not be stored. The session keeps them in memory and tries to
    /// store them again with the next request.
    Store {
        /// The reason the token store gave.
        reason: String,
        /// See [`SessionFailure::next_step`].
        next: NextStep,
    },
    /// The token refresh failed. The tokens are kept.
    Refresh {
        /// Why the last refresh failed.
        failure: TokenFailure,
        /// Set if the Hub may already have replaced the refresh token: what is left of the 60
        /// seconds in which it accepts the old one, in whole seconds. The session remembers this in
        /// memory only: null after a restart of the app does not mean that the Hub kept the refresh
        /// token.
        within_seconds: Option<u64>,
        /// See [`SessionFailure::next_step`].
        next: NextStep,
    },
    /// The slot request failed.
    Api {
        /// Why.
        failure: ApiFailure,
        /// See [`SessionFailure::next_step`].
        next: NextStep,
    },
    /// A write may be in effect although it failed for the app. Every write whose outcome is
    /// unknown ends with this error and no other.
    ///
    /// Keep what belongs to the write, such as new keys, until the outcome is known. Deal with
    /// `failure`, then call again with the same request object, or read again and compare.
    Unconfirmed {
        /// How the Hub answered the write.
        kind: UnconfirmedKind,
        /// Why the outcome could not be found out. Never `Unconfirmed` itself. Its own `next` tells
        /// what has to happen first, for example a new login.
        failure: Box<SessionFailure>,
        /// See [`SessionFailure::next_step`].
        next: NextStep,
    },
    /// Another failure.
    Other {
        /// Its text.
        detail: String,
        /// See [`SessionFailure::next_step`].
        next: NextStep,
    },
}

#[uniffi::export]
impl SessionFailure {
    /// What the API rules tell the app to do next.
    ///
    /// For `Unconfirmed` this is always `ConfirmOutcome`; the step of its `failure` comes before.
    pub fn next_step(&self) -> NextStep {
        match self {
            Self::LoginRequired { next, .. }
            | Self::Store { next, .. }
            | Self::Refresh { next, .. }
            | Self::Api { next, .. }
            | Self::Unconfirmed { next, .. }
            | Self::Other { next, .. } => *next,
        }
    }
}

impl SessionFailure {
    /// `clear_failure` is what the token store answered if this call deleted the tokens.
    pub(crate) fn from_core(error: core::SessionError, clear_failure: Option<String>) -> Self {
        use core::SessionError as E;
        let next = error.next_step().into();
        match error {
            E::LoginRequired => Self::LoginRequired {
                clear_failure,
                next,
            },
            E::Store(core::StoreError(reason)) => Self::Store { reason, next },
            E::Refresh { error, within } => Self::Refresh {
                failure: error.into(),
                within_seconds: within.map(|within| within.as_secs()),
                next,
            },
            E::Api(error) => Self::Api {
                failure: error.into(),
                next,
            },
            E::Unconfirmed { kind, cause } => Self::Unconfirmed {
                kind: kind.into(),
                failure: Box::new(Self::from_core(*cause, clear_failure)),
                next,
            },
            other => Self::Other {
                detail: other.to_string(),
                next,
            },
        }
    }
}

impl fmt::Display for SessionFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LoginRequired { .. } => f.write_str("a new login is required"),
            Self::Store { reason, .. } => write!(f, "the tokens could not be stored: {reason}"),
            Self::Refresh { failure, .. } => write!(f, "the token refresh failed: {failure}"),
            Self::Api { failure, .. } => failure.fmt(f),
            Self::Unconfirmed { failure, .. } => write!(
                f,
                "the change may be in effect, but could not be confirmed: {failure}"
            ),
            Self::Other { detail, .. } => f.write_str(detail),
        }
    }
}

impl std::error::Error for SessionFailure {}
