use std::collections::BTreeSet;

use toml_edit::Table;

use super::Body;
use crate::error::{DropReason, Problem, ValueKind};
use crate::fields::{Field, Fields, Notes, Result, put, put_tables};

/// The `terminal_input` section.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TerminalInput {
    /// One rule per application, each application at most once.
    pub rules: Vec<TerminalInputRule>,
}

/// How keys reach one application.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalInputRule {
    /// The executable name as [`normalize_app`] returns it. Normalizing it again has to change
    /// nothing.
    pub app: String,
    /// Whether Shift+Enter is sent as a line feed.
    pub shift_enter_newline: bool,
}

/// The executable name without its folder and one `.exe`, in ASCII lower case, as the desktop app
/// matches it.
///
/// A result that this function would change again is not a usable name: `foo.exe.exe` becomes
/// `foo.exe`, and `foo .exe` keeps the space. Reading drops such a rule and writing refuses it.
pub fn normalize_app(app: &str) -> String {
    stem(app).to_ascii_lowercase()
}

/// The name without its folder and one `.exe` in any ASCII case. The suffix alone stays.
fn stem(app: &str) -> &str {
    let name = app.trim().rsplit(['/', '\\']).next().unwrap_or_default();
    let end = name.len().saturating_sub(".exe".len());
    match name.split_at_checked(end) {
        Some((stem, suffix)) if !stem.is_empty() && suffix.eq_ignore_ascii_case(".exe") => stem,
        _ => name,
    }
}

impl Body for TerminalInput {
    fn read(mut fields: Fields<'_>, notes: &mut Notes<'_>) -> Result<Self> {
        let mut rules = Vec::new();
        let mut seen = BTreeSet::new();
        for mut rule in fields.tables("rules")?.unwrap_or_default() {
            let app = normalize_app(&rule.required::<String>("app")?);
            if app.is_empty() || app.chars().any(char::is_control) {
                return Err(rule.error("app", Problem::NotAllowed));
            }
            let shift_enter_newline = rule.required("shift_enter_newline")?;
            if stem(&app) != app {
                let kind = ValueKind::TerminalInputRule;
                notes.drop_value(rule.path(), kind, DropReason::UnstableName);
                continue;
            }
            if !seen.insert(app.clone()) {
                return Err(rule.error("app", Problem::Duplicate));
            }
            rule.finish(notes);
            rules.push(TerminalInputRule {
                app,
                shift_enter_newline,
            });
        }
        fields.finish(notes);
        Ok(Self { rules })
    }

    fn write(&self) -> Table {
        let rules = self.rules.iter().map(|rule| {
            let mut table = Table::new();
            // As it is: the check that reads this back normalizes it once.
            put(&mut table, "app", rule.app.write());
            put(
                &mut table,
                "shift_enter_newline",
                rule.shift_enter_newline.write(),
            );
            table
        });
        let mut table = Table::new();
        put_tables(&mut table, "rules", rules.collect());
        table
    }
}
