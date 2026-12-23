use toml_edit::Table;

use super::Body;
use crate::error::Problem;
use crate::fields::{Fields, Notes, Result, put_optional};

/// The `language` section.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Language {
    /// The language code, such as `ko` or `zh-Hans`. `None` follows the device language; a desktop
    /// app, which cannot follow it, uses `en`. An app that lacks the language keeps the value or
    /// uses the device language; the code is not an error.
    pub code: Option<String>,
}

impl Body for Language {
    fn read(mut fields: Fields<'_>, notes: &mut Notes<'_>) -> Result<Self> {
        let code: Option<String> = fields.optional("code")?;
        if code.as_deref() == Some("") {
            return Err(fields.error("code", Problem::NotAllowed));
        }
        fields.finish(notes);
        Ok(Self { code })
    }

    fn write(&self) -> Table {
        let mut table = Table::new();
        put_optional(&mut table, "code", self.code.as_ref());
        table
    }
}
