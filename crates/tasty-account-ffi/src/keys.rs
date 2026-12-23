//! The keys of an account (docs/spec/envelope.md).

use std::sync::Arc;

use tasty_account_envelope as core;

use crate::envelope::AccountMode;
use crate::envelope_error::EnvelopeFailure;
use crate::secret::{secret_array, secret_text};

/// The key that encrypts the three slots during one key epoch.
///
/// It stays in Rust memory and is wiped when the last handle is gone. Keep it on the device with
/// its key epoch, encrypted by a key of the Android Keystore: [`DataKey::export_bytes`] gives the
/// bytes to encrypt and [`DataKey::from_bytes`] takes them back.
#[derive(Debug, uniffi::Object)]
pub struct DataKey {
    pub(crate) key: core::DataKey,
}

#[uniffi::export]
impl DataKey {
    /// Restores a key the app kept. Takes exactly 32 bytes. Overwrite the array afterwards.
    #[uniffi::constructor]
    pub fn from_bytes(bytes: Vec<u8>) -> Result<Arc<Self>, EnvelopeFailure> {
        let bytes = secret_array(bytes).ok_or(EnvelopeFailure::WrongDataKeyLength)?;
        Ok(Self::wrap(core::DataKey::from_bytes(&bytes)))
    }

    /// The 32 bytes, only to encrypt them for the storage of the device. Overwrite the array as
    /// soon as that is done.
    pub fn export_bytes(&self) -> Vec<u8> {
        self.key.as_bytes().to_vec()
    }
}

impl DataKey {
    pub(crate) fn wrap(key: core::DataKey) -> Arc<Self> {
        Arc::new(Self { key })
    }
}

/// A sharing password the user typed.
#[derive(Debug, uniffi::Object)]
pub struct SharePassword {
    pub(crate) password: core::Password,
}

#[uniffi::export]
impl SharePassword {
    /// Takes the UTF-8 bytes of what the user typed, and normalizes them (NFC). Any length is
    /// accepted, because a password that unlocks is right or wrong but never too short. Overwrite
    /// the array afterwards.
    #[uniffi::constructor]
    pub fn from_utf8(bytes: Vec<u8>) -> Result<Arc<Self>, EnvelopeFailure> {
        let text = secret_text(bytes).ok_or(EnvelopeFailure::NotUtf8)?;
        Ok(Arc::new(Self {
            password: core::Password::new(&text),
        }))
    }

    /// Checks that it may be used as a new password. The functions that set one check it too.
    pub fn check_new(&self) -> Result<(), EnvelopeFailure> {
        Ok(self.password.check_new()?)
    }
}

/// The key that unlocks the data key when the sharing password is lost. The app shows it once and
/// does not keep it.
#[derive(Debug, uniffi::Object)]
pub struct RecoveryKey {
    key: core::RecoveryKey,
}

#[uniffi::export]
impl RecoveryKey {
    /// Reads the UTF-8 bytes of what the user typed. Ignores case, hyphens and white space, and
    /// reads `O` as `0` and `I` and `L` as `1`. Overwrite the array afterwards.
    #[uniffi::constructor]
    pub fn parse(bytes: Vec<u8>) -> Result<Arc<Self>, EnvelopeFailure> {
        let text = secret_text(bytes).ok_or(EnvelopeFailure::NotUtf8)?;
        Ok(Self::wrap(core::RecoveryKey::parse(&text)?))
    }

    /// The notation to show to the user, as ASCII bytes: 27 characters with a hyphen after every
    /// fourth. Overwrite the array when the key is no longer shown.
    pub fn notation(&self) -> Vec<u8> {
        self.key.to_text().as_bytes().to_vec()
    }
}

impl RecoveryKey {
    pub(crate) fn wrap(key: core::RecoveryKey) -> Arc<Self> {
        Arc::new(Self { key })
    }
}

/// The key state of an account that has one.
#[derive(Debug, uniffi::Object)]
pub struct KeyState {
    pub(crate) state: core::KeyState,
}

#[uniffi::export]
impl KeyState {
    /// Reads and checks the JSON of a key state.
    #[uniffi::constructor]
    pub fn parse(json: String) -> Result<Arc<Self>, EnvelopeFailure> {
        Ok(Self::wrap(core::KeyState::from_json(&json)?))
    }

    /// The JSON the Hub keeps.
    pub fn json(&self) -> String {
        self.state.to_json()
    }

    /// The mode of the account.
    pub fn mode(&self) -> AccountMode {
        self.state.mode().into()
    }

    /// The key epoch of the account.
    pub fn key_epoch(&self) -> u64 {
        self.state.key_epoch().get()
    }

    /// Unlocks the data key with the sharing password. Takes noticeable time and memory
    /// (Argon2id).
    pub fn unlock_with_password(
        &self,
        account_id: String,
        password: Arc<SharePassword>,
    ) -> Result<Arc<DataKey>, EnvelopeFailure> {
        let account = account_id.parse()?;
        let key = self
            .state
            .unlock_with_password(&account, &password.password)?;
        Ok(DataKey::wrap(key))
    }

    /// Unlocks the data key with the recovery key, to set a new password with `change_password`.
    pub fn unlock_with_recovery_key(
        &self,
        account_id: String,
        recovery_key: Arc<RecoveryKey>,
    ) -> Result<Arc<DataKey>, EnvelopeFailure> {
        let account = account_id.parse()?;
        let key = self
            .state
            .unlock_with_recovery_key(&account, &recovery_key.key)?;
        Ok(DataKey::wrap(key))
    }
}

impl KeyState {
    pub(crate) fn wrap(state: core::KeyState) -> Arc<Self> {
        Arc::new(Self { state })
    }
}
