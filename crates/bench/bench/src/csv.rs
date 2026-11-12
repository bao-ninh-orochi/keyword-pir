// PORTED-FROM: LanePIR crates/lanepir-bench/src/csv.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: the header comes from the schema of the recipe crate (09 section 5, 16 provenance columns) instead of a hand-kept list; rows are built by column name (`RowBuilder`) so a bench cannot misorder or omit a column; the comma mapping of D81 (1) is applied by `set_variant` and `set_expr`; `PaperSink` accepts only rows backed by a `Measured` contract proof (D37); the unquoted-field rule and the append-only header check are kept.

//! Header-checked, append-only CSV sinks, built on the schemas of `keyword_pir_recipe::result`.
//!
//! # Design
//!
//! Every bench appends rows to its own `<results-dir>/<bench>.csv` across many process invocations, so the file
//! gains its header once and refuses an invocation whose columns have since changed. No field is quoted: every
//! field is a number, identifier, digest or provenance string, and a `,` inside a variant id or an adapter
//! expression is written `;` (D81 (1)). A [`RowBuilder`] fills columns by name and refuses an unknown, a doubly
//! set or a missing column, and a value that does not fit the column type.
//!
//! Two sinks: [`PaperSink`] takes an `answer` row together with the [`Measured`] proof that
//! [`criterion_contract`](crate::measure::criterion_contract) returned and accepts only a row whose
//! `contract` column is 1 and whose proof says so; [`PlainSink`] takes every other row but refuses an `answer`
//! row that claims `contract = 1`, so a contract row cannot be written without a proof.

use std::fmt::Display;
use std::path::{Path, PathBuf};

use keyword_pir_recipe::result::{self, Bench, ColType, Column};
use keyword_pir_recipe::{RecipeHash, VariantId};

use crate::env::{RunMeta, SetupMode};
use crate::error::BenchError;
use crate::measure::Measured;

/// Which CSV a row belongs to: one of the four schemas of the recipe crate, or the local `appb` one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// `answer.csv`, `setup.csv`, `params.csv` or `expansion.csv`.
    Bench(Bench),
    /// `appb.csv` (the count of Appendix B; a fifth schema, S4 Q3).
    Appb,
}

impl Kind {
    /// The file stem and the value of the `bench` column.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Kind::Bench(b) => b.as_str(),
            Kind::Appb => "appb",
        }
    }

    /// The value of the `schema` column.
    #[must_use]
    pub fn schema_id(self) -> String {
        format!("keyword-pir/{}/v1", self.name())
    }

    /// The columns in header order.
    #[must_use]
    pub fn columns(self) -> Vec<Column> {
        match self {
            Kind::Bench(b) => result::columns(b),
            Kind::Appb => appb_columns(),
        }
    }

    /// The header line.
    #[must_use]
    pub fn header(self) -> String {
        self.columns()
            .iter()
            .map(|c| c.name)
            .collect::<Vec<_>>()
            .join(",")
    }
}

/// The columns of `appb.csv`: the 16 provenance columns of 09 section 5, then the count.
fn appb_columns() -> Vec<Column> {
    let mut cols: Vec<Column> = result::columns(Bench::Expansion)
        .into_iter()
        .filter(|c| c.group == "provenance")
        .collect();
    let extra: [(&'static str, ColType, &'static str); 12] = [
        ("m", ColType::Int, "number of keys"),
        ("arity", ColType::Int, "BFF arity"),
        ("seed", ColType::Int, "seed"),
        ("array_len", ColType::Int, "cells of the BFF"),
        ("w", ColType::Int, "record width in Z_p elements"),
        ("lanes", ColType::Int, "lanes L of the row-major layout"),
        (
            "same_lane",
            ColType::Int,
            "keys whose probes share one lane",
        ),
        (
            "expected_same_lane",
            ColType::Float,
            "m times the probability that the probes share a lane",
        ),
        ("same_row", ColType::Int, "keys whose probes share one row"),
        (
            "lane_or_row",
            ColType::Int,
            "keys with a shared lane or a shared row",
        ),
        ("wall_s", ColType::Float, "wall-clock seconds"),
        ("jobs", ColType::Int, "parallel workers"),
    ];
    for (name, ty, doc) in extra {
        cols.push(Column {
            name,
            group: "appb",
            ty,
            doc,
        });
    }
    cols
}

/// A row under construction: values are set by column name.
#[derive(Debug, Clone)]
pub struct RowBuilder {
    kind: Kind,
    cols: Vec<Column>,
    vals: Vec<Option<String>>,
}

impl RowBuilder {
    /// An empty row of this CSV.
    #[must_use]
    pub fn new(kind: Kind) -> Self {
        let cols = kind.columns();
        let vals = vec![None; cols.len()];
        Self { kind, cols, vals }
    }

    /// The CSV this row belongs to.
    #[must_use]
    pub fn kind(&self) -> Kind {
        self.kind
    }

    fn index(&self, name: &str) -> Result<usize, BenchError> {
        self.cols
            .iter()
            .position(|c| c.name == name)
            .ok_or_else(|| BenchError::Schema {
                what: format!("`{name}` is not a column of {}.csv", self.kind.name()),
            })
    }

    fn put(&mut self, name: &str, text: String) -> Result<&mut Self, BenchError> {
        let i = self.index(name)?;
        if self.vals[i].is_some() {
            return Err(BenchError::Schema {
                what: format!("`{name}` is set twice"),
            });
        }
        let col = self.cols[i];
        check_field(&col, &text)?;
        self.vals[i] = Some(text);
        Ok(self)
    }

    /// Set a column from any `Display` value.
    ///
    /// # Errors
    /// [`BenchError::Schema`] for an unknown or doubly set column; [`BenchError::CsvField`] for a value with a
    /// comma or a newline, or one that does not fit the column type.
    pub fn set(&mut self, name: &str, v: impl Display) -> Result<&mut Self, BenchError> {
        self.put(name, v.to_string())
    }

    /// Set a column to the empty string (a column that does not apply to this row).
    ///
    /// # Errors
    /// As [`set`](Self::set).
    pub fn blank(&mut self, name: &str) -> Result<&mut Self, BenchError> {
        self.put(name, String::new())
    }

    /// Set an optional column: the value, or blank when `None`.
    ///
    /// # Errors
    /// As [`set`](Self::set).
    pub fn set_opt<T: Display>(
        &mut self,
        name: &str,
        v: Option<T>,
    ) -> Result<&mut Self, BenchError> {
        match v {
            Some(v) => self.set(name, v),
            None => self.blank(name),
        }
    }

    /// Set a variant-id column; the comma of `,d<arity>` is written `;` (D81 (1)).
    ///
    /// # Errors
    /// As [`set`](Self::set).
    pub fn set_variant(&mut self, name: &str, v: &VariantId) -> Result<&mut Self, BenchError> {
        self.put(name, v.to_csv())
    }

    /// Set an expression column; every `,` is written `;` (D81 (1)).
    ///
    /// # Errors
    /// As [`set`](Self::set).
    pub fn set_expr(&mut self, name: &str, expr: &str) -> Result<&mut Self, BenchError> {
        let t = result::csv_field(expr).map_err(|e| BenchError::CsvField {
            what: format!("{name}: {e}"),
        })?;
        self.put(name, t)
    }

    /// Fill the 16 provenance columns.
    ///
    /// # Errors
    /// As [`set`](Self::set).
    #[allow(clippy::too_many_arguments)]
    pub fn provenance(
        &mut self,
        meta: &RunMeta,
        recipe: &str,
        variant: &VariantId,
        hash: &RecipeHash,
        table: &str,
        setup_mode: SetupMode,
        profile: &str,
        path: &str,
        insecure: bool,
    ) -> Result<&mut Self, BenchError> {
        let kind = self.kind;
        self.set("bench", kind.name())?;
        self.set("recipe", recipe)?;
        self.set_variant("variant", variant)?;
        self.set("config", hash.short())?;
        self.set("schema", kind.schema_id())?;
        self.set("table", table)?;
        self.set("run_id", &meta.run_id)?;
        self.set("git_commit", &meta.git_commit)?;
        self.set("machine", &meta.machine)?;
        self.set("rustc", &meta.rustc)?;
        self.set("rustflags", &meta.rustflags)?;
        self.set("target_features", &meta.target_features)?;
        self.set("setup_mode", setup_mode)?;
        self.set("profile", profile)?;
        self.set("path", path)?;
        self.set("insecure", u8::from(insecure))?;
        Ok(self)
    }

    /// The value of a column set so far.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&str> {
        let i = self.cols.iter().position(|c| c.name == name)?;
        self.vals[i].as_deref()
    }

    /// The finished line (without the newline).
    ///
    /// # Errors
    /// [`BenchError::Schema`] naming every column that was never set.
    pub fn line(&self) -> Result<String, BenchError> {
        let missing: Vec<&str> = self
            .cols
            .iter()
            .zip(&self.vals)
            .filter(|(_, v)| v.is_none())
            .map(|(c, _)| c.name)
            .collect();
        if !missing.is_empty() {
            return Err(BenchError::Schema {
                what: format!("{}.csv row misses {}", self.kind.name(), missing.join(", ")),
            });
        }
        Ok(self
            .vals
            .iter()
            .map(|v| v.as_deref().unwrap_or(""))
            .collect::<Vec<_>>()
            .join(","))
    }
}

/// Why `text` cannot sit in `col`, or `Ok`.
fn check_field(col: &Column, text: &str) -> Result<(), BenchError> {
    let bad = |why: &str| BenchError::CsvField {
        what: format!("column `{}`: {:?} {why}", col.name, text),
    };
    if text.contains([',', '\n', '\r']) {
        return Err(bad("contains a comma or a newline"));
    }
    if text.is_empty() {
        return Ok(());
    }
    match col.ty {
        ColType::Str => Ok(()),
        ColType::Int => text
            .parse::<i128>()
            .map(|_| ())
            .map_err(|_| bad("is not an integer")),
        ColType::Float => text
            .parse::<f64>()
            .ok()
            .filter(|x| x.is_finite())
            .map(|_| ())
            .ok_or_else(|| bad("is not a finite number")),
        ColType::Flag => (text == "0" || text == "1")
            .then_some(())
            .ok_or_else(|| bad("is not 0 or 1")),
    }
}

/// The run-level provenance values that a row carries as plain strings must not hold a comma or a newline (no
/// field is quoted). Checked before a run starts, so a bad `KWPIR_*` value (for example `KWPIR_RUSTFLAGS` with
/// `-Ctarget-feature=+avx2,+fma`) fails in milliseconds and not after the measurement (F-BENA-09). `machine` maps
/// `,` to `;` when it is read; `table` is the tag the row will carry.
///
/// # Errors
/// [`BenchError::CsvField`] naming the variable.
pub fn check_meta(meta: &RunMeta, table: &str) -> Result<(), BenchError> {
    let fields = [
        ("KWPIR_RUN_ID", &meta.run_id),
        ("KWPIR_GIT_COMMIT", &meta.git_commit),
        ("KWPIR_MACHINE", &meta.machine),
        ("KWPIR_RUSTC", &meta.rustc),
        ("KWPIR_RUSTFLAGS", &meta.rustflags),
        ("target_features", &meta.target_features),
        ("KWPIR_TABLE", &table.to_string()),
    ];
    for (name, v) in fields {
        if v.contains([',', '\n', '\r']) {
            return Err(BenchError::CsvField {
                what: format!("{name}: {v:?} contains a comma or a newline"),
            });
        }
    }
    Ok(())
}

/// Check that `<results_dir>/<kind>.csv`, if it exists, has the header of this build, without creating
/// anything: a run whose rows would be refused at the end fails before it measures (F-BENA-09).
///
/// # Errors
/// [`BenchError::CsvHeaderMismatch`] or [`BenchError::Io`].
pub fn preflight(results_dir: &Path, kind: Kind) -> Result<(), BenchError> {
    let path = results_dir.join(format!("{}.csv", kind.name()));
    header_is_fresh(&path, kind).map(|_| ())
}

/// True if the file at `path` is new or empty (it needs a header); an error if its header is not `kind`'s, or if
/// it does not end in a newline (a writer killed in the middle of a row, which the next row would be glued to).
fn header_is_fresh(path: &Path, kind: Kind) -> Result<bool, BenchError> {
    let header = kind.header();
    match std::fs::read_to_string(path) {
        Ok(text) if text.is_empty() => Ok(true),
        Ok(text) => {
            let found = text.lines().next().unwrap_or("");
            if found != header {
                return Err(BenchError::CsvHeaderMismatch {
                    path: path.display().to_string(),
                    expected: header,
                    found: found.to_string(),
                });
            }
            if !text.ends_with('\n') {
                return Err(BenchError::CsvTruncated {
                    path: path.display().to_string(),
                });
            }
            Ok(false)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(true),
        Err(e) => Err(BenchError::io(format!("read {}", path.display()), &e)),
    }
}

/// An open CSV file whose header is written or verified.
#[derive(Debug)]
struct Csv {
    kind: Kind,
    file: std::fs::File,
    path: PathBuf,
}

impl Csv {
    /// Open (creating if needed) `<results_dir>/<bench>.csv`. Writes the header if the file is new or empty;
    /// refuses to append if the first line differs.
    fn open(results_dir: &Path, kind: Kind) -> Result<Self, BenchError> {
        std::fs::create_dir_all(results_dir).map_err(|e| {
            BenchError::io(
                format!("create results directory {}", results_dir.display()),
                &e,
            )
        })?;
        let path = results_dir.join(format!("{}.csv", kind.name()));
        let mut fresh = header_is_fresh(&path, kind)?;
        let mut file = if fresh && !path.exists() {
            // A new file is created exclusively, so two processes that both found none cannot both write a
            // header: the loser opens the winner's file and checks its header instead.
            match std::fs::OpenOptions::new()
                .create_new(true)
                .append(true)
                .open(&path)
            {
                Ok(f) => f,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    fresh = header_is_fresh(&path, kind)?;
                    Self::open_append(&path)?
                }
                Err(e) => return Err(BenchError::io(format!("create {}", path.display()), &e)),
            }
        } else {
            Self::open_append(&path)?
        };
        if fresh {
            use std::io::Write as _;
            // One write: a kill cannot leave a header without its newline.
            file.write_all(format!("{}\n", kind.header()).as_bytes())
                .map_err(|e| BenchError::io(format!("write header to {}", path.display()), &e))?;
        }
        Ok(Self { kind, file, path })
    }

    fn open_append(path: &Path) -> Result<std::fs::File, BenchError> {
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .map_err(|e| BenchError::io(format!("open {}", path.display()), &e))
    }

    fn append(&mut self, row: &RowBuilder) -> Result<(), BenchError> {
        if row.kind() != self.kind {
            return Err(BenchError::Schema {
                what: format!(
                    "a {}.csv row offered to {}.csv",
                    row.kind().name(),
                    self.kind.name()
                ),
            });
        }
        let mut line = row.line()?;
        line.push('\n');
        use std::io::Write as _;
        // One write of the row and its newline (the file is opened in append mode): a kill between the two
        // halves cannot leave a row without its newline for the next process to glue its row to.
        self.file
            .write_all(line.as_bytes())
            .map_err(|e| BenchError::io(format!("append row to {}", self.path.display()), &e))
    }
}

/// The sink of every row that needs no Criterion proof, and of non-contract `answer` rows.
#[derive(Debug)]
pub struct PlainSink(Csv);

impl PlainSink {
    /// Open `<results_dir>/<kind>.csv`.
    ///
    /// # Errors
    /// [`BenchError::CsvHeaderMismatch`] or [`BenchError::Io`].
    pub fn open(results_dir: &Path, kind: Kind) -> Result<Self, BenchError> {
        Csv::open(results_dir, kind).map(Self)
    }

    /// Append a row. An `answer` row with `contract = 1` is refused: only [`PaperSink`] writes those.
    ///
    /// # Errors
    /// [`BenchError::ContractViolation`] as above; [`BenchError::Schema`] for a missing column or a row of
    /// another CSV; [`BenchError::Io`].
    pub fn append(&mut self, row: &RowBuilder) -> Result<(), BenchError> {
        if self.0.kind == Kind::Bench(Bench::Answer) && row.get("contract") == Some("1") {
            return Err(BenchError::ContractViolation {
                what: "an answer row with contract = 1 needs a contract proof: use PaperSink"
                    .into(),
            });
        }
        self.0.append(row)
    }
}

/// The sink of contract `answer` rows (D37).
#[derive(Debug)]
pub struct PaperSink(Csv);

impl PaperSink {
    /// Open `<results_dir>/answer.csv`.
    ///
    /// # Errors
    /// [`BenchError::CsvHeaderMismatch`] or [`BenchError::Io`].
    pub fn open(results_dir: &Path) -> Result<Self, BenchError> {
        Csv::open(results_dir, Kind::Bench(Bench::Answer)).map(Self)
    }

    /// Append a contract row. Accepted only if the proof says the run met the contract and the row agrees
    /// (`contract = 1`, `non_contract` empty, `path = typed`, `insecure = 0`, and the knob and timing columns
    /// of [`Measured::columns`]).
    ///
    /// # Errors
    /// [`BenchError::ContractViolation`] naming what disagrees; [`BenchError::Schema`]; [`BenchError::Io`].
    pub fn append(&mut self, row: &RowBuilder, proof: &Measured) -> Result<(), BenchError> {
        let viol = |what: &str| BenchError::ContractViolation { what: what.into() };
        if !proof.contract() {
            return Err(viol(&format!(
                "the run is non-contract ({}); it cannot enter the paper sink",
                proof.non_contract().join(";")
            )));
        }
        let expect = [
            ("contract", "1"),
            ("non_contract", ""),
            ("path", "typed"),
            ("insecure", "0"),
        ];
        for (col, want) in expect {
            if row.get(col) != Some(want) {
                return Err(viol(&format!(
                    "column `{col}` is {:?}, a paper row needs {want:?}",
                    row.get(col)
                )));
            }
        }
        // The row is the run the proof vouches for: its knob and timing columns are the proof's, character for
        // character, so a contract proof cannot carry a row with other numbers.
        for (col, want) in proof.columns() {
            if row.get(col) != Some(want.as_str()) {
                return Err(viol(&format!(
                    "column `{col}` is {:?}, the proof's run has {want:?}",
                    row.get(col)
                )));
            }
        }
        self.0.append(row)
    }
}

/// `$KWPIR_RESULTS_DIR`, defaulting to `results/`.
#[must_use]
pub fn results_dir() -> PathBuf {
    resolve_results_dir(std::env::var("KWPIR_RESULTS_DIR").ok().as_deref())
}

fn resolve_results_dir(env_value: Option<&str>) -> PathBuf {
    match env_value {
        Some(v) if !v.is_empty() => PathBuf::from(v),
        _ => PathBuf::from("results"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::measure::Measured;

    #[test]
    fn results_dir_resolution() {
        assert_eq!(resolve_results_dir(Some("/x/y")), PathBuf::from("/x/y"));
        assert_eq!(resolve_results_dir(Some("")), PathBuf::from("results"));
        assert_eq!(resolve_results_dir(None), PathBuf::from("results"));
    }

    #[test]
    fn answer_header_has_the_77_columns_of_09() {
        let h = Kind::Bench(Bench::Answer).header();
        assert_eq!(h.split(',').count(), 77);
        assert!(h.starts_with("bench,recipe,variant,config,schema,table,run_id,git_commit"));
    }

    #[test]
    fn a_row_refuses_unknown_double_and_ill_typed_values() {
        let mut r = RowBuilder::new(Kind::Bench(Bench::Params));
        assert!(matches!(r.set("nope", 1), Err(BenchError::Schema { .. })));
        r.set("m", 5).unwrap();
        assert!(matches!(r.set("m", 6), Err(BenchError::Schema { .. })));
        assert!(matches!(
            r.set("rho", "x"),
            Err(BenchError::CsvField { .. })
        ));
        assert!(matches!(
            r.set("insecure", 2),
            Err(BenchError::CsvField { .. })
        ));
        assert!(matches!(
            r.set("recipe", "a,b"),
            Err(BenchError::CsvField { .. })
        ));
        assert!(matches!(
            r.set("sigma", f64::NAN),
            Err(BenchError::CsvField { .. })
        ));
        let missing = r.line().unwrap_err().to_string();
        assert!(missing.contains("recipe"), "{missing}");
    }

    #[test]
    fn variants_and_expressions_use_semicolons() {
        let mut r = RowBuilder::new(Kind::Bench(Bench::Answer));
        let v: VariantId = "kpir-kvs-f@1024,d4".parse().unwrap();
        r.set_variant("variant", &v).unwrap();
        r.set_expr("adapter", "anylane{eta=4,l0=4}(ribbon{beta=128,f=64})")
            .unwrap();
        assert_eq!(r.get("variant"), Some("kpir-kvs-f@1024;d4"));
        assert_eq!(
            r.get("adapter"),
            Some("anylane{eta=4;l0=4}(ribbon{beta=128;f=64})")
        );
    }

    /// A complete row of `kind`: every column a placeholder of its type, then the given overrides.
    fn full_row(kind: Kind, overrides: &[(&str, &str)]) -> RowBuilder {
        let mut r = RowBuilder::new(kind);
        for c in kind.columns() {
            let v = overrides.iter().find(|(n, _)| *n == c.name).map_or_else(
                || match c.ty {
                    ColType::Str => "x",
                    ColType::Int => "1",
                    ColType::Float => "1.5",
                    ColType::Flag => "0",
                },
                |(_, v)| v,
            );
            r.set(c.name, v).unwrap();
        }
        r
    }

    /// The columns a row must carry to match `proof`, plus the flag columns of a typed, secure contract row.
    fn paper_columns(proof: &Measured) -> Vec<(&'static str, String)> {
        let mut v: Vec<(&'static str, String)> = vec![
            ("contract", "1".into()),
            ("non_contract", String::new()),
            ("path", "typed".into()),
        ];
        v.extend(proof.columns());
        v
    }

    fn row_with(kind: Kind, cols: &[(&'static str, String)]) -> RowBuilder {
        let borrowed: Vec<(&str, &str)> = cols.iter().map(|(n, v)| (*n, v.as_str())).collect();
        full_row(kind, &borrowed)
    }

    #[test]
    fn a_row_with_other_numbers_than_its_proof_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let answer = Kind::Bench(Bench::Answer);
        let good = Measured::fake_for_tests(true);
        let mut paper = PaperSink::open(dir.path()).unwrap();
        // Each knob and timing column, changed alone, is refused and names the column.
        for (col, _) in good.columns() {
            let mut cols = paper_columns(&good);
            for c in &mut cols {
                if c.0 == col {
                    c.1 = "12345".into();
                }
            }
            let err = paper
                .append(&row_with(answer, &cols), &good)
                .unwrap_err()
                .to_string();
            assert!(err.contains(&format!("`{col}`")), "{col}: {err}");
        }
        assert!(
            !std::fs::read_to_string(dir.path().join("answer.csv"))
                .unwrap()
                .contains("12345")
        );
        paper
            .append(&row_with(answer, &paper_columns(&good)), &good)
            .unwrap();
    }

    #[test]
    fn only_a_contract_proof_lets_a_contract_row_into_the_paper_sink() {
        let dir = tempfile::tempdir().unwrap();
        let answer = Kind::Bench(Bench::Answer);
        let good = Measured::fake_for_tests(true);
        let contract_row = row_with(answer, &paper_columns(&good));
        // The plain sink refuses a row that claims the contract without a proof.
        let mut plain = PlainSink::open(dir.path(), answer).unwrap();
        assert!(matches!(
            plain.append(&contract_row),
            Err(BenchError::ContractViolation { .. })
        ));
        // The paper sink refuses a non-contract proof, and a proof that the row contradicts ...
        let mut paper = PaperSink::open(dir.path()).unwrap();
        let bad = Measured::fake_for_tests(false);
        assert!(matches!(
            paper.append(&contract_row, &bad),
            Err(BenchError::ContractViolation { .. })
        ));
        let non_contract_row = full_row(answer, &[("contract", "0"), ("non_contract", "samples")]);
        assert!(matches!(
            paper.append(&non_contract_row, &good),
            Err(BenchError::ContractViolation { .. })
        ));
        let insecure_row = full_row(
            answer,
            &[
                ("contract", "1"),
                ("non_contract", ""),
                ("path", "typed"),
                ("insecure", "1"),
            ],
        );
        assert!(matches!(
            paper.append(&insecure_row, &good),
            Err(BenchError::ContractViolation { .. })
        ));
        let dyn_row = full_row(
            answer,
            &[("contract", "1"), ("non_contract", ""), ("path", "dyn")],
        );
        assert!(matches!(
            paper.append(&dyn_row, &good),
            Err(BenchError::ContractViolation { .. })
        ));
        // ... and takes the matching row.
        paper.append(&contract_row, &good).unwrap();
        // A non-contract row goes through the plain sink.
        plain.append(&non_contract_row).unwrap();
        let text = std::fs::read_to_string(dir.path().join("answer.csv")).unwrap();
        assert_eq!(text.lines().count(), 3, "header + two rows");
        // Other benches write contract = 1 rows (analytic params, three-trial setups) through the plain sink.
        let mut params = PlainSink::open(dir.path(), Kind::Bench(Bench::Params)).unwrap();
        params
            .append(&full_row(Kind::Bench(Bench::Params), &[("contract", "1")]))
            .unwrap();
    }

    #[test]
    fn a_changed_header_is_refused_and_rows_of_another_csv_too() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("answer.csv"), "a,b,c\n1,2,3\n").unwrap();
        let err = PlainSink::open(dir.path(), Kind::Bench(Bench::Answer)).unwrap_err();
        assert!(matches!(err, BenchError::CsvHeaderMismatch { .. }), "{err}");
        let err = PaperSink::open(dir.path()).unwrap_err();
        assert!(matches!(err, BenchError::CsvHeaderMismatch { .. }));
        let mut ok = PlainSink::open(dir.path(), Kind::Appb).unwrap();
        let wrong = full_row(Kind::Bench(Bench::Params), &[]);
        assert!(matches!(ok.append(&wrong), Err(BenchError::Schema { .. })));
    }

    #[test]
    fn provenance_with_a_comma_or_newline_is_refused_up_front() {
        let mut meta = RunMeta::from_lookup(|_| None, 0);
        assert!(check_meta(&meta, "t2").is_ok());
        meta.rustflags = "-Ctarget-feature=+avx2,+fma".into();
        let e = check_meta(&meta, "t2").unwrap_err().to_string();
        assert!(e.contains("KWPIR_RUSTFLAGS"), "{e}");
        meta.rustflags = "none".into();
        meta.run_id = "a\nb".into();
        assert!(check_meta(&meta, "t2").is_err());
        meta.run_id = "ok".into();
        assert!(check_meta(&meta, "dev,x").is_err());
    }

    #[test]
    fn a_file_that_does_not_end_in_a_newline_is_refused_before_the_next_row() {
        let dir = tempfile::tempdir().unwrap();
        let answer = Kind::Bench(Bench::Answer);
        let path = dir.path().join("answer.csv");
        // A killed writer: the header, then half a row.
        std::fs::write(&path, format!("{}\nhalf,a,row", answer.header())).unwrap();
        assert!(matches!(
            preflight(dir.path(), answer),
            Err(BenchError::CsvTruncated { .. })
        ));
        assert!(matches!(
            PlainSink::open(dir.path(), answer),
            Err(BenchError::CsvTruncated { .. })
        ));
        assert!(matches!(
            PaperSink::open(dir.path()),
            Err(BenchError::CsvTruncated { .. })
        ));
        // Nothing was appended to it.
        assert!(
            std::fs::read_to_string(&path)
                .unwrap()
                .ends_with("half,a,row")
        );
        // A header with its newline is fine, and so is a header-only file written by this code.
        std::fs::write(&path, format!("{}\n", answer.header())).unwrap();
        preflight(dir.path(), answer).unwrap();
        // A header written by this code ends in a newline and a row is one line.
        let fresh = tempfile::tempdir().unwrap();
        let mut sink = PlainSink::open(fresh.path(), Kind::Bench(Bench::Params)).unwrap();
        sink.append(&full_row(Kind::Bench(Bench::Params), &[]))
            .unwrap();
        let text = std::fs::read_to_string(fresh.path().join("params.csv")).unwrap();
        assert!(text.ends_with('\n'));
        assert_eq!(text.lines().count(), 2);
        // A second open of that file finds the header and writes no second one.
        let mut again = PlainSink::open(fresh.path(), Kind::Bench(Bench::Params)).unwrap();
        again
            .append(&full_row(Kind::Bench(Bench::Params), &[]))
            .unwrap();
        let text = std::fs::read_to_string(fresh.path().join("params.csv")).unwrap();
        assert_eq!(text.lines().count(), 3);
    }

    #[test]
    fn preflight_checks_an_existing_header_and_creates_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let answer = Kind::Bench(Bench::Answer);
        preflight(dir.path(), answer).unwrap();
        assert!(
            !dir.path().join("answer.csv").exists(),
            "nothing is created"
        );
        std::fs::write(dir.path().join("answer.csv"), "a,b,c\n1,2,3\n").unwrap();
        assert!(matches!(
            preflight(dir.path(), answer),
            Err(BenchError::CsvHeaderMismatch { .. })
        ));
        std::fs::write(
            dir.path().join("answer.csv"),
            format!("{}\n", answer.header()),
        )
        .unwrap();
        preflight(dir.path(), answer).unwrap();
    }

    #[test]
    fn appb_schema_has_the_provenance_first() {
        let h = Kind::Appb.header();
        assert!(h.starts_with("bench,recipe,variant"));
        assert!(h.ends_with("wall_s,jobs"));
    }
}
