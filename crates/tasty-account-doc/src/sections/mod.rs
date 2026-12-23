//! The sections of a document as typed values (docs/spec/sections.md).

mod appearance;
mod bars;
mod easy_controls;
mod general;
mod icons;
mod key_remote;
mod keybindings;
mod language;
mod layouts;
mod plugin_settings;
mod small;
mod terminal_input;
mod theme;

pub use appearance::{Appearance, Font, FontOverride, FontScaleMode, TabIndicator, UiScale};
pub use bars::{BarWidget, BarWidth, Bars, CornerOwner, Corners, SideBar, StripBar, WidgetLength};
pub use easy_controls::{EasyControls, Entry, GivenWords, MenuEntry, RunEntry, Words};
pub use general::{
    AltDisplayStyle, CloseBehavior, General, LinkClickModifier, OptionDisplayStyle,
    ShiftDisplayStyle,
};
pub use icons::{Icon, MAX_SVG_BYTES, UserSvg};
pub use key_remote::{KeyRemote, RemoteKey};
pub use keybindings::{
    DesktopKeybindings, Keybindings, MacAltKey, NumberSwitch, PluginCommand, SubEvent,
    SubEventAction, SwitchAxis, SwitchModifier,
};
pub use language::Language;
pub use layouts::{
    Layout, LayoutAddition, LayoutBars, LayoutSideBar, LayoutStripBar, LayoutWidget, Layouts,
    PadAxis, PadPlace,
};
pub use plugin_settings::{PluginSettings, PluginValue};
pub use small::{
    Accessibility, AnomalyDetection, ChildGraph, ModifierHint, Notification, Overlay, Performance,
    RemoteAttach, TaskPipeline,
};
pub use terminal_input::{TerminalInput, TerminalInputRule, normalize_app};
pub use theme::{Color, InvalidColor, SurfaceColors, Theme, ThemeColors};

use toml_edit::Table;

use crate::error::{DropReason, Problem, SectionError};
use crate::fields::{Fields, Notes, Result};
use crate::platform::{Platform, Target};

/// Which platforms read a section.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Readers {
    /// Every platform.
    All,
    /// Linux, macOS and Windows.
    Desktop,
    /// Android.
    Android,
}

impl Readers {
    /// Whether the platform is one of them.
    pub const fn includes(self, platform: Platform) -> bool {
        match self {
            Self::All => true,
            Self::Desktop => platform.is_desktop(),
            Self::Android => !platform.is_desktop(),
        }
    }
}

/// The content of one section.
pub(crate) trait Body: Sized {
    /// Reads and normalizes the values. Values the target does not have are noted and left out.
    fn read(fields: Fields<'_>, notes: &mut Notes<'_>) -> Result<Self>;

    /// Writes every value. The caller checks the result by reading it.
    fn write(&self) -> Table;

    /// Refuses what cannot be written at all, or what the written table would not show.
    fn check_before_write(&self, _platform: Platform) -> Result<()> {
        Ok(())
    }

    /// Applies the export rules for values out of range and returns the paths it changed, without
    /// the section name.
    fn repair(&mut self) -> Vec<String> {
        Vec::new()
    }
}

macro_rules! sections {
    ($($(#[$meta:meta])* $name:ident = $text:literal, $readers:ident;)*) => {
        /// The sections this crate knows.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        #[non_exhaustive]
        pub enum SectionKind {
            $($(#[$meta])* $name,)*
        }

        impl SectionKind {
            /// Every section, in the order of the specification.
            pub const ALL: &'static [Self] = &[$(Self::$name),*];

            /// The name in a document.
            pub const fn name(self) -> &'static str {
                match self {
                    $(Self::$name => $text,)*
                }
            }

            /// The platforms that read it.
            pub const fn readers(self) -> Readers {
                match self {
                    $(Self::$name => Readers::$readers,)*
                }
            }

            fn read_body(self, fields: Fields<'_>, notes: &mut Notes<'_>) -> Result<Section> {
                match self {
                    $(Self::$name => $name::read(fields, notes).map(|s| Section::$name(s.into())),)*
                }
            }
        }

        /// One section with its values.
        #[derive(Debug, Clone, PartialEq)]
        #[non_exhaustive]
        pub enum Section {
            $($(#[$meta])* $name(Box<$name>),)*
        }

        impl Section {
            /// Which section it is.
            pub const fn kind(&self) -> SectionKind {
                match self {
                    $(Self::$name(_) => SectionKind::$name,)*
                }
            }

            fn check_before_write(&self, platform: Platform) -> Result<()> {
                match self {
                    $(Self::$name(s) => s.check_before_write(platform),)*
                }
            }

            fn write_body(&self) -> Table {
                match self {
                    $(Self::$name(s) => s.write(),)*
                }
            }

            /// Applies the export rules for app values that are out of range ("내보낼 때 범위 밖 값"
            /// in docs/spec/sections.md) and returns the paths it changed, so that the app can tell
            /// the user. Values those rules do not cover stay as they are and fail when written.
            pub fn repair(&mut self) -> Vec<String> {
                let paths = match self {
                    $(Self::$name(s) => s.repair(),)*
                };
                let name = self.kind().name();
                paths.into_iter().map(|p| format!("{name}.{p}")).collect()
            }
        }

        $(impl From<$name> for Section {
            fn from(section: $name) -> Self {
                Self::$name(Box::new(section))
            }
        })*
    };
}

sections! {
    /// The display language.
    Language = "language", All;
    /// Shortcuts.
    Keybindings = "keybindings", All;
    /// General behavior of the desktop app.
    General = "general", Desktop;
    /// Key encoding rules per terminal application.
    TerminalInput = "terminal_input", Desktop;
    /// Scale, tabs and fonts.
    Appearance = "appearance", Desktop;
    /// Every color on screen.
    Theme = "theme", Desktop;
    /// Notifications.
    Notification = "notification", Desktop;
    /// Accessibility.
    Accessibility = "accessibility", Desktop;
    /// Toasts.
    Overlay = "overlay", Desktop;
    /// Shortcut hints while a modifier is held.
    ModifierHint = "modifier_hint", Desktop;
    /// Remote attach timeouts.
    RemoteAttach = "remote_attach", Desktop;
    /// The bars of the main window.
    Bars = "bars", Desktop;
    /// Task report sizes.
    TaskPipeline = "task_pipeline", Desktop;
    /// Anomaly notifications.
    AnomalyDetection = "anomaly_detection", Desktop;
    /// The child graph.
    ChildGraph = "child_graph", Desktop;
    /// How terminal output is processed.
    Performance = "performance", Desktop;
    /// Settings of plugins.
    PluginSettings = "plugin_settings", Desktop;
    /// The buttons of the easy controls.
    EasyControls = "easy_controls", Android;
    /// The key remote.
    KeyRemote = "key_remote", Android;
    /// The active layouts.
    Layouts = "layouts", Android;
}

impl SectionKind {
    /// The section of this name.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|k| k.name() == name)
    }

    /// The newest schema of the section this crate reads, and the one it writes.
    pub const fn schema(self) -> i64 {
        1
    }

    pub(crate) fn read<'t>(
        self,
        table: &dyn toml_edit::TableLike,
        target: &'t Target<'t>,
    ) -> Result<(Section, Notes<'t>)> {
        let mut notes = Notes::new(target);
        let section = self.read_body(Fields::new(table, self.name()), &mut notes)?;
        Ok((section, notes))
    }
}

impl Section {
    /// Checks the section by the rules a reader applies, and returns its normalized table.
    ///
    /// A value that a reader on `platform` would drop is an error. Only SVGs that nothing uses are
    /// left out silently.
    pub(crate) fn to_table(&self, platform: Platform) -> Result<Table> {
        let kind = self.kind();
        if !kind.readers().includes(platform) {
            return Err(SectionError::new(
                kind.name(),
                Problem::WouldBeDropped(DropReason::NotOnThisPlatform),
            ));
        }
        self.check_before_write(platform)?;
        let target = Target::new(platform);
        let (normalized, notes) = kind.read(&self.write_body(), &target)?;
        let lost = notes
            .dropped
            .into_iter()
            .find(|d| d.reason != DropReason::Unreferenced);
        match lost {
            Some(lost) => Err(SectionError::new(
                lost.path,
                Problem::WouldBeDropped(lost.reason),
            )),
            None => Ok(normalized.write_body()),
        }
    }

    /// Checks that the section can be written by an app on `platform`. Writing a document does the
    /// same check. A [`Keybindings`] section has to have every action that takes shortcuts on the
    /// platform, and on desktop its desktop parts.
    pub fn check(&self, platform: Platform) -> std::result::Result<(), SectionError> {
        self.to_table(platform).map(drop)
    }
}
