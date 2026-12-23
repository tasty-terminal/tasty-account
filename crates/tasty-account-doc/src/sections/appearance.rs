use std::collections::BTreeMap;

use toml_edit::{Item, Table};

use super::Body;
use super::general::repair_positive;
use crate::error::Problem;
use crate::fields::{Field, Fields, Notes, Result, flat_table, put, string_enum, unit_number};

string_enum! {
    /// The scale of the interface.
    pub enum UiScale {
        /// Small.
        Small = "small",
        /// Medium.
        Medium = "medium",
        /// Large.
        Large = "large",
    }
}

string_enum! {
    /// How the active tab is marked.
    pub enum TabIndicator {
        /// A line under it.
        Underline = "underline",
        /// A filled background.
        Fill = "fill",
        /// A dot.
        Dot = "dot",
    }
}

string_enum! {
    /// Whether a font follows the interface scale.
    pub enum FontScaleMode {
        /// It follows the scale.
        Auto = "auto",
        /// It keeps its size.
        Fixed = "fixed",
    }
}

flat_table! {
    /// The default font.
    pub struct Font {
        /// The font name. Empty means the font of the app.
        font_family: String = String::new();
        /// The size (above 0).
        font_size: f32 = 14.0, if |v| *v > 0.0;
        /// The line height as a multiple of the size (above 0).
        line_height: f32 = 1.0, if |v| *v > 0.0;
        /// Whether the font follows the interface scale.
        font_scale_mode: FontScaleMode = FontScaleMode::Auto;
    }
}

flat_table! {
    /// A font for the terminal or for one kind of surface. A missing value follows the default font.
    pub struct FontOverride {
        @optional {
            /// The font name.
            font_family: String;
            /// The size (above 0).
            font_size: f32, if |v| *v > 0.0;
            /// The line height as a multiple of the size (above 0).
            line_height: f32, if |v| *v > 0.0;
            /// Whether the font follows the interface scale.
            font_scale_mode: FontScaleMode;
        }
    }
}

/// The `appearance` section.
#[derive(Debug, Clone, PartialEq)]
pub struct Appearance {
    /// Background opacity (0 to 1).
    pub background_opacity: f32,
    /// Whether font ligatures are used.
    pub ligatures: bool,
    /// The scale of the interface.
    pub ui_scale: UiScale,
    /// How the active tab is marked.
    pub active_tab_indicator: TabIndicator,
    /// The width of a tab (above 0).
    pub tab_width: f32,
    /// The font size of a tab (above 0).
    pub tab_font_size: f32,
    /// The default font.
    pub default_font: Font,
    /// The terminal font.
    pub terminal_font: FontOverride,
    /// The font of each kind of surface, by kind id such as `markdown`.
    pub plugin_font_overrides: BTreeMap<String, FontOverride>,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            background_opacity: 1.0,
            ligatures: true,
            ui_scale: UiScale::Medium,
            active_tab_indicator: TabIndicator::Underline,
            tab_width: 150.0,
            tab_font_size: 11.0,
            default_font: Font::default(),
            terminal_font: FontOverride::default(),
            plugin_font_overrides: BTreeMap::new(),
        }
    }
}

fn read_override(mut fields: Fields<'_>, notes: &mut Notes<'_>) -> Result<FontOverride> {
    let font = FontOverride::read_flat(&mut fields, notes)?;
    fields.finish(notes);
    Ok(font)
}

impl Body for Appearance {
    fn read(mut fields: Fields<'_>, notes: &mut Notes<'_>) -> Result<Self> {
        let default = Self::default();
        let path = fields.path_of("background_opacity");
        let background_opacity = match fields.get("background_opacity") {
            Some(item) => unit_number(item, &path)?,
            None => {
                notes.defaulted.push(path);
                default.background_opacity
            }
        };
        let ligatures = fields.or_default("ligatures", default.ligatures, notes)?;
        let ui_scale = fields.or_default("ui_scale", default.ui_scale, notes)?;
        let active_tab_indicator =
            fields.or_default("active_tab_indicator", default.active_tab_indicator, notes)?;
        let mut positive = |key, default| {
            let value: f32 = fields.or_default(key, default, notes)?;
            if value > 0.0 {
                Ok(value)
            } else {
                Err(fields.error(key, Problem::OutOfRange))
            }
        };
        let tab_width = positive("tab_width", default.tab_width)?;
        let tab_font_size = positive("tab_font_size", default.tab_font_size)?;
        let default_font = match fields.table("default_font")? {
            Some(mut font) => {
                let read = Font::read_flat(&mut font, notes)?;
                font.finish(notes);
                read
            }
            None => {
                notes.defaulted.push(fields.path_of("default_font"));
                default.default_font
            }
        };
        let terminal_font = match fields.table("terminal_font")? {
            Some(font) => read_override(font, notes)?,
            None => {
                notes.defaulted.push(fields.path_of("terminal_font"));
                default.terminal_font
            }
        };
        let mut plugin_font_overrides = BTreeMap::new();
        if let Some(kinds) = fields.table("plugin_font_overrides")? {
            for (kind, item) in kinds.entries() {
                let font = Fields::from_item(item, kinds.path_of(kind))?;
                plugin_font_overrides.insert(kind.to_owned(), read_override(font, notes)?);
            }
        }
        fields.finish(notes);
        Ok(Self {
            background_opacity,
            ligatures,
            ui_scale,
            active_tab_indicator,
            tab_width,
            tab_font_size,
            default_font,
            terminal_font,
            plugin_font_overrides,
        })
    }

    fn write(&self) -> Table {
        let mut table = Table::new();
        put(
            &mut table,
            "background_opacity",
            self.background_opacity.write(),
        );
        put(&mut table, "ligatures", self.ligatures.write());
        put(&mut table, "ui_scale", self.ui_scale.write());
        put(
            &mut table,
            "active_tab_indicator",
            self.active_tab_indicator.write(),
        );
        put(&mut table, "tab_width", self.tab_width.write());
        put(&mut table, "tab_font_size", self.tab_font_size.write());
        table.insert("default_font", Item::Table(self.default_font.write_flat()));
        table.insert(
            "terminal_font",
            Item::Table(self.terminal_font.write_flat()),
        );
        let mut kinds = Table::new();
        kinds.set_implicit(!self.plugin_font_overrides.is_empty());
        for (kind, font) in &self.plugin_font_overrides {
            kinds.insert(kind, Item::Table(font.write_flat()));
        }
        table.insert("plugin_font_overrides", Item::Table(kinds));
        table
    }

    fn repair(&mut self) -> Vec<String> {
        let default = Self::default();
        let mut changed = Vec::new();
        let opacity = self.background_opacity;
        self.background_opacity = if opacity.is_finite() {
            opacity.clamp(0.0, 1.0)
        } else {
            default.background_opacity
        };
        if self.background_opacity != opacity {
            changed.push("background_opacity".to_owned());
        }
        for (value, default, path) in [
            (&mut self.tab_width, default.tab_width, "tab_width"),
            (
                &mut self.tab_font_size,
                default.tab_font_size,
                "tab_font_size",
            ),
            (
                &mut self.default_font.font_size,
                default.default_font.font_size,
                "default_font.font_size",
            ),
            (
                &mut self.default_font.line_height,
                default.default_font.line_height,
                "default_font.line_height",
            ),
        ] {
            repair_positive(value, default, path, &mut changed);
        }
        let overrides = self
            .plugin_font_overrides
            .iter_mut()
            .map(|(kind, font)| (crate::fields::join("plugin_font_overrides", kind), font));
        let fonts = std::iter::once(("terminal_font".to_owned(), &mut self.terminal_font));
        for (path, font) in fonts.chain(overrides) {
            for (value, key) in [
                (&mut font.font_size, "font_size"),
                (&mut font.line_height, "line_height"),
            ] {
                if value.is_some_and(|v| !(v.is_finite() && v > 0.0)) {
                    *value = None;
                    changed.push(format!("{path}.{key}"));
                }
            }
        }
        changed
    }
}
