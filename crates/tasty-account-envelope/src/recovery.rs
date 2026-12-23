use std::fmt;

use hkdf::Hkdf;
use sha2::Sha256;
use zeroize::Zeroizing;

use crate::error::{Error, RecoveryKeyError};
use crate::ids::{AccountId, KeyEpoch};
use crate::keys::{DataKey, WrappedKey, WrappingKey, wrap_aad};
use crate::random::RandomSource;

/// The length of a recovery key in bytes.
pub const RECOVERY_KEY_LEN: usize = 16;

/// Also the HKDF info.
const LABEL: &str = "tasty-account/key/recovery/v1";

/// Characters without the check character: 26 × 5 bits hold the 128 bits.
const DIGITS: usize = 26;

/// The values 0 to 36. Only the check character uses 32 and up.
const ALPHABET: [char; 37] = [
    '0', '1', '2', '3', '4', '5', '6', '7', '8', '9', 'A', 'B', 'C', 'D', 'E', 'F', 'G', 'H', 'J',
    'K', 'M', 'N', 'P', 'Q', 'R', 'S', 'T', 'V', 'W', 'X', 'Y', 'Z', '*', '~', '$', '=', 'U',
];

/// The key that unlocks the data key when the sharing password is lost.
///
/// The app shows it once and does not keep it. The bytes are wiped from memory when the value is
/// dropped, and `Debug` does not show them.
#[derive(Clone)]
pub struct RecoveryKey(Zeroizing<[u8; RECOVERY_KEY_LEN]>);

impl RecoveryKey {
    pub(crate) fn generate(random: &mut dyn RandomSource) -> Result<Self, Error> {
        let mut key = Zeroizing::new([0; RECOVERY_KEY_LEN]);
        random.fill(key.as_mut_slice())?;
        Ok(Self(key))
    }

    /// Makes a recovery key from its 16 bytes.
    pub fn from_bytes(bytes: &[u8; RECOVERY_KEY_LEN]) -> Self {
        Self(Zeroizing::new(*bytes))
    }

    /// The 16 bytes.
    pub fn as_bytes(&self) -> &[u8; RECOVERY_KEY_LEN] {
        &self.0
    }

    /// Reads what the user typed. Ignores case, hyphens and white space, and reads `O` as `0` and
    /// `I` and `L` as `1`.
    pub fn parse(text: &str) -> Result<Self, RecoveryKeyError> {
        let typed = || text.chars().filter(|c| *c != '-' && !c.is_whitespace());
        if typed().count() != DIGITS + 1 {
            return Err(RecoveryKeyError::Length);
        }
        let mut value = Zeroizing::new(0_u128);
        let mut first = 0;
        let mut check = 0;
        for (i, c) in typed().enumerate() {
            let digit = digit_value(c).ok_or(RecoveryKeyError::UnknownCharacter)?;
            if i == DIGITS {
                check = digit;
                break;
            }
            if digit >= 32 {
                return Err(RecoveryKeyError::UnknownCharacter);
            }
            if i == 0 {
                first = digit;
            }
            // The top two bits of the first character fall out here. They are checked below.
            *value = *value << 5 | u128::from(digit);
        }
        if first > 7 {
            return Err(RecoveryKeyError::FirstCharacter);
        }
        if *value % 37 != u128::from(check) {
            return Err(RecoveryKeyError::Checksum);
        }
        Ok(Self(Zeroizing::new(value.to_be_bytes())))
    }

    /// The notation to show to the user: 27 characters with a hyphen after every fourth.
    pub fn to_text(&self) -> Zeroizing<String> {
        let value = Zeroizing::new(u128::from_be_bytes(*self.0));
        let digits = (0..DIGITS)
            .rev()
            .map(|i| *value >> (5 * i) & 31)
            .chain([*value % 37]);
        let mut text = Zeroizing::new(String::with_capacity(DIGITS + 1 + DIGITS / 4));
        for (i, digit) in digits.enumerate() {
            if i > 0 && i % 4 == 0 {
                text.push('-');
            }
            // Always found: the digits are below 37.
            text.extend(
                usize::try_from(digit)
                    .ok()
                    .and_then(|digit| ALPHABET.get(digit)),
            );
        }
        text
    }

    fn derive(&self, account: &AccountId) -> Result<WrappingKey, Error> {
        let mut key = WrappingKey::default();
        Hkdf::<Sha256>::new(Some(account.as_bytes()), self.as_bytes())
            .expand(LABEL.as_bytes(), key.as_mut_slice())
            .map_err(|_| Error::Cipher)?;
        Ok(key)
    }
}

impl fmt::Debug for RecoveryKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RecoveryKey(..)")
    }
}

fn digit_value(c: char) -> Option<u8> {
    let c = match c.to_ascii_uppercase() {
        'O' => '0',
        'I' | 'L' => '1',
        c => c,
    };
    let position = ALPHABET.iter().position(|a| *a == c)?;
    u8::try_from(position).ok()
}

pub(crate) fn lock(
    recovery_key: &RecoveryKey,
    account: &AccountId,
    epoch: KeyEpoch,
    data_key: &DataKey,
    random: &mut dyn RandomSource,
) -> Result<WrappedKey, Error> {
    let key = recovery_key.derive(account)?;
    WrappedKey::lock(&key, &wrap_aad(LABEL, account, epoch), data_key, random)
}

pub(crate) fn unlock(
    recovery_key: &RecoveryKey,
    account: &AccountId,
    epoch: KeyEpoch,
    wrap: &WrappedKey,
) -> Result<DataKey, Error> {
    let key = recovery_key.derive(account)?;
    wrap.unlock(&key, &wrap_aad(LABEL, account, epoch))
}
