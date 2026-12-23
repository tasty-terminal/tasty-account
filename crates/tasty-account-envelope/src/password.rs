use std::fmt;
use std::ops::RangeInclusive;

use argon2::{Algorithm, Argon2, Block, Params, Version};
use unicode_normalization::UnicodeNormalization;
use zeroize::Zeroizing;

use crate::error::Error;
use crate::ids::{AccountId, KeyEpoch};
use crate::keys::{DataKey, WrappedKey, WrappingKey, wrap_aad};
use crate::random::{RandomSource, random_array};

/// The fewest code points a new password may have, counted after NFC normalization.
pub const MIN_PASSWORD_CHARS: usize = 10;

pub(crate) const SALT_LEN: usize = 16;

const LABEL: &str = "tasty-account/key/password/v1";

const M_KIB: RangeInclusive<u32> = 19_456..=262_144;
const T: RangeInclusive<u32> = 2..=10;
const P: RangeInclusive<u32> = 1..=4;

/// A sharing password, normalized to Unicode NFC.
///
/// Spaces and letter case are kept as typed. The text is wiped from memory when the value is
/// dropped, and `Debug` does not show it.
#[derive(Clone)]
pub struct Password(Zeroizing<String>);

impl Password {
    /// Normalizes what the user typed. Accepts any length, because a password that is only used to
    /// unlock is right or wrong but never too short. The functions that set a new password check
    /// its length themselves.
    pub fn new(text: &str) -> Self {
        // Reserve the exact length first: a growing string would leave copies behind.
        let len = text.nfc().map(char::len_utf8).sum();
        let mut normalized = Zeroizing::new(String::with_capacity(len));
        normalized.extend(text.nfc());
        Self(normalized)
    }

    /// Checks that the password may be used as a new one: at least [`MIN_PASSWORD_CHARS`] code
    /// points.
    pub fn check_new(&self) -> Result<(), Error> {
        if self.0.chars().count() < MIN_PASSWORD_CHARS {
            return Err(Error::PasswordTooShort);
        }
        Ok(())
    }
}

impl fmt::Debug for Password {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Password(..)")
    }
}

/// The Argon2id parameters a password was locked with. Always within the accepted range.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KdfParams {
    m_kib: u32,
    t: u32,
    p: u32,
    salt: [u8; SALT_LEN],
}

impl KdfParams {
    /// Checks parameters that came from the server: memory 19456 to 262144 KiB, 2 to 10 passes and
    /// 1 to 4 lanes.
    pub fn new(m_kib: u32, t: u32, p: u32, salt: [u8; SALT_LEN]) -> Result<Self, Error> {
        if !M_KIB.contains(&m_kib) || !T.contains(&t) || !P.contains(&p) {
            return Err(Error::KdfParamsOutOfRange);
        }
        Ok(Self { m_kib, t, p, salt })
    }

    /// The parameters every new lock uses, with a new salt.
    fn generate(random: &mut dyn RandomSource) -> Result<Self, Error> {
        Self::new(65_536, 3, 1, random_array(random)?)
    }

    /// The memory in KiB.
    pub const fn m_kib(&self) -> u32 {
        self.m_kib
    }

    /// The number of passes.
    pub const fn t(&self) -> u32 {
        self.t
    }

    /// The number of lanes.
    pub const fn p(&self) -> u32 {
        self.p
    }

    /// The salt.
    pub const fn salt(&self) -> &[u8; SALT_LEN] {
        &self.salt
    }

    fn derive(&self, password: &Password) -> Result<WrappingKey, Error> {
        let mut key = WrappingKey::default();
        let params = Params::new(self.m_kib, self.t, self.p, Some(key.len()))
            .map_err(|_| Error::KdfParamsOutOfRange)?;
        // The memory is allocated here so that running out of it is an error and not an abort, and
        // so that it is wiped afterwards. The argon2 crate does not wipe the memory it allocates.
        let mut memory = Zeroizing::new(Vec::new());
        memory
            .try_reserve_exact(params.block_count())
            .map_err(|_| Error::KdfFailed)?;
        memory.resize(params.block_count(), Block::new());
        Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
            .hash_password_into_with_memory(
                password.0.as_bytes(),
                &self.salt,
                key.as_mut_slice(),
                memory.as_mut_slice(),
            )
            .map_err(|_| Error::KdfFailed)?;
        Ok(key)
    }
}

pub(crate) fn lock(
    password: &Password,
    account: &AccountId,
    epoch: KeyEpoch,
    data_key: &DataKey,
    random: &mut dyn RandomSource,
) -> Result<(KdfParams, WrappedKey), Error> {
    let kdf = KdfParams::generate(random)?;
    let key = kdf.derive(password)?;
    let wrap = WrappedKey::lock(&key, &wrap_aad(LABEL, account, epoch), data_key, random)?;
    Ok((kdf, wrap))
}

pub(crate) fn unlock(
    password: &Password,
    account: &AccountId,
    epoch: KeyEpoch,
    kdf: &KdfParams,
    wrap: &WrappedKey,
) -> Result<DataKey, Error> {
    wrap.unlock(&kdf.derive(password)?, &wrap_aad(LABEL, account, epoch))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn length_is_counted_in_code_points_after_normalization() {
        // Ten base letters with ten combining marks compose to ten code points.
        assert_eq!(Password::new(&"e\u{301}".repeat(10)).check_new(), Ok(()));
        let nine = Password::new(&"e\u{301}".repeat(9));
        assert_eq!(nine.check_new(), Err(Error::PasswordTooShort));
        assert_eq!(Password::new("0123456789").check_new(), Ok(()));
        assert_eq!(
            Password::new("012345678").check_new(),
            Err(Error::PasswordTooShort)
        );
    }

    #[test]
    fn normalization_keeps_spaces_and_case() {
        assert_eq!(Password::new(" Ab c ").0.as_str(), " Ab c ");
        // NFC and not NFKC: the ligature stays.
        assert_eq!(Password::new("\u{fb01}").0.as_str(), "\u{fb01}");
    }

    #[test]
    fn debug_hides_the_password() {
        assert_eq!(
            format!("{:?}", Password::new("hunter2hunter2")),
            "Password(..)"
        );
    }
}
