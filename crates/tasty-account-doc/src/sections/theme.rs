use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

use toml_edit::{Item, Table, Value};

use super::Body;
use crate::error::{Problem, SectionError};
use crate::fields::{Field, Fields, Notes, Result, put, put_optional};

/// A color with opacity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Color {
    /// Red.
    pub r: u8,
    /// Green.
    pub g: u8,
    /// Blue.
    pub b: u8,
    /// Opacity. 255 is opaque.
    pub a: u8,
}

/// The text is not `#rgb`, `#rrggbb` or `#rrggbbaa`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidColor;

impl fmt::Display for InvalidColor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("not a color such as #1e1e2e")
    }
}

impl std::error::Error for InvalidColor {}

impl FromStr for Color {
    type Err = InvalidColor;

    fn from_str(text: &str) -> std::result::Result<Self, InvalidColor> {
        let hex = text.strip_prefix('#').ok_or(InvalidColor)?;
        let digits: Option<Vec<u8>> = hex
            .chars()
            .map(|c| c.to_digit(16).and_then(|d| u8::try_from(d).ok()))
            .collect();
        match *digits.ok_or(InvalidColor)?.as_slice() {
            [r, g, b] => Ok(Self {
                r: r * 17,
                g: g * 17,
                b: b * 17,
                a: 255,
            }),
            [r1, r0, g1, g0, b1, b0] => Ok(Self {
                r: r1 * 16 + r0,
                g: g1 * 16 + g0,
                b: b1 * 16 + b0,
                a: 255,
            }),
            [r1, r0, g1, g0, b1, b0, a1, a0] => Ok(Self {
                r: r1 * 16 + r0,
                g: g1 * 16 + g0,
                b: b1 * 16 + b0,
                a: a1 * 16 + a0,
            }),
            _ => Err(InvalidColor),
        }
    }
}

/// Writes lower case `#rrggbb`, or `#rrggbbaa` when the color is not opaque.
impl fmt::Display for Color {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:02x}{:02x}{:02x}", self.r, self.g, self.b)?;
        if self.a != 255 {
            write!(f, "{:02x}", self.a)?;
        }
        Ok(())
    }
}

impl Field for Color {
    fn read(item: &Item, path: &str) -> Result<Self> {
        String::read(item, path)?
            .parse()
            .map_err(|_| SectionError::new(path, Problem::NotAllowed))
    }
    fn write(&self) -> Value {
        self.to_string().into()
    }
}

macro_rules! theme_colors {
    ($($name:ident)*) => {
        /// The named colors of a theme.
        #[derive(Debug, Clone, PartialEq, Eq)]
        #[allow(missing_docs)]
        pub struct ThemeColors {
            $(pub $name: Color,)*
            /// The text of the current search match. `None` keeps the text color.
            pub search_match_active_fg: Option<Color>,
        }

        impl ThemeColors {
            /// The names of the required colors.
            pub const REQUIRED: &'static [&'static str] = &[$(stringify!($name)),*];

            /// A theme whose required colors are all the same. A start for filling in the rest.
            pub fn filled(color: Color) -> Self {
                Self { $($name: color,)* search_match_active_fg: None }
            }

            fn read(mut fields: Fields<'_>, notes: &mut Notes<'_>) -> Result<Self> {
                let colors = Self {
                    $($name: fields.required(stringify!($name))?,)*
                    search_match_active_fg: fields.optional("search_match_active_fg")?,
                };
                fields.finish(notes);
                Ok(colors)
            }

            fn write(&self) -> Table {
                let mut table = Table::new();
                $(put(&mut table, stringify!($name), self.$name.write());)*
                put_optional(
                    &mut table,
                    "search_match_active_fg",
                    self.search_match_active_fg.as_ref(),
                );
                table
            }
        }
    };
}

theme_colors! {
    crust mantle base surface0 surface1 surface2 overlay0 overlay1 overlay2
    text subtext1 subtext0 placeholder
    blue green red yellow peach mauve teal sky lavender flamingo pink maroon rosewater
    selection_bg vi_cursor_bg search_match_bg search_match_active_bg
    ansi_black ansi_red ansi_green ansi_yellow ansi_blue ansi_magenta ansi_cyan ansi_white
    ansi_bright_black ansi_bright_red ansi_bright_green ansi_bright_yellow
    ansi_bright_blue ansi_bright_magenta ansi_bright_cyan ansi_bright_white
}

/// The colors of one kind of surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SurfaceColors {
    /// Background with focus.
    pub focused_bg: Color,
    /// Text with focus.
    pub focused_fg: Color,
    /// Background without focus.
    pub unfocused_bg: Color,
    /// Text without focus.
    pub unfocused_fg: Color,
}

/// The `theme` section: every color on screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Theme {
    /// The shown name. Not empty.
    pub label: String,
    /// Whether it is a light theme.
    pub is_light: bool,
    /// The named colors.
    pub colors: ThemeColors,
    /// The colors of each kind of surface, by kind id.
    pub surfaces: BTreeMap<String, SurfaceColors>,
}

impl Theme {
    /// Whether both themes look the same. The label does not count.
    pub fn same_content(&self, other: &Self) -> bool {
        self.is_light == other.is_light
            && self.colors == other.colors
            && self.surfaces == other.surfaces
    }
}

impl Body for Theme {
    fn read(mut fields: Fields<'_>, notes: &mut Notes<'_>) -> Result<Self> {
        let label: String = fields.required("label")?;
        if label.is_empty() {
            return Err(fields.error("label", Problem::NotAllowed));
        }
        let is_light = fields.required("is_light")?;
        let colors = fields
            .table("colors")?
            .ok_or_else(|| fields.error("colors", Problem::Missing))?;
        let colors = ThemeColors::read(colors, notes)?;
        let mut surfaces = BTreeMap::new();
        if let Some(kinds) = fields.table("surfaces")? {
            for (kind, item) in kinds.entries() {
                let mut surface = Fields::from_item(item, kinds.path_of(kind))?;
                let read = SurfaceColors {
                    focused_bg: surface.required("focused_bg")?,
                    focused_fg: surface.required("focused_fg")?,
                    unfocused_bg: surface.required("unfocused_bg")?,
                    unfocused_fg: surface.required("unfocused_fg")?,
                };
                surface.finish(notes);
                surfaces.insert(kind.to_owned(), read);
            }
        }
        fields.finish(notes);
        Ok(Self {
            label,
            is_light,
            colors,
            surfaces,
        })
    }

    fn write(&self) -> Table {
        let mut table = Table::new();
        put(&mut table, "label", self.label.write());
        put(&mut table, "is_light", self.is_light.write());
        table.insert("colors", Item::Table(self.colors.write()));
        let mut kinds = Table::new();
        kinds.set_implicit(true);
        for (kind, colors) in &self.surfaces {
            let mut surface = Table::new();
            for (key, color) in [
                ("focused_bg", colors.focused_bg),
                ("focused_fg", colors.focused_fg),
                ("unfocused_bg", colors.unfocused_bg),
                ("unfocused_fg", colors.unfocused_fg),
            ] {
                put(&mut surface, key, color.write());
            }
            kinds.insert(kind, Item::Table(surface));
        }
        table.insert("surfaces", Item::Table(kinds));
        table
    }
}
