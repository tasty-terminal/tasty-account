use crate::aead::{self, NONCE_LEN, TAG_LEN};
use crate::error::Error;
use crate::ids::{AccountId, Generation, KeyEpoch, Mode, SlotNumber};
use crate::keys::DataKey;
use crate::random::{RandomSource, random_array};

/// The envelope version this crate writes and reads.
pub const ENVELOPE_VERSION: u8 = 1;

/// The largest settings document in bytes: 4 MiB.
pub const MAX_DOCUMENT_LEN: usize = 4 * 1024 * 1024;

/// The most bytes a slot may hold: the largest document and 4 KiB for the envelope.
pub const MAX_SLOT_LEN: usize = MAX_DOCUMENT_LEN + 4 * 1024;

const MAGIC_ENCRYPTED: [u8; 4] = *b"TSE1";
const MAGIC_PLAIN: [u8; 4] = *b"TSP1";
/// The magic and the version.
const HEADER_LEN: usize = 5;
const LABEL: &[u8] = b"tasty-account/slot/v1";

/// Which slot contents these are. Encrypted slots are bound to all four values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlotContext {
    /// The account the app asked for.
    pub account_id: AccountId,
    /// The slot the app asked for.
    pub slot: SlotNumber,
    /// The key epoch the contents were saved in.
    pub key_epoch: KeyEpoch,
    /// The generation that saving the contents made.
    pub generation: Generation,
}

impl SlotContext {
    /// The context of a save on top of this one: the same slot and key epoch, one generation later.
    pub fn next_save(self) -> Result<Self, Error> {
        Ok(Self {
            generation: self.generation.next()?,
            ..self
        })
    }

    fn aad(&self) -> Vec<u8> {
        let mut aad = Vec::with_capacity(LABEL.len() + 34);
        aad.extend_from_slice(LABEL);
        aad.push(0);
        aad.extend_from_slice(self.account_id.as_bytes());
        aad.push(self.slot.get());
        aad.extend_from_slice(&self.key_epoch.get().to_be_bytes());
        aad.extend_from_slice(&self.generation.get().to_be_bytes());
        aad
    }
}

/// How the slots of an account are read and written: the mode, and the data key it needs.
#[derive(Debug, Clone, Copy)]
pub enum SlotKey<'a> {
    /// The account is in encrypted mode and this is its data key.
    Encrypted(&'a DataKey),
    /// The account is in plain mode.
    Plain,
}

impl SlotKey<'_> {
    /// The mode of the account.
    pub const fn mode(&self) -> Mode {
        match self {
            Self::Encrypted(_) => Mode::Encrypted,
            Self::Plain => Mode::Plain,
        }
    }
}

/// Makes the bytes of a slot from a document.
///
/// `context.generation` is the generation this save makes, the expected one + 1
/// ([`SlotContext::next_save`]). Encryption uses a new nonce every time. Plain mode uses neither
/// the context nor the random source.
pub fn seal_slot(
    key: SlotKey<'_>,
    context: &SlotContext,
    document: &[u8],
    random: &mut dyn RandomSource,
) -> Result<Vec<u8>, Error> {
    if document.len() > MAX_DOCUMENT_LEN {
        return Err(Error::DocumentTooLarge);
    }
    match key {
        SlotKey::Encrypted(data_key) => {
            let nonce: [u8; NONCE_LEN] = random_array(random)?;
            let ct = aead::encrypt(data_key.as_bytes(), &nonce, &context.aad(), document)?;
            Ok([
                MAGIC_ENCRYPTED.as_slice(),
                &[ENVELOPE_VERSION],
                nonce.as_slice(),
                ct.as_slice(),
            ]
            .concat())
        }
        SlotKey::Plain => Ok([MAGIC_PLAIN.as_slice(), &[ENVELOPE_VERSION], document].concat()),
    }
}

/// Gets the document out of the bytes of a slot.
///
/// `context` holds the account and the slot the app asked for, and the key epoch and the generation
/// the Hub reported. Contents in the format of the other mode are refused. The result is only known
/// to be what was sealed; whether it is a valid settings document is checked elsewhere. In plain
/// mode not even that is known.
pub fn open_slot(key: SlotKey<'_>, context: &SlotContext, bytes: &[u8]) -> Result<Vec<u8>, Error> {
    if bytes.len() > MAX_SLOT_LEN {
        return Err(Error::SlotTooLarge);
    }
    let (header, body) = bytes
        .split_first_chunk::<HEADER_LEN>()
        .ok_or(Error::Truncated)?;
    let [magic @ .., version] = *header;
    let mode = match magic {
        MAGIC_ENCRYPTED => Mode::Encrypted,
        MAGIC_PLAIN => Mode::Plain,
        _ => return Err(Error::UnknownMagic),
    };
    if mode != key.mode() {
        return Err(Error::SlotModeMismatch {
            expected: key.mode(),
        });
    }
    if version != ENVELOPE_VERSION {
        return Err(Error::UnsupportedEnvelopeVersion(version));
    }
    match key {
        SlotKey::Encrypted(data_key) => {
            let (nonce, ct) = body
                .split_first_chunk::<NONCE_LEN>()
                .ok_or(Error::Truncated)?;
            let document_len = ct.len().checked_sub(TAG_LEN).ok_or(Error::Truncated)?;
            if document_len > MAX_DOCUMENT_LEN {
                return Err(Error::DocumentTooLarge);
            }
            aead::decrypt(data_key.as_bytes(), nonce, &context.aad(), ct)
        }
        SlotKey::Plain => {
            if body.len() > MAX_DOCUMENT_LEN {
                return Err(Error::DocumentTooLarge);
            }
            Ok(body.to_vec())
        }
    }
}
