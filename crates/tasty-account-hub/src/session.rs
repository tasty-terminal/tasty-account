//! Requests of a logged-in app: token refresh and the re-read rules of the slot API.

use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use uuid::Uuid;

use crate::api::{KeyStateChange, KeyStateCommit, SettingsOverview, SlotContent, SlotId, SlotSave};
use crate::client::HubClient;
use crate::error::{
    ApiError, InvalidInput, NextStep, ProblemCode, TokenError, Transient, TransientKind,
};
use crate::login::AppClient;
use crate::secret::{AccessToken, RefreshToken, same_secret};
use crate::token::TokenSet;

/// Longest wait before the next refresh that the session accepts from `Retry-After`.
const MAX_REFRESH_WAIT: Duration = Duration::from_secs(60 * 60);

/// The Hub returns the new pair for a replaced refresh token this long.
const REFRESH_GRACE: Duration = Duration::from_secs(60);

/// The device storage refused to keep the tokens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreError(
    /// Reason for people. Must not contain a token.
    pub String,
);

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the tokens could not be stored: {}", self.0)
    }
}

impl std::error::Error for StoreError {}

/// Where the app keeps the tokens of one Hub and account.
///
/// The session calls these methods while it holds its lock. They must not call the session.
pub trait TokenStore: Send + Sync {
    /// Replaces the stored tokens. The session uses the new tokens only after this succeeds.
    fn save(&self, tokens: &TokenSet) -> Result<(), StoreError>;

    /// Deletes the stored tokens, after a logout or when the login is no longer valid.
    fn clear(&self);
}

/// Failure of a [`Session`] request.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum SessionError {
    /// There is no valid login. The tokens are deleted; ask the user to log in again. Data keys
    /// stay valid.
    LoginRequired,
    /// New tokens arrived but could not be stored. The session keeps them in memory and tries to
    /// store them again with the next request.
    Store(StoreError),
    /// The token refresh failed. The tokens are kept.
    ///
    /// - [`TokenError::OAuth`]: the Hub refused the refresh for a mistake of the app. Trying again
    ///   does not help, even if `within` is set.
    /// - [`TokenError::Transient`]: try again later. If `retry_after` is set, the session sends no
    ///   refresh before that time, which is at most one hour.
    Refresh {
        /// Why the last refresh failed.
        error: TokenError,
        /// Set if the Hub may already have replaced the refresh token, by this refresh or by an
        /// earlier one since the last success. The session remembers this until a refresh succeeds
        /// or the login ends.
        ///
        /// The Hub returns the new pair for the old token for 60 seconds after replacing it. Later
        /// it takes the old token for a leak and ends the login. This is what is left of the 60
        /// seconds, see [`NextStep::RefreshAgain`].
        ///
        /// The session remembers this in memory only, see [`Session::restore`]: `None` after a
        /// restart of the app does not mean that the Hub kept the refresh token.
        within: Option<Duration>,
    },
    /// The slot request failed.
    Api(ApiError),
    /// A write may be in effect although it failed for the app. Its response was lost or
    /// unreadable, the Hub failed (5xx), or the account could not be read again after a conflict.
    ///
    /// Every write whose outcome is unknown ends with this error and no other. Keep what belongs to
    /// the write, such as new keys, until the outcome is known. Deal with `cause`, then call again
    /// with the same request, or read again and compare.
    Unconfirmed {
        /// How the Hub answered the write.
        kind: UnconfirmedKind,
        /// Why the outcome could not be found out. Never `Unconfirmed` itself.
        cause: Box<SessionError>,
    },
}

/// How the Hub answered a write that ended as [`SessionError::Unconfirmed`].
///
/// This is for what the app tells the user. Whatever the kind is, the write may be in effect: a
/// conflict can also come from an earlier call with the same request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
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
    /// [`Session::confirm_key_state`] could not read the account. It sends no write, so it does not
    /// know how the write was answered. The kind of the error of the write itself still holds.
    NotRead,
}

impl SessionError {
    /// What the API rules tell the app to do next.
    ///
    /// For [`Unconfirmed`](Self::Unconfirmed) this is always [`NextStep::ConfirmOutcome`]. Its
    /// `cause` tells what has to happen before that, for example a new login.
    pub fn next_step(&self) -> NextStep {
        match self {
            Self::LoginRequired => NextStep::LogIn,
            Self::Store(_) => NextStep::RetryLater { after: None },
            Self::Refresh {
                error: TokenError::Transient(t),
                within: Some(within),
            } => NextStep::RefreshAgain {
                within: *within,
                after: t.retry_after,
            },
            Self::Refresh {
                error: TokenError::Transient(t),
                within: None,
            } => NextStep::RetryLater {
                after: t.retry_after,
            },
            Self::Refresh { .. } => NextStep::DoNotRetry,
            // The session has already refreshed the token and sent the request once more, which is
            // all the API allows.
            Self::Api(e) if e.status() == Some(401) => NextStep::DoNotRetry,
            Self::Api(e) => e.next_step(),
            Self::Unconfirmed { .. } => NextStep::ConfirmOutcome {
                after: self.retry_after(),
            },
        }
    }

    fn retry_after(&self) -> Option<Duration> {
        match self {
            Self::Refresh {
                error: TokenError::Transient(t),
                ..
            }
            | Self::Api(ApiError::Transient(t)) => t.retry_after,
            Self::Unconfirmed { cause, .. } => cause.retry_after(),
            _ => None,
        }
    }
}

impl fmt::Display for SessionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LoginRequired => f.write_str("a new login is required"),
            Self::Store(e) => e.fmt(f),
            Self::Refresh { error, .. } => write!(f, "the token refresh failed: {error}"),
            Self::Api(e) => e.fmt(f),
            Self::Unconfirmed { cause, .. } => {
                write!(
                    f,
                    "the change may be in effect, but could not be confirmed: {cause}"
                )
            }
        }
    }
}

impl std::error::Error for SessionError {}

impl From<ApiError> for SessionError {
    fn from(e: ApiError) -> Self {
        Self::Api(e)
    }
}

/// Result of [`Session::save_slot`].
///
/// If `observed` is set, this call got no success response: the session read again after a conflict
/// and found that the save is in effect. Compare what it read with what the device remembers before
/// using it, like every other answer of the Hub. The state may be older than the remembered one.
#[derive(Debug, Clone, PartialEq)]
pub enum SaveOutcome {
    /// The slot holds the payload that was sent.
    Saved {
        /// Generation of the slot.
        generation: u64,
        /// The slot as it was read again. `None` after a success response.
        observed: Option<SlotContent>,
    },
    /// The slot has other content than this save. Another device saved first, or, when the response
    /// to a sending was lost, this save took effect and another device then saved over it. Show the
    /// current content and ask the user before saving again.
    SlotChanged {
        /// The slot as it is now.
        current: SlotContent,
    },
    /// The key state is not the one the payload was made for. Compare `current` with what the
    /// device remembers: a higher epoch means another device changed the password, or turned it off
    /// if the mode is now plain; a missing key state means a first save only if this device never
    /// saw one for the account.
    KeyStateChanged {
        /// The account as it is now.
        current: SettingsOverview,
    },
}

/// Result of [`Session::clear_slot`].
///
/// If `observed` is set, this call got no success response: the session read again after a conflict
/// and found that the slot was cleared. Compare what it read with what the device remembers before
/// using it.
#[derive(Debug, Clone, PartialEq)]
pub enum ClearOutcome {
    /// The slot is empty.
    Cleared {
        /// Generation of the slot.
        generation: u64,
        /// The account as it was read again. `None` after a success response.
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

/// Result of [`Session::replace_key_state`] and [`Session::confirm_key_state`].
///
/// If `observed` is set, this call got no success response: the session read again and found that
/// the change is in effect. Compare what it read with what the device remembers before using it.
#[derive(Debug, Clone, PartialEq)]
pub enum KeyStateOutcome {
    /// The change is in effect. Only now show a new recovery key as final.
    Committed {
        /// The numbers of the change. `generations` are the ones the change gave to the slots. If
        /// `observed` is set, `account_revision` is the one that was read again, and the
        /// generations the slots have now are in `observed.slots`: they are higher if another
        /// device has saved since.
        commit: KeyStateCommit,
        /// The account as it was read again. `None` after a success response. For a key state that
        /// is not encrypted, this is the overview read before the slots were compared one by one.
        observed: Option<SettingsOverview>,
    },
    /// The change is not in effect. Drop the new keys and start over from `current`.
    Superseded {
        /// The account as it is now.
        current: SettingsOverview,
        /// Whether the change may have been in effect before the account changed again: the first
        /// response was lost, and the repetition was refused. Always true after
        /// [`Session::confirm_key_state`], which sends no write and does not know how the
        /// earlier one was answered. Only if this is false may the app say that the change was not
        /// carried out.
        ///
        /// This is about this call alone. If an earlier call for the same request ended as
        /// `Unconfirmed`, the app has to remember that itself.
        maybe_applied: bool,
    },
}

/// A logged-in app and its tokens.
///
/// Share one session between threads: it refreshes the tokens one at a time, and threads that wait
/// for a refresh use its result. Slot requests of several threads are sent at the same time. Do not
/// send many at once: the Hub may limit how many large ones an account has open (429).
pub struct Session {
    client: HubClient,
    app: AppClient,
    account_id: Uuid,
    store: Arc<dyn TokenStore>,
    /// Number of finished refreshes. Tells a request whether one ended since it began.
    refreshes: AtomicU64,
    state: Mutex<State>,
}

struct State {
    /// `None` after the login ended.
    login: Option<Login>,
    /// Result of the last refresh, if it failed.
    last_failure: Option<SessionError>,
    /// No refresh before this time (`Retry-After`).
    hold_until: Option<Instant>,
}

struct Login {
    refresh: RefreshToken,
    access: Option<Access>,
    /// When the first refresh that may have replaced `refresh` was sent. The Hub replaced the token
    /// after that, if it did.
    maybe_replaced: Option<Instant>,
    /// Received but not yet stored.
    unsaved: Option<(TokenSet, Instant)>,
}

/// An access token handed to one request.
struct Issued {
    token: AccessToken,
    /// Number of finished refreshes when the token was handed out.
    refreshes: u64,
}

struct Access {
    token: AccessToken,
    expires: Option<Instant>,
    /// The Hub answered 401 to this token. It is not used again.
    rejected: bool,
}

impl Login {
    fn install(&mut self, tokens: TokenSet, received: Instant) {
        self.refresh = tokens.refresh_token;
        self.maybe_replaced = None;
        self.access = Some(Access {
            token: tokens.access_token,
            expires: received.checked_add(tokens.expires_in),
            rejected: false,
        });
    }

    /// Notes a 401, unless the token has been replaced since it was handed out.
    fn reject(&mut self, issued: &Issued) {
        if let Some(access) = &mut self.access
            && same_secret(issued.token.expose(), access.token.expose())
        {
            access.rejected = true;
        }
    }

    /// What is left of the time in which the Hub returns the pair for a token it may have replaced.
    fn grace_left(&self) -> Option<Duration> {
        self.maybe_replaced
            .map(|sent| REFRESH_GRACE.saturating_sub(sent.elapsed()))
    }
}

impl fmt::Debug for Session {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Session")
            .field("hub", self.client.hub())
            .field("app", &self.app)
            .field("account_id", &self.account_id)
            .finish_non_exhaustive()
    }
}

impl Session {
    /// Starts a session with the tokens of a new login and stores them first.
    pub fn start(
        client: HubClient,
        app: AppClient,
        tokens: &TokenSet,
        store: Arc<dyn TokenStore>,
    ) -> Result<Self, StoreError> {
        let received = Instant::now();
        store.save(tokens)?;
        let session = Self::restore(
            client,
            app,
            tokens.account_id,
            tokens.refresh_token.clone(),
            store,
        );
        if let Some(login) = &mut session.lock().login {
            login.install(tokens.clone(), received);
        }
        Ok(session)
    }

    /// Continues a login from the stored refresh token. The first request refreshes the tokens.
    ///
    /// A session remembers only in memory that the Hub may already have replaced the refresh token.
    /// This is lost when the app restarts. [`NextStep::RetryLater`] after a restart therefore does
    /// not guarantee that the token was not replaced before; make the next request as soon as
    /// `after` allows.
    pub fn restore(
        client: HubClient,
        app: AppClient,
        account_id: Uuid,
        refresh_token: RefreshToken,
        store: Arc<dyn TokenStore>,
    ) -> Self {
        Self {
            client,
            app,
            account_id,
            store,
            refreshes: AtomicU64::new(0),
            state: Mutex::new(State {
                login: Some(Login {
                    refresh: refresh_token,
                    access: None,
                    maybe_replaced: None,
                    unsaved: None,
                }),
                last_failure: None,
                hold_until: None,
            }),
        }
    }

    /// The account of this session.
    pub fn account_id(&self) -> Uuid {
        self.account_id
    }

    /// Ends the login: deletes the tokens from the store, then disconnects the app on the Hub.
    ///
    /// The tokens are deleted in every case. On an error the connection may remain on the Hub; tell
    /// the user that the list of connected apps on the Hub website can end it.
    pub fn logout(&self) -> Result<(), TokenError> {
        let login = {
            let mut state = self.lock();
            self.store.clear();
            state.login.take()
        };
        let Some(login) = login else { return Ok(()) };
        let token = match login.unsaved {
            Some((tokens, _)) => tokens.refresh_token,
            None => login.refresh,
        };
        self.client.revoke(self.app, token.expose())
    }

    /// Reads the key state and the summaries of the three slots.
    pub fn overview(&self) -> Result<SettingsOverview, SessionError> {
        let overview = self.with_token(|token| self.client.overview(token))?;
        if overview.account_id != self.account_id {
            return Err(ApiError::from(Transient::unreadable(200)).into());
        }
        Ok(overview)
    }

    /// Reads one slot.
    pub fn read_slot(&self, slot: SlotId) -> Result<SlotContent, SessionError> {
        self.with_token(|token| self.client.read_slot(token, slot))
    }

    /// Saves one slot.
    ///
    /// A lost response is followed by one repetition of the same request. If the slot generation
    /// does not fit (412), the slot is read again: equal bytes mean that the save had succeeded. The
    /// session never saves over a change of another device.
    ///
    /// After [`SessionError::Unconfirmed`] the save may have happened. Call again with the same
    /// `save` to find out. After any other error this call saved nothing. The
    /// [kind](UnconfirmedKind) tells whether the Hub refused the save and only reading again
    /// failed. If a lost response came before the refusal, it is [`UnconfirmedKind::NoResponse`].
    ///
    /// A save made for another account is refused with [`InvalidInput::OtherAccount`] before
    /// anything is sent.
    pub fn save_slot(&self, save: &SlotSave) -> Result<SaveOutcome, SessionError> {
        self.check_account(save.account_id)?;
        let (lost, result) =
            self.write(|token| self.client.save_slot(token, save), is_slot_conflict);
        match result {
            Ok(generation) => Ok(SaveOutcome::Saved {
                generation,
                observed: None,
            }),
            Err(SessionError::Api(e)) if e.status() == Some(412) => {
                let current = self
                    .read_slot(save.slot)
                    .map_err(unconfirmed(conflict_kind(lost, &e)))?;
                Ok(if current.payload.as_ref() == Some(&save.payload) {
                    SaveOutcome::Saved {
                        generation: current.generation,
                        observed: Some(current),
                    }
                } else {
                    SaveOutcome::SlotChanged { current }
                })
            }
            Err(SessionError::Api(e)) if is_conflict(&e) => Ok(SaveOutcome::KeyStateChanged {
                current: self
                    .overview()
                    .map_err(unconfirmed(conflict_kind(lost, &e)))?,
            }),
            Err(e) => Err(e),
        }
    }

    /// Empties one slot.
    ///
    /// If the generation does not fit (412), the overview is read again: an empty slot at
    /// `expected_generation + 1` means that the request had succeeded.
    ///
    /// After [`SessionError::Unconfirmed`] the slot may have been cleared. Call again with the same
    /// values to find out. After any other error this call cleared nothing. The
    /// [kind](UnconfirmedKind) tells whether the Hub refused the request and only reading again
    /// failed. If a lost response came before the refusal, it is [`UnconfirmedKind::NoResponse`].
    pub fn clear_slot(
        &self,
        slot: SlotId,
        expected_generation: u64,
    ) -> Result<ClearOutcome, SessionError> {
        let (lost, result) = self.write(
            |token| self.client.clear_slot(token, slot, expected_generation),
            is_slot_conflict,
        );
        match result {
            Ok(generation) => Ok(ClearOutcome::Cleared {
                generation,
                observed: None,
            }),
            Err(SessionError::Api(e)) if is_slot_conflict(&e) => {
                let current = self
                    .overview()
                    .map_err(unconfirmed(conflict_kind(lost, &e)))?;
                let now = current.slot(slot);
                Ok(
                    if e.status() == Some(412)
                        && now.empty
                        && now.generation.checked_sub(1) == Some(expected_generation)
                    {
                        ClearOutcome::Cleared {
                            generation: now.generation,
                            observed: Some(current),
                        }
                    } else {
                        ClearOutcome::Changed {
                            current,
                            maybe_applied: lost,
                        }
                    },
                )
            }
            Err(e) => Err(e),
        }
    }

    /// Replaces the key state and all three slots at once.
    ///
    /// A lost response is followed by one repetition of the same request, and a conflict (409) by
    /// [`confirm_key_state`](Self::confirm_key_state).
    ///
    /// After [`SessionError::Unconfirmed`] the change may have happened. Call again with the same
    /// `change`, or confirm. After any other error this call changed nothing. The
    /// [kind](UnconfirmedKind) tells whether the Hub refused the change and only reading again
    /// failed. If a lost response came before the refusal, it is [`UnconfirmedKind::NoResponse`].
    ///
    /// A change made for another account is refused with [`InvalidInput::OtherAccount`] before
    /// anything is sent.
    pub fn replace_key_state(
        &self,
        change: &KeyStateChange,
    ) -> Result<KeyStateOutcome, SessionError> {
        self.check_account(change.account_id)?;
        let (lost, result) = self.write(
            |token| self.client.replace_key_state(token, change),
            |e| e.status() == Some(409),
        );
        match result {
            Ok(commit) => Ok(KeyStateOutcome::Committed {
                commit,
                observed: None,
            }),
            Err(SessionError::Api(e)) if e.status() == Some(409) => {
                self.compare_key_state(change, conflict_kind(lost, &e))
            }
            Err(e) => Err(e),
        }
    }

    /// Reads the account again and tells whether `change` is in effect.
    ///
    /// The key state has to equal the one that was sent. A key state in encrypted mode contains
    /// random values, so that is enough. In any other mode the bytes of all three slots have to be
    /// equal too. Equal generations alone prove nothing.
    ///
    /// If the account cannot be read, the kind of the error is [`UnconfirmedKind::NotRead`].
    ///
    /// A change made for another account is refused with [`InvalidInput::OtherAccount`]: this
    /// account says nothing about its outcome.
    pub fn confirm_key_state(
        &self,
        change: &KeyStateChange,
    ) -> Result<KeyStateOutcome, SessionError> {
        self.check_account(change.account_id)?;
        self.compare_key_state(change, UnconfirmedKind::NotRead)
    }

    /// `kind` is the kind of the error if the account cannot be read. It also tells whether the
    /// change may have been carried out: not if the Hub refused the only sending.
    fn compare_key_state(
        &self,
        change: &KeyStateChange,
        kind: UnconfirmedKind,
    ) -> Result<KeyStateOutcome, SessionError> {
        let current = self.overview().map_err(unconfirmed(kind))?;
        let mut same = current.key_state.as_ref() == Some(&change.key_state);
        let encrypted = change.key_state.get("mode").and_then(|m| m.as_str()) == Some("encrypted");
        if same && !encrypted {
            for (id, sent) in SlotId::ALL.into_iter().zip(&change.slots) {
                if self.read_slot(id).map_err(unconfirmed(kind))?.payload != sent.payload {
                    same = false;
                    break;
                }
            }
        }
        Ok(if same {
            KeyStateOutcome::Committed {
                commit: KeyStateCommit {
                    account_revision: current.account_revision,
                    key_epoch: current.key_epoch(),
                    generations: change.new_generations(),
                },
                observed: Some(current),
            }
        } else {
            KeyStateOutcome::Superseded {
                current,
                maybe_applied: kind != UnconfirmedKind::AccountConflict,
            }
        })
    }

    /// Refuses a request made for another account. The Hub cannot notice the mistake: it keeps the
    /// request ids of each account apart.
    fn check_account(&self, made_for: Uuid) -> Result<(), SessionError> {
        if made_for == self.account_id {
            Ok(())
        } else {
            Err(ApiError::from(InvalidInput::OtherAccount).into())
        }
    }

    /// Sends a write, and repeats it once if its response was lost.
    ///
    /// An error after which the write may be in effect becomes [`SessionError::Unconfirmed`]; after
    /// a lost response that is every error. The errors that `can_reconcile` picks are returned as
    /// they are: the caller reads again and finds out.
    ///
    /// Also returns whether the response of the first sending was lost. No answer to the second one
    /// tells what became of the first.
    fn write<T>(
        &self,
        request: impl Fn(&AccessToken) -> Result<T, ApiError>,
        can_reconcile: impl Fn(&ApiError) -> bool,
    ) -> (bool, Result<T, SessionError>) {
        let no_response = unconfirmed(UnconfirmedKind::NoResponse);
        match self.with_token(&request) {
            Err(SessionError::Api(ApiError::Transient(t)))
                if t.kind == TransientKind::ResponseLost => {}
            Err(SessionError::Api(ApiError::Transient(t))) if t.outcome_unknown() => {
                return (false, Err(no_response(ApiError::from(t).into())));
            }
            result => return (false, result),
        }
        let result = self.with_token(&request).map_err(|e| match e {
            SessionError::Api(e) if can_reconcile(&e) => SessionError::Api(e),
            e => no_response(e),
        });
        (true, result)
    }

    /// Sends a request; on 401 refreshes once and sends it once more.
    fn with_token<T>(
        &self,
        request: impl Fn(&AccessToken) -> Result<T, ApiError>,
    ) -> Result<T, SessionError> {
        let issued = self.access_token(None)?;
        match request(&issued.token) {
            Err(e) if e.status() == Some(401) => {
                let issued = self.access_token(Some(&issued))?;
                let result = request(&issued.token);
                if matches!(&result, Err(e) if e.status() == Some(401))
                    && let Some(login) = &mut self.lock().login
                {
                    login.reject(&issued);
                }
                Ok(result?)
            }
            result => Ok(result?),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The current access token, refreshed if it is missing, expired or was refused with 401.
    /// `rejected` is the token that this request has just been refused with.
    fn access_token(&self, rejected: Option<&Issued>) -> Result<Issued, SessionError> {
        let refreshes_before = match rejected {
            Some(issued) => issued.refreshes,
            None => self.refreshes.load(Ordering::Acquire),
        };
        let mut state = self.lock();
        let state = &mut *state;
        // Changes only while the lock is held.
        let refreshes = self.refreshes.load(Ordering::Acquire);
        let login = state.login.as_mut().ok_or(SessionError::LoginRequired)?;
        if let Some((tokens, received)) = login.unsaved.take() {
            if let Err(e) = self.store.save(&tokens) {
                login.unsaved = Some((tokens, received));
                return Err(SessionError::Store(e));
            }
            login.install(tokens, received);
        }
        if let Some(issued) = rejected {
            login.reject(issued);
        }
        if let Some(access) = &login.access {
            let expired = access.expires.is_some_and(|at| Instant::now() >= at);
            if !expired && !access.rejected {
                return Ok(Issued {
                    token: access.token.clone(),
                    refreshes,
                });
            }
        }
        // Another thread refreshed since the token was handed out or while this one waited for the
        // lock, or the Hub asked to wait.
        let shared = refreshes != refreshes_before;
        let wait = state
            .hold_until
            .map(|until| until.saturating_duration_since(Instant::now()))
            .filter(|wait| !wait.is_zero());
        if let (true, Some(failure)) = (shared || wait.is_some(), &state.last_failure) {
            let mut failure = failure.clone();
            if let SessionError::Refresh { error, within } = &mut failure {
                *within = login.grace_left();
                if let TokenError::Transient(t) = error {
                    t.retry_after = wait;
                }
            }
            return Err(failure);
        }

        let sent = Instant::now();
        let (first_unknown, result) = self.refresh_twice(&login.refresh);
        let result = match result {
            Ok(tokens) if tokens.account_id != self.account_id => {
                Err(TokenError::Transient(Transient::unreadable(200)))
            }
            result => result,
        };
        let received = Instant::now();
        let refreshes = refreshes.wrapping_add(1);
        state.last_failure = None;
        state.hold_until = None;
        let result = match result {
            Ok(tokens) => match self.store.save(&tokens) {
                Ok(()) => {
                    let token = tokens.access_token.clone();
                    login.install(tokens, received);
                    Ok(Issued { token, refreshes })
                }
                Err(e) => {
                    login.unsaved = Some((tokens, received));
                    Err(SessionError::Store(e))
                }
            },
            Err(e) if e.is_invalid_grant() => {
                self.store.clear();
                state.login = None;
                Err(SessionError::LoginRequired)
            }
            Err(mut error) => {
                let mut unknown = first_unknown;
                if let TokenError::Transient(t) = &mut error {
                    t.earlier_outcome_unknown |= first_unknown || login.maybe_replaced.is_some();
                    unknown |= t.outcome_unknown();
                    t.retry_after = t.retry_after.map(|wait| wait.min(MAX_REFRESH_WAIT));
                    state.hold_until = t.retry_after.and_then(|wait| received.checked_add(wait));
                }
                if unknown {
                    // The first of several such refreshes counts: the time does not start over.
                    login.maybe_replaced.get_or_insert(sent);
                }
                Err(SessionError::Refresh {
                    error,
                    within: login.grace_left(),
                })
            }
        };
        state.last_failure = result.as_ref().err().cloned();
        self.refreshes.store(refreshes, Ordering::Release);
        result
    }

    /// Refreshes, and repeats at once with the same token if no usable response arrived.
    ///
    /// The Hub may have replaced the refresh token. It returns the new pair again for 60 seconds
    /// only and later ends the login, so this must not wait for the next request of the app.
    ///
    /// Also returns whether the outcome of the first sending is unknown. No failure of the second
    /// one tells it.
    fn refresh_twice(&self, refresh: &RefreshToken) -> (bool, Result<TokenSet, TokenError>) {
        match self.client.refresh(self.app, refresh) {
            Err(TokenError::Transient(t))
                if t.kind == TransientKind::ResponseLost
                    || (t.kind == TransientKind::Unreadable && t.status == Some(200)) =>
            {
                (true, self.client.refresh(self.app, refresh))
            }
            result => (false, result),
        }
    }
}

/// Keeps a failure together with the fact that the write may have been carried out.
fn unconfirmed(kind: UnconfirmedKind) -> impl Fn(SessionError) -> SessionError {
    move |cause| SessionError::Unconfirmed {
        kind,
        cause: Box::new(cause),
    }
}

/// The kind of a write that was refused with the conflict `e`. `lost` tells whether an earlier
/// sending of the same call got no response.
fn conflict_kind(lost: bool, e: &ApiError) -> UnconfirmedKind {
    if lost {
        UnconfirmedKind::NoResponse
    } else if e.status() == Some(412) {
        UnconfirmedKind::SlotConflict
    } else {
        UnconfirmedKind::AccountConflict
    }
}

/// Conflicts of a slot write that reading again can explain.
fn is_slot_conflict(e: &ApiError) -> bool {
    e.status() == Some(412) || is_conflict(e)
}

/// 409, except for a request id that belongs to a different request.
fn is_conflict(e: &ApiError) -> bool {
    matches!(e, ApiError::Refused(p)
        if p.status == 409 && p.code != Some(ProblemCode::RequestIdReused))
}
