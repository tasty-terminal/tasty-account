use std::fmt;

/// Where random bytes come from.
///
/// Apps always pass [`OsRandom`]. Tests pass a source with fixed bytes to get fixed results. Any
/// other source breaks the encryption: a nonce must never repeat and a key must not be guessable.
pub trait RandomSource {
    /// Fills the whole buffer with random bytes.
    fn fill(&mut self, buf: &mut [u8]) -> Result<(), RandomError>;
}

/// The random number generator of the operating system.
#[derive(Debug, Clone, Copy, Default)]
pub struct OsRandom;

impl RandomSource for OsRandom {
    fn fill(&mut self, buf: &mut [u8]) -> Result<(), RandomError> {
        getrandom::fill(buf).map_err(|_| RandomError)
    }
}

/// The random number generator failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RandomError;

impl fmt::Display for RandomError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the random number generator failed")
    }
}

impl std::error::Error for RandomError {}

/// A public random value such as a nonce or a salt.
pub(crate) fn random_array<const N: usize>(
    random: &mut dyn RandomSource,
) -> Result<[u8; N], RandomError> {
    let mut out = [0; N];
    random.fill(&mut out)?;
    Ok(out)
}
