use std::fmt;
use std::str::FromStr;

use crate::error::Error;

/// The largest key epoch and slot generation, 2^53 − 1: the integers JSON carries exactly.
pub const MAX_COUNTER: u64 = (1 << 53) - 1;

/// The id of a Hub account: the 16 bytes of a UUID, in the order of its notation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AccountId([u8; 16]);

impl AccountId {
    /// Makes an id from the 16 bytes of the UUID.
    pub const fn from_bytes(bytes: [u8; 16]) -> Self {
        Self(bytes)
    }

    /// The 16 bytes of the UUID.
    pub const fn as_bytes(&self) -> &[u8; 16] {
        &self.0
    }
}

impl FromStr for AccountId {
    type Err = Error;

    /// Reads the hyphenated notation `00112233-4455-6677-8899-aabbccddeeff`, in either case.
    fn from_str(text: &str) -> Result<Self, Error> {
        if text.len() != 36 {
            return Err(Error::InvalidAccountId);
        }
        let mut value: u128 = 0;
        for (i, c) in text.chars().enumerate() {
            if matches!(i, 8 | 13 | 18 | 23) {
                if c != '-' {
                    return Err(Error::InvalidAccountId);
                }
            } else {
                let digit = c.to_digit(16).ok_or(Error::InvalidAccountId)?;
                value = value << 4 | u128::from(digit);
            }
        }
        Ok(Self(value.to_be_bytes()))
    }
}

/// The number of a save slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SlotNumber {
    /// Slot 1.
    One,
    /// Slot 2.
    Two,
    /// Slot 3.
    Three,
}

impl SlotNumber {
    /// The three slots in order. Every array of three slots in this crate is in this order.
    pub const ALL: [Self; 3] = [Self::One, Self::Two, Self::Three];

    /// The number 1, 2 or 3.
    pub const fn get(self) -> u8 {
        match self {
            Self::One => 1,
            Self::Two => 2,
            Self::Three => 3,
        }
    }

    /// Picks the element of this slot from an array in the order of [`SlotNumber::ALL`].
    pub(crate) fn pick<T>(self, [one, two, three]: &[T; 3]) -> &T {
        match self {
            Self::One => one,
            Self::Two => two,
            Self::Three => three,
        }
    }
}

impl TryFrom<u8> for SlotNumber {
    type Error = Error;

    fn try_from(number: u8) -> Result<Self, Error> {
        match number {
            1 => Ok(Self::One),
            2 => Ok(Self::Two),
            3 => Ok(Self::Three),
            _ => Err(Error::InvalidSlotNumber),
        }
    }
}

impl fmt::Display for SlotNumber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.get().fmt(f)
    }
}

/// The key epoch of an account: 1 for the first key state, one more for every change of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct KeyEpoch(u64);

impl KeyEpoch {
    /// The epoch of the first key state of an account.
    pub const FIRST: Self = Self(1);

    /// Checks the range, 1 to [`MAX_COUNTER`].
    pub const fn new(value: u64) -> Result<Self, Error> {
        if value == 0 || value > MAX_COUNTER {
            return Err(Error::CounterOutOfRange);
        }
        Ok(Self(value))
    }

    /// The number.
    pub const fn get(self) -> u64 {
        self.0
    }

    /// The epoch after the next change of the key state.
    pub const fn next(self) -> Result<Self, Error> {
        Self::new(self.0.saturating_add(1))
    }
}

/// The generation of a slot: 0 at first, one more every time the slot is saved or emptied.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Generation(u64);

impl Generation {
    /// The generation of every slot of an account without a key state.
    pub const ZERO: Self = Self(0);

    /// Checks the range, 0 to [`MAX_COUNTER`].
    pub const fn new(value: u64) -> Result<Self, Error> {
        if value > MAX_COUNTER {
            return Err(Error::CounterOutOfRange);
        }
        Ok(Self(value))
    }

    /// The number.
    pub const fn get(self) -> u64 {
        self.0
    }

    /// The generation the next save makes.
    pub const fn next(self) -> Result<Self, Error> {
        Self::new(self.0.saturating_add(1))
    }
}

/// The mode of an account. All three slots are in the same mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mode {
    /// There is a sharing password. The slots hold ciphertext.
    Encrypted,
    /// There is no sharing password. The server can read and change the slots.
    Plain,
}

impl Mode {
    /// The name in the key state JSON.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Encrypted => "encrypted",
            Self::Plain => "plain",
        }
    }
}

impl fmt::Display for Mode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}
