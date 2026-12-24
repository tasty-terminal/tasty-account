//! A logged-in app and its requests for the save slots.

use std::cell::RefCell;
use std::fmt;
use std::sync::Arc;

use tasty_account_hub as core;

use crate::change::KeyChange;
use crate::envelope_error::EnvelopeFailure;
use crate::hub::{HubClient, TokenSet};
use crate::hub_error::{HubInputProblem, HubSetupFailure, SessionFailure, TokenFailure};
use crate::keys::KeyState;
use crate::secret::secret_text;

/// The device storage failed.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Error)]
#[uniffi::export(Display)]
pub enum TokenStoreError {
    /// The tokens could not be stored or deleted.
    Failed {
        /// Reason for people. Must not contain a token.
        reason: String,
    },
}

impl fmt::Display for TokenStoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self::Failed { reason } = self;
        write!(f, "the token store failed: {reason}")
    }
}

impl std::error::Error for TokenStoreError {}

impl From<uniffi::UnexpectedUniFFICallbackError> for TokenStoreError {
    /// Leaves out the text of the exception, which could contain a token.
    fn from(_: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::Failed {
            reason: "unexpected exception in the token store".to_owned(),
        }
    }
}

/// Where the app keeps the refresh token of one Hub and account: encrypted by a key of the Android
/// Keystore.
///
/// The session calls these methods on the thread of the request and while it holds its lock. They
/// must not call the session, which would block forever.
#[uniffi::export(with_foreign)]
pub trait TokenStore: Send + Sync {
    /// Replaces the stored refresh token and account id. Return only when they are written to disk:
    /// the session uses the new tokens after this succeeds, and the old ones end then.
    fn save(&self, tokens: Arc<TokenSet>) -> Result<(), TokenStoreError>;

    /// Deletes the stored tokens, after a logout or when the login is no longer valid. A failure is
    /// reported by the call that caused it.
    fn clear(&self) -> Result<(), TokenStoreError>;
}

thread_local! {
    /// Why the store could not delete the tokens during the call this thread is making. The Hub
    /// client cannot take that failure. It calls the store on the thread of the call, so calls on
    /// other threads do not mix with it.
    static CLEAR_FAILURE: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Runs one call of a session. Also returns why the store could not delete the tokens, if this call
/// had it delete them and it could not.
fn with_clear_failure<T>(call: impl FnOnce() -> T) -> (T, Option<String>) {
    // The store may use another session inside a call, so what was there is put back.
    let outer = CLEAR_FAILURE.take();
    let result = call();
    (result, CLEAR_FAILURE.replace(outer))
}

/// Passes the calls of the session to the app's store.
struct StoreAdapter {
    app: Arc<dyn TokenStore>,
}

impl core::TokenStore for StoreAdapter {
    fn save(&self, tokens: &core::TokenSet) -> Result<(), core::StoreError> {
        self.app
            .save(TokenSet::wrap(tokens.clone()))
            .map_err(|TokenStoreError::Failed { reason }| core::StoreError(reason))
    }

    fn clear(&self) {
        let failure = self.app.clear().err();
        CLEAR_FAILURE.set(failure.map(|TokenStoreError::Failed { reason }| reason));
    }
}

/// A logged-in app and its tokens.
///
/// Use one session for all threads: it refreshes the tokens one at a time. Every request blocks
/// the calling thread, for a slot up to minutes. Do not call from the UI thread, and do not send many
/// slot requests at once: the Hub may limit how many large ones an account has open (429).
#[derive(uniffi::Object)]
pub struct HubSession {
    session: core::Session,
}

#[uniffi::export]
impl HubSession {
    /// Starts a session with the tokens of a new login and stores them first. If storing fails, try
    /// again with the same tokens or give them up with `HubClient.revoke`.
    #[uniffi::constructor]
    pub fn start(
        client: Arc<HubClient>,
        tokens: Arc<TokenSet>,
        store: Arc<dyn TokenStore>,
    ) -> Result<Arc<Self>, TokenStoreError> {
        let session = core::Session::start(
            client.client.clone(),
            core::AppClient::Android,
            &tokens.tokens,
            Arc::new(StoreAdapter { app: store }),
        )
        .map_err(|core::StoreError(reason)| TokenStoreError::Failed { reason })?;
        Ok(Arc::new(Self { session }))
    }

    /// Continues a login from the stored account id and refresh token (UTF-8 bytes; overwrite the
    /// array afterwards). Sends nothing; the first request refreshes the tokens.
    ///
    /// Make a request soon after a restart: the session does not know whether the Hub has already
    /// replaced the refresh token before the restart.
    #[uniffi::constructor]
    pub fn restore(
        client: Arc<HubClient>,
        account_id: String,
        refresh_token: Vec<u8>,
        store: Arc<dyn TokenStore>,
    ) -> Result<Arc<Self>, HubSetupFailure> {
        let mut token = secret_text(refresh_token)
            .filter(|token| !token.is_empty())
            .ok_or(HubInputProblem::RefreshToken)?;
        let account_id = parse_account(&account_id)?;
        let session = core::Session::restore(
            client.client.clone(),
            core::AppClient::Android,
            account_id,
            core::RefreshToken::new(std::mem::take(&mut *token)),
            Arc::new(StoreAdapter { app: store }),
        );
        Ok(Arc::new(Self { session }))
    }

    /// The account of this session (a UUID).
    pub fn account_id(&self) -> String {
        self.session.account_id().to_string()
    }

    /// Ends the login: deletes the tokens from the store, then disconnects the app on the Hub. The
    /// session is over in every case.
    ///
    /// When the user logs out, the app also deletes the data key it stored, and keeps the device
    /// record. When a login ends by itself ([`SessionFailure::LoginRequired`]), it keeps the data
    /// key too: the next login of the same account uses it.
    pub fn logout(&self) -> LogoutReport {
        let (revoked, clear_failure) = with_clear_failure(|| self.session.logout());
        LogoutReport {
            clear_failure,
            revoke_failure: revoked.err().map(Into::into),
        }
    }

    /// Reads the key state and the summaries of the three slots.
    pub fn overview(&self) -> Result<SettingsOverview, SessionFailure> {
        self.call(|session| session.overview())
    }

    /// Reads one slot.
    pub fn read_slot(&self, slot: u8) -> Result<SlotContent, SessionFailure> {
        let slot = slot_id(slot)?;
        self.call(|session| session.read_slot(slot))
    }

    /// Saves one slot. Never saves over a change of another device.
    ///
    /// After `Unconfirmed` the save may have happened: call again with the same `save` to find out.
    /// After any other error this call saved nothing. A save made for another account is refused
    /// with [`HubInputProblem::OtherAccount`] before anything is sent.
    pub fn save_slot(&self, save: Arc<SlotSave>) -> Result<SaveOutcome, SessionFailure> {
        self.call(|session| session.save_slot(&save.save))
    }

    /// Empties one slot.
    ///
    /// After `Unconfirmed` the slot may have been cleared: call again with the same values to find
    /// out. After any other error this call cleared nothing.
    pub fn clear_slot(
        &self,
        slot: u8,
        expected_generation: u64,
    ) -> Result<ClearOutcome, SessionFailure> {
        let slot = slot_id(slot)?;
        self.call(|session| session.clear_slot(slot, expected_generation))
    }

    /// Replaces the key state and all three slots at once.
    ///
    /// After `Unconfirmed` the change may have happened: call again with the same `request`, or
    /// [`HubSession::confirm_key_state`]. Keep the new keys until then. After any other error this
    /// call changed nothing. A request made for another account is refused with
    /// [`HubInputProblem::OtherAccount`] before anything is sent.
    pub fn replace_key_state(
        &self,
        request: Arc<KeyStateRequest>,
    ) -> Result<KeyStateOutcome, SessionFailure> {
        self.call(|session| session.replace_key_state(&request.change))
    }

    /// Reads the account again and tells whether `request` is in effect. A request made for another
    /// account is refused with [`HubInputProblem::OtherAccount`]: this account says nothing about
    /// its outcome.
    pub fn confirm_key_state(
        &self,
        request: Arc<KeyStateRequest>,
    ) -> Result<KeyStateOutcome, SessionFailure> {
        self.call(|session| session.confirm_key_state(&request.change))
    }
}

impl HubSession {
    fn call<A, B: From<A>>(
        &self,
        request: impl FnOnce(&core::Session) -> Result<A, core::SessionError>,
    ) -> Result<B, SessionFailure> {
        let (result, clear_failure) = with_clear_failure(|| request(&self.session));
        result
            .map(Into::into)
            .map_err(|error| SessionFailure::from_core(error, clear_failure))
    }
}

fn parse_account(id: &str) -> Result<core::Uuid, HubSetupFailure> {
    core::Uuid::parse_str(id).map_err(|_| HubInputProblem::AccountId.into())
}

fn slot_id(number: u8) -> Result<core::SlotId, SessionFailure> {
    core::SlotId::new(number)
        .map_err(|error| SessionFailure::from_core(core::ApiError::from(error).into(), None))
}

/// How a logout went. The session is over in every case.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct LogoutReport {
    /// Why the token store could not delete the tokens in this call, if it could not. Delete them
    /// then.
    pub clear_failure: Option<String>,
    /// Why the Hub could not be told, if it could not. The connection may remain; tell the user
    /// that the list of connected apps on the Hub website can end it.
    pub revoke_failure: Option<TokenFailure>,
}

/// The key state as the Hub returned it. Not a text field, so that it does not get into logs with
/// the overview: it contains the locked data key.
#[derive(uniffi::Object)]
pub struct HubKeyState {
    json: String,
}

#[uniffi::export]
impl HubKeyState {
    /// The JSON.
    pub fn json(&self) -> String {
        self.json.clone()
    }

    /// Reads and checks it. The overview is usable even if this fails.
    pub fn read(&self) -> Result<Arc<KeyState>, EnvelopeFailure> {
        KeyState::parse(self.json.clone())
    }
}

impl fmt::Debug for HubKeyState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("HubKeyState(..)")
    }
}

/// What the app shows to tell the user which account is logged in.
///
/// Only for display. Two accounts can have the same name and service, and both can change: compare
/// the `account_id` of the overview to find out whether it is the same account.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
#[uniffi::export(Debug)]
pub struct AccountProfile {
    /// The name on the Hub, made safe to show in one line: it has no control characters, line breaks
    /// or characters that change the text direction, and at most 64 characters (Unicode code
    /// points). Null if nothing is left of it.
    ///
    /// Personal data: `toString()` leaves it out. Do not log it.
    pub display_name: Option<String>,
    /// The service of the latest login.
    pub login_provider: LoginProvider,
}

impl fmt::Debug for AccountProfile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AccountProfile")
            .field("login_provider", &self.login_provider)
            .finish_non_exhaustive()
    }
}

/// The service with which the user logs in to the Hub.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum LoginProvider {
    /// GitHub.
    Github,
    /// Google.
    Google,
    /// Naver.
    Naver,
    /// A service this version does not know. Show the name alone.
    Other,
}

crate::same_variants!(core::LoginProvider => LoginProvider { Github, Google, Naver, Other });

/// State of the account: the key state and what the Hub knows about each slot.
#[derive(Clone, Debug, uniffi::Record)]
pub struct SettingsOverview {
    /// The account (a UUID).
    pub account_id: String,
    /// Name and login service of the account, for display.
    pub account: AccountProfile,
    /// Rises with every change of a slot or of the key state.
    pub account_revision: u64,
    /// The key state, null if the account never saved a slot or turned the password on.
    pub key_state: Option<Arc<HubKeyState>>,
    /// The key epoch, also when the key state cannot be read. 0 without a key state.
    pub key_epoch: u64,
    /// Slots 1, 2 and 3 in order.
    pub slots: Vec<SlotSummary>,
}

impl From<core::SettingsOverview> for SettingsOverview {
    fn from(overview: core::SettingsOverview) -> Self {
        let slot = |slot: core::SlotSummary| SlotSummary {
            slot: slot.slot.get(),
            generation: slot.generation,
            empty: slot.empty,
            saved_at: slot.saved_at,
            size: slot.size,
        };
        Self {
            key_epoch: overview.key_epoch(),
            account_id: overview.account_id.to_string(),
            account: AccountProfile {
                display_name: overview.account.display_name,
                login_provider: overview.account.login_provider.into(),
            },
            account_revision: overview.account_revision,
            key_state: overview.key_state.map(|state| {
                Arc::new(HubKeyState {
                    json: state.to_string(),
                })
            }),
            slots: overview.slots.map(slot).into(),
        }
    }
}

/// What the overview says about one slot.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct SlotSummary {
    /// The slot: 1, 2 or 3.
    pub slot: u8,
    /// Slot generation. Rises by 1 with every save and every clear.
    pub generation: u64,
    /// Whether the slot has no content.
    pub empty: bool,
    /// Time of the last save on the clock of the Hub (RFC 3339, UTC). Null for an empty slot.
    pub saved_at: Option<String>,
    /// Payload size in bytes.
    pub size: u64,
}

/// Content of one slot.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct SlotContent {
    /// The slot: 1, 2 or 3.
    pub slot: u8,
    /// Slot generation.
    pub generation: u64,
    /// Key epoch of the account.
    pub key_epoch: u64,
    /// Time of the save on the clock of the Hub (RFC 3339, UTC). Null for an empty slot.
    pub saved_at: Option<String>,
    /// The bytes for `open_slot`. Null for an empty slot.
    pub payload: Option<Vec<u8>>,
}

impl fmt::Debug for SlotContent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SlotContent")
            .field("slot", &self.slot)
            .field("generation", &self.generation)
            .field("key_epoch", &self.key_epoch)
            .field("saved_at", &self.saved_at)
            .field("payload_len", &self.payload.as_ref().map(Vec::len))
            .finish()
    }
}

impl From<core::SlotContent> for SlotContent {
    fn from(content: core::SlotContent) -> Self {
        Self {
            slot: content.slot.get(),
            generation: content.generation,
            key_epoch: content.key_epoch,
            saved_at: content.saved_at,
            payload: content.payload,
        }
    }
}

/// One save of a slot, with a request id that belongs to exactly this content and this account.
///
/// Keep the object and send it again if the outcome is unknown; make a new one for every other
/// save. Drop it when the user logs out or changes the account. It lives in memory only. After a
/// restart of the app, read the slot and compare.
#[derive(Debug, uniffi::Object)]
pub struct SlotSave {
    save: core::SlotSave,
}

#[uniffi::export]
impl SlotSave {
    /// Prepares a save. `account_id` is the one of the overview that the save was made from; a
    /// session of another account refuses the save. `expected_generation` is the generation the app
    /// last read. `payload` comes from `seal_slot` with the generation after it.
    #[uniffi::constructor]
    pub fn new(
        account_id: String,
        slot: u8,
        expected_generation: u64,
        key_epoch: u64,
        payload: Vec<u8>,
    ) -> Result<Arc<Self>, HubSetupFailure> {
        let account_id = parse_account(&account_id)?;
        let slot = core::SlotId::new(slot)?;
        let save = core::SlotSave::new(account_id, slot, expected_generation, key_epoch, payload)?;
        Ok(Arc::new(Self { save }))
    }

    /// The id that lets the Hub recognize a repeated request (a UUID).
    pub fn request_id(&self) -> String {
        self.save.request_id().to_string()
    }
}

/// The request that commits a [`KeyChange`], with a request id that belongs to exactly this
/// content and to the account of the change. Keep the object until the outcome is known, and drop it
/// when the user logs out or changes the account. It lives in memory only.
#[derive(Debug, uniffi::Object)]
pub struct KeyStateRequest {
    change: core::KeyStateChange,
}

#[uniffi::export]
impl KeyStateRequest {
    /// Prepares the request. `expected_account_revision` is the one of the overview that the change
    /// was made from.
    #[uniffi::constructor]
    pub fn new(
        change: Arc<KeyChange>,
        expected_account_revision: u64,
    ) -> Result<Arc<Self>, HubSetupFailure> {
        let account_id = core::Uuid::from_bytes(*change.account_id.as_bytes());
        let change = &change.change;
        let key_state = change
            .key_state
            .to_json()
            .parse()
            .map_err(|_| HubSetupFailure::from(HubInputProblem::KeyState))?;
        let slots = change.slots.each_ref().map(|slot| core::SlotReplacement {
            expected_generation: slot.expected_generation.get(),
            payload: slot.payload.clone(),
        });
        let change =
            core::KeyStateChange::new(account_id, expected_account_revision, key_state, slots)?;
        Ok(Arc::new(Self { change }))
    }

    /// The id that lets the Hub recognize a repeated request (a UUID).
    pub fn request_id(&self) -> String {
        self.change.request_id().to_string()
    }
}

/// Result of `HubSession.save_slot`.
///
/// If `observed` is set, this call got no success response: the session read again after a conflict
/// and found that the save is in effect. Compare what it read with the device record before using
/// it, like every other answer of the Hub. The state may be older than the recorded one.
#[derive(Clone, Debug, uniffi::Enum)]
pub enum SaveOutcome {
    /// The slot holds the payload that was sent.
    Saved {
        /// Generation of the slot.
        generation: u64,
        /// The slot as it was read again. Null after a success response.
        observed: Option<SlotContent>,
    },
    /// The slot has other content than this save. Another device saved first, or, when the response
    /// to a sending was lost, this save took effect and another device then saved over it. Show the
    /// current content and ask the user before saving again.
    SlotChanged {
        /// The slot as it is now.
        current: SlotContent,
    },
    /// The key state is not the one the payload was made for. Compare `current` with the device
    /// record.
    KeyStateChanged {
        /// The account as it is now.
        current: SettingsOverview,
    },
}

impl From<core::SaveOutcome> for SaveOutcome {
    fn from(outcome: core::SaveOutcome) -> Self {
        use core::SaveOutcome as O;
        match outcome {
            O::Saved {
                generation,
                observed,
            } => Self::Saved {
                generation,
                observed: observed.map(Into::into),
            },
            O::SlotChanged { current } => Self::SlotChanged {
                current: current.into(),
            },
            O::KeyStateChanged { current } => Self::KeyStateChanged {
                current: current.into(),
            },
        }
    }
}

/// Result of `HubSession.clear_slot`.
///
/// If `observed` is set, this call got no success response: the session read again after a conflict
/// and found that the slot was cleared. Compare what it read with the device record before using it.
#[derive(Clone, Debug, uniffi::Enum)]
pub enum ClearOutcome {
    /// The slot is empty.
    Cleared {
        /// Generation of the slot.
        generation: u64,
        /// The account as it was read again. Null after a success response.
        observed: Option<SettingsOverview>,
    },
    /// The Hub refused the request because the slot or the key state changed. Show the new overview.
    Changed {
        /// The account as it is now.
        current: SettingsOverview,
        /// Whether the slot may have been cleared before it changed again: the first response was
        /// lost, and the repetition was refused. Only if this is false may the app say that
        /// nothing was cleared.
        ///
        /// This is about this call alone. If an earlier call for the same request ended as
        /// `Unconfirmed`, the app has to remember that itself.
        maybe_applied: bool,
    },
}

impl From<core::ClearOutcome> for ClearOutcome {
    fn from(outcome: core::ClearOutcome) -> Self {
        use core::ClearOutcome as O;
        match outcome {
            O::Cleared {
                generation,
                observed,
            } => Self::Cleared {
                generation,
                observed: observed.map(Into::into),
            },
            O::Changed {
                current,
                maybe_applied,
            } => Self::Changed {
                current: current.into(),
                maybe_applied,
            },
        }
    }
}

/// Numbers after a successful change of the key state.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct KeyStateCommit {
    /// Account revision.
    pub account_revision: u64,
    /// New key epoch.
    pub key_epoch: u64,
    /// Generations the change gave to slots 1, 2 and 3.
    pub generations: Vec<u64>,
}

/// Result of `HubSession.replace_key_state` and `HubSession.confirm_key_state`.
///
/// If `observed` is set, this call got no success response: the session read again and found that
/// the change is in effect. Compare what it read with the device record before using it.
#[derive(Clone, Debug, uniffi::Enum)]
pub enum KeyStateOutcome {
    /// The change is in effect. Only now replace the stored data key and show a new recovery key as
    /// final.
    Committed {
        /// The numbers of the change. `generations` are the ones the change gave to the slots. If
        /// `observed` is set, `account_revision` is the one that was read again, and the
        /// generations the slots have now are in `observed.slots`: they are higher if another
        /// device has saved since.
        commit: KeyStateCommit,
        /// The account as it was read again. Null after a success response. For a key state that is
        /// not encrypted, this is the overview read before the slots were compared one by one.
        observed: Option<SettingsOverview>,
    },
    /// The change is not in effect. Drop the new keys and start over from `current`.
    Superseded {
        /// The account as it is now.
        current: SettingsOverview,
        /// Whether the change may have been in effect before the account changed again: the first
        /// response was lost, and the repetition was refused. Always true after
        /// `HubSession.confirm_key_state`, which sends no write and does not know how the
        /// earlier one was answered. Only if this is false may the app say that the change was not
        /// carried out.
        ///
        /// This is about this call alone. If an earlier call for the same request ended as
        /// `Unconfirmed`, the app has to remember that itself.
        maybe_applied: bool,
    },
}

impl From<core::KeyStateOutcome> for KeyStateOutcome {
    fn from(outcome: core::KeyStateOutcome) -> Self {
        use core::KeyStateOutcome as O;
        match outcome {
            O::Committed { commit, observed } => Self::Committed {
                commit: KeyStateCommit {
                    account_revision: commit.account_revision,
                    key_epoch: commit.key_epoch,
                    generations: commit.generations.into(),
                },
                observed: observed.map(Into::into),
            },
            O::Superseded {
                current,
                maybe_applied,
            } => Self::Superseded {
                current: current.into(),
                maybe_applied,
            },
        }
    }
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;
