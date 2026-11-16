//! Reading the CSVs and pins, [`load`], [`run`], [`write`] and [`drift_only`].

use super::*;
use std::path::{Path, PathBuf};

fn read_csv(path: &Path, errors: &mut Vec<(String, String)>) -> Option<Csv> {
    let name = path.display().to_string();
    match std::fs::read_to_string(path) {
        Err(e) => {
            if path.exists() {
                errors.push((name, e.to_string()));
            }
            None
        }
        Ok(text) => match Csv::parse(&name, &text) {
            Ok(c) => Some(c),
            Err(e) => {
                errors.push((name, e.to_string()));
                None
            }
        },
    }
}

/// The pins of recipe texts `(stem, text)` as variant ids.
fn pins_of(
    texts: impl IntoIterator<Item = (String, String, String)>,
    errors: &mut Vec<(String, String)>,
) -> Pins {
    let mut pins = Pins::new();
    for (stem, text, name) in texts {
        match keyword_pir_recipe::pins::read_pins(&text) {
            Err(e) => errors.push((name, e.to_string())),
            Ok(map) => {
                for (key, table) in map {
                    if !table.is_empty() {
                        pins.insert(format!("{stem}@{key}"), table);
                    }
                }
            }
        }
    }
    pins
}

/// Read the pins of every `recipes/*.toml` into variant ids; a directory that
/// cannot be listed is an error, not an empty pin set.
fn read_pins(dir: &Path, errors: &mut Vec<(String, String)>) -> Pins {
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) => {
            errors.push((dir.display().to_string(), e.to_string()));
            return Pins::new();
        }
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "toml"))
        .collect();
    files.sort();
    let mut texts = Vec::new();
    for f in files {
        let Some(stem) = f.file_stem().and_then(|s| s.to_str()).map(String::from) else {
            continue;
        };
        match std::fs::read_to_string(&f) {
            Err(e) => errors.push((f.display().to_string(), e.to_string())),
            Ok(text) => texts.push((stem, text, f.display().to_string())),
        }
    }
    pins_of(texts, errors)
}

/// The pins of the recipes embedded in the binary.
fn embedded_pins(errors: &mut Vec<(String, String)>) -> Pins {
    pins_of(
        keyword_pir_zoo::EMBEDDED.iter().map(|(stem, text)| {
            (
                (*stem).to_string(),
                (*text).to_string(),
                format!("embedded recipe {stem}"),
            )
        }),
        errors,
    )
}

fn external_of(b: &Path, errors: &mut Vec<(String, String)>) -> External {
    External {
        ikpir: read_csv(
            &b.join("ikpir/ikpir-server/ikpir_headtohead_server_answer.csv"),
            errors,
        ),
        kpir_index: read_csv(&b.join("kpir/kpir-index/kpir_headtohead.csv"), errors),
        chalamet: read_csv(&b.join("chalamet/chalamet_server_answer.csv"), errors),
        provenance: read_csv(&b.join("baselines_provenance.csv"), errors),
    }
}

/// The rows of `answer.csv` of every directory; a directory without the file is an error.
fn read_answers(dirs: &[PathBuf], errors: &mut Vec<(String, String)>) -> Vec<Rec> {
    let mut rows = Vec::new();
    for d in dirs {
        let p = d.join("answer.csv");
        if !p.exists() {
            errors.push((p.display().to_string(), "no such file".to_string()));
        }
        rows.extend(read_csv(&p, errors).map(|c| c.rows).unwrap_or_default());
    }
    rows
}

/// Read the inputs named by `opts`. A file that is absent is "not run"; a file
/// that exists but cannot be read or parsed becomes a [`ReportInput::load_errors`]
/// entry (rendered as `error reading <file>`, failing `--verify`). A `--setup-from`
/// directory without `setup.csv` is an error.
pub fn load(opts: &ReportOptions) -> ReportInput {
    let mut errors = Vec::new();
    let rows = |path: PathBuf, errors: &mut Vec<(String, String)>| -> Vec<Rec> {
        read_csv(&path, errors).map(|c| c.rows).unwrap_or_default()
    };
    let dirs = opts.answer_dirs();
    let answer = (!dirs.is_empty()).then(|| read_answers(&dirs, &mut errors));
    let mut setup = Vec::new();
    for d in opts.setup_dirs() {
        let p = d.join("setup.csv");
        if !opts.setup_from.is_empty() && !p.exists() {
            errors.push((p.display().to_string(), "no such file".to_string()));
        }
        setup.extend(rows(p, &mut errors));
    }
    let params = rows(opts.params_dir().join("params.csv"), &mut errors);
    let expansion = rows(opts.expansion_dir().join("expansion.csv"), &mut errors);
    let appb = rows(opts.expansion_dir().join("appb.csv"), &mut errors);
    let external = external_of(&opts.baselines_dir(), &mut errors);
    let pins = match &opts.recipes_dir {
        Some(d) if !opts.dev && d.is_dir() => read_pins(d, &mut errors),
        Some(_) if !opts.dev => embedded_pins(&mut errors),
        _ => Pins::new(),
    };
    let figure_baseline = opts
        .figure_baseline
        .as_ref()
        .and_then(|p| read_csv(p, &mut errors));
    let paper_mismatch = opts.paper.as_ref().and_then(|p| match std::fs::read(p) {
        Err(e) => {
            errors.push((p.display().to_string(), e.to_string()));
            None
        }
        Ok(bytes) => ids::check_paper(&bytes).err(),
    });
    ReportInput {
        answer,
        setup,
        params,
        expansion,
        appb,
        external,
        pins,
        figure_baseline,
        paper_mismatch,
        load_errors: errors,
    }
}

/// Read the inputs and generate the report.
pub fn run(opts: &ReportOptions) -> Report {
    generate(&load(opts), opts)
}

/// Write every file of the report under `dir`.
///
/// # Errors
/// [`ReportError::Io`] if a directory or file cannot be written.
pub fn write(report: &Report, dir: &Path) -> Result<(), ReportError> {
    for (name, text) in &report.files {
        let path = dir.join(name);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| ReportError::Io(format!("{}: {e}", parent.display())))?;
        }
        std::fs::write(&path, text)
            .map_err(|e| ReportError::Io(format!("{}: {e}", path.display())))?;
    }
    Ok(())
}

/// Compute only the drift table (the `drift` subcommand): the native rows of the
/// answer directories (`table2_from` and `table3_from`, else `results_dir`) against
/// the `baselines/` directory. Writes nothing.
///
/// The check is strict: a file that cannot be read, an answer directory without
/// `answer.csv` and a run in which nothing was compared are [`Severity::Fail`]
/// issues of the returned table, so the subcommand cannot pass on an empty input.
pub fn drift_only(opts: &ReportOptions) -> (DriftTable, Vec<(String, String)>) {
    let mut errors = Vec::new();
    let mut dirs = opts.answer_dirs();
    if dirs.is_empty() {
        dirs.push(opts.results_dir.clone());
    }
    let rows = read_answers(&dirs, &mut errors);
    let tags: &[&str] = if opts.dev { &["dev"] } else { &["t2", "t3"] };
    let sel = select::select_with(&rows, tags, "answer", "answer.csv", opts.dev);
    let external = external_of(&opts.baselines_dir(), &mut errors);
    let mut table = drift::compute(&sel, &external, opts.session);
    for (f, e) in &errors {
        table.issues.push(Issue::new(
            Severity::Fail,
            IssueKind::BadCsv,
            format!("error reading {f}: {e}"),
        ));
    }
    if table.compared() == 0 {
        table.issues.push(Issue::new(
            Severity::Fail,
            IssueKind::MissingRow,
            "drift: nothing was compared (no native row has an external twin)".to_string(),
        ));
    }
    (table, errors)
}
