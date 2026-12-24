use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Map, Value};

use crate::error::Error;
use crate::ids::{AccountId, KeyEpoch, Mode};
use crate::json::has_special_key;
use crate::keys::{DataKey, WrappedKey};
use crate::password::{self, KdfParams, Password};
use crate::random::RandomSource;
use crate::recovery::{self, RecoveryKey};

/// The key state version this crate writes and reads.
pub const KEY_STATE_VERSION: u64 = 1;

/// The most bytes the key state JSON may have: 16 KiB.
pub const MAX_KEY_STATE_LEN: usize = 16 * 1024;

const KDF_ALG: &str = "argon2id";
/// Argon2 version 0x13.
const KDF_VERSION: u64 = 19;

/// The key state of an account, as the Hub keeps it.
///
/// An account that never saved a slot or turned the password on has none. The Hub answers `null`
/// then, which is `None` in this crate and not a `KeyState`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyState {
    /// The account is in plain mode.
    Plain {
        /// The key epoch.
        key_epoch: KeyEpoch,
    },
    /// The account is in encrypted mode.
    Encrypted(EncryptedKeyState),
}

/// The key state of an account in encrypted mode: the data key, locked twice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncryptedKeyState {
    key_epoch: KeyEpoch,
    kdf: KdfParams,
    password_wrap: WrappedKey,
    recovery_wrap: WrappedKey,
}

impl KeyState {
    /// Reads and checks the JSON of a key state. Keys it does not know are ignored.
    pub fn from_json(json: &str) -> Result<Self, Error> {
        let root = parse_json(json)?;
        let root = root
            .as_object()
            .ok_or(Error::InvalidKeyState("key_state"))?;
        // The version comes first: nothing else is known about another version.
        let version = integer(root, "v")?;
        if version != KEY_STATE_VERSION {
            return Err(Error::UnsupportedKeyStateVersion(version));
        }
        let mode = match string(root, "mode")? {
            "encrypted" => Mode::Encrypted,
            "plain" => Mode::Plain,
            _ => return Err(Error::UnknownMode),
        };
        let key_epoch = KeyEpoch::new(integer(root, "key_epoch")?)?;
        Ok(match mode {
            Mode::Plain => Self::Plain { key_epoch },
            Mode::Encrypted => Self::Encrypted(EncryptedKeyState {
                key_epoch,
                kdf: read_kdf(object(root, "kdf")?)?,
                password_wrap: read_wrap(object(root, "password_wrap")?)?,
                recovery_wrap: read_wrap(object(root, "recovery_wrap")?)?,
            }),
        })
    }

    /// The JSON to send to the Hub.
    pub fn to_json(&self) -> String {
        // Every value is a number, a fixed name or Base64, so nothing needs escaping.
        let mode = self.mode();
        let epoch = self.key_epoch().get();
        let head = format!(r#"{{"v":{KEY_STATE_VERSION},"mode":"{mode}","key_epoch":{epoch}"#);
        match self {
            Self::Plain { .. } => format!("{head}}}"),
            Self::Encrypted(state) => {
                let (m_kib, t, p) = (state.kdf.m_kib(), state.kdf.t(), state.kdf.p());
                let salt = STANDARD.encode(state.kdf.salt());
                let password_wrap = write_wrap(&state.password_wrap);
                let recovery_wrap = write_wrap(&state.recovery_wrap);
                format!(
                    r#"{head},"kdf":{{"alg":"{KDF_ALG}","version":{KDF_VERSION},"m_kib":{m_kib},"t":{t},"p":{p},"salt":"{salt}"}},"password_wrap":{password_wrap},"recovery_wrap":{recovery_wrap}}}"#
                )
            }
        }
    }

    /// The mode of the account.
    pub const fn mode(&self) -> Mode {
        match self {
            Self::Plain { .. } => Mode::Plain,
            Self::Encrypted(_) => Mode::Encrypted,
        }
    }

    /// The key epoch of the account.
    pub const fn key_epoch(&self) -> KeyEpoch {
        match self {
            Self::Plain { key_epoch } => *key_epoch,
            Self::Encrypted(state) => state.key_epoch,
        }
    }

    /// Unlocks the data key with the sharing password. Takes noticeable time and memory (Argon2id).
    pub fn unlock_with_password(
        &self,
        account_id: &AccountId,
        password: &Password,
    ) -> Result<DataKey, Error> {
        let state = self.encrypted()?;
        password::unlock(
            password,
            account_id,
            state.key_epoch,
            &state.kdf,
            &state.password_wrap,
        )
    }

    /// Unlocks the data key with the recovery key.
    pub fn unlock_with_recovery_key(
        &self,
        account_id: &AccountId,
        recovery_key: &RecoveryKey,
    ) -> Result<DataKey, Error> {
        let state = self.encrypted()?;
        recovery::unlock(
            recovery_key,
            account_id,
            state.key_epoch,
            &state.recovery_wrap,
        )
    }

    /// The encrypted state, or an error in plain mode.
    pub(crate) fn encrypted(&self) -> Result<&EncryptedKeyState, Error> {
        match self {
            Self::Encrypted(state) => Ok(state),
            Self::Plain { .. } => Err(Error::WrongMode {
                actual: Mode::Plain,
            }),
        }
    }
}

impl EncryptedKeyState {
    /// Locks a data key with a password and a recovery key.
    pub(crate) fn lock(
        account_id: &AccountId,
        key_epoch: KeyEpoch,
        data_key: &DataKey,
        password: &Password,
        recovery_key: &RecoveryKey,
        random: &mut dyn RandomSource,
    ) -> Result<Self, Error> {
        let (kdf, password_wrap) =
            password::lock(password, account_id, key_epoch, data_key, random)?;
        let recovery_wrap = recovery::lock(recovery_key, account_id, key_epoch, data_key, random)?;
        Ok(Self {
            key_epoch,
            kdf,
            password_wrap,
            recovery_wrap,
        })
    }

    /// The Argon2id parameters of the password lock.
    pub const fn kdf(&self) -> &KdfParams {
        &self.kdf
    }

    /// The data key locked with the password.
    pub const fn password_wrap(&self) -> &WrappedKey {
        &self.password_wrap
    }

    /// The data key locked with the recovery key.
    pub const fn recovery_wrap(&self) -> &WrappedKey {
        &self.recovery_wrap
    }
}

/// Checks the size before parsing: the text comes from the server. Refuses objects that `serde_json`
/// could replace by something else, so the value is always that of the text.
pub(crate) fn parse_json(json: &str) -> Result<Value, Error> {
    if json.len() > MAX_KEY_STATE_LEN {
        return Err(Error::KeyStateTooLarge);
    }
    if has_special_key(json.as_bytes()) {
        return Err(Error::InvalidKeyState("key_state"));
    }
    serde_json::from_str(json).map_err(|_| Error::InvalidKeyState("key_state"))
}

fn read_kdf(kdf: &Map<String, Value>) -> Result<KdfParams, Error> {
    if string(kdf, "alg")? != KDF_ALG || integer(kdf, "version")? != KDF_VERSION {
        return Err(Error::UnsupportedKdf);
    }
    let number = |key| u32::try_from(integer(kdf, key)?).map_err(|_| Error::KdfParamsOutOfRange);
    KdfParams::new(
        number("m_kib")?,
        number("t")?,
        number("p")?,
        bytes(kdf, "salt")?,
    )
}

fn read_wrap(wrap: &Map<String, Value>) -> Result<WrappedKey, Error> {
    Ok(WrappedKey {
        nonce: bytes(wrap, "nonce")?,
        ct: bytes(wrap, "ct")?,
    })
}

fn write_wrap(wrap: &WrappedKey) -> String {
    let nonce = STANDARD.encode(wrap.nonce);
    let ct = STANDARD.encode(wrap.ct);
    format!(r#"{{"nonce":"{nonce}","ct":"{ct}"}}"#)
}

fn integer(map: &Map<String, Value>, key: &'static str) -> Result<u64, Error> {
    map.get(key)
        .and_then(Value::as_u64)
        .ok_or(Error::InvalidKeyState(key))
}

fn string<'a>(map: &'a Map<String, Value>, key: &'static str) -> Result<&'a str, Error> {
    map.get(key)
        .and_then(Value::as_str)
        .ok_or(Error::InvalidKeyState(key))
}

fn object<'a>(
    map: &'a Map<String, Value>,
    key: &'static str,
) -> Result<&'a Map<String, Value>, Error> {
    map.get(key)
        .and_then(Value::as_object)
        .ok_or(Error::InvalidKeyState(key))
}

/// Standard Base64 with padding, of exactly `N` bytes.
fn bytes<const N: usize>(map: &Map<String, Value>, key: &'static str) -> Result<[u8; N], Error> {
    STANDARD
        .decode(string(map, key)?)
        .ok()
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or(Error::InvalidKeyState(key))
}
