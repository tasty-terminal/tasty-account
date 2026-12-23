//! What only the app can judge while a section is read.

use std::cell::RefCell;
use std::fmt;

use tasty_account_doc::{KeyToken as CoreToken, Platform, Target};

use crate::sections::KeyToken;

/// The app could not answer. The call that asked fails with this error or its reason.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Error)]
#[uniffi::export(Display)]
pub enum AppCheckError {
    /// The check failed.
    Failed {
        /// The app's error text.
        reason: String,
    },
}

impl fmt::Display for AppCheckError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self::Failed { reason } = self;
        write!(f, "the app could not check the section: {reason}")
    }
}

impl std::error::Error for AppCheckError {}

impl From<uniffi::UnexpectedUniFFICallbackError> for AppCheckError {
    fn from(error: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::Failed {
            reason: error.reason,
        }
    }
}

/// The app's answers while sections are read. Called on the thread that made the call, before the
/// call returns.
///
/// After an answer fails, the call asks nothing more and fails as a whole. A failed check never
/// counts as "no", which would drop values without anyone noticing.
#[uniffi::export(with_foreign)]
pub trait AppChecks: Send + Sync {
    /// Whether the app has an icon of this name. An unknown icon is dropped.
    fn knows_icon(&self, name: String) -> Result<bool, AppCheckError>;
    /// Whether the app knows the key of this token. An unknown token is dropped. Called only for
    /// tokens that follow the specification.
    fn knows_key(&self, token: KeyToken) -> Result<bool, AppCheckError>;
    /// Whether the app accepts this SVG source, by the check it makes when the user adds a file. A
    /// refused SVG makes its section unreadable.
    fn accepts_svg(&self, svg: String) -> Result<bool, AppCheckError>;
}

/// Runs `read` with an Android target that asks the app.
pub(crate) fn with_target<T>(
    app: &dyn AppChecks,
    read: impl FnOnce(&Target<'_>) -> T,
) -> Result<T, AppCheckError> {
    let failure = RefCell::new(None);
    let answer = |ask: &dyn Fn() -> Result<bool, AppCheckError>| {
        // The result is thrown away after a failure.
        if failure.borrow().is_some() {
            return true;
        }
        ask().unwrap_or_else(|error| {
            failure.replace(Some(error));
            true
        })
    };
    let knows_icon = |name: &str| answer(&|| app.knows_icon(name.to_owned()));
    let knows_key = |token: &CoreToken| answer(&|| app.knows_key(KeyToken::from(token)));
    let accepts_svg = |svg: &str| answer(&|| app.accepts_svg(svg.to_owned()));
    let result = read(&Target {
        platform: Platform::Android,
        knows_icon: Some(&knows_icon),
        knows_key: Some(&knows_key),
        accepts_svg: Some(&accepts_svg),
    });
    match failure.take() {
        Some(error) => Err(error),
        None => Ok(result),
    }
}
