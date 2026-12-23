//! Secrets that arrive as byte arrays.

use zeroize::Zeroizing;

/// The bytes as text, without a copy. The buffer is wiped when the text is dropped, and also when
/// the bytes are not UTF-8.
pub(crate) fn secret_text(bytes: Vec<u8>) -> Option<Zeroizing<String>> {
    match String::from_utf8(bytes) {
        Ok(text) => Some(Zeroizing::new(text)),
        Err(error) => {
            drop(Zeroizing::new(error.into_bytes()));
            None
        }
    }
}

/// The bytes as an array. The buffer is wiped in every case.
pub(crate) fn secret_array<const N: usize>(bytes: Vec<u8>) -> Option<Zeroizing<[u8; N]>> {
    let bytes = Zeroizing::new(bytes);
    let mut array = Zeroizing::new([0; N]);
    if bytes.len() != N {
        return None;
    }
    array.copy_from_slice(&bytes);
    Some(array)
}
