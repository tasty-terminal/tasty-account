//! Everything that replaces the key state of an account. The new key state and the three slots are
//! committed in one request.

use crate::error::Error;
use crate::ids::{AccountId, Generation, KeyEpoch, Mode, SlotNumber};
use crate::key_state::{EncryptedKeyState, KeyState, parse_json};
use crate::keys::DataKey;
use crate::password::Password;
use crate::random::{OsRandom, RandomSource};
use crate::recovery::RecoveryKey;
use crate::slot::{SlotContext, SlotKey, open_slot, seal_slot};

/// One slot as the Hub returned it.
#[derive(Debug, Clone, Copy)]
pub struct SlotSnapshot<'a> {
    /// The generation of the slot.
    pub generation: Generation,
    /// The bytes of the slot, or `None` when it is empty.
    pub payload: Option<&'a [u8]>,
}

/// The state of an account as the Hub returned it: what a change starts from.
///
/// All parts have to be read at the same account revision, and the commit has to expect that
/// revision. Compare the state with the [`DeviceRecord`](crate::DeviceRecord) first.
#[derive(Debug, Clone, Copy)]
pub struct AccountSnapshot<'a> {
    /// The account.
    pub account_id: AccountId,
    /// The key state, or `None` when the Hub answered `null`.
    pub key_state: Option<&'a KeyState>,
    /// The three slots in order.
    pub slots: [SlotSnapshot<'a>; 3],
}

/// The mode to start an account in.
#[derive(Debug, Clone, Copy)]
pub enum NewMode<'a> {
    /// Encrypt with this new sharing password.
    Encrypted(&'a Password),
    /// Do not encrypt.
    Plain,
}

/// One slot of a [`KeyChange`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotChange {
    /// The slot.
    pub slot: SlotNumber,
    /// The generation the slot must still have. The commit makes the one after it.
    pub expected_generation: Generation,
    /// The new bytes, or `None` to leave the slot empty.
    pub payload: Option<Vec<u8>>,
}

/// A new key state and the three slots that go with it, to commit in one request.
///
/// Until the commit is confirmed the app must not show the recovery key as finished or replace the
/// data key it keeps. If the commit turns out to have failed, drop this value and start again from
/// the latest state.
#[derive(Debug)]
pub struct KeyChange {
    /// The new key state. Send [`KeyState::to_json`].
    pub key_state: KeyState,
    /// The three slots in order.
    pub slots: [SlotChange; 3],
    /// The new keys, or `None` when the new mode is plain.
    pub keys: Option<NewKeys>,
}

/// The keys an encrypted [`KeyChange`] made.
#[derive(Debug)]
pub struct NewKeys {
    /// The new data key, to keep on the device with the new key epoch.
    pub data_key: DataKey,
    /// The new recovery key, to show to the user once.
    pub recovery_key: RecoveryKey,
}

/// Whether a commit has taken effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommitCheck {
    /// The Hub holds what was sent. The commit succeeded.
    Committed,
    /// The Hub holds something else: another device changed the account first. Drop the new keys and
    /// start again from the latest state.
    NotCommitted,
}

impl KeyChange {
    /// Decides whether this change was committed, for when the response was lost or the Hub
    /// answered with a conflict. Takes the key state JSON (`None` for `null`) and the slot bytes
    /// read from the Hub afterwards.
    ///
    /// In encrypted mode the key state alone decides, because its random values cannot be those of
    /// another device; another device may already have saved a slot again. In plain mode the key
    /// state has nothing unique, so the bytes of the three slots have to match too. An equal key
    /// epoch or generation alone never counts.
    pub fn check_commit(
        &self,
        read_key_state: Option<&str>,
        read_slots: [Option<&[u8]>; 3],
    ) -> Result<CommitCheck, Error> {
        let Some(read_key_state) = read_key_state else {
            return Ok(CommitCheck::NotCommitted);
        };
        let same_key_state = parse_json(read_key_state)? == parse_json(&self.key_state.to_json())?;
        let same_slots = || {
            self.slots
                .iter()
                .zip(read_slots)
                .all(|(sent, read)| sent.payload.as_deref() == read)
        };
        let committed = same_key_state
            && match self.key_state.mode() {
                Mode::Encrypted => true,
                Mode::Plain => same_slots(),
            };
        Ok(if committed {
            CommitCheck::Committed
        } else {
            CommitCheck::NotCommitted
        })
    }
}

/// Whether nothing was ever written to the account: no key state, and three empty slots at
/// generation 0.
fn never_used(account: &AccountSnapshot<'_>) -> bool {
    let untouched = |s: &SlotSnapshot<'_>| s.generation == Generation::ZERO && s.payload.is_none();
    account.key_state.is_none() && account.slots.iter().all(untouched)
}

/// The first save of an account that has no key state: fills one slot and leaves the others empty.
///
/// Fails with [`Error::NotFirstWrite`] if the account has a key state or was written to. Whether
/// the device remembers a key state for this account has to be checked before
/// ([`DeviceRecord::check`](crate::DeviceRecord::check)).
pub fn first_write(
    account: &AccountSnapshot<'_>,
    mode: NewMode<'_>,
    slot: SlotNumber,
    document: &[u8],
    random: &mut dyn RandomSource,
) -> Result<KeyChange, Error> {
    if !never_used(account) {
        return Err(Error::NotFirstWrite);
    }
    let documents = SlotNumber::ALL.map(|s| (s == slot).then_some(document));
    build(
        account.account_id,
        KeyEpoch::FIRST,
        account.slots.map(|s| s.generation),
        documents,
        mode,
        random,
    )
}

/// Turns encryption on: plain to encrypted, with a new password, data key and recovery key.
///
/// Also works for an account that never saved a slot or turned the password on: the change then
/// makes its first key state and leaves the three slots empty. Whether the device remembers a key
/// state for this account has to be checked before
/// ([`DeviceRecord::check`](crate::DeviceRecord::check) fails with
/// [`DeviceAlert::KeyStateMissing`](crate::DeviceAlert::KeyStateMissing)). An account without a
/// key state whose slots were written to fails with [`Error::NoKeyState`].
pub fn enable_password(
    account: &AccountSnapshot<'_>,
    new_password: &Password,
    random: &mut dyn RandomSource,
) -> Result<KeyChange, Error> {
    let mode = NewMode::Encrypted(new_password);
    if never_used(account) {
        return build(
            account.account_id,
            KeyEpoch::FIRST,
            account.slots.map(|s| s.generation),
            [None; 3],
            mode,
            random,
        );
    }
    rebuild(account, SlotKey::Plain, mode, random)
}

/// Turns encryption off: the server can read the slots afterwards.
pub fn disable_password(
    account: &AccountSnapshot<'_>,
    data_key: &DataKey,
) -> Result<KeyChange, Error> {
    // Plain mode has no random values, so the source is never asked.
    rebuild(
        account,
        SlotKey::Encrypted(data_key),
        NewMode::Plain,
        &mut OsRandom,
    )
}

/// Sets a new password, and makes a new data key and recovery key.
///
/// `data_key` is the current data key: the one on the device or, for a forgotten password, the one
/// from [`KeyState::unlock_with_recovery_key`].
pub fn change_password(
    account: &AccountSnapshot<'_>,
    data_key: &DataKey,
    new_password: &Password,
    random: &mut dyn RandomSource,
) -> Result<KeyChange, Error> {
    rebuild(
        account,
        SlotKey::Encrypted(data_key),
        NewMode::Encrypted(new_password),
        random,
    )
}

/// Makes a new recovery key, and with it a new data key. The password stays the same.
///
/// The user has to type the current password again, because the app does not keep it. A wrong one
/// fails with [`Error::AuthenticationFailed`].
pub fn renew_recovery_key(
    account: &AccountSnapshot<'_>,
    current_password: &Password,
    random: &mut dyn RandomSource,
) -> Result<KeyChange, Error> {
    let data_key = account
        .key_state
        .ok_or(Error::NoKeyState)?
        .unlock_with_password(&account.account_id, current_password)?;
    let (epoch, documents) = open_all(account, SlotKey::Encrypted(&data_key))?;
    // Not a new password, so its length is not checked again.
    build_encrypted(
        account.account_id,
        epoch,
        account.slots.map(|s| s.generation),
        borrow(&documents),
        current_password,
        random,
    )
}

/// Empties the three slots without opening them and starts again in a new mode, for when both the
/// password and the recovery key are lost. The contents cannot be brought back.
///
/// Takes the current key epoch instead of the key state, so that it also works when the key state
/// itself cannot be read.
pub fn start_over(
    account_id: AccountId,
    current_epoch: KeyEpoch,
    generations: [Generation; 3],
    mode: NewMode<'_>,
    random: &mut dyn RandomSource,
) -> Result<KeyChange, Error> {
    build(
        account_id,
        current_epoch.next()?,
        generations,
        [None; 3],
        mode,
        random,
    )
}

/// Opens every slot with the current key and seals it again in the new mode.
fn rebuild(
    account: &AccountSnapshot<'_>,
    current: SlotKey<'_>,
    mode: NewMode<'_>,
    random: &mut dyn RandomSource,
) -> Result<KeyChange, Error> {
    let (epoch, documents) = open_all(account, current)?;
    build(
        account.account_id,
        epoch,
        account.slots.map(|s| s.generation),
        borrow(&documents),
        mode,
        random,
    )
}

type Documents = [Option<Vec<u8>>; 3];

fn borrow(documents: &Documents) -> [Option<&[u8]>; 3] {
    documents.each_ref().map(Option::as_deref)
}

/// Checks the mode and opens every slot. One slot that does not open stops the change. Returns the
/// next key epoch and the documents.
fn open_all(
    account: &AccountSnapshot<'_>,
    current: SlotKey<'_>,
) -> Result<(KeyEpoch, Documents), Error> {
    let state = account.key_state.ok_or(Error::NoKeyState)?;
    if state.mode() != current.mode() {
        return Err(Error::WrongMode {
            actual: state.mode(),
        });
    }
    let open = |slot: SlotNumber| {
        let SlotSnapshot {
            generation,
            payload,
        } = *slot.pick(&account.slots);
        let context = SlotContext {
            account_id: account.account_id,
            slot,
            key_epoch: state.key_epoch(),
            generation,
        };
        payload
            .map(|bytes| open_slot(current, &context, bytes))
            .transpose()
            .map_err(|e| Error::Slot {
                slot,
                source: Box::new(e),
            })
    };
    let [one, two, three] = SlotNumber::ALL;
    let documents = [open(one)?, open(two)?, open(three)?];
    Ok((state.key_epoch().next()?, documents))
}

fn build(
    account_id: AccountId,
    epoch: KeyEpoch,
    generations: [Generation; 3],
    documents: [Option<&[u8]>; 3],
    mode: NewMode<'_>,
    random: &mut dyn RandomSource,
) -> Result<KeyChange, Error> {
    match mode {
        NewMode::Encrypted(password) => {
            password.check_new()?;
            build_encrypted(account_id, epoch, generations, documents, password, random)
        }
        NewMode::Plain => Ok(KeyChange {
            key_state: KeyState::Plain { key_epoch: epoch },
            slots: seal_all(
                account_id,
                epoch,
                generations,
                documents,
                SlotKey::Plain,
                random,
            )?,
            keys: None,
        }),
    }
}

fn build_encrypted(
    account_id: AccountId,
    epoch: KeyEpoch,
    generations: [Generation; 3],
    documents: [Option<&[u8]>; 3],
    password: &Password,
    random: &mut dyn RandomSource,
) -> Result<KeyChange, Error> {
    let data_key = DataKey::generate(random)?;
    let recovery_key = RecoveryKey::generate(random)?;
    let state = EncryptedKeyState::lock(
        &account_id,
        epoch,
        &data_key,
        password,
        &recovery_key,
        random,
    )?;
    let key = SlotKey::Encrypted(&data_key);
    let slots = seal_all(account_id, epoch, generations, documents, key, random)?;
    Ok(KeyChange {
        key_state: KeyState::Encrypted(state),
        slots,
        keys: Some(NewKeys {
            data_key,
            recovery_key,
        }),
    })
}

fn seal_all(
    account_id: AccountId,
    key_epoch: KeyEpoch,
    generations: [Generation; 3],
    documents: [Option<&[u8]>; 3],
    key: SlotKey<'_>,
    random: &mut dyn RandomSource,
) -> Result<[SlotChange; 3], Error> {
    let mut seal = |slot: SlotNumber| {
        let expected_generation = *slot.pick(&generations);
        // Also for an empty slot: its generation goes up as well.
        let context = SlotContext {
            account_id,
            slot,
            key_epoch,
            generation: expected_generation.next()?,
        };
        let payload = slot
            .pick(&documents)
            .map(|document| seal_slot(key, &context, document, random))
            .transpose()?;
        Ok::<_, Error>(SlotChange {
            slot,
            expected_generation,
            payload,
        })
    };
    let [one, two, three] = SlotNumber::ALL;
    Ok([seal(one)?, seal(two)?, seal(three)?])
}
