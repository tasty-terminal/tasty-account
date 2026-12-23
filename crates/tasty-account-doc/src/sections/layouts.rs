use toml_edit::{Item, Table, Value};

use super::Body;
use super::bars::BarWidth;
use crate::error::{Problem, SectionError};
use crate::fields::{
    Field, Fields, Notes, Result, inline, put, put_optional, put_tables, string_enum, unit_number,
};

/// The `layouts` section: the active layouts of an Android device.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Layouts {
    /// The layouts, at most [`Layouts::MAX`].
    pub layouts: Vec<Layout>,
}

/// One layout.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    /// The name.
    pub name: String,
    /// The bars.
    pub bars: LayoutBars,
    /// Whether the easy controls bar shows.
    pub easy: bool,
    /// Whether the list shows.
    pub list: bool,
    /// Whether the key remote shows.
    pub pad: bool,
    /// Where the key remote is.
    pub place: PadPlace,
}

/// The bars of a layout.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LayoutBars {
    /// The left sidebar.
    pub left: LayoutSideBar,
    /// The right sidebar.
    pub right: LayoutSideBar,
    /// The top bar.
    pub top: LayoutStripBar,
    /// The bottom bar.
    pub bottom: LayoutStripBar,
}

/// A sidebar of a layout.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LayoutSideBar {
    /// Whether it is on.
    pub on: bool,
    /// The width. `None` lets the app fit it to the window.
    pub width: Option<BarWidth>,
    /// The widgets in order.
    pub widgets: Vec<LayoutWidget>,
}

/// A top or bottom bar of a layout.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LayoutStripBar {
    /// Whether it is on.
    pub on: bool,
    /// The widgets in order. Workspaces cannot be here.
    pub widgets: Vec<LayoutWidget>,
}

string_enum! {
    /// A widget of a layout bar.
    pub enum LayoutWidget {
        /// The logo.
        Logo = "logo",
        /// The workspaces. In sidebars only.
        Workspaces = "workspaces",
        /// The easy controls buttons.
        Buttons = "buttons",
    }
}

/// Where the key remote is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PadPlace {
    /// Left to right.
    pub x: PadAxis,
    /// Top to bottom.
    pub y: PadAxis,
}

/// A position along one axis.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PadAxis {
    /// At the left or top.
    Start,
    /// At the right or bottom.
    End,
    /// At this share (0 to 1) of the length it can move over, to four decimal places.
    At(f32),
}

impl Default for PadPlace {
    fn default() -> Self {
        Self {
            x: PadAxis::End,
            y: PadAxis::At(0.5),
        }
    }
}

impl PadAxis {
    fn rounded(self) -> Self {
        match self {
            Self::At(share) => {
                let share = (f64::from(share) * 10_000.0).round() / 10_000.0;
                Self::At(share as f32)
            }
            edge => edge,
        }
    }

    fn repair(&mut self, default: Self) -> bool {
        match self {
            Self::At(share) if !share.is_finite() => *self = default,
            Self::At(share) if !(0.0..=1.0).contains(share) => *share = share.clamp(0.0, 1.0),
            _ => return false,
        }
        true
    }
}

impl Field for PadAxis {
    fn read(item: &Item, path: &str) -> Result<Self> {
        match item.as_str() {
            Some("start") => Ok(Self::Start),
            Some("end") => Ok(Self::End),
            Some(_) => Err(SectionError::new(path, Problem::NotAllowed)),
            None => Ok(Self::At(unit_number(item, path)?).rounded()),
        }
    }

    fn write(&self) -> Value {
        match self {
            Self::Start => "start".into(),
            Self::End => "end".into(),
            Self::At(share) => share.write(),
        }
    }
}

/// What adding received layouts to the spare layouts does.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LayoutAddition {
    /// The layouts to add, in order.
    pub add: Vec<Layout>,
    /// How many are skipped because the same layout is already there.
    pub skipped: usize,
}

impl Layout {
    /// Whether both layouts are the same apart from the name.
    pub fn same_content(&self, other: &Self) -> bool {
        self.bars == other.bars
            && (self.easy, self.list, self.pad) == (other.easy, other.list, other.pad)
            && self.place.x.rounded() == other.place.x.rounded()
            && self.place.y.rounded() == other.place.y.rounded()
    }
}

impl Layouts {
    /// The most layouts a document holds.
    pub const MAX: usize = 5;

    /// Decides which layouts an import adds to the spare layouts. `existing` is every active and
    /// spare layout of the app.
    pub fn addition<'l>(&self, existing: impl IntoIterator<Item = &'l Layout>) -> LayoutAddition {
        let existing: Vec<&Layout> = existing.into_iter().collect();
        let mut plan = LayoutAddition::default();
        for layout in &self.layouts {
            let same = |other: &Layout| layout.same_content(other);
            if existing.iter().any(|e| same(e)) || plan.add.iter().any(same) {
                plan.skipped += 1;
            } else {
                plan.add.push(layout.clone());
            }
        }
        plan
    }
}

/// Reads a widget list. `seen` holds the widgets already placed in the layout.
fn read_widgets(
    fields: &mut Fields<'_>,
    side: bool,
    seen: &mut Vec<LayoutWidget>,
    notes: &mut Notes<'_>,
) -> Result<Vec<LayoutWidget>> {
    let widgets: Vec<LayoutWidget> = fields.or_default("widgets", Vec::new(), notes)?;
    for widget in &widgets {
        if *widget == LayoutWidget::Workspaces && !side {
            return Err(fields.error("widgets", Problem::NotAllowed));
        }
        if seen.contains(widget) {
            return Err(fields.error("widgets", Problem::Duplicate));
        }
        seen.push(*widget);
    }
    Ok(widgets)
}

fn read_side(
    bars: &mut Fields<'_>,
    key: &'static str,
    seen: &mut Vec<LayoutWidget>,
    notes: &mut Notes<'_>,
) -> Result<LayoutSideBar> {
    let Some(mut bar) = bars.table(key)? else {
        notes.defaulted.push(bars.path_of(key));
        return Ok(LayoutSideBar::default());
    };
    let read = LayoutSideBar {
        on: bar.or_default("on", false, notes)?,
        width: bar.optional("width")?,
        widgets: read_widgets(&mut bar, true, seen, notes)?,
    };
    bar.finish(notes);
    Ok(read)
}

fn read_strip(
    bars: &mut Fields<'_>,
    key: &'static str,
    seen: &mut Vec<LayoutWidget>,
    notes: &mut Notes<'_>,
) -> Result<LayoutStripBar> {
    let Some(mut bar) = bars.table(key)? else {
        notes.defaulted.push(bars.path_of(key));
        return Ok(LayoutStripBar::default());
    };
    let read = LayoutStripBar {
        on: bar.or_default("on", false, notes)?,
        widgets: read_widgets(&mut bar, false, seen, notes)?,
    };
    bar.finish(notes);
    Ok(read)
}

fn read_layout(mut fields: Fields<'_>, notes: &mut Notes<'_>) -> Result<Layout> {
    let name = fields.required("name")?;
    let bars = match fields.table("bars")? {
        Some(mut bars) => {
            let seen = &mut Vec::new();
            let read = LayoutBars {
                left: read_side(&mut bars, "left", seen, notes)?,
                right: read_side(&mut bars, "right", seen, notes)?,
                top: read_strip(&mut bars, "top", seen, notes)?,
                bottom: read_strip(&mut bars, "bottom", seen, notes)?,
            };
            bars.finish(notes);
            read
        }
        None => {
            notes.defaulted.push(fields.path_of("bars"));
            LayoutBars::default()
        }
    };
    let default = PadPlace::default();
    let place = match fields.table("place")? {
        Some(mut place) => {
            let read = PadPlace {
                x: place.or_default("x", default.x, notes)?,
                y: place.or_default("y", default.y, notes)?,
            };
            place.finish(notes);
            read
        }
        None => {
            notes.defaulted.push(fields.path_of("place"));
            default
        }
    };
    let layout = Layout {
        name,
        bars,
        easy: fields.or_default("easy", true, notes)?,
        list: fields.or_default("list", false, notes)?,
        pad: fields.or_default("pad", true, notes)?,
        place,
    };
    fields.finish(notes);
    Ok(layout)
}

fn write_layout(layout: &Layout) -> Table {
    let mut table = Table::new();
    put(&mut table, "name", layout.name.write());
    put(&mut table, "easy", layout.easy.write());
    put(&mut table, "list", layout.list.write());
    put(&mut table, "pad", layout.pad.write());
    let place = inline([("x", layout.place.x.write()), ("y", layout.place.y.write())]);
    put(&mut table, "place", place.into());
    let LayoutBars {
        left,
        right,
        top,
        bottom,
    } = &layout.bars;
    let mut bars = Table::new();
    bars.set_implicit(true);
    for (key, on, width, widgets) in [
        ("left", left.on, left.width, &left.widgets),
        ("right", right.on, right.width, &right.widgets),
        ("top", top.on, None, &top.widgets),
        ("bottom", bottom.on, None, &bottom.widgets),
    ] {
        let mut bar = Table::new();
        put(&mut bar, "on", on.write());
        put_optional(&mut bar, "width", width.as_ref());
        put(&mut bar, "widgets", widgets.write());
        bars.insert(key, Item::Table(bar));
    }
    table.insert("bars", Item::Table(bars));
    table
}

impl Body for Layouts {
    fn read(mut fields: Fields<'_>, notes: &mut Notes<'_>) -> Result<Self> {
        let list = fields.tables("layout")?.unwrap_or_default();
        if list.len() > Self::MAX {
            return Err(fields.error("layout", Problem::TooLong { max: Self::MAX }));
        }
        let layouts = list
            .into_iter()
            .map(|layout| read_layout(layout, notes))
            .collect::<Result<_>>()?;
        fields.finish(notes);
        Ok(Self { layouts })
    }

    fn write(&self) -> Table {
        let mut table = Table::new();
        put_tables(
            &mut table,
            "layout",
            self.layouts.iter().map(write_layout).collect(),
        );
        table
    }

    fn repair(&mut self) -> Vec<String> {
        let default = PadPlace::default();
        let mut changed = Vec::new();
        for (i, layout) in self.layouts.iter_mut().enumerate() {
            let place = &mut layout.place;
            for (axis, default, key) in [
                (&mut place.x, default.x, "x"),
                (&mut place.y, default.y, "y"),
            ] {
                if axis.repair(default) {
                    changed.push(format!("layout[{i}].place.{key}"));
                }
            }
        }
        changed
    }
}
