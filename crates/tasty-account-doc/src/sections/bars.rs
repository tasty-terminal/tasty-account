use std::collections::{BTreeMap, BTreeSet};

use toml_edit::{InlineTable, Item, Table, Value};

use super::Body;
use crate::error::{Problem, SectionError};
use crate::fields::{Field, Fields, Notes, Result, put, string_enum};

const MAX_TOOLBAR: i64 = i32::MAX as i64;
const MAX_LENGTH: i64 = 8192;

string_enum! {
    /// The width of a sidebar.
    pub enum BarWidth {
        /// Narrow.
        Narrow = "narrow",
        /// Medium.
        Medium = "medium",
        /// Wide.
        Wide = "wide",
    }
}

/// Which of the two bars that meet in a corner takes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CornerOwner {
    /// The top or bottom bar.
    Strip,
    /// The sidebar.
    Side,
}

/// The `bars` section: the bars of the main window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bars {
    /// The number a new toolbar gets (1 to 2147483648, the last meaning that none is left).
    /// Greater than every number in use.
    pub next_toolbar: i64,
    /// The left sidebar.
    pub left: SideBar,
    /// The right sidebar.
    pub right: SideBar,
    /// The top bar.
    pub top: StripBar,
    /// The bottom bar.
    pub bottom: StripBar,
    /// Which bar takes each corner.
    pub corners: Corners,
    /// The item ids of each toolbar, by number. Ids the app does not know are kept.
    pub toolbars: BTreeMap<u32, Vec<String>>,
}

/// A sidebar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SideBar {
    /// Whether it is on.
    pub on: bool,
    /// Its width.
    pub width: BarWidth,
    /// Its widgets from the top.
    pub widgets: Vec<BarWidget>,
}

/// The top or bottom bar.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StripBar {
    /// Whether it is on.
    pub on: bool,
    /// Its widgets from the left. Workspaces cannot be here.
    pub widgets: Vec<BarWidget>,
}

/// The owner of each corner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Corners {
    /// Top left.
    pub top_left: CornerOwner,
    /// Top right.
    pub top_right: CornerOwner,
    /// Bottom left.
    pub bottom_left: CornerOwner,
    /// Bottom right.
    pub bottom_right: CornerOwner,
}

/// A widget of a bar. Each one appears once over all four bars; toolbars once per number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarWidget {
    /// The logo.
    Logo {
        /// Length in logical px (1 to 8192).
        length: u32,
    },
    /// The workspaces. In sidebars only.
    Workspaces {
        /// The length.
        length: WidgetLength,
    },
    /// The notifications.
    Notifications {
        /// Length in logical px (1 to 8192).
        length: u32,
    },
    /// A toolbar.
    Toolbar {
        /// The toolbar number (1 to 2147483647).
        n: u32,
        /// Length in logical px (1 to 8192).
        length: u32,
    },
}

/// The length of the workspaces widget.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WidgetLength {
    /// Logical px (1 to 8192).
    Px(u32),
    /// The rest of the bar.
    Fill,
}

impl Default for Corners {
    fn default() -> Self {
        Self {
            top_left: CornerOwner::Side,
            top_right: CornerOwner::Side,
            bottom_left: CornerOwner::Side,
            bottom_right: CornerOwner::Side,
        }
    }
}

impl Default for Bars {
    fn default() -> Self {
        let items = ["tools", "plugins", "settings"].map(str::to_owned);
        Self {
            next_toolbar: 2,
            left: SideBar {
                on: true,
                width: BarWidth::Medium,
                widgets: vec![
                    BarWidget::Logo { length: 40 },
                    BarWidget::Workspaces {
                        length: WidgetLength::Fill,
                    },
                    BarWidget::Notifications { length: 60 },
                    BarWidget::Toolbar { n: 1, length: 92 },
                ],
            },
            right: SideBar {
                on: false,
                width: BarWidth::Medium,
                widgets: Vec::new(),
            },
            top: StripBar::default(),
            bottom: StripBar::default(),
            corners: Corners::default(),
            toolbars: BTreeMap::from([(1, items.to_vec())]),
        }
    }
}

impl BarWidget {
    fn read(mut fields: Fields<'_>, side: bool, notes: &mut Notes<'_>) -> Result<Self> {
        let kind: String = fields.required("kind")?;
        let fill = kind == "workspaces" && fields.get("length").and_then(Item::as_str).is_some();
        let widget = if fill {
            if fields.required::<String>("length")? != "fill" {
                return Err(fields.error("length", Problem::NotAllowed));
            }
            Self::Workspaces {
                length: WidgetLength::Fill,
            }
        } else {
            if !matches!(
                kind.as_str(),
                "logo" | "workspaces" | "notifications" | "toolbar"
            ) {
                return Err(fields.error("kind", Problem::NotAllowed));
            }
            let length = to_u32(fields.number("length", 1..=MAX_LENGTH, None, notes)?);
            match kind.as_str() {
                "logo" => Self::Logo { length },
                "workspaces" => Self::Workspaces {
                    length: WidgetLength::Px(length),
                },
                "notifications" => Self::Notifications { length },
                _ => Self::Toolbar {
                    n: to_u32(fields.number("n", 1..=MAX_TOOLBAR, None, notes)?),
                    length,
                },
            }
        };
        if matches!(widget, Self::Workspaces { .. }) && !side {
            return Err(fields.error("kind", Problem::NotAllowed));
        }
        fields.finish(notes);
        Ok(widget)
    }

    fn write(&self) -> Value {
        let (kind, length) = match *self {
            Self::Logo { length } => ("logo", length.write()),
            Self::Workspaces {
                length: WidgetLength::Px(length),
            } => ("workspaces", length.write()),
            Self::Workspaces {
                length: WidgetLength::Fill,
            } => ("workspaces", "fill".into()),
            Self::Notifications { length } => ("notifications", length.write()),
            Self::Toolbar { length, .. } => ("toolbar", length.write()),
        };
        let mut table = InlineTable::new();
        table.insert("kind", kind.into());
        if let Self::Toolbar { n, .. } = self {
            table.insert("n", n.write());
        }
        table.insert("length", length);
        table.into()
    }

    /// Two widgets with the same identity cannot be placed together.
    fn identity(&self) -> (&'static str, u32) {
        match *self {
            Self::Logo { .. } => ("logo", 0),
            Self::Workspaces { .. } => ("workspaces", 0),
            Self::Notifications { .. } => ("notifications", 0),
            Self::Toolbar { n, .. } => ("toolbar", n),
        }
    }
}

/// For numbers whose range was checked.
fn to_u32(n: i64) -> u32 {
    u32::try_from(n).unwrap_or_default()
}

fn read_widgets(
    bar: &mut Fields<'_>,
    side: bool,
    default: Vec<BarWidget>,
    notes: &mut Notes<'_>,
) -> Result<Vec<BarWidget>> {
    match bar.tables("widgets")? {
        Some(list) => list
            .into_iter()
            .map(|fields| BarWidget::read(fields, side, notes))
            .collect(),
        None => {
            notes.defaulted.push(bar.path_of("widgets"));
            Ok(default)
        }
    }
}

fn read_side(
    fields: &mut Fields<'_>,
    key: &'static str,
    default: SideBar,
    notes: &mut Notes<'_>,
) -> Result<SideBar> {
    let Some(mut bar) = fields.table(key)? else {
        notes.defaulted.push(fields.path_of(key));
        return Ok(default);
    };
    let read = SideBar {
        on: bar.or_default("on", default.on, notes)?,
        width: bar.or_default("width", default.width, notes)?,
        widgets: read_widgets(&mut bar, true, default.widgets, notes)?,
    };
    bar.finish(notes);
    Ok(read)
}

fn read_strip(
    fields: &mut Fields<'_>,
    key: &'static str,
    notes: &mut Notes<'_>,
) -> Result<StripBar> {
    let Some(mut bar) = fields.table(key)? else {
        notes.defaulted.push(fields.path_of(key));
        return Ok(StripBar::default());
    };
    let read = StripBar {
        on: bar.or_default("on", false, notes)?,
        widgets: read_widgets(&mut bar, false, Vec::new(), notes)?,
    };
    bar.finish(notes);
    Ok(read)
}

fn read_corners(fields: &mut Fields<'_>, notes: &mut Notes<'_>) -> Result<Corners> {
    let Some(mut table) = fields.table("corners")? else {
        notes.defaulted.push(fields.path_of("corners"));
        return Ok(Corners::default());
    };
    let mut corner = |key, strip, side: &str| {
        let owner: String = table.or_default(key, side.to_owned(), notes)?;
        if owner == strip {
            Ok(CornerOwner::Strip)
        } else if owner == side {
            Ok(CornerOwner::Side)
        } else {
            Err(table.error(key, Problem::NotAllowed))
        }
    };
    let read = Corners {
        top_left: corner("top_left", "top", "left")?,
        top_right: corner("top_right", "top", "right")?,
        bottom_left: corner("bottom_left", "bottom", "left")?,
        bottom_right: corner("bottom_right", "bottom", "right")?,
    };
    table.finish(notes);
    Ok(read)
}

fn read_toolbars(table: &Fields<'_>) -> Result<BTreeMap<u32, Vec<String>>> {
    let mut toolbars = BTreeMap::new();
    for (key, item) in table.entries() {
        let path = table.path_of(key);
        let decimal = !key.starts_with('0') && key.bytes().all(|b| b.is_ascii_digit());
        let n = key
            .parse()
            .ok()
            .filter(|n| decimal && (1..=MAX_TOOLBAR).contains(n))
            .ok_or_else(|| SectionError::new(path.as_str(), Problem::OutOfRange))?;
        let items = Vec::<String>::read(item, &path)?;
        let mut seen = BTreeSet::new();
        if !items.iter().all(|id| seen.insert(id)) {
            return Err(SectionError::new(path, Problem::Duplicate));
        }
        toolbars.insert(to_u32(n), items);
    }
    Ok(toolbars)
}

impl Body for Bars {
    fn read(mut fields: Fields<'_>, notes: &mut Notes<'_>) -> Result<Self> {
        let default = Self::default();
        let range = 1..=MAX_TOOLBAR + 1;
        let next = Some(default.next_toolbar);
        let bars = Self {
            next_toolbar: fields.number("next_toolbar", range, next, notes)?,
            left: read_side(&mut fields, "left", default.left, notes)?,
            right: read_side(&mut fields, "right", default.right, notes)?,
            top: read_strip(&mut fields, "top", notes)?,
            bottom: read_strip(&mut fields, "bottom", notes)?,
            corners: read_corners(&mut fields, notes)?,
            toolbars: match fields.table("toolbars")? {
                Some(table) => read_toolbars(&table)?,
                None => {
                    notes.defaulted.push(fields.path_of("toolbars"));
                    default.toolbars
                }
            },
        };
        let mut placed = BTreeSet::new();
        for (edge, widgets) in [
            ("left", &bars.left.widgets),
            ("right", &bars.right.widgets),
            ("top", &bars.top.widgets),
            ("bottom", &bars.bottom.widgets),
        ] {
            if !widgets.iter().all(|w| placed.insert(w.identity())) {
                let path = format!("{}.widgets", fields.path_of(edge));
                return Err(SectionError::new(path, Problem::Duplicate));
            }
        }
        // Widgets other than toolbars have the number 0.
        let placed_numbers = placed.iter().map(|(_, n)| n);
        let highest = bars.toolbars.keys().chain(placed_numbers).max();
        if highest.is_some_and(|n| bars.next_toolbar <= i64::from(*n)) {
            return Err(fields.error("next_toolbar", Problem::OutOfRange));
        }
        fields.finish(notes);
        Ok(bars)
    }

    fn write(&self) -> Table {
        let widgets =
            |list: &[BarWidget]| Value::Array(list.iter().map(BarWidget::write).collect());
        let mut table = Table::new();
        put(&mut table, "next_toolbar", self.next_toolbar.write());
        for (key, bar) in [("left", &self.left), ("right", &self.right)] {
            let mut side = Table::new();
            put(&mut side, "on", bar.on.write());
            put(&mut side, "width", bar.width.write());
            put(&mut side, "widgets", widgets(&bar.widgets));
            table.insert(key, Item::Table(side));
        }
        for (key, bar) in [("top", &self.top), ("bottom", &self.bottom)] {
            let mut strip = Table::new();
            put(&mut strip, "on", bar.on.write());
            put(&mut strip, "widgets", widgets(&bar.widgets));
            table.insert(key, Item::Table(strip));
        }
        let mut corners = Table::new();
        for (key, owner, strip, side) in [
            ("top_left", self.corners.top_left, "top", "left"),
            ("top_right", self.corners.top_right, "top", "right"),
            ("bottom_left", self.corners.bottom_left, "bottom", "left"),
            ("bottom_right", self.corners.bottom_right, "bottom", "right"),
        ] {
            let name = match owner {
                CornerOwner::Strip => strip,
                CornerOwner::Side => side,
            };
            put(&mut corners, key, name.into());
        }
        table.insert("corners", Item::Table(corners));
        let mut toolbars = Table::new();
        for (n, items) in &self.toolbars {
            put(&mut toolbars, &n.to_string(), items.write());
        }
        table.insert("toolbars", Item::Table(toolbars));
        table
    }
}
