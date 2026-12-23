//! The registry of shortcut actions (docs/spec/actions.md).

use std::collections::{BTreeMap, HashMap};

use tasty_account_doc::{Platform, actions as core};

use crate::document_error::SectionFailure;
use crate::sections::{KeyToken, tokens_from_core, tokens_to_core};

/// How Android uses an action.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum AndroidUse {
    /// It takes shortcuts, and the easy controls can run it.
    Keys,
    /// Only the easy controls can run it.
    EasyControlsOnly,
    /// Android does not have it.
    No,
}

crate::same_variants!(core::AndroidUse => AndroidUse { Keys, EasyControlsOnly, No });

/// One action of the registry.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ActionInfo {
    /// The name used in documents.
    pub name: String,
    /// What it does, as the specification words it (Korean).
    pub meaning: String,
    /// Whether desktop has it.
    pub desktop: bool,
    /// How Android uses it.
    pub android: AndroidUse,
    /// The default key tokens on Android.
    pub android_keys: Vec<KeyToken>,
}

impl From<&core::Action> for ActionInfo {
    fn from(action: &core::Action) -> Self {
        let keys = action.default_keys(Platform::Android).iter();
        Self {
            name: action.name.to_owned(),
            meaning: action.meaning.to_owned(),
            desktop: action.desktop,
            android: action.android.into(),
            android_keys: keys
                .flat_map(|key| key.parse())
                .map(|token| KeyToken::from(&token))
                .collect(),
        }
    }
}

/// Two actions that may have the same keys, for [`fill_actions`].
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ActionPair {
    /// The action that is filled in with its default.
    pub filled: String,
    /// The action that is in the section.
    pub in_section: String,
}

/// Every action of the registry, in the order of the specification. Includes the actions only
/// desktop has.
#[uniffi::export]
pub fn actions() -> Vec<ActionInfo> {
    core::ACTIONS.iter().map(ActionInfo::from).collect()
}

/// The action of this name.
#[uniffi::export]
pub fn find_action(name: String) -> Option<ActionInfo> {
    core::find(&name).map(ActionInfo::from)
}

/// The default shortcuts of every action that takes shortcuts on Android.
#[uniffi::export]
pub fn default_actions() -> HashMap<String, Vec<KeyToken>> {
    from_core(&core::default_actions(Platform::Android))
}

/// Fills the actions missing from `section` with `defaults`: [`default_actions`] or the app's own.
///
/// A default token that the section already uses for another action is left out, unless the two
/// actions are in `may_share`. Entries of the section are never changed. Call it after an import,
/// and before writing a section that lacks actions.
#[uniffi::export]
pub fn fill_actions(
    section: HashMap<String, Vec<KeyToken>>,
    defaults: HashMap<String, Vec<KeyToken>>,
    may_share: Vec<ActionPair>,
) -> Result<HashMap<String, Vec<KeyToken>>, SectionFailure> {
    let may_share = |filled: &str, in_section: &str| {
        may_share
            .iter()
            .any(|pair| pair.filled == filled && pair.in_section == in_section)
    };
    let filled = core::fill_actions(&to_core(&section)?, &to_core(&defaults)?, may_share);
    Ok(from_core(&filled))
}

pub(crate) fn to_core(
    actions: &HashMap<String, Vec<KeyToken>>,
) -> Result<BTreeMap<String, Vec<tasty_account_doc::KeyToken>>, tasty_account_doc::SectionError> {
    // Sorted, so that the same section always reports the same error.
    let mut sorted: Vec<_> = actions.iter().collect();
    sorted.sort_by_key(|(name, _)| *name);
    sorted
        .into_iter()
        .map(|(name, tokens)| {
            let path = format!("keybindings.actions.{name}");
            Ok((name.clone(), tokens_to_core(tokens, &path)?))
        })
        .collect()
}

pub(crate) fn from_core(
    actions: &BTreeMap<String, Vec<tasty_account_doc::KeyToken>>,
) -> HashMap<String, Vec<KeyToken>> {
    actions
        .iter()
        .map(|(name, tokens)| (name.clone(), tokens_from_core(tokens)))
        .collect()
}
