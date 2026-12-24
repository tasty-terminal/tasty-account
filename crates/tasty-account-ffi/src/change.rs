//! Everything that replaces the key state of an account.

use std::fmt;
use std::sync::Arc;

use tasty_account_envelope as core;

use crate::envelope::three;
use crate::envelope_error::EnvelopeFailure;
use crate::keys::{DataKey, KeyState, RecoveryKey, SharePassword};

/// One slot as the Hub returned it.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct SlotSnapshot {
    /// The generation of the slot.
    pub generation: u64,
    /// The bytes of the slot, null when it is empty.
    pub payload: Option<Vec<u8>>,
}

impl fmt::Debug for SlotSnapshot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SlotSnapshot")
            .field("generation", &self.generation)
            .field("payload_len", &self.payload.as_ref().map(Vec::len))
            .finish()
    }
}

/// The state of an account as the Hub returned it: what a change starts from.
///
/// All parts have to be read at the same account revision, and the commit has to expect that
/// revision. Compare the state with the device record first.
#[derive(Clone, Debug, uniffi::Record)]
pub struct AccountSnapshot {
    /// The account (a UUID).
    pub account_id: String,
    /// The key state, null when the account has none.
    pub key_state: Option<Arc<KeyState>>,
    /// Slots 1, 2 and 3 in order.
    pub slots: Vec<SlotSnapshot>,
}

/// The mode to start an account in.
#[derive(Clone, Debug, uniffi::Enum)]
pub enum NewMode {
    /// Encrypt with a new sharing password.
    Encrypted {
        /// The password.
        password: Arc<SharePassword>,
    },
    /// Do not encrypt.
    Plain,
}

impl NewMode {
    fn as_core(&self) -> core::NewMode<'_> {
        match self {
            Self::Encrypted { password } => core::NewMode::Encrypted(&password.password),
            Self::Plain => core::NewMode::Plain,
        }
    }
}

/// One slot of a [`KeyChange`].
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct SlotChange {
    /// The slot: 1, 2 or 3.
    pub slot: u8,
    /// The generation the slot must still have. The commit makes the one after it.
    pub expected_generation: u64,
    /// The new bytes, null to leave the slot empty.
    pub payload: Option<Vec<u8>>,
}

impl fmt::Debug for SlotChange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SlotChange")
            .field("slot", &self.slot)
            .field("expected_generation", &self.expected_generation)
            .field("payload_len", &self.payload.as_ref().map(Vec::len))
            .finish()
    }
}

/// Whether a commit has taken effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CommitCheck {
    /// The Hub holds what was sent. The commit succeeded.
    Committed,
    /// The Hub holds something else: another device changed the account first. Drop the new keys
    /// and start again from the latest state.
    NotCommitted,
}

crate::same_variants!(core::CommitCheck => CommitCheck { Committed, NotCommitted });

/// A new key state and the three slots that go with it. Commit it with a `KeyStateRequest`.
///
/// Until the commit is confirmed the app must not show the recovery key as finished or replace the
/// data key it keeps. If the commit turns out to have failed, drop this value and start again from
/// the latest state.
#[derive(Debug, uniffi::Object)]
pub struct KeyChange {
    /// The account the change was made for. Only the requests to the Hub need it.
    #[cfg_attr(not(feature = "hub"), allow(dead_code))]
    pub(crate) account_id: core::AccountId,
    pub(crate) change: core::KeyChange,
}

#[uniffi::export]
impl KeyChange {
    /// The new key state.
    pub fn key_state(&self) -> Arc<KeyState> {
        KeyState::wrap(self.change.key_state.clone())
    }

    /// Slots 1, 2 and 3 in order.
    pub fn slots(&self) -> Vec<SlotChange> {
        let slot = |slot: &core::SlotChange| SlotChange {
            slot: slot.slot.get(),
            expected_generation: slot.expected_generation.get(),
            payload: slot.payload.clone(),
        };
        self.change.slots.iter().map(slot).collect()
    }

    /// The new data key, to keep on the device with the new key epoch. Null when the new mode is
    /// plain.
    pub fn data_key(&self) -> Option<Arc<DataKey>> {
        let keys = self.change.keys.as_ref()?;
        Some(DataKey::wrap(keys.data_key.clone()))
    }

    /// The new recovery key, to show to the user once. Null when the new mode is plain.
    pub fn recovery_key(&self) -> Option<Arc<RecoveryKey>> {
        let keys = self.change.keys.as_ref()?;
        Some(RecoveryKey::wrap(keys.recovery_key.clone()))
    }

    /// Decides whether this change was committed, from the key state JSON (null for none) and the
    /// bytes of the three slots read from the Hub afterwards. `HubSession.confirm_key_state` reads
    /// and decides in one call.
    pub fn check_commit(
        &self,
        read_key_state: Option<String>,
        read_slots: Vec<Option<Vec<u8>>>,
    ) -> Result<CommitCheck, EnvelopeFailure> {
        let slots = three(read_slots)?;
        let slots = slots.each_ref().map(Option::as_deref);
        let check = self.change.check_commit(read_key_state.as_deref(), slots)?;
        Ok(check.into())
    }
}

/// The first save of an account that has no key state: fills one slot and leaves the others empty.
///
/// Check the account against the device record first: this device may remember a key state.
#[uniffi::export]
pub fn first_write(
    account: AccountSnapshot,
    mode: NewMode,
    slot: u8,
    document: Vec<u8>,
) -> Result<Arc<KeyChange>, EnvelopeFailure> {
    let slot = slot.try_into()?;
    change(&account, |account| {
        core::first_write(
            account,
            mode.as_core(),
            slot,
            &document,
            &mut core::OsRandom,
        )
    })
}

/// Turns encryption on, with a new password, data key and recovery key.
///
/// Also works for an account that never saved a slot or turned the password on: the change then
/// makes its first key state and leaves the three slots empty. Check the account against the device
/// record first: this device may remember a key state. An account without a key state whose slots
/// were written to fails with [`EnvelopeFailure::NoKeyState`].
#[uniffi::export]
pub fn enable_password(
    account: AccountSnapshot,
    new_password: Arc<SharePassword>,
) -> Result<Arc<KeyChange>, EnvelopeFailure> {
    change(&account, |account| {
        core::enable_password(account, &new_password.password, &mut core::OsRandom)
    })
}

/// Turns encryption off: the server can read the slots afterwards.
#[uniffi::export]
pub fn disable_password(
    account: AccountSnapshot,
    data_key: Arc<DataKey>,
) -> Result<Arc<KeyChange>, EnvelopeFailure> {
    change(&account, |account| {
        core::disable_password(account, &data_key.key)
    })
}

/// Sets a new password, and makes a new data key and recovery key.
///
/// `data_key` is the current one: the one on the device or, for a forgotten password, the one from
/// `KeyState.unlock_with_recovery_key`.
#[uniffi::export]
pub fn change_password(
    account: AccountSnapshot,
    data_key: Arc<DataKey>,
    new_password: Arc<SharePassword>,
) -> Result<Arc<KeyChange>, EnvelopeFailure> {
    change(&account, |account| {
        core::change_password(
            account,
            &data_key.key,
            &new_password.password,
            &mut core::OsRandom,
        )
    })
}

/// Makes a new recovery key, and with it a new data key. The password stays the same and has to be
/// typed again; a wrong one fails with [`EnvelopeFailure::AuthenticationFailed`].
#[uniffi::export]
pub fn renew_recovery_key(
    account: AccountSnapshot,
    current_password: Arc<SharePassword>,
) -> Result<Arc<KeyChange>, EnvelopeFailure> {
    change(&account, |account| {
        core::renew_recovery_key(account, &current_password.password, &mut core::OsRandom)
    })
}

/// Empties the three slots without opening them and starts again in a new mode, for when both the
/// password and the recovery key are lost. The contents cannot be brought back.
///
/// Takes the current key epoch and the three generations of the overview, so that it also works
/// when the key state itself cannot be read.
#[uniffi::export]
pub fn start_over(
    account_id: String,
    current_epoch: u64,
    generations: Vec<u64>,
    mode: NewMode,
) -> Result<Arc<KeyChange>, EnvelopeFailure> {
    let [one, two, three] = three(generations)?;
    let generations = [
        core::Generation::new(one)?,
        core::Generation::new(two)?,
        core::Generation::new(three)?,
    ];
    let account_id = account_id.parse()?;
    let change = core::start_over(
        account_id,
        core::KeyEpoch::new(current_epoch)?,
        generations,
        mode.as_core(),
        &mut core::OsRandom,
    )?;
    Ok(Arc::new(KeyChange { account_id, change }))
}

fn change(
    account: &AccountSnapshot,
    make: impl FnOnce(&core::AccountSnapshot<'_>) -> Result<core::KeyChange, core::Error>,
) -> Result<Arc<KeyChange>, EnvelopeFailure> {
    let slots = account
        .slots
        .iter()
        .map(|slot| {
            Ok(core::SlotSnapshot {
                generation: core::Generation::new(slot.generation)?,
                payload: slot.payload.as_deref(),
            })
        })
        .collect::<Result<_, EnvelopeFailure>>()?;
    let account_id = account.account_id.parse()?;
    let change = make(&core::AccountSnapshot {
        account_id,
        key_state: account.key_state.as_deref().map(|state| &state.state),
        slots: three(slots)?,
    })?;
    Ok(Arc::new(KeyChange { account_id, change }))
}
