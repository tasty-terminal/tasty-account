//! The encryption envelope of Tasty settings.
//!
//! This crate makes and opens the bytes of a save slot, locks the data key of an account with a
//! sharing password and with a recovery key, and reads and writes the key state of an account. The
//! format is defined in `docs/spec/envelope.md`.
//!
//! Everything here is a pure computation. The crate does not talk to the network, does not store
//! anything on the device and does not read the settings document: a document is a byte string.
//!
//! - [`seal_slot`] and [`open_slot`]: the bytes of one save slot.
//! - [`KeyState`]: the key state of an account, and unlocking its data key.
//! - [`first_write`], [`enable_password`], [`disable_password`], [`change_password`],
//!   [`renew_recovery_key`] and [`start_over`]: everything that replaces the key state. Each
//!   returns a [`KeyChange`] to commit in one request.
//! - [`KeyChange::check_commit`]: whether a commit whose response was lost has succeeded.
//! - [`DeviceRecord`]: what a device remembers, to notice an old state, changed keys and a password
//!   that was turned off.
//!
//! # Secrets in memory
//!
//! Data keys, recovery keys, passwords, the keys derived from them and the Argon2id memory are
//! wiped when they are dropped. This covers the buffers this crate owns. Temporary copies inside
//! its dependencies are not all wiped (`hkdf` leaves the output blocks it computes, and Unicode
//! normalization its small buffer), and neither are copies the caller makes, such as the typed
//! password. Opened documents are ordinary byte vectors and are not wiped.
#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod aead;
mod change;
mod device;
mod error;
mod ids;
mod json;
mod key_state;
mod keys;
mod password;
mod random;
mod recovery;
mod slot;

pub use change::{
    AccountSnapshot, CommitCheck, KeyChange, NewKeys, NewMode, SlotChange, SlotSnapshot,
    change_password, disable_password, enable_password, first_write, renew_recovery_key,
    start_over,
};
pub use device::{AccountStatus, DeviceAlert, DeviceRecord, SeenAccount};
pub use error::{Error, RecoveryKeyError};
pub use ids::{AccountId, Generation, KeyEpoch, MAX_COUNTER, Mode, SlotNumber};
pub use key_state::{EncryptedKeyState, KEY_STATE_VERSION, KeyState, MAX_KEY_STATE_LEN};
pub use keys::{DATA_KEY_LEN, DataKey, WrappedKey};
pub use password::{KdfParams, MIN_PASSWORD_CHARS, Password};
pub use random::{OsRandom, RandomError, RandomSource};
pub use recovery::{RECOVERY_KEY_LEN, RecoveryKey};
pub use slot::{
    ENVELOPE_VERSION, MAX_DOCUMENT_LEN, MAX_SLOT_LEN, SlotContext, SlotKey, open_slot, seal_slot,
};
