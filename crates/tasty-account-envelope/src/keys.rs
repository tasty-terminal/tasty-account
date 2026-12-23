use std::fmt;

use zeroize::Zeroizing;

use crate::aead::{self, NONCE_LEN, TAG_LEN};
use crate::error::Error;
use crate::ids::{AccountId, KeyEpoch};
use crate::random::{RandomSource, random_array};

/// The length of a data key in bytes.
pub const DATA_KEY_LEN: usize = 32;

/// The length of a locked data key: the ciphertext and the tag.
pub(crate) const WRAPPED_LEN: usize = DATA_KEY_LEN + TAG_LEN;

/// The key that encrypts the three slots of an account during one key epoch.
///
/// The app keeps it in the secret store of the device together with its key epoch. The bytes are
/// wiped from memory when the value is dropped, and `Debug` does not show them.
#[derive(Clone)]
pub struct DataKey(Zeroizing<[u8; DATA_KEY_LEN]>);

impl DataKey {
    pub(crate) fn generate(random: &mut dyn RandomSource) -> Result<Self, Error> {
        let mut key = Zeroizing::new([0; DATA_KEY_LEN]);
        random.fill(key.as_mut_slice())?;
        Ok(Self(key))
    }

    /// Restores a key the app kept in the secret store of the device.
    pub fn from_bytes(bytes: &[u8; DATA_KEY_LEN]) -> Self {
        Self(Zeroizing::new(*bytes))
    }

    /// The bytes, for the secret store of the device only.
    pub fn as_bytes(&self) -> &[u8; DATA_KEY_LEN] {
        &self.0
    }
}

impl fmt::Debug for DataKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("DataKey(..)")
    }
}

/// The key a data key is locked with, derived from a password or a recovery key.
pub(crate) type WrappingKey = Zeroizing<[u8; 32]>;

/// A data key locked with a password or a recovery key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WrappedKey {
    pub(crate) nonce: [u8; NONCE_LEN],
    pub(crate) ct: [u8; WRAPPED_LEN],
}

impl WrappedKey {
    /// The nonce.
    pub const fn nonce(&self) -> &[u8; NONCE_LEN] {
        &self.nonce
    }

    /// The ciphertext of the data key followed by the tag.
    pub const fn ciphertext(&self) -> &[u8; WRAPPED_LEN] {
        &self.ct
    }

    pub(crate) fn lock(
        wrapping_key: &WrappingKey,
        aad: &[u8],
        data_key: &DataKey,
        random: &mut dyn RandomSource,
    ) -> Result<Self, Error> {
        let nonce = random_array(random)?;
        let ct = aead::encrypt(wrapping_key, &nonce, aad, data_key.as_bytes())?;
        let ct = ct.try_into().map_err(|_| Error::Cipher)?;
        Ok(Self { nonce, ct })
    }

    pub(crate) fn unlock(&self, wrapping_key: &WrappingKey, aad: &[u8]) -> Result<DataKey, Error> {
        let plain = Zeroizing::new(aead::decrypt(wrapping_key, &self.nonce, aad, &self.ct)?);
        let bytes = plain.as_slice().try_into().map_err(|_| Error::Cipher)?;
        Ok(DataKey::from_bytes(bytes))
    }
}

/// `label | 0x00 | account_id | key_epoch (u64 BE)`.
pub(crate) fn wrap_aad(label: &str, account: &AccountId, epoch: KeyEpoch) -> Vec<u8> {
    let mut aad = Vec::with_capacity(label.len() + 25);
    aad.extend_from_slice(label.as_bytes());
    aad.push(0);
    aad.extend_from_slice(account.as_bytes());
    aad.extend_from_slice(&epoch.get().to_be_bytes());
    aad
}
