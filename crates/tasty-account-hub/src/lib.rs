//! Client of the Tasty Hub app login and save slot API (docs/spec/hub-api.md).
//!
//! The crate has three layers:
//!
//! - Login: [`DesktopLogin`] (loopback redirect) and [`LoginAttempt`] (private URI scheme) produce a
//!   [`LoginGrant`], which [`HubClient::exchange_code`] turns into a [`TokenSet`].
//! - Requests: [`HubClient`] has one method for each request of the API. It holds no tokens.
//! - Session: [`Session`] refreshes tokens one at a time and turns the re-read rules of the API into
//!   outcome types.
//!
//! The app opens the browser and stores the tokens. The crate knows no device storage: a
//! [`Session`] hands new tokens to the app through [`TokenStore`] before it uses them.
//!
//! Slot contents are bytes and the key state is a JSON value. The crate neither opens envelopes nor
//! reads settings documents.
//!
//! # Threads
//!
//! Every request blocks the calling thread. Do not call from a UI thread or from inside an
//! asynchronous runtime; the HTTP client underneath panics in the latter case.
//!
//! # Android
//!
//! Certificates are checked by the operating system through `rustls-platform-verifier`. The app has
//! to initialize that crate with its `Context` before the first HTTPS request.
//!
//! # Secrets
//!
//! Tokens, authorization codes and PKCE verifiers are left out of `Debug` output and wiped when
//! dropped. Copies inside the HTTP and TLS buffers are out of reach of this crate.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod api;
mod client;
mod error;
mod hub_url;
mod json;
mod login;
mod loopback;
mod secret;
mod session;
mod token;
mod wire;

pub use api::{
    AccountProfile, KeyStateChange, KeyStateCommit, LoginProvider, MAX_COUNTER,
    MAX_DISPLAY_NAME_CHARS, MAX_KEY_STATE_BYTES, MAX_PAYLOAD_BYTES, SettingsOverview, SlotContent,
    SlotId, SlotReplacement, SlotSave, SlotSummary,
};
pub use client::HubClient;
pub use error::{
    ApiError, ApiProblem, InvalidInput, NextStep, OAuthError, OAuthErrorCode, ProblemCode,
    SetupError, TokenError, Transient, TransientKind,
};
pub use hub_url::{HubUrl, HubUrlError};
pub use login::{AppClient, AuthorizationRefusal, CallbackOutcome, LoginAttempt, LoginGrant};
pub use loopback::{CancelHandle, DesktopLogin, LoginError, PendingPage};
pub use secret::{AccessToken, RefreshToken};
/// JSON value type that carries the account key state.
pub use serde_json::Value;
pub use session::{
    ClearOutcome, KeyStateOutcome, SaveOutcome, Session, SessionError, StoreError, TokenStore,
    UnconfirmedKind,
};
pub use token::{DeviceName, TokenSet};
/// UUID type of account and request ids.
pub use uuid::Uuid;
