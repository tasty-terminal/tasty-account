//! The bytes of a save slot (docs/spec/envelope.md).

use std::fmt;
use std::sync::Arc;

use tasty_account_envelope as core;

use crate::envelope_error::EnvelopeFailure;
use crate::keys::DataKey;

/// The mode of an account. All three slots are in the same mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum AccountMode {
    /// There is a sharing password. The slots hold ciphertext.
    Encrypted,
    /// There is no sharing password. The server can read and change the slots.
    Plain,
}

crate::same_variants!(core::Mode => AccountMode { Encrypted, Plain });
crate::same_variants!(AccountMode => core::Mode { Encrypted, Plain });

impl fmt::Display for AccountMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        core::Mode::from(*self).fmt(f)
    }
}

/// Which slot contents these are. Encrypted slots are bound to all four values.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct SlotContext {
    /// The account the app asked for (a UUID).
    pub account_id: String,
    /// The slot the app asked for: 1, 2 or 3.
    pub slot: u8,
    /// The key epoch of the account.
    pub key_epoch: u64,
    /// To open: the generation the Hub reported. To seal: the generation the save makes, which is
    /// the expected one + 1 ([`next_save`]).
    pub generation: u64,
}

impl SlotContext {
    fn to_core(&self) -> Result<core::SlotContext, EnvelopeFailure> {
        Ok(core::SlotContext {
            account_id: self.account_id.parse()?,
            slot: self.slot.try_into()?,
            key_epoch: core::KeyEpoch::new(self.key_epoch)?,
            generation: core::Generation::new(self.generation)?,
        })
    }
}

/// How the slots of an account are read and written. The app has to choose [`SlotKey::Plain`]
/// itself: a missing data key never means plain mode.
#[derive(Clone, Debug, uniffi::Enum)]
pub enum SlotKey {
    /// The account is in encrypted mode.
    Encrypted {
        /// Its data key.
        key: Arc<DataKey>,
    },
    /// The account is in plain mode.
    Plain,
}

impl SlotKey {
    fn as_core(&self) -> core::SlotKey<'_> {
        match self {
            Self::Encrypted { key } => core::SlotKey::Encrypted(&key.key),
            Self::Plain => core::SlotKey::Plain,
        }
    }
}

/// The context of a save on top of this one: one generation later.
#[uniffi::export]
pub fn next_save(context: SlotContext) -> Result<SlotContext, EnvelopeFailure> {
    let next = context.to_core()?.next_save()?;
    Ok(SlotContext {
        generation: next.generation.get(),
        ..context
    })
}

/// Makes the bytes of a slot from the bytes of a document.
#[uniffi::export]
pub fn seal_slot(
    key: SlotKey,
    context: SlotContext,
    document: Vec<u8>,
) -> Result<Vec<u8>, EnvelopeFailure> {
    Ok(core::seal_slot(
        key.as_core(),
        &context.to_core()?,
        &document,
        &mut core::OsRandom,
    )?)
}

/// Gets the bytes of the document out of the bytes of a slot. Contents in the format of the other
/// mode are refused.
#[uniffi::export]
pub fn open_slot(
    key: SlotKey,
    context: SlotContext,
    payload: Vec<u8>,
) -> Result<Vec<u8>, EnvelopeFailure> {
    Ok(core::open_slot(
        key.as_core(),
        &context.to_core()?,
        &payload,
    )?)
}

/// Lists of slots cross the boundary as lists, always slots 1, 2 and 3 in order.
pub(crate) fn three<T>(items: Vec<T>) -> Result<[T; 3], EnvelopeFailure> {
    items.try_into().map_err(|_| EnvelopeFailure::NotThreeSlots)
}
