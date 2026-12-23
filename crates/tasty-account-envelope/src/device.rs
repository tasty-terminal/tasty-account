use std::fmt;

use crate::ids::{Generation, KeyEpoch, Mode, SlotNumber};
use crate::key_state::KeyState;

/// What a device remembers about one account of one Hub.
///
/// It is not secret and outlives a logout, so that an old state is noticed after the next login
/// too. The app stores the fields as it likes, separately for each Hub address and account.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceRecord {
    /// The mode seen last.
    pub mode: Mode,
    /// The key epoch seen last.
    pub key_epoch: KeyEpoch,
    /// The generation of each slot seen last, or `None` for a slot never seen.
    pub generations: [Option<Generation>; 3],
}

/// What the Hub reported about an account.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SeenAccount {
    /// The mode and the key epoch of the key state, or `None` when the Hub answered `null`.
    pub key_state: Option<(Mode, KeyEpoch)>,
    /// The generation of each slot in the answer, or `None` for a slot that was not asked for.
    pub generations: [Option<Generation>; 3],
}

impl SeenAccount {
    /// Takes the mode and the key epoch from a key state.
    pub fn new(key_state: Option<&KeyState>, generations: [Option<Generation>; 3]) -> Self {
        Self {
            key_state: key_state.map(|state| (state.mode(), state.key_epoch())),
            generations,
        }
    }
}

/// How an accepted answer compares with the record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountStatus {
    /// Neither the Hub nor this device knows a key state: the next save is a first write.
    Unused,
    /// This device sees the account for the first time. There is nothing to compare with, so the
    /// app shows the mode to the user.
    FirstSeen,
    /// The key epoch is the one this device remembers.
    SameKeys,
    /// Another device changed the key state. The data key on this device is outdated; in encrypted
    /// mode the user has to type the password again.
    KeysChanged,
}

/// Why an answer of the Hub must not be used. Stop loading and saving, and tell the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum DeviceAlert {
    /// The account was encrypted and the Hub now says it is plain. Continue only after the user
    /// confirms that they turned the password off, with [`DeviceRecord::accept_plain`].
    PlainDowngrade,
    /// The account was encrypted and the Hub now says it is plain in the same key epoch. Turning the
    /// password off always raises the epoch, so the user cannot confirm this.
    ///
    /// There is one honest way to get here: the Hub was restored from a backup with an older epoch,
    /// and another device then turned the password off and reached the epoch in this record. It is
    /// refused all the same, because it looks like a lying server. Changing the key state on another
    /// device until its epoch is above the one in this record resolves it: the answer then is
    /// [`PlainDowngrade`](Self::PlainDowngrade), which the user can confirm, or an encrypted state
    /// with new keys. If a slot generation is still below the record, the answer is
    /// [`SlotRollback`](Self::SlotRollback) first, and the user gets past it by confirming that the
    /// record is forgotten.
    PlainInSameEpoch,
    /// This device has seen a key state and the Hub now says there is none. This is not a new
    /// account, unless the user has the record forgotten.
    KeyStateMissing,
    /// The key epoch is older than the one this device has seen.
    KeyEpochRollback {
        /// The epoch in the record.
        remembered: KeyEpoch,
        /// The epoch the Hub reported.
        received: KeyEpoch,
        /// The mode the Hub reported, which the app accepts if the user has the record forgotten.
        mode: Mode,
    },
    /// The generation of a slot is older than the one this device has seen.
    SlotRollback {
        /// The slot.
        slot: SlotNumber,
        /// The generation in the record.
        remembered: Generation,
        /// The generation the Hub reported.
        received: Generation,
        /// The mode the Hub reported, which the app accepts if the user has the record forgotten.
        mode: Mode,
    },
}

impl fmt::Display for DeviceAlert {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PlainDowngrade => f.write_str("the account is no longer encrypted"),
            Self::PlainInSameEpoch => {
                f.write_str("the account is no longer encrypted, but its key epoch is the same")
            }
            Self::KeyStateMissing => f.write_str("the key state of the account is gone"),
            Self::KeyEpochRollback {
                remembered,
                received,
                ..
            } => write!(
                f,
                "the Hub returned key epoch {} after {}",
                received.get(),
                remembered.get()
            ),
            Self::SlotRollback {
                slot,
                remembered,
                received,
                ..
            } => write!(
                f,
                "the Hub returned generation {} of slot {slot} after {}",
                received.get(),
                remembered.get()
            ),
        }
    }
}

impl std::error::Error for DeviceAlert {}

impl DeviceAlert {
    /// Whether the app may offer to forget the record of this account.
    ///
    /// True for an older key epoch or generation and for a missing key state: the Hub may have been
    /// restored from a backup, and then its answers stay behind the record. After the user confirms
    /// the warning, the app deletes the [`DeviceRecord`] and checks the answer again with no
    /// record, like a device that sees the account for the first time.
    ///
    /// That also gives up the protection against a downgrade. The warning therefore has to say when
    /// the state to accept is plain: the `mode` of the alert. With
    /// [`KeyStateMissing`](Self::KeyStateMissing) there is no mode yet, and the next save is a first
    /// write that chooses one.
    pub const fn can_forget_record(&self) -> bool {
        match self {
            Self::KeyEpochRollback { .. } | Self::SlotRollback { .. } | Self::KeyStateMissing => {
                true
            }
            Self::PlainDowngrade | Self::PlainInSameEpoch => false,
        }
    }
}

impl DeviceRecord {
    /// Compares an answer of the Hub with the record of this device, `None` when it has none.
    ///
    /// Call it before using the answer. Without a record nothing is refused: a missing key state is
    /// [`AccountStatus::Unused`] and any other is [`AccountStatus::FirstSeen`]. With a record, a
    /// missing key state is reported first. Then the first of these that applies is reported:
    ///
    /// 1. An older key epoch. [`DeviceRecord::accept_plain`] does not get past it; it is accepted
    ///    only by forgetting the record ([`DeviceAlert::can_forget_record`]). So it comes before a
    ///    downgrade, which the user could confirm without learning that the state is old.
    /// 2. A downgrade from an encrypted record to a plain state in the same key epoch, which is not
    ///    accepted at all. It comes before the slots, because an older slot would let the user
    ///    forget the record.
    /// 3. An older generation of a slot, accepted only by forgetting the record as well.
    /// 4. A downgrade from an encrypted record to a plain state in a newer key epoch, which the user
    ///    can confirm.
    ///
    /// A plain state is not a downgrade when the record is plain as well.
    pub fn check(record: Option<&Self>, seen: &SeenAccount) -> Result<AccountStatus, DeviceAlert> {
        let status = Self::check_age(record, seen)?;
        match (record, seen.key_state) {
            (Some(record), Some((Mode::Plain, _))) if record.mode == Mode::Encrypted => {
                Err(DeviceAlert::PlainDowngrade)
            }
            _ => Ok(status),
        }
    }

    /// Checks like [`DeviceRecord::check`] and returns the record to keep from now on. It is `None`
    /// only for an account without a key state.
    pub fn update(record: Option<&Self>, seen: &SeenAccount) -> Result<Option<Self>, DeviceAlert> {
        Self::check(record, seen)?;
        Ok(Self::merge(record, seen))
    }

    /// Like [`DeviceRecord::update`], but accepts that the account is now plain. Call it only after
    /// the user confirmed that the password was turned off, or after this device turned it off
    /// itself. An old state and a plain state in the same key epoch are still refused.
    pub fn accept_plain(
        record: Option<&Self>,
        seen: &SeenAccount,
    ) -> Result<Option<Self>, DeviceAlert> {
        Self::check_age(record, seen)?;
        Ok(Self::merge(record, seen))
    }

    /// Everything but the downgrade that the user can confirm.
    fn check_age(record: Option<&Self>, seen: &SeenAccount) -> Result<AccountStatus, DeviceAlert> {
        let Some(record) = record else {
            return Ok(match seen.key_state {
                None => AccountStatus::Unused,
                Some(_) => AccountStatus::FirstSeen,
            });
        };
        let (mode, received) = seen.key_state.ok_or(DeviceAlert::KeyStateMissing)?;
        if received < record.key_epoch {
            return Err(DeviceAlert::KeyEpochRollback {
                remembered: record.key_epoch,
                received,
                mode,
            });
        }
        // Before the slots: an older slot would let the user forget the record.
        if (record.mode, mode) == (Mode::Encrypted, Mode::Plain) && received == record.key_epoch {
            return Err(DeviceAlert::PlainInSameEpoch);
        }
        for slot in SlotNumber::ALL {
            if let (Some(remembered), Some(received)) = (
                *slot.pick(&record.generations),
                *slot.pick(&seen.generations),
            ) && received < remembered
            {
                return Err(DeviceAlert::SlotRollback {
                    slot,
                    remembered,
                    received,
                    mode,
                });
            }
        }
        Ok(if (mode, received) == (record.mode, record.key_epoch) {
            AccountStatus::SameKeys
        } else {
            AccountStatus::KeysChanged
        })
    }

    /// The record after an accepted answer. Slots that were not asked for keep their generation.
    fn merge(record: Option<&Self>, seen: &SeenAccount) -> Option<Self> {
        let (mode, key_epoch) = seen.key_state?;
        let generations = SlotNumber::ALL.map(|slot| {
            slot.pick(&seen.generations)
                .or_else(|| record.and_then(|r| *slot.pick(&r.generations)))
        });
        Some(Self {
            mode,
            key_epoch,
            generations,
        })
    }
}
