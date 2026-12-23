//! A test-only cdylib in the shape of an app's library: its own UniFFI namespace and export, and
//! `tasty-account-ffi` linked in as an rlib. `scripts/check-ffi-bindgen.sh` generates the bindings
//! of both from the one library (docs/spec/crates.md).
#![forbid(unsafe_code)]

// An rlib nothing refers to is not linked, and its exports would be missing from the library; an
// app keeps it with the same line.
use tasty_account_ffi as _;

uniffi::setup_scaffolding!("tasty_link_test");

/// The export of this crate, next to those of `tasty-account-ffi`.
#[uniffi::export]
pub fn link_test_text_len(text: String) -> u64 {
    text.len() as u64
}
