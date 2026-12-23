use crate::token::KeyToken;

/// The platforms a section can come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Platform {
    /// Desktop Tasty on Linux.
    Linux,
    /// Desktop Tasty on macOS.
    Macos,
    /// Desktop Tasty on Windows.
    Windows,
    /// Tasty Android.
    Android,
}

impl Platform {
    /// Every platform.
    pub const ALL: [Self; 4] = [Self::Linux, Self::Macos, Self::Windows, Self::Android];

    /// The name used in a document.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Linux => "linux",
            Self::Macos => "macos",
            Self::Windows => "windows",
            Self::Android => "android",
        }
    }

    /// The platform with this document name.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.as_str() == name)
    }

    /// Whether this is one of the desktop platforms.
    pub const fn is_desktop(self) -> bool {
        !matches!(self, Self::Android)
    }
}

impl std::fmt::Display for Platform {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The app that reads a section: its platform, and what only the app itself can judge.
///
/// A check that is `None` accepts everything.
#[derive(Clone, Copy)]
pub struct Target<'a> {
    /// The platform of the app.
    pub platform: Platform,
    /// Whether the app has an icon of this name. An unknown icon is dropped.
    pub knows_icon: Option<&'a dyn Fn(&str) -> bool>,
    /// Whether the app knows the key of this token. An unknown token is dropped. Called only for
    /// tokens that follow the specification.
    pub knows_key: Option<&'a dyn Fn(&KeyToken) -> bool>,
    /// Whether the app accepts this SVG source. A refused SVG makes its section unreadable.
    pub accepts_svg: Option<&'a dyn Fn(&str) -> bool>,
}

impl Target<'_> {
    /// A target that applies the rules of the specification only.
    pub const fn new(platform: Platform) -> Self {
        Self {
            platform,
            knows_icon: None,
            knows_key: None,
            accepts_svg: None,
        }
    }
}
