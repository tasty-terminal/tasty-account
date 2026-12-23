//! Desktop sections whose keys are independent flags and numbers.

use toml_edit::Table;

use super::Body;
use crate::error::Problem;
use crate::fields::{Fields, Notes, Result, flat_table};

flat_table! {
    /// The `notification` section.
    pub struct Notification {
        /// Whether notifications are on.
        enabled: bool = true;
        /// Whether they make a sound.
        sound: bool = false;
        /// Notifications within this time (ms) become one.
        coalesce_ms: i64 = 500, if |v| *v >= 0;
    }
}

flat_table! {
    /// The `accessibility` section.
    pub struct Accessibility {
        /// Whether motion is reduced.
        reduced_motion: bool = false;
    }
}

flat_table! {
    /// The `overlay` section.
    pub struct Overlay {
        /// How long a toast shows (ms).
        toast_duration_ms: i64 = 2000, if |v| *v >= 0;
    }
}

flat_table! {
    /// The `modifier_hint` section.
    pub struct ModifierHint {
        /// Whether holding a modifier shows its shortcuts.
        enabled: bool = true;
    }
}

flat_table! {
    /// The `remote_attach` section.
    pub struct RemoteAttach {
        /// Silence after which a connection counts as lost (seconds, 10 to 600).
        heartbeat_timeout_secs: u32 = 30, if |v| (10..=600).contains(v);
        /// How long reconnecting is tried (seconds, 0 to 3600).
        reconnect_timeout_secs: u32 = 300, if |v| (0..=3600).contains(v);
    }
}

flat_table! {
    /// The `task_pipeline` section.
    pub struct TaskPipeline {
        /// The most bytes one appended record of a report holds (64 to 65536).
        report_append_bytes: u32 = 1024, if |v| (64..=65_536).contains(v);
        /// The most bytes of text a report block holds (128 to 131072). Greater than
        /// `report_append_bytes`.
        report_block_bytes: u32 = 16_384, if |v| (128..=131_072).contains(v);
    }
}

flat_table! {
    /// The `anomaly_detection` section.
    pub struct AnomalyDetection {
        /// Whether a memory surge notifies.
        rss_surge_notify: bool = true;
        /// How many samples decide a surge (3 to 20).
        rss_surge_samples: u32 = 5, if |v| (3..=20).contains(v);
        /// The least growth that notifies (MiB, 0 to 65536).
        rss_surge_min_mib: u32 = 256, if |v| (0..=65_536).contains(v);
        /// Whether slow loops notify.
        slow_loop_notify: bool = false;
        /// The time in which slow loops are counted (seconds, 30 to 3600).
        slow_loop_window_secs: u32 = 300, if |v| (30..=3600).contains(v);
        /// How many slow loops notify (2 to 10000).
        slow_loop_threshold: u32 = 20, if |v| (2..=10_000).contains(v);
        /// Whether a burst of calls notifies.
        call_burst_notify: bool = true;
        /// The time in which calls are counted (seconds, 1 to 600).
        call_burst_window_secs: u32 = 60, if |v| (1..=600).contains(v);
        /// How many calls notify (10 to 100000).
        call_burst_threshold: u32 = 1000, if |v| (10..=100_000).contains(v);
    }
}

flat_table! {
    /// The `child_graph` section.
    pub struct ChildGraph {
        /// Whether the whole tree shows by default.
        show_full_tree: bool = false;
    }
}

flat_table! {
    /// The `performance` section.
    pub struct Performance {
        /// Whether only terminals with new output are processed.
        targeted_pty_polling: bool = true;
    }
}

macro_rules! flat_bodies {
    ($($name:ident)*) => {$(
        impl Body for $name {
            fn read(mut fields: Fields<'_>, notes: &mut Notes<'_>) -> Result<Self> {
                let section = Self::read_flat(&mut fields, notes)?;
                fields.finish(notes);
                Ok(section)
            }

            fn write(&self) -> Table {
                self.write_flat()
            }
        }
    )*};
}

flat_bodies! { Notification Accessibility Overlay ModifierHint ChildGraph Performance }

/// Sections that go back to their defaults as a whole when one value is out of range.
macro_rules! whole_bodies {
    ($($name:ident, $check:expr;)*) => {$(
        impl Body for $name {
            fn read(mut fields: Fields<'_>, notes: &mut Notes<'_>) -> Result<Self> {
                let section = Self::read_flat(&mut fields, notes)?;
                let check: fn(&Self) -> Option<&'static str> = $check;
                if let Some(key) = check(&section) {
                    return Err(fields.error(key, Problem::OutOfRange));
                }
                fields.finish(notes);
                Ok(section)
            }

            fn write(&self) -> Table {
                self.write_flat()
            }

            fn repair(&mut self) -> Vec<String> {
                let table = self.write();
                let target = crate::Target::new(crate::Platform::Linux);
                if Self::read(Fields::new(&table, ""), &mut Notes::new(&target)).is_ok() {
                    return Vec::new();
                }
                *self = Self::default();
                table.iter().map(|(key, _)| key.to_owned()).collect()
            }
        }
    )*};
}

whole_bodies! {
    RemoteAttach, |_| None;
    TaskPipeline, |s| {
        (s.report_block_bytes <= s.report_append_bytes).then_some("report_block_bytes")
    };
    AnomalyDetection, |_| None;
}
