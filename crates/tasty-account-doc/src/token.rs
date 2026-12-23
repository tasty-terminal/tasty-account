use std::fmt;
use std::str::FromStr;

/// A set of modifier keys. `alt` and `extra` are positions, not labels: on macOS they are Command
/// and Option in the order `keybindings.mac.alt_key` picks, elsewhere Alt and Super.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Modifiers {
    /// Control.
    pub ctrl: bool,
    /// The `alt` position.
    pub alt: bool,
    /// The `extra` position.
    pub extra: bool,
    /// Shift.
    pub shift: bool,
}

impl Modifiers {
    /// Whether no modifier is in the set.
    pub fn is_empty(self) -> bool {
        self == Self::default()
    }

    /// Adds the modifier of this name. False when the name is unknown or already in the set.
    fn add(&mut self, name: &str) -> bool {
        let slot = match name {
            "ctrl" => &mut self.ctrl,
            "alt" => &mut self.alt,
            "extra" => &mut self.extra,
            "shift" => &mut self.shift,
            _ => return false,
        };
        !std::mem::replace(slot, true)
    }

    fn names(self) -> impl Iterator<Item = &'static str> {
        [
            (self.ctrl, "ctrl"),
            (self.alt, "alt"),
            (self.extra, "extra"),
            (self.shift, "shift"),
        ]
        .into_iter()
        .filter_map(|(held, name)| held.then_some(name))
    }
}

/// Writes the names in the order ctrl, alt, extra, shift, joined by `+`.
impl fmt::Display for Modifiers {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, name) in self.names().enumerate() {
            if i > 0 {
                f.write_str("+")?;
            }
            f.write_str(name)?;
        }
        Ok(())
    }
}

/// Reads one or more modifier names in any order and case.
impl FromStr for Modifiers {
    type Err = InvalidToken;

    fn from_str(text: &str) -> Result<Self, InvalidToken> {
        let mut modifiers = Self::default();
        for name in text.to_ascii_lowercase().split('+') {
            if !modifiers.add(name) {
                return Err(InvalidToken);
            }
        }
        Ok(modifiers)
    }
}

/// The text is not a key token of docs/spec/actions.md, or names a key or modifier it does not list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidToken;

impl fmt::Display for InvalidToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("not a key token")
    }
}

impl std::error::Error for InvalidToken {}

/// A key combination such as `alt+shift+w`, or a modifier pressed twice such as `shift+shift`.
///
/// Reading takes modifiers in any order and any case; the value holds the written form. `-` and
/// `minus` name the same key. The value keeps the name it was given, so compare keys with
/// [`KeyToken::same_keys`].
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct KeyToken {
    modifiers: Modifiers,
    /// None for a modifier pressed twice.
    key: Option<String>,
}

const NAMED_KEYS: [&str; 16] = [
    "escape",
    "tab",
    "space",
    "enter",
    "backspace",
    "delete",
    "insert",
    "home",
    "end",
    "pageup",
    "pagedown",
    "up",
    "down",
    "left",
    "right",
    "minus",
];

fn is_key(name: &str) -> bool {
    let mut chars = name.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        return !c.is_whitespace() && !c.is_control();
    }
    let function = name.strip_prefix('f').is_some_and(|n| {
        !n.starts_with('0')
            && n.bytes().all(|b| b.is_ascii_digit())
            && n.parse().is_ok_and(|n: u8| (1..=24).contains(&n))
    });
    function || NAMED_KEYS.contains(&name)
}

impl KeyToken {
    /// The modifiers held with the key. For a double tap, the modifier pressed twice.
    pub fn modifiers(&self) -> Modifiers {
        self.modifiers
    }

    /// The key name, or `None` for a double tap.
    pub fn key(&self) -> Option<&str> {
        self.key.as_deref()
    }

    /// Whether this is a modifier pressed twice.
    pub fn is_double_tap(&self) -> bool {
        self.key.is_none()
    }

    /// Whether both tokens stand for the same keys. `-` and `minus` are the same key.
    pub fn same_keys(&self, other: &Self) -> bool {
        fn canonical(key: Option<&str>) -> Option<&str> {
            key.map(|k| if k == "-" { "minus" } else { k })
        }
        self.modifiers == other.modifiers && canonical(self.key()) == canonical(other.key())
    }
}

impl FromStr for KeyToken {
    type Err = InvalidToken;

    fn from_str(text: &str) -> Result<Self, InvalidToken> {
        let lower = text.to_ascii_lowercase();
        if matches!(lower.as_str(), "shift+shift" | "ctrl+ctrl" | "alt+alt") {
            let name = lower.split('+').next().unwrap_or_default();
            return Ok(Self {
                modifiers: name.parse()?,
                key: None,
            });
        }
        let mut modifiers = Modifiers::default();
        let mut rest = lower.as_str();
        // The last part is the key, even when it is `+` itself (`ctrl++`).
        while !is_key(rest) {
            let (name, after) = rest.split_once('+').ok_or(InvalidToken)?;
            if !modifiers.add(name) {
                return Err(InvalidToken);
            }
            rest = after;
        }
        Ok(Self {
            modifiers,
            key: Some(rest.to_owned()),
        })
    }
}

/// Writes the form used in a document.
impl fmt::Display for KeyToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let modifiers = self.modifiers;
        match &self.key {
            None => write!(f, "{modifiers}+{modifiers}"),
            Some(key) if modifiers.is_empty() => f.write_str(key),
            Some(key) => write!(f, "{modifiers}+{key}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_and_normalizes_tokens() {
        for (text, written) in [
            ("alt+shift+w", "alt+shift+w"),
            ("Shift+ALT+W", "alt+shift+w"),
            ("shift+extra+alt+ctrl+f24", "ctrl+alt+extra+shift+f24"),
            ("ctrl++", "ctrl++"),
            ("+", "+"),
            ("ctrl+-", "ctrl+-"),
            ("ctrl+minus", "ctrl+minus"),
            ("escape", "escape"),
            ("f1", "f1"),
            ("가", "가"),
            ("Shift+Shift", "shift+shift"),
            ("ctrl+ctrl", "ctrl+ctrl"),
            ("alt+alt", "alt+alt"),
        ] {
            assert_eq!(text.parse::<KeyToken>().unwrap().to_string(), written);
        }
    }

    #[test]
    fn refuses_what_is_not_a_token() {
        for text in [
            "",
            " ",
            "ctrl",
            "ctrl+",
            "extra+extra",
            "ctrl+ctrl+a",
            "cmd+a",
            "f0",
            "f01",
            "f25",
            "f+1",
            "esc",
            "two keys",
            "ctrl+\u{7}",
            "ctrl+++",
        ] {
            assert_eq!(text.parse::<KeyToken>(), Err(InvalidToken), "{text:?}");
        }
    }

    #[test]
    fn minus_has_two_names() {
        let token = |s: &str| s.parse::<KeyToken>().unwrap();
        assert!(token("ctrl+-").same_keys(&token("ctrl+minus")));
        assert!(!token("ctrl+-").same_keys(&token("alt+minus")));
        assert!(!token("ctrl+ctrl").same_keys(&token("ctrl+c")));
    }

    #[test]
    fn reads_modifier_sets() {
        assert_eq!(
            "Shift+ctrl".parse::<Modifiers>().unwrap().to_string(),
            "ctrl+shift"
        );
        for bad in ["", "ctrl+", "ctrl+ctrl", "super", "individual"] {
            assert!(bad.parse::<Modifiers>().is_err(), "{bad}");
        }
    }
}
