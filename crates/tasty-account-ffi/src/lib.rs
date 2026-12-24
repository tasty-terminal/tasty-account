//! UniFFI bindings of the Tasty account library for Tasty Android (docs/spec/crates.md).
//!
//! The bindings copy the types of the three crates below into records, enums, errors and objects
//! that Kotlin can use. They add no rules of their own. The order of the steps (read, open, merge,
//! seal, save) is up to the app.
//!
//! - Settings document: [`SettingsDocument`] reads, lists, imports, creates and overwrites. The
//!   sections Android has are [`SettingsSection`] values. What only the app can judge (its icons,
//!   its keys, its SVG renderer) it answers through [`AppChecks`]. [`actions`], [`default_actions`]
//!   and [`fill_actions`] are the action registry.
//! - Envelope: [`seal_slot`] and [`open_slot`] for the slots, [`KeyState`] to unlock the
//!   [`DataKey`], [`first_write`], [`enable_password`], [`disable_password`], [`change_password`],
//!   [`renew_recovery_key`] and [`start_over`] for every [`KeyChange`], and
//!   [`check_device_record`] and [`update_device_record`] for what the device remembers.
//! - Hub: `HubClient` starts a `HubLogin` and exchanges its code for a `TokenSet`.
//!   `HubSession` makes the slot requests and keeps the tokens in the app's `TokenStore`.
//!
//! # Features
//!
//! `hub` is on by default. Without it the Hub part above is missing, and neither the Hub client nor
//! its HTTP and TLS crates are linked. The rest is the same either way.
//!
//! # Threads
//!
//! Every call blocks the calling thread until it is done. Do not call from the UI thread:
//! requests to the Hub wait for the network (up to minutes for the slots), and everything that
//! takes a [`SharePassword`] runs Argon2id with 64 MiB of memory or more. Reading and writing
//! documents works on up to 4 MiB of text.
//!
//! # Certificates
//!
//! This section applies only with the feature `hub`.
//!
//! HTTPS certificates are checked by Android through `rustls-platform-verifier`. This crate does
//! not set that up. Before the first HTTPS request, the app's own crate has to call one of the
//! `init_with_*` functions of `rustls_platform_verifier::android` with the app's `Context`, and the
//! app has to contain the Kotlin component of that crate.
//!
//! Every version of `rustls-platform-verifier` has a state of its own. The app has to initialize the
//! one version that `reqwest` uses in the app's dependency graph; initializing another one has no
//! effect here. Without it, checking a certificate panics. Do not count on catching that in Kotlin:
//! a library built with `panic = "abort"` ends the process.
//!
//! # Secrets
//!
//! Data keys, passwords, recovery keys and tokens are objects here. They are wiped when the last
//! handle is gone, so close them (`use { }`) rather than leaving them to the garbage collector.
//! None of them shows its content in `Debug` or `toString()`. Where a secret has to cross the
//! boundary it is a byte array, which Kotlin can overwrite after use, and not a string.
//!
//! The buffers that UniFFI uses to move a byte array between Kotlin and Rust are out of reach of
//! this crate and are freed without being wiped.
//!
//! # Linking into an app's library
//!
//! An app links this crate as an rlib into its own cdylib, with `use tasty_account_ffi as _;` in
//! its crate root, and generates the bindings from that one library. The namespace is
//! `tasty_account`. The crate sets up no process-wide state: no logger, no asynchronous runtime,
//! no panic hook.
#![forbid(unsafe_code)]
#![deny(missing_docs)]
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing,
        clippy::string_slice,
        clippy::unreachable
    )
)]

uniffi::setup_scaffolding!("tasty_account");

mod actions;
mod change;
mod checks;
mod device;
mod document;
mod document_error;
mod envelope;
mod envelope_error;
#[cfg(feature = "hub")]
mod hub;
#[cfg(feature = "hub")]
mod hub_error;
mod keys;
mod secret;
mod sections;
#[cfg(feature = "hub")]
mod session;

pub use actions::{
    ActionInfo, ActionPair, AndroidUse, actions, default_actions, fill_actions, find_action,
};
pub use change::{
    AccountSnapshot, CommitCheck, KeyChange, NewMode, SlotChange, SlotSnapshot, change_password,
    disable_password, enable_password, first_write, renew_recovery_key, start_over,
};
pub use checks::{AppCheckError, AppChecks};
pub use device::{
    AccountStatus, DeviceFailure, DeviceRecord, SeenAccount, SeenKeyState, check_device_record,
    seen_account, update_device_record,
};
pub use document::{
    AndroidSection, DocumentHeader, DroppedValue, LostValues, OverwriteWarning, Platform,
    ReadSection, RepairedSection, SaveInfo, SectionEntry, SectionProvenance, SectionState,
    SettingsDocument, check_section, repair_section,
};
pub use document_error::{
    DocumentFailure, DropReason, ImportFailure, SectionFailure, ValueKind, ValueProblem,
    WriteFailure,
};
pub use envelope::{AccountMode, SlotContext, SlotKey, next_save, open_slot, seal_slot};
pub use envelope_error::{EnvelopeFailure, RecoveryKeyProblem};
#[cfg(feature = "hub")]
pub use hub::{HubClient, HubLogin, LoginCallback, LoginGrant, TokenSet};
#[cfg(feature = "hub")]
pub use hub_error::{
    ApiFailure, HubInputProblem, HubSetupFailure, HubUrlProblem, NextStep, OAuthCode, ProblemCode,
    SessionFailure, TokenFailure, TransientFailure, TransientKind, UnconfirmedKind,
};
pub use keys::{DataKey, KeyState, RecoveryKey, SharePassword};
pub use sections::{
    BarWidth, EasyControlEntry, EasyControlsSection, EntryText, GivenText, Icon, KeyRemoteSection,
    KeyToken, KeybindingsSection, LanguageSection, Layout, LayoutAddition, LayoutBars,
    LayoutSideBar, LayoutStripBar, LayoutWidget, LayoutsSection, PadAxis, PadPlace, RemoteKey,
    SettingsSection, UserSvg, key_token_text, layout_addition, parse_key_token,
};
#[cfg(feature = "hub")]
pub use session::{
    AccountProfile, ClearOutcome, HubKeyState, HubSession, KeyStateCommit, KeyStateOutcome,
    KeyStateRequest, LoginProvider, LogoutReport, SaveOutcome, SettingsOverview, SlotContent,
    SlotSave, SlotSummary, TokenStore, TokenStoreError,
};

/// The size limits of the formats, so that the app can check before it reads or asks.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct Limits {
    /// The largest settings document in bytes. Check the size of a file before reading it.
    pub document_bytes: u64,
    /// The longest device name in a document and on the Hub, in Unicode code points.
    pub device_name_chars: u64,
    /// The longest slot name, in Unicode code points.
    pub slot_name_chars: u64,
    /// The largest user SVG in bytes of UTF-8.
    pub svg_bytes: u64,
    /// The most buttons in the easy controls bar.
    pub easy_control_buttons: u64,
    /// The deepest menu of the easy controls. The menu of a button is at depth 1.
    pub easy_control_depth: u64,
    /// The most layouts in a document.
    pub layouts: u64,
    /// The fewest code points of a new sharing password, after NFC normalization.
    pub new_password_chars: u64,
}

/// The size limits of the formats.
#[uniffi::export]
pub fn limits() -> Limits {
    use tasty_account_doc as doc;
    Limits {
        document_bytes: count(doc::MAX_DOCUMENT_BYTES),
        device_name_chars: count(doc::MAX_DEVICE_NAME_CHARS),
        slot_name_chars: count(doc::MAX_SLOT_NAME_CHARS),
        svg_bytes: count(doc::sections::MAX_SVG_BYTES),
        easy_control_buttons: count(doc::sections::EasyControls::MAX_BUTTONS),
        easy_control_depth: count(doc::sections::EasyControls::MAX_DEPTH),
        layouts: count(doc::sections::Layouts::MAX),
        new_password_chars: count(tasty_account_envelope::MIN_PASSWORD_CHARS),
    }
}

/// A wait in whole seconds, rounded up so that nobody asks too early.
///
/// Times cross the boundary as `u64` seconds. A UniFFI `Duration` cannot hold every value a Hub can
/// send: Kotlin throws for 2^63 seconds and more, and the error that carried the time would be lost.
#[cfg(feature = "hub")]
fn wait_seconds(wait: std::time::Duration) -> u64 {
    wait.as_secs()
        .saturating_add(u64::from(wait.subsec_nanos() > 0))
}

/// UniFFI has no `usize`.
fn count(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

/// Copies fieldless variants of one enum to the variants of the same name of another.
macro_rules! same_variants {
    ($from:ty => $to:ty { $($variant:ident),* $(,)? }) => {
        impl From<$from> for $to {
            fn from(value: $from) -> Self {
                match value {
                    $(<$from>::$variant => Self::$variant,)*
                }
            }
        }
    };
}
use same_variants;

#[cfg(test)]
mod document_tests;
#[cfg(test)]
mod envelope_tests;
#[cfg(all(test, feature = "hub"))]
mod hub_tests;
#[cfg(test)]
mod vector_tests;
