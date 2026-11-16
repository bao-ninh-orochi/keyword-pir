//! CSV text to records, by column name (`docs/paper-numbers.md`).
//!
//! The bench CSVs never quote: a field contains no `,`, no newline (D81 (1)). A
//! row whose field count differs from the header is an error, not a guess.

use std::collections::BTreeMap;
use std::fmt;

/// One CSV row, by column name.
pub type Rec = BTreeMap<String, String>;

/// An error of the report generator.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReportError {
    /// A file could not be read or written.
    Io(String),
    /// A CSV file is malformed.
    Csv {
        /// The file or label the text came from.
        file: String,
        /// What is wrong.
        msg: String,
    },
    /// An input is inconsistent (for example a recipe file that does not parse).
    Input(String),
}

impl fmt::Display for ReportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ReportError::Io(m) | ReportError::Input(m) => f.write_str(m),
            ReportError::Csv { file, msg } => write!(f, "{file}: {msg}"),
        }
    }
}

impl std::error::Error for ReportError {}

/// A parsed CSV: the header and the rows as records.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Csv {
    /// Column names, in file order.
    pub header: Vec<String>,
    /// The rows.
    pub rows: Vec<Rec>,
}

impl Csv {
    /// Parse CSV text. `file` is only used in error messages.
    ///
    /// # Errors
    /// [`ReportError::Csv`] for a missing header, a duplicate column name or a row
    /// with a different number of fields than the header.
    pub fn parse(file: &str, text: &str) -> Result<Csv, ReportError> {
        let bad = |msg: String| ReportError::Csv {
            file: file.to_string(),
            msg,
        };
        let mut lines = text.lines().map(|l| l.trim_end_matches('\r'));
        let header_line = loop {
            match lines.next() {
                Some(l) if l.trim().is_empty() => {}
                Some(l) => break l,
                None => return Err(bad("empty file, no header".into())),
            }
        };
        let header: Vec<String> = header_line
            .split(',')
            .map(|s| s.trim().to_string())
            .collect();
        for (i, h) in header.iter().enumerate() {
            if h.is_empty() {
                return Err(bad(format!("header column {} has no name", i + 1)));
            }
            if header[..i].contains(h) {
                return Err(bad(format!("duplicate column `{h}`")));
            }
        }
        let mut rows = Vec::new();
        for (n, line) in lines.enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            let fields: Vec<&str> = line.split(',').collect();
            if fields.len() != header.len() {
                return Err(bad(format!(
                    "data row {} has {} fields, the header has {}",
                    n + 1,
                    fields.len(),
                    header.len()
                )));
            }
            rows.push(
                header
                    .iter()
                    .cloned()
                    .zip(fields.iter().map(|s| s.trim().to_string()))
                    .collect(),
            );
        }
        Ok(Csv { header, rows })
    }

    /// True if the header names `col`.
    pub fn has(&self, col: &str) -> bool {
        self.header.iter().any(|h| h == col)
    }
}

/// Typed access to a record's fields by column name.
pub trait RecExt {
    /// The field as text, `""` if the column is absent or blank.
    fn s(&self, col: &str) -> &str;
    /// The field as a float; `None` if absent, blank or not a number.
    fn f(&self, col: &str) -> Option<f64>;
    /// The field as an unsigned integer (a float with no fraction is accepted).
    fn u(&self, col: &str) -> Option<u64>;
    /// A `0`/`1` flag; `None` if the column is absent or blank.
    fn flag(&self, col: &str) -> Option<bool>;
    /// The `variant` column with its `;` mapped back to `,` (D81 (1)).
    fn variant(&self) -> String;
}

impl RecExt for Rec {
    fn s(&self, col: &str) -> &str {
        self.get(col).map_or("", String::as_str)
    }

    fn f(&self, col: &str) -> Option<f64> {
        let v = self.s(col);
        if v.is_empty() {
            return None;
        }
        v.parse::<f64>().ok().filter(|x| x.is_finite())
    }

    fn u(&self, col: &str) -> Option<u64> {
        let v = self.s(col);
        if let Ok(n) = v.parse::<u64>() {
            return Some(n);
        }
        let x = self.f(col)?;
        // A float with no fraction (for example `4.0`): exact below 2^53.
        if x >= 0.0 && x.fract() == 0.0 && x < 9_007_199_254_740_992.0 {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            return Some(x as u64);
        }
        None
    }

    fn flag(&self, col: &str) -> Option<bool> {
        match self.s(col) {
            "1" | "true" => Some(true),
            "0" | "false" => Some(false),
            _ => None,
        }
    }

    fn variant(&self) -> String {
        keyword_pir_recipe::result::csv_unfield(self.s("variant"))
    }
}
