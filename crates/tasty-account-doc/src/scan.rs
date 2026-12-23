//! Cuts the text of a valid TOML document into pieces, so that sections can be moved without
//! writing them again.

use std::ops::Range;

use toml_edit::{Item, Key, TableLike, Value};

/// A piece of the document: a table header with everything up to the next one, or one key/value
/// above the first header.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Piece {
    /// The key path of the header or of the key.
    pub path: Vec<String>,
    /// Whether the piece starts with a table header.
    pub header: bool,
    /// The bytes of the piece. Comment lines right above it belong to it; comments followed by an
    /// empty line stay with the piece before.
    pub range: Range<usize>,
}

impl Piece {
    pub fn section(&self) -> &str {
        self.path.first().map_or("", String::as_str)
    }
}

/// Cuts `text`, which must be valid TOML. The bytes before the first piece belong to none.
/// Returns `None` when the text cannot be followed, which does not happen for valid TOML.
pub(crate) fn pieces(text: &str) -> Option<Vec<Piece>> {
    let bytes = text.as_bytes();
    let mut pieces: Vec<Piece> = Vec::new();
    let mut at = if text.starts_with('\u{feff}') { 3 } else { 0 };
    // The start of the comment lines right above `at`.
    let mut comment: Option<usize> = None;
    while at < bytes.len() {
        let line = at;
        while matches!(bytes.get(at), Some(b' ' | b'\t')) {
            at += 1;
        }
        match bytes.get(at) {
            None => break,
            Some(b'#') => {
                comment.get_or_insert(line);
                at = after_line(bytes, at);
                continue;
            }
            Some(b'\r' | b'\n') => {
                comment = None;
                at = after_line(bytes, at);
                continue;
            }
            Some(_) => {}
        }
        let start = comment.take().unwrap_or(line);
        let header = bytes.get(at) == Some(&b'[');
        if !header && pieces.last().is_some_and(|p| p.header) {
            // A key/value of the current table.
            at = after_value(bytes, at)?;
            continue;
        }
        if let Some(last) = pieces.last_mut() {
            last.range.end = start;
        }
        let key = if header {
            let open = if bytes.get(at + 1) == Some(&b'[') {
                2
            } else {
                1
            };
            let end = find_outside_strings(bytes, at + open, b']')?;
            let key = text.get(at + open..end)?;
            at = after_line(bytes, end);
            key
        } else {
            let end = find_outside_strings(bytes, at, b'=')?;
            let key = text.get(at..end)?;
            at = after_value(bytes, end)?;
            key
        };
        let path = Key::parse(key).ok()?;
        pieces.push(Piece {
            path: path.iter().map(|k| k.get().to_owned()).collect(),
            header,
            range: start..bytes.len(),
        });
    }
    Some(pieces)
}

/// The position after the line break that ends the line at `at`.
fn after_line(bytes: &[u8], at: usize) -> usize {
    let rest = bytes.get(at..).unwrap_or_default();
    rest.iter()
        .position(|b| *b == b'\n')
        .map_or(bytes.len(), |n| at + n + 1)
}

/// The position after the line on which the value starting at or after `at` ends.
fn after_value(bytes: &[u8], mut at: usize) -> Option<usize> {
    let mut depth = 0_usize;
    while let Some(byte) = bytes.get(at) {
        match byte {
            b'"' | b'\'' => {
                at = after_string(bytes, at)?;
                continue;
            }
            b'#' => {
                at = after_line(bytes, at);
                if depth == 0 {
                    return Some(at);
                }
                continue;
            }
            b'[' | b'{' => depth += 1,
            b']' | b'}' => depth = depth.checked_sub(1)?,
            b'\n' if depth == 0 => return Some(at + 1),
            _ => {}
        }
        at += 1;
    }
    Some(at)
}

fn find_outside_strings(bytes: &[u8], mut at: usize, wanted: u8) -> Option<usize> {
    loop {
        match bytes.get(at)? {
            b'"' | b'\'' => at = after_string(bytes, at)?,
            byte if *byte == wanted => return Some(at),
            _ => at += 1,
        }
    }
}

/// The position after the string that starts at `at`.
fn after_string(bytes: &[u8], at: usize) -> Option<usize> {
    let quote = *bytes.get(at)?;
    let triple = [quote; 3];
    let multiline = bytes.get(at..)?.starts_with(&triple);
    let mut at = at + if multiline { 3 } else { 1 };
    loop {
        let rest = bytes.get(at..)?;
        match rest.first()? {
            b'\\' if quote == b'"' => at += 2,
            b if *b != quote => at += 1,
            _ if !multiline => return Some(at + 1),
            _ if rest.starts_with(&triple) => {
                // Up to two quotes may stand right before the closing three.
                let run = rest.iter().take(5).take_while(|b| **b == quote).count();
                return Some(at + run);
            }
            _ => at += 1,
        }
    }
}

/// Whether both tables hold the same data, whatever their notation.
pub(crate) fn same_table(a: &dyn TableLike, b: &dyn TableLike) -> bool {
    a.len() == b.len()
        && a.iter()
            .all(|(key, item)| b.get(key).is_some_and(|other| same_item(item, other)))
}

fn same_item(a: &Item, b: &Item) -> bool {
    if let (Some(a), Some(b)) = (a.as_table_like(), b.as_table_like()) {
        return same_table(a, b);
    }
    match (a, b) {
        (Item::ArrayOfTables(a), Item::ArrayOfTables(b)) => {
            a.len() == b.len() && a.iter().zip(b.iter()).all(|(a, b)| same_table(a, b))
        }
        (Item::Value(a), Item::Value(b)) => same_value(a, b),
        _ => false,
    }
}

fn same_value(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::String(a), Value::String(b)) => a.value() == b.value(),
        (Value::Integer(a), Value::Integer(b)) => a.value() == b.value(),
        (Value::Float(a), Value::Float(b)) => {
            a.value() == b.value() || (a.value().is_nan() && b.value().is_nan())
        }
        (Value::Boolean(a), Value::Boolean(b)) => a.value() == b.value(),
        (Value::Datetime(a), Value::Datetime(b)) => a.value() == b.value(),
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b.iter()).all(|(a, b)| same_value(a, b))
        }
        (Value::InlineTable(a), Value::InlineTable(b)) => same_table(a, b),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cut(text: &str) -> Vec<(String, &str)> {
        text.parse::<toml_edit::DocumentMut>().unwrap();
        pieces(text)
            .unwrap()
            .into_iter()
            .map(|p| (p.path.join("/"), &text[p.range]))
            .collect()
    }

    #[test]
    fn cuts_at_headers_only() {
        let text = concat!(
            "# title\n\n",
            "x.y = 1 # c\n",
            "[a]\n",
            "s = \"\"\"\n[no]\n\\\"\"\"\"\"\n",
            "l = '''\n[no]\n'''''\n",
            "e = \"\"\n",
            "v = [\n  1, # ]\n  [2],\n  { k = \"]\" },\n]\n",
            "# end of a\n\n",
            "# about b\r\n",
            "  [ \"b\" . 'c]' ] # tail\r\n",
            "k = 1\r\n",
            "[[\"\\u0064\"]]",
        );
        assert_eq!(
            cut(text),
            [
                ("x/y".to_owned(), "x.y = 1 # c\n"),
                (
                    "a".to_owned(),
                    &text[text.find("[a]").unwrap()..text.find("# about b").unwrap()]
                ),
                (
                    "b/c]".to_owned(),
                    "# about b\r\n  [ \"b\" . 'c]' ] # tail\r\nk = 1\r\n"
                ),
                ("d".to_owned(), "[[\"\\u0064\"]]"),
            ]
        );
    }

    #[test]
    fn a_mark_at_the_start_is_not_part_of_a_piece() {
        assert_eq!(cut("\u{feff}[a]\nb = 1"), [("a".to_owned(), "[a]\nb = 1")]);
        assert!(cut("# only a comment").is_empty());
    }
}
