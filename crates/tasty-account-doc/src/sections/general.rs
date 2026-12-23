use toml_edit::Table;

use super::Body;
use crate::error::{DropReason, ValueKind};
use crate::fields::{Fields, Notes, Result, flat_table, string_enum};
use crate::platform::Platform;

string_enum! {
    /// What closing the last window does.
    pub enum CloseBehavior {
        /// Asks.
        Ask = "ask",
        /// Minimizes to the background.
        Minimize = "minimize",
        /// Quits.
        Quit = "quit",
    }
}

string_enum! {
    /// The modifier a click on a link needs.
    pub enum LinkClickModifier {
        /// Control.
        Ctrl = "ctrl",
        /// Alt.
        Alt = "alt",
        /// Command. macOS only.
        Super = "super",
        /// None.
        None = "none",
    }
}

string_enum! {
    /// How macOS shows the alt modifier.
    pub enum AltDisplayStyle {
        /// `Alt`.
        Alt = "alt",
        /// `Cmd`.
        Cmd = "cmd",
        /// The symbol.
        Symbol = "symbol",
    }
}

string_enum! {
    /// How macOS shows the Option modifier.
    pub enum OptionDisplayStyle {
        /// `Option`.
        Option = "option",
        /// The symbol.
        Symbol = "symbol",
    }
}

string_enum! {
    /// How the Shift modifier shows.
    pub enum ShiftDisplayStyle {
        /// `Shift`.
        Shift = "shift",
        /// The symbol.
        Symbol = "symbol",
    }
}

flat_table! {
    /// The `general` section.
    pub struct General {
        /// Lines of scrollback kept in memory.
        scrollback_lines: i64 = 10_000, if |v| *v >= 0;
        /// Whether closing a screen with a running process asks first.
        confirm_close_running: bool = true;
        /// Whether a click moves the shell cursor.
        click_to_move_cursor: bool = true;
        /// Whether a new screen inherits the working directory.
        inherit_cwd: bool = true;
        /// What closing the last window does.
        close_behavior: CloseBehavior = CloseBehavior::Ask;
        /// Whether a restart restores the layout.
        restore_layout: bool = true;
        /// Whether it also restores the scrollback.
        restore_surface_content: bool = true;
        /// The distance of one wheel step (logical px, above 0).
        wheel_line_scroll: f32 = 50.0, if |v| *v > 0.0;
        /// How many pasted screenshots are remembered (0 to 100).
        screenshot_history: u32 = 10, if |v| *v <= 100;
        /// The modifier a click on a link needs.
        link_click_modifier: LinkClickModifier = LinkClickModifier::Ctrl;
        /// Whether reverse screen (DECSCNM) shows.
        reverse_screen_enabled: bool = true;
        /// Whether a bell notifies.
        bell_notification: bool = false;
        /// Whether the bell of the terminal in view sounds.
        bell_sound: bool = true;
        /// Whether apps that take the mouse show how to bypass them.
        mouse_capture_hint: bool = true;
        /// Processes that do not get mouse buttons.
        mouse_capture_blacklist: Vec<String> = Vec::new();
        /// Processes for which only the hint is hidden.
        mouse_capture_banner_blacklist: Vec<String> = Vec::new();
        /// Whether workspace categories are used.
        workspace_categories_enabled: bool = false;
        /// Whether moving between workspaces crosses categories.
        workspace_switch_crosses_category: bool = false;
        /// Whether the explorer compares details when files change outside.
        explorer_refresh_file_details: bool = false;
        /// The time format of file properties. A value the app does not know is kept.
        explorer_props_time_format: String = "minutes".to_owned();
        /// How macOS shows the alt modifier.
        alt_display_style: AltDisplayStyle = AltDisplayStyle::Alt;
        /// How macOS shows the Option modifier.
        option_display_style: OptionDisplayStyle = OptionDisplayStyle::Option;
        /// How the Shift modifier shows.
        shift_display_style: ShiftDisplayStyle = ShiftDisplayStyle::Shift;
        @optional {
            /// Whether Option with a character sends Meta. `None` except on macOS.
            option_as_meta: bool;
        }
    }
}

impl Body for General {
    fn read(mut fields: Fields<'_>, notes: &mut Notes<'_>) -> Result<Self> {
        let mut section = Self::read_flat(&mut fields, notes)?;
        let mac = notes.target.platform == Platform::Macos;
        if mac && section.option_as_meta.is_none() {
            notes.defaulted.push(fields.path_of("option_as_meta"));
            section.option_as_meta = Some(false);
        }
        if !mac {
            let mut drop_mac_value = |key| {
                let reason = DropReason::NotOnThisPlatform;
                notes.drop_value(fields.path_of(key), ValueKind::MacSetting, reason);
            };
            if section.option_as_meta.take().is_some() {
                drop_mac_value("option_as_meta");
            }
            if section.link_click_modifier == LinkClickModifier::Super {
                section.link_click_modifier = Self::default().link_click_modifier;
                drop_mac_value("link_click_modifier");
                notes.defaulted.push(fields.path_of("link_click_modifier"));
            }
        }
        fields.finish(notes);
        Ok(section)
    }

    fn write(&self) -> Table {
        self.write_flat()
    }

    fn repair(&mut self) -> Vec<String> {
        let mut changed = Vec::new();
        repair_positive(
            &mut self.wheel_line_scroll,
            Self::default().wheel_line_scroll,
            "wheel_line_scroll",
            &mut changed,
        );
        if self.screenshot_history > 100 {
            self.screenshot_history = 100;
            changed.push("screenshot_history".to_owned());
        }
        changed
    }
}

/// Replaces a number that is not finite and above 0 with the default.
pub(super) fn repair_positive(
    value: &mut f32,
    default: f32,
    path: &str,
    changed: &mut Vec<String>,
) {
    if !(value.is_finite() && *value > 0.0) {
        *value = default;
        changed.push(path.to_owned());
    }
}
