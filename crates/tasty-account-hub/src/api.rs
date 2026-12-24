//! Values of the save slot API.

use std::fmt;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::de::{Error, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::error::{InvalidInput, SetupError};
use crate::token::is_refused;
use crate::wire::{Object, member_text, parse_object};

/// Largest slot payload, counted before Base64: a 4 MiB document and 4 KiB of envelope.
pub const MAX_PAYLOAD_BYTES: usize = 4_198_400;
/// Largest key state, counted as UTF-8 JSON.
pub const MAX_KEY_STATE_BYTES: usize = 16_384;
/// Largest generation, key epoch and account revision: 2^53 - 1.
pub const MAX_COUNTER: u64 = (1 << 53) - 1;
/// Longest [`AccountProfile::display_name`], in Unicode code points. A longer name is cut.
pub const MAX_DISPLAY_NAME_CHARS: usize = 64;

/// Number of a save slot: 1, 2 or 3.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SlotId(u8);

impl SlotId {
    /// All slots in order.
    pub const ALL: [Self; 3] = [Self(1), Self(2), Self(3)];

    /// Checks a slot number.
    pub fn new(number: u8) -> Result<Self, InvalidInput> {
        if (1..=3).contains(&number) {
            Ok(Self(number))
        } else {
            Err(InvalidInput::Slot)
        }
    }

    /// The number, 1 to 3.
    pub fn get(self) -> u8 {
        self.0
    }
}

impl fmt::Display for SlotId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// What an app shows to tell the user which account is logged in.
///
/// Only for display. Two accounts can have the same name and service, and both can change: compare
/// [`SettingsOverview::account_id`] to find out whether it is the same account.
#[derive(Clone, PartialEq, Eq)]
pub struct AccountProfile {
    /// The name on the Hub, made safe to show in one line: it has no control characters, line breaks
    /// or characters that change the text direction, and at most [`MAX_DISPLAY_NAME_CHARS`]
    /// characters. `None` if nothing is left of it.
    ///
    /// Personal data: `Debug` leaves it out. Do not log it.
    pub display_name: Option<String>,
    /// The service of the latest login.
    pub login_provider: LoginProvider,
}

impl fmt::Debug for AccountProfile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AccountProfile")
            .field("login_provider", &self.login_provider)
            .finish_non_exhaustive()
    }
}

/// The service with which the user logs in to the Hub.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoginProvider {
    /// GitHub.
    Github,
    /// Google.
    Google,
    /// Naver.
    Naver,
    /// A service this version does not know. Show the name alone.
    Other,
}

impl LoginProvider {
    fn from_wire(text: &str) -> Self {
        match text {
            "github" => Self::Github,
            "google" => Self::Google,
            "naver" => Self::Naver,
            _ => Self::Other,
        }
    }
}

/// State of the account: the key state and what the Hub knows about each slot.
#[derive(Clone, PartialEq)]
pub struct SettingsOverview {
    /// The account.
    pub account_id: Uuid,
    /// Name and login service of the account, for display.
    pub account: AccountProfile,
    /// Rises with every change of a slot or of the key state.
    pub account_revision: u64,
    /// Account key state, unchanged as the Hub returned it. `None` if the account never
    /// saved a slot or turned the password on.
    pub key_state: Option<Value>,
    /// The slots in order.
    pub slots: [SlotSummary; 3],
}

impl SettingsOverview {
    /// `key_epoch` of the key state. 0 without a key state.
    pub fn key_epoch(&self) -> u64 {
        self.key_state.as_ref().and_then(key_epoch_of).unwrap_or(0)
    }

    /// Summary of one slot.
    pub fn slot(&self, slot: SlotId) -> &SlotSummary {
        let [one, two, three] = &self.slots;
        match slot.get() {
            1 => one,
            2 => two,
            _ => three,
        }
    }
}

impl fmt::Debug for SettingsOverview {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The key state contains the wrapped data key.
        f.debug_struct("SettingsOverview")
            .field("account_id", &self.account_id)
            .field("account", &self.account)
            .field("account_revision", &self.account_revision)
            .field("key_epoch", &self.key_epoch())
            .field("slots", &self.slots)
            .finish_non_exhaustive()
    }
}

/// What the overview says about one slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotSummary {
    /// The slot.
    pub slot: SlotId,
    /// Slot generation. Rises by 1 with every save and every clear.
    pub generation: u64,
    /// Whether the slot has no content.
    pub empty: bool,
    /// Time of the last save on the clock of the Hub (RFC 3339, UTC). `None` for an empty slot.
    pub saved_at: Option<String>,
    /// Payload size in bytes, before Base64.
    pub size: u64,
}

/// Content of one slot.
#[derive(Clone, PartialEq, Eq)]
pub struct SlotContent {
    /// The slot.
    pub slot: SlotId,
    /// Slot generation.
    pub generation: u64,
    /// Key epoch of the account.
    pub key_epoch: u64,
    /// Time of the save on the clock of the Hub (RFC 3339, UTC). `None` for an empty slot.
    pub saved_at: Option<String>,
    /// The envelope. `None` for an empty slot.
    pub payload: Option<Vec<u8>>,
}

impl fmt::Debug for SlotContent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SlotContent")
            .field("slot", &self.slot)
            .field("generation", &self.generation)
            .field("key_epoch", &self.key_epoch)
            .field("saved_at", &self.saved_at)
            .field("payload_len", &self.payload.as_ref().map(Vec::len))
            .finish()
    }
}

/// One save of a slot.
///
/// The request id belongs to exactly this content and this account. Keep the value and send it again
/// if the response did not arrive; the body then has the same bytes, which the Hub compares. Build a
/// new one for every other save, and drop it when the user logs out or changes the account.
#[derive(Clone, PartialEq, Eq)]
pub struct SlotSave {
    pub(crate) account_id: Uuid,
    pub(crate) slot: SlotId,
    pub(crate) expected_generation: u64,
    pub(crate) key_epoch: u64,
    pub(crate) payload: Vec<u8>,
    request_id: Uuid,
}

impl SlotSave {
    /// Prepares a save with a new request id.
    ///
    /// `account_id` is the account of the overview that the save was made from. A
    /// [`Session`](crate::Session) of another account refuses the save.
    /// `expected_generation` is the generation the app last read. The save makes
    /// `expected_generation + 1`, which the envelope has to be sealed with.
    pub fn new(
        account_id: Uuid,
        slot: SlotId,
        expected_generation: u64,
        key_epoch: u64,
        payload: Vec<u8>,
    ) -> Result<Self, SetupError> {
        Ok(Self {
            account_id,
            slot,
            expected_generation,
            key_epoch,
            payload,
            request_id: new_request_id()?,
        })
    }

    /// The account this save was made for.
    pub fn account_id(&self) -> Uuid {
        self.account_id
    }

    /// The slot to save.
    pub fn slot(&self) -> SlotId {
        self.slot
    }

    /// The id that lets the Hub recognize a repeated request.
    pub fn request_id(&self) -> Uuid {
        self.request_id
    }

    pub(crate) fn body(&self) -> Result<Vec<u8>, InvalidInput> {
        #[derive(Serialize)]
        struct Wire {
            payload: String,
            key_epoch: u64,
            request_id: String,
        }
        check_successor(self.expected_generation)?;
        check_counter(self.key_epoch)?;
        to_json(&Wire {
            payload: encode_payload(&self.payload)?,
            key_epoch: self.key_epoch,
            request_id: self.request_id.to_string(),
        })
    }
}

impl fmt::Debug for SlotSave {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SlotSave")
            .field("account_id", &self.account_id)
            .field("slot", &self.slot)
            .field("expected_generation", &self.expected_generation)
            .field("key_epoch", &self.key_epoch)
            .field("payload_len", &self.payload.len())
            .field("request_id", &self.request_id)
            .finish()
    }
}

/// New content of one slot in a [`KeyStateChange`].
#[derive(Clone, PartialEq, Eq)]
pub struct SlotReplacement {
    /// Generation the app last read. The change makes the next one, also for an empty slot.
    pub expected_generation: u64,
    /// The envelope. `None` empties the slot, also if it had content.
    pub payload: Option<Vec<u8>>,
}

impl fmt::Debug for SlotReplacement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SlotReplacement")
            .field("expected_generation", &self.expected_generation)
            .field("payload_len", &self.payload.as_ref().map(Vec::len))
            .finish()
    }
}

/// Atomic change of the key state together with all three slots.
///
/// As with [`SlotSave`], the request id belongs to exactly this content and this account.
#[derive(Clone, PartialEq)]
pub struct KeyStateChange {
    pub(crate) account_id: Uuid,
    pub(crate) expected_account_revision: u64,
    pub(crate) key_state: Value,
    pub(crate) slots: [SlotReplacement; 3],
    request_id: Uuid,
}

impl KeyStateChange {
    /// Prepares a change with a new request id. `slots` are slots 1, 2 and 3 in order.
    ///
    /// `account_id` is the account of the overview that the change was made from. A
    /// [`Session`](crate::Session) of another account refuses the change.
    ///
    /// `key_state.key_epoch` has to be the current key epoch + 1, or 1 for an account without a key
    /// state.
    pub fn new(
        account_id: Uuid,
        expected_account_revision: u64,
        key_state: Value,
        slots: [SlotReplacement; 3],
    ) -> Result<Self, SetupError> {
        Ok(Self {
            account_id,
            expected_account_revision,
            key_state,
            slots,
            request_id: new_request_id()?,
        })
    }

    /// The account this change was made for.
    pub fn account_id(&self) -> Uuid {
        self.account_id
    }

    /// The id that lets the Hub recognize a repeated request.
    pub fn request_id(&self) -> Uuid {
        self.request_id
    }

    pub(crate) fn key_epoch(&self) -> Result<u64, InvalidInput> {
        key_epoch_of(&self.key_state)
            .filter(|epoch| *epoch >= 1)
            .ok_or(InvalidInput::KeyState)
    }

    pub(crate) fn new_generations(&self) -> [u64; 3] {
        self.slots
            .each_ref()
            .map(|slot| slot.expected_generation.saturating_add(1))
    }

    pub(crate) fn body(&self) -> Result<Vec<u8>, InvalidInput> {
        #[derive(Serialize)]
        struct Slot {
            slot: u8,
            expected_generation: u64,
            payload: Option<String>,
        }
        #[derive(Serialize)]
        struct Wire<'a> {
            expected_account_revision: u64,
            key_state: &'a Value,
            slots: Vec<Slot>,
            request_id: String,
        }
        self.key_epoch()?;
        if to_json(&self.key_state)?.len() > MAX_KEY_STATE_BYTES {
            return Err(InvalidInput::KeyStateTooLarge);
        }
        check_successor(self.expected_account_revision)?;
        let slots = SlotId::ALL
            .iter()
            .zip(&self.slots)
            .map(|(id, slot)| {
                check_successor(slot.expected_generation)?;
                Ok(Slot {
                    slot: id.get(),
                    expected_generation: slot.expected_generation,
                    payload: slot.payload.as_deref().map(encode_payload).transpose()?,
                })
            })
            .collect::<Result<_, InvalidInput>>()?;
        to_json(&Wire {
            expected_account_revision: self.expected_account_revision,
            key_state: &self.key_state,
            slots,
            request_id: self.request_id.to_string(),
        })
    }
}

impl fmt::Debug for KeyStateChange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KeyStateChange")
            .field("account_id", &self.account_id)
            .field("expected_account_revision", &self.expected_account_revision)
            .field("key_epoch", &key_epoch_of(&self.key_state))
            .field("slots", &self.slots)
            .field("request_id", &self.request_id)
            .finish_non_exhaustive()
    }
}

/// Numbers after a successful [`KeyStateChange`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyStateCommit {
    /// Account revision.
    pub account_revision: u64,
    /// New key epoch.
    pub key_epoch: u64,
    /// Generations the change gave to slots 1, 2 and 3.
    pub generations: [u64; 3],
}

fn key_epoch_of(key_state: &Value) -> Option<u64> {
    key_state
        .get("key_epoch")?
        .as_u64()
        .filter(|epoch| *epoch <= MAX_COUNTER)
}

fn new_request_id() -> Result<Uuid, SetupError> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| SetupError::Random)?;
    Ok(uuid::Builder::from_random_bytes(bytes).into_uuid())
}

fn check_counter(value: u64) -> Result<(), InvalidInput> {
    if value <= MAX_COUNTER {
        Ok(())
    } else {
        Err(InvalidInput::Counter)
    }
}

/// Checks that the next value is in range as well.
pub(crate) fn check_successor(value: u64) -> Result<(), InvalidInput> {
    if value < MAX_COUNTER {
        Ok(())
    } else {
        Err(InvalidInput::Counter)
    }
}

fn encode_payload(payload: &[u8]) -> Result<String, InvalidInput> {
    match payload.len() {
        0 => Err(InvalidInput::EmptyPayload),
        n if n > MAX_PAYLOAD_BYTES => Err(InvalidInput::PayloadTooLarge),
        _ => Ok(STANDARD.encode(payload)),
    }
}

fn to_json(value: &impl Serialize) -> Result<Vec<u8>, InvalidInput> {
    // Only a value nested too deeply or with keys that are not strings could fail here.
    serde_json::to_vec(value).map_err(|_| InvalidInput::KeyState)
}

/// Accepts only the lower-case hyphenated form.
pub(crate) fn parse_uuid(text: &str) -> Option<Uuid> {
    Uuid::parse_str(text)
        .ok()
        .filter(|uuid| uuid.to_string() == text)
}

/// A field that may be `null` but not absent. An absent key state or payload must not read as an
/// unused account or an empty slot.
fn nullable<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<T>, D::Error> {
    Option::deserialize(d)
}

/// Orders three numbered items as slots 1, 2 and 3. `None` if they are not exactly these.
fn in_slot_order<T>(mut items: Vec<T>, number: impl Fn(&T) -> u8) -> Option<[T; 3]> {
    items.sort_by_key(&number);
    let items: [T; 3] = items.try_into().ok()?;
    (items.each_ref().map(&number) == [1, 2, 3]).then_some(items)
}

/// The first change of an account gives it a key state and raises all three generations, so an
/// account without a key state has only empty slots of generation 0, and one with a key state has
/// none of generation 0.
fn is_possible_slot(has_key_state: bool, generation: u64, empty: bool) -> bool {
    if has_key_state {
        generation >= 1
    } else {
        generation == 0 && empty
    }
}

fn in_range(value: u64) -> Option<u64> {
    (value <= MAX_COUNTER).then_some(value)
}

/// Makes a name of the Hub safe to show in one line. A line break becomes a space, and the other
/// characters that a [`DeviceName`](crate::DeviceName) must not have are left out.
fn display_name(text: &str) -> Option<String> {
    let mut line = String::new();
    for c in text.chars() {
        if !is_refused(c) {
            line.push(c);
        } else if c.is_whitespace() && !line.ends_with(char::is_whitespace) {
            line.push(' ');
        }
    }
    let cut: String = line.trim().chars().take(MAX_DISPLAY_NAME_CHARS).collect();
    let name = cut.trim_end();
    (!name.is_empty()).then(|| name.to_owned())
}

/// A display name as the Hub sent it, read by [`display_name`].
///
/// It is read as bytes because `serde_json` refuses an unpaired surrogate (`\ud83d`) in a `String`,
/// and one character of the name must not make the overview unreadable.
struct WireName(Option<String>);

impl<'de> Deserialize<'de> for WireName {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct NameVisitor;

        impl Visitor<'_> for NameVisitor {
            type Value = WireName;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a string")
            }

            fn visit_bytes<E: Error>(self, bytes: &[u8]) -> Result<Self::Value, E> {
                Ok(WireName(display_name(&String::from_utf8_lossy(bytes))))
            }
        }

        deserializer.deserialize_bytes(NameVisitor)
    }
}

pub(crate) fn parse_overview(body: &[u8]) -> Option<SettingsOverview> {
    #[derive(Deserialize)]
    struct Slot {
        slot: u8,
        generation: u64,
        empty: bool,
        #[serde(deserialize_with = "nullable")]
        saved_at: Option<String>,
        size: u64,
    }
    #[derive(Deserialize)]
    struct Account {
        display_name: WireName,
        login_provider: String,
    }
    #[derive(Deserialize)]
    struct Wire {
        account_id: String,
        account: Object<Account>,
        account_revision: u64,
        #[serde(deserialize_with = "nullable")]
        key_state: Option<Value>,
        slots: Vec<Object<Slot>>,
    }
    let wire: Wire = parse_object(body)?;
    if let Some(key_state) = &wire.key_state {
        key_epoch_of(key_state).filter(|epoch| *epoch >= 1)?;
        // The limit applies to the text as the Hub sent it, with its spaces and escapes.
        let text = member_text(body, "key_state")?;
        if text.len() > MAX_KEY_STATE_BYTES {
            return None;
        }
    }
    let used = wire.key_state.is_some();
    let [one, two, three] = in_slot_order(wire.slots, |s| s.0.slot)?.map(|Object(s)| {
        let size = usize::try_from(s.size).ok()?;
        let consistent = is_possible_slot(used, s.generation, s.empty)
            && s.empty == (size == 0)
            && s.empty == s.saved_at.is_none()
            && size <= MAX_PAYLOAD_BYTES;
        consistent.then_some(SlotSummary {
            slot: SlotId::new(s.slot).ok()?,
            generation: in_range(s.generation)?,
            empty: s.empty,
            saved_at: s.saved_at,
            size: s.size,
        })
    });
    let Object(account) = wire.account;
    Some(SettingsOverview {
        account_id: parse_uuid(&wire.account_id)?,
        account: AccountProfile {
            display_name: account.display_name.0,
            login_provider: LoginProvider::from_wire(&account.login_provider),
        },
        account_revision: in_range(wire.account_revision)?,
        key_state: wire.key_state,
        slots: [one?, two?, three?],
    })
}

pub(crate) fn parse_slot(body: &[u8], requested: SlotId) -> Option<SlotContent> {
    #[derive(Deserialize)]
    struct Wire {
        slot: u8,
        generation: u64,
        key_epoch: u64,
        #[serde(deserialize_with = "nullable")]
        saved_at: Option<String>,
        #[serde(deserialize_with = "nullable")]
        payload: Option<String>,
    }
    let wire: Wire = parse_object(body)?;
    let payload = match wire.payload {
        Some(text) => Some(
            STANDARD
                .decode(text)
                .ok()
                .filter(|p| !p.is_empty() && p.len() <= MAX_PAYLOAD_BYTES)?,
        ),
        None => None,
    };
    let consistent = wire.slot == requested.get()
        && is_possible_slot(wire.key_epoch >= 1, wire.generation, payload.is_none())
        && payload.is_none() == wire.saved_at.is_none();
    consistent.then_some(SlotContent {
        slot: requested,
        generation: in_range(wire.generation)?,
        key_epoch: in_range(wire.key_epoch)?,
        saved_at: wire.saved_at,
        payload,
    })
}

/// The new generation, which is always the expected one + 1.
pub(crate) fn parse_generation(body: &[u8], expected: u64) -> Option<u64> {
    #[derive(Deserialize)]
    struct Wire {
        generation: u64,
    }
    let wire: Wire = parse_object(body)?;
    (Some(wire.generation) == expected.checked_add(1)).then_some(wire.generation)
}

pub(crate) fn parse_commit(body: &[u8], change: &KeyStateChange) -> Option<KeyStateCommit> {
    #[derive(Deserialize)]
    struct Slot {
        slot: u8,
        generation: u64,
    }
    #[derive(Deserialize)]
    struct Wire {
        account_revision: u64,
        key_epoch: u64,
        slots: Vec<Object<Slot>>,
    }
    let wire: Wire = parse_object(body)?;
    let generations = in_slot_order(wire.slots, |s| s.0.slot)?.map(|s| s.0.generation);
    let expected = generations == change.new_generations()
        && Some(wire.key_epoch) == change.key_epoch().ok()
        && wire.account_revision > change.expected_account_revision;
    expected.then_some(KeyStateCommit {
        account_revision: in_range(wire.account_revision)?,
        key_epoch: wire.key_epoch,
        generations,
    })
}
