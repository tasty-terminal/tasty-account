use std::fmt;

use crate::ids::{Mode, SlotNumber};
use crate::random::RandomError;

/// Why an operation of this crate failed. No partial result is returned with an error.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// The account id is not a UUID in the hyphenated notation.
    InvalidAccountId,
    /// The slot number is not 1, 2 or 3.
    InvalidSlotNumber,
    /// A key epoch or a slot generation is outside its range.
    CounterOutOfRange,
    /// The slot bytes are shorter than their header, or than the header and the tag.
    Truncated,
    /// The slot bytes start with an unknown magic.
    UnknownMagic,
    /// The slot bytes have an envelope version this crate does not know. The app needs an update.
    UnsupportedEnvelopeVersion(u8),
    /// The slot bytes are in the format of the other mode than the one of the account.
    SlotModeMismatch {
        /// The mode of the account.
        expected: Mode,
    },
    /// The slot bytes are longer than [`MAX_SLOT_LEN`](crate::MAX_SLOT_LEN).
    SlotTooLarge,
    /// The document is longer than [`MAX_DOCUMENT_LEN`](crate::MAX_DOCUMENT_LEN).
    DocumentTooLarge,
    /// The authentication tag does not match: the password or the key is wrong, or the data was
    /// changed. The two cannot be told apart.
    AuthenticationFailed,
    /// A new password has fewer than [`MIN_PASSWORD_CHARS`](crate::MIN_PASSWORD_CHARS) code points.
    PasswordTooShort,
    /// The Argon2id parameters are outside the accepted range. Nothing was computed.
    KdfParamsOutOfRange,
    /// The device could not provide the memory Argon2id needs, or Argon2id refused the input.
    KdfFailed,
    /// The recovery key was not typed correctly.
    RecoveryKey(RecoveryKeyError),
    /// The key state JSON is longer than [`MAX_KEY_STATE_LEN`](crate::MAX_KEY_STATE_LEN).
    KeyStateTooLarge,
    /// The key state is not JSON of the expected shape. Holds the name of the offending key.
    InvalidKeyState(&'static str),
    /// The key state has a version this crate does not know. The app needs an update.
    UnsupportedKeyStateVersion(u64),
    /// The key state names an unknown mode.
    UnknownMode,
    /// The key state names an unknown key derivation algorithm or version of it.
    UnsupportedKdf,
    /// The operation does not apply to the mode the account is in.
    WrongMode {
        /// The mode of the account.
        actual: Mode,
    },
    /// The account already has a key state or slot contents, so this is not a first write.
    NotFirstWrite,
    /// The account has no key state.
    NoKeyState,
    /// One slot could not be opened, so nothing was changed.
    Slot {
        /// The slot that could not be opened.
        slot: SlotNumber,
        /// Why it could not be opened.
        source: Box<Error>,
    },
    /// The random number generator failed.
    Random(RandomError),
    /// The cipher refused the input. Does not happen within the size limits.
    Cipher,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidAccountId => f.write_str("the account id is not a UUID"),
            Self::InvalidSlotNumber => f.write_str("the slot number is not 1, 2 or 3"),
            Self::CounterOutOfRange => f.write_str("the key epoch or generation is out of range"),
            Self::Truncated => f.write_str("the slot contents are cut short"),
            Self::UnknownMagic => f.write_str("the slot contents have an unknown format"),
            Self::UnsupportedEnvelopeVersion(v) => {
                write!(f, "envelope version {v} is not supported")
            }
            Self::SlotModeMismatch { expected } => {
                write!(f, "the slot contents do not match the {expected} mode")
            }
            Self::SlotTooLarge => f.write_str("the slot contents are too large"),
            Self::DocumentTooLarge => f.write_str("the document is too large"),
            Self::AuthenticationFailed => {
                f.write_str("the password is wrong or the data was changed")
            }
            Self::PasswordTooShort => f.write_str("the password is too short"),
            Self::KdfParamsOutOfRange => f.write_str("the Argon2id parameters are out of range"),
            Self::KdfFailed => f.write_str("the key could not be derived from the password"),
            Self::RecoveryKey(e) => write!(f, "invalid recovery key: {e}"),
            Self::KeyStateTooLarge => f.write_str("the key state is too large"),
            Self::InvalidKeyState(key) => write!(f, "the key state is invalid at `{key}`"),
            Self::UnsupportedKeyStateVersion(v) => {
                write!(f, "key state version {v} is not supported")
            }
            Self::UnknownMode => f.write_str("the key state has an unknown mode"),
            Self::UnsupportedKdf => f.write_str("the key derivation is not supported"),
            Self::WrongMode { actual } => write!(f, "the account is in {actual} mode"),
            Self::NotFirstWrite => f.write_str("the account was already written to"),
            Self::NoKeyState => f.write_str("the account has no key state"),
            Self::Slot { slot, source } => write!(f, "slot {slot}: {source}"),
            Self::Random(e) => e.fmt(f),
            Self::Cipher => f.write_str("the cipher refused the input"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Slot { source, .. } => Some(source.as_ref()),
            Self::RecoveryKey(e) => Some(e),
            Self::Random(e) => Some(e),
            _ => None,
        }
    }
}

impl From<RandomError> for Error {
    fn from(e: RandomError) -> Self {
        Self::Random(e)
    }
}

impl From<RecoveryKeyError> for Error {
    fn from(e: RecoveryKeyError) -> Self {
        Self::RecoveryKey(e)
    }
}

/// Why a typed recovery key was refused. Known before any key is unlocked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum RecoveryKeyError {
    /// There are not exactly 27 characters without hyphens and spaces.
    Length,
    /// A character is not part of the notation, or stands where only the check character may.
    UnknownCharacter,
    /// The first character is greater than `7`, so the value does not fit in 128 bits.
    FirstCharacter,
    /// The check character does not match the others.
    Checksum,
}

impl fmt::Display for RecoveryKeyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Length => "it does not have 27 characters",
            Self::UnknownCharacter => "it has a character that is never used",
            Self::FirstCharacter => "the first character is out of range",
            Self::Checksum => "the check character does not match",
        })
    }
}

impl std::error::Error for RecoveryKeyError {}
