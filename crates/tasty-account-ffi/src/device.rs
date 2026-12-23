//! What a device remembers about an account, to notice an old state or a lost encryption.

use std::fmt;
use std::sync::Arc;

use tasty_account_envelope as core;

use crate::envelope::{AccountMode, three};
use crate::envelope_error::EnvelopeFailure;
use crate::keys::KeyState;

/// What a device remembers about one account of one Hub.
///
/// It is not secret and outlives a logout. Store the fields separately for each Hub address and
/// account.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct DeviceRecord {
    /// The mode seen last.
    pub mode: AccountMode,
    /// The key epoch seen last.
    pub key_epoch: u64,
    /// The generation of slots 1, 2 and 3 seen last, null for a slot never seen.
    pub generations: Vec<Option<u64>>,
}

/// The mode and the key epoch of a key state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Record)]
pub struct SeenKeyState {
    /// The mode.
    pub mode: AccountMode,
    /// The key epoch.
    pub key_epoch: u64,
}

/// What the Hub reported about an account.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct SeenAccount {
    /// The key state, null when the account has none.
    pub key_state: Option<SeenKeyState>,
    /// The generation of slots 1, 2 and 3 in the answer, null for a slot that was not asked for.
    pub generations: Vec<Option<u64>>,
}

/// How an accepted answer compares with the record.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum AccountStatus {
    /// Neither the Hub nor this device knows a key state: the next save is a first write.
    Unused,
    /// This device sees the account for the first time. Show the mode to the user.
    FirstSeen,
    /// The key epoch is the one this device remembers.
    SameKeys,
    /// Another device changed the key state. The data key on this device is outdated; in encrypted
    /// mode the user has to type the password again.
    KeysChanged,
}

crate::same_variants!(core::AccountStatus => AccountStatus {
    Unused, FirstSeen, SameKeys, KeysChanged,
});

/// Why an answer of the Hub must not be used. Stop loading and saving, and tell the user.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Error)]
#[uniffi::export(Display)]
pub enum DeviceFailure {
    /// The account was encrypted and the Hub now says it is plain. Continue only after the user
    /// confirms that they turned the password off, with [`accept_plain`].
    PlainDowngrade,
    /// The same without a newer key epoch. Turning the password off always raises the epoch, so
    /// the user cannot confirm this.
    PlainInSameEpoch,
    /// This device has seen a key state and the Hub now says there is none.
    KeyStateMissing,
    /// The key epoch is older than the one this device has seen.
    KeyEpochRollback {
        /// The epoch in the record.
        remembered: u64,
        /// The epoch the Hub reported.
        received: u64,
        /// The mode the Hub reported, which is accepted if the user has the record forgotten.
        mode: AccountMode,
    },
    /// The generation of a slot is older than the one this device has seen.
    SlotRollback {
        /// The slot.
        slot: u8,
        /// The generation in the record.
        remembered: u64,
        /// The generation the Hub reported.
        received: u64,
        /// The mode the Hub reported, which is accepted if the user has the record forgotten.
        mode: AccountMode,
    },
    /// The record or the answer passed in is not valid. Says nothing about the Hub.
    InvalidInput {
        /// What is wrong.
        failure: EnvelopeFailure,
    },
    /// Another reason.
    Other {
        /// Its text.
        detail: String,
    },
}

#[uniffi::export]
impl DeviceFailure {
    /// Whether the app may offer to forget the record of this account.
    ///
    /// After the user confirms the warning, delete the record and check the answer again without
    /// one. That gives up the protection against a downgrade, so the warning has to say when the
    /// `mode` to accept is plain.
    pub fn can_forget_record(&self) -> bool {
        self.to_core()
            .is_some_and(|alert| alert.can_forget_record())
    }
}

impl DeviceFailure {
    /// `None` for a failure that is not an alert of the core crate.
    fn to_core(&self) -> Option<core::DeviceAlert> {
        use core::DeviceAlert as A;
        Some(match *self {
            Self::PlainDowngrade => A::PlainDowngrade,
            Self::PlainInSameEpoch => A::PlainInSameEpoch,
            Self::KeyStateMissing => A::KeyStateMissing,
            Self::KeyEpochRollback {
                remembered,
                received,
                mode,
            } => A::KeyEpochRollback {
                remembered: core::KeyEpoch::new(remembered).ok()?,
                received: core::KeyEpoch::new(received).ok()?,
                mode: mode.into(),
            },
            Self::SlotRollback {
                slot,
                remembered,
                received,
                mode,
            } => A::SlotRollback {
                slot: slot.try_into().ok()?,
                remembered: core::Generation::new(remembered).ok()?,
                received: core::Generation::new(received).ok()?,
                mode: mode.into(),
            },
            Self::InvalidInput { .. } | Self::Other { .. } => return None,
        })
    }
}

impl From<core::DeviceAlert> for DeviceFailure {
    fn from(alert: core::DeviceAlert) -> Self {
        use core::DeviceAlert as A;
        match alert {
            A::PlainDowngrade => Self::PlainDowngrade,
            A::PlainInSameEpoch => Self::PlainInSameEpoch,
            A::KeyStateMissing => Self::KeyStateMissing,
            A::KeyEpochRollback {
                remembered,
                received,
                mode,
            } => Self::KeyEpochRollback {
                remembered: remembered.get(),
                received: received.get(),
                mode: mode.into(),
            },
            A::SlotRollback {
                slot,
                remembered,
                received,
                mode,
            } => Self::SlotRollback {
                slot: slot.get(),
                remembered: remembered.get(),
                received: received.get(),
                mode: mode.into(),
            },
            other => Self::Other {
                detail: other.to_string(),
            },
        }
    }
}

impl From<EnvelopeFailure> for DeviceFailure {
    fn from(failure: EnvelopeFailure) -> Self {
        Self::InvalidInput { failure }
    }
}

impl fmt::Display for DeviceFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (self.to_core(), self) {
            (Some(alert), _) => alert.fmt(f),
            (None, Self::InvalidInput { failure }) => failure.fmt(f),
            (None, Self::Other { detail }) => f.write_str(detail),
            // Only for numbers no Hub answer can have.
            (None, _) => f.write_str("the Hub returned an older state"),
        }
    }
}

impl std::error::Error for DeviceFailure {}

/// What to compare with the record, from a key state (null when the account has none) and the
/// generations of slots 1, 2 and 3 (null for a slot that was not asked for).
#[uniffi::export]
pub fn seen_account(
    key_state: Option<Arc<KeyState>>,
    generations: Vec<Option<u64>>,
) -> SeenAccount {
    SeenAccount {
        key_state: key_state.map(|state| SeenKeyState {
            mode: state.mode(),
            key_epoch: state.key_epoch(),
        }),
        generations,
    }
}

/// Compares an answer of the Hub with the record of this device, null when it has none. Call it
/// before using the answer.
#[uniffi::export]
pub fn check_device_record(
    record: Option<DeviceRecord>,
    seen: SeenAccount,
) -> Result<AccountStatus, DeviceFailure> {
    let record = record.map(|record| record.to_core()).transpose()?;
    Ok(core::DeviceRecord::check(record.as_ref(), &seen.to_core()?)?.into())
}

/// Checks like [`check_device_record`] and returns the record to keep from now on. Null only for
/// an account without a key state.
#[uniffi::export]
pub fn update_device_record(
    record: Option<DeviceRecord>,
    seen: SeenAccount,
) -> Result<Option<DeviceRecord>, DeviceFailure> {
    let record = record.map(|record| record.to_core()).transpose()?;
    let kept = core::DeviceRecord::update(record.as_ref(), &seen.to_core()?)?;
    Ok(kept.map(Into::into))
}

/// Like [`update_device_record`], but accepts that the account is now plain. Call it only after
/// the user confirmed that the password was turned off, or after this device turned it off itself.
#[uniffi::export]
pub fn accept_plain(
    record: Option<DeviceRecord>,
    seen: SeenAccount,
) -> Result<Option<DeviceRecord>, DeviceFailure> {
    let record = record.map(|record| record.to_core()).transpose()?;
    let kept = core::DeviceRecord::accept_plain(record.as_ref(), &seen.to_core()?)?;
    Ok(kept.map(Into::into))
}

impl DeviceRecord {
    fn to_core(&self) -> Result<core::DeviceRecord, EnvelopeFailure> {
        Ok(core::DeviceRecord {
            mode: self.mode.into(),
            key_epoch: core::KeyEpoch::new(self.key_epoch)?,
            generations: generations(&self.generations)?,
        })
    }
}

impl From<core::DeviceRecord> for DeviceRecord {
    fn from(record: core::DeviceRecord) -> Self {
        let generation = |generation: Option<core::Generation>| generation.map(|g| g.get());
        Self {
            mode: record.mode.into(),
            key_epoch: record.key_epoch.get(),
            generations: record.generations.map(generation).to_vec(),
        }
    }
}

impl SeenAccount {
    fn to_core(&self) -> Result<core::SeenAccount, EnvelopeFailure> {
        let key_state = |state: SeenKeyState| {
            Ok::<_, EnvelopeFailure>((state.mode.into(), core::KeyEpoch::new(state.key_epoch)?))
        };
        Ok(core::SeenAccount {
            key_state: self.key_state.map(key_state).transpose()?,
            generations: generations(&self.generations)?,
        })
    }
}

fn generations(list: &[Option<u64>]) -> Result<[Option<core::Generation>; 3], EnvelopeFailure> {
    let checked = list
        .iter()
        .map(|generation| generation.map(core::Generation::new).transpose())
        .collect::<Result<_, _>>()?;
    three(checked)
}
