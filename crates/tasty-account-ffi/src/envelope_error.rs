//! The error of the envelope functions. It has the variants of the error of
//! `tasty-account-envelope`, and its text is the same sentence.

use std::fmt;

use tasty_account_envelope as core;

use crate::envelope::AccountMode;

/// Why a typed recovery key was refused. Known before any key is unlocked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum RecoveryKeyProblem {
    /// There are not exactly 27 characters without hyphens and spaces.
    Length,
    /// A character is not part of the notation, or stands where only the check character may.
    UnknownCharacter,
    /// The first character is out of range.
    FirstCharacter,
    /// The check character does not match the others.
    Checksum,
    /// Another problem.
    Other,
}

impl From<core::RecoveryKeyError> for RecoveryKeyProblem {
    fn from(error: core::RecoveryKeyError) -> Self {
        use core::RecoveryKeyError as E;
        match error {
            E::Length => Self::Length,
            E::UnknownCharacter => Self::UnknownCharacter,
            E::FirstCharacter => Self::FirstCharacter,
            E::Checksum => Self::Checksum,
            _ => Self::Other,
        }
    }
}

impl fmt::Display for RecoveryKeyProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Length => "it does not have 27 characters",
            Self::UnknownCharacter => "it has a character that is never used",
            Self::FirstCharacter => "the first character is out of range",
            Self::Checksum => "the check character does not match",
            Self::Other => "it is not valid",
        })
    }
}

/// Why an operation on slots or keys failed. No partial result is returned with an error.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Error)]
#[uniffi::export(Display)]
pub enum EnvelopeFailure {
    /// The account id is not a UUID in the hyphenated notation.
    InvalidAccountId,
    /// The slot number is not 1, 2 or 3.
    InvalidSlotNumber,
    /// A list of slots does not have exactly three items.
    NotThreeSlots,
    /// A key epoch or a slot generation is outside its range.
    CounterOutOfRange,
    /// The bytes of a password or a recovery key are not UTF-8.
    NotUtf8,
    /// The bytes of a data key are not 32.
    WrongDataKeyLength,
    /// The slot bytes are cut short.
    Truncated,
    /// The slot bytes start with an unknown magic.
    UnknownMagic,
    /// The slot bytes have an unknown envelope version. The app needs an update.
    UnsupportedEnvelopeVersion {
        /// The version.
        version: u8,
    },
    /// The slot bytes are in the format of the other mode than the one of the account.
    SlotModeMismatch {
        /// The mode of the account.
        expected: AccountMode,
    },
    /// The slot bytes are longer than allowed.
    SlotTooLarge,
    /// The document is longer than allowed.
    DocumentTooLarge,
    /// The password or the key is wrong, or the data was changed. The two cannot be told apart.
    AuthenticationFailed,
    /// A new password has fewer than `Limits.new_password_chars` code points.
    PasswordTooShort,
    /// The Argon2id parameters are outside the accepted range. Nothing was computed.
    KdfParamsOutOfRange,
    /// The device could not provide the memory Argon2id needs, or Argon2id refused the input.
    KdfFailed,
    /// The recovery key was not typed correctly.
    InvalidRecoveryKey {
        /// What is wrong with it.
        problem: RecoveryKeyProblem,
    },
    /// The key state JSON is longer than allowed.
    KeyStateTooLarge,
    /// The key state is not JSON of the expected shape.
    InvalidKeyState {
        /// The offending key.
        key: String,
    },
    /// The key state has an unknown version. The app needs an update.
    UnsupportedKeyStateVersion {
        /// The version.
        version: u64,
    },
    /// The key state names an unknown mode.
    UnknownMode,
    /// The key state names an unknown key derivation algorithm or version of it.
    UnsupportedKdf,
    /// The operation does not apply to the mode the account is in.
    WrongMode {
        /// The mode of the account.
        actual: AccountMode,
    },
    /// The account already has a key state or slot contents, so this is not a first write.
    NotFirstWrite,
    /// The account has no key state.
    NoKeyState,
    /// One slot could not be opened, so nothing was changed.
    Slot {
        /// The slot that could not be opened.
        slot: u8,
        /// Why it could not be opened.
        failure: Box<EnvelopeFailure>,
    },
    /// The random number generator failed.
    Random,
    /// The cipher refused the input.
    Cipher,
    /// Another failure.
    Other {
        /// Its text.
        detail: String,
    },
}

impl From<core::Error> for EnvelopeFailure {
    fn from(error: core::Error) -> Self {
        use core::Error as E;
        match error {
            E::InvalidAccountId => Self::InvalidAccountId,
            E::InvalidSlotNumber => Self::InvalidSlotNumber,
            E::CounterOutOfRange => Self::CounterOutOfRange,
            E::Truncated => Self::Truncated,
            E::UnknownMagic => Self::UnknownMagic,
            E::UnsupportedEnvelopeVersion(version) => Self::UnsupportedEnvelopeVersion { version },
            E::SlotModeMismatch { expected } => Self::SlotModeMismatch {
                expected: expected.into(),
            },
            E::SlotTooLarge => Self::SlotTooLarge,
            E::DocumentTooLarge => Self::DocumentTooLarge,
            E::AuthenticationFailed => Self::AuthenticationFailed,
            E::PasswordTooShort => Self::PasswordTooShort,
            E::KdfParamsOutOfRange => Self::KdfParamsOutOfRange,
            E::KdfFailed => Self::KdfFailed,
            E::RecoveryKey(problem) => problem.into(),
            E::KeyStateTooLarge => Self::KeyStateTooLarge,
            E::InvalidKeyState(key) => Self::InvalidKeyState {
                key: key.to_owned(),
            },
            E::UnsupportedKeyStateVersion(version) => Self::UnsupportedKeyStateVersion { version },
            E::UnknownMode => Self::UnknownMode,
            E::UnsupportedKdf => Self::UnsupportedKdf,
            E::WrongMode { actual } => Self::WrongMode {
                actual: actual.into(),
            },
            E::NotFirstWrite => Self::NotFirstWrite,
            E::NoKeyState => Self::NoKeyState,
            E::Slot { slot, source } => Self::Slot {
                slot: slot.get(),
                failure: Box::new((*source).into()),
            },
            E::Random(_) => Self::Random,
            E::Cipher => Self::Cipher,
            other => Self::Other {
                detail: other.to_string(),
            },
        }
    }
}

impl From<core::RecoveryKeyError> for EnvelopeFailure {
    fn from(error: core::RecoveryKeyError) -> Self {
        Self::InvalidRecoveryKey {
            problem: error.into(),
        }
    }
}

impl fmt::Display for EnvelopeFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidAccountId => f.write_str("the account id is not a UUID"),
            Self::InvalidSlotNumber => f.write_str("the slot number is not 1, 2 or 3"),
            Self::NotThreeSlots => f.write_str("there are not exactly three slots"),
            Self::CounterOutOfRange => f.write_str("the key epoch or generation is out of range"),
            Self::NotUtf8 => f.write_str("the password or recovery key is not UTF-8"),
            Self::WrongDataKeyLength => f.write_str("the data key does not have 32 bytes"),
            Self::Truncated => f.write_str("the slot contents are cut short"),
            Self::UnknownMagic => f.write_str("the slot contents have an unknown format"),
            Self::UnsupportedEnvelopeVersion { version } => {
                write!(f, "envelope version {version} is not supported")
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
            Self::InvalidRecoveryKey { problem } => write!(f, "invalid recovery key: {problem}"),
            Self::KeyStateTooLarge => f.write_str("the key state is too large"),
            Self::InvalidKeyState { key } => write!(f, "the key state is invalid at `{key}`"),
            Self::UnsupportedKeyStateVersion { version } => {
                write!(f, "key state version {version} is not supported")
            }
            Self::UnknownMode => f.write_str("the key state has an unknown mode"),
            Self::UnsupportedKdf => f.write_str("the key derivation is not supported"),
            Self::WrongMode { actual } => write!(f, "the account is in {actual} mode"),
            Self::NotFirstWrite => f.write_str("the account was already written to"),
            Self::NoKeyState => f.write_str("the account has no key state"),
            Self::Slot { slot, failure } => write!(f, "slot {slot}: {failure}"),
            Self::Random => f.write_str("the random number generator failed"),
            Self::Cipher => f.write_str("the cipher refused the input"),
            Self::Other { detail } => f.write_str(detail),
        }
    }
}

impl std::error::Error for EnvelopeFailure {}
