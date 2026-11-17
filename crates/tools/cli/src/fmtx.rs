//! Small text helpers: aligned tables, Markdown tables, and the names of capability flags.
use keyword_pir_core::Caps;
use keyword_pir_registry::{
    AdapterCaps, AdapterShape, DecodeKind, ParamDefault, ParamSpec, ParamTy, PpRClass, ProbeRule,
    ShapeSupport, TauRule,
};

/// Left-aligned columns separated by two spaces, trailing blanks trimmed, one line per row.
pub fn table(header: &[&str], rows: &[Vec<String>]) -> String {
    let cols = header.len();
    let mut width: Vec<usize> = header.iter().map(|h| h.chars().count()).collect();
    for r in rows {
        for (i, c) in r.iter().enumerate().take(cols) {
            width[i] = width[i].max(c.chars().count());
        }
    }
    let line = |cells: &[String]| {
        let mut s = String::new();
        for (i, c) in cells.iter().enumerate().take(cols) {
            if i > 0 {
                s.push_str("  ");
            }
            s.push_str(c);
            if i + 1 < cols {
                for _ in c.chars().count()..width[i] {
                    s.push(' ');
                }
            }
        }
        s.trim_end().to_string()
    };
    let mut out = String::new();
    out.push_str(&line(
        &header.iter().map(ToString::to_string).collect::<Vec<_>>(),
    ));
    out.push('\n');
    for r in rows {
        out.push_str(&line(r));
        out.push('\n');
    }
    out
}

/// A Markdown table; `|` inside a cell is escaped.
#[must_use]
pub fn md_table(header: &[&str], rows: &[Vec<String>]) -> String {
    let esc = |s: &str| s.replace('|', "\\|");
    let mut out = String::new();
    out.push_str(&format!("| {} |\n", header.join(" | ")));
    out.push_str(&format!("|{}|\n", vec!["---"; header.len()].join("|")));
    for r in rows {
        let cells: Vec<String> = r.iter().map(|c| esc(c)).collect();
        out.push_str(&format!("| {} |\n", cells.join(" | ")));
    }
    out
}

const PIR_CAPS: [(Caps, &str); 7] = [
    (Caps::ADDITIVE, "additive"),
    (Caps::LINEAR_ANSWER, "linear-answer"),
    (Caps::SAME_SLOT_MERGE, "same-slot-merge"),
    (Caps::HINTLESS, "hintless"),
    (Caps::STATEFUL_CLIENT, "stateful-client"),
    (Caps::MULTI_SERVER, "multi-server"),
    (Caps::CLIENT_KEYS, "client-keys"),
];

/// The names of the PIR capability flags.
#[must_use]
pub fn pir_caps(c: Caps) -> Vec<&'static str> {
    PIR_CAPS
        .into_iter()
        .filter(|(f, _)| c.contains(*f))
        .map(|(_, n)| n)
        .collect()
}

/// Every capability name that `list --caps` accepts: the PIR flags, then the adapter flags.
#[must_use]
pub fn all_cap_names() -> Vec<&'static str> {
    PIR_CAPS
        .into_iter()
        .map(|(_, n)| n)
        .chain(AdapterCaps::all_names())
        .collect()
}

/// The names of the adapter capability flags.
#[must_use]
pub fn adapter_caps(c: AdapterCaps) -> Vec<&'static str> {
    c.names()
}

/// The matrix shapes a PIR serves well.
#[must_use]
pub fn serves(s: ShapeSupport) -> Vec<&'static str> {
    [
        (ShapeSupport::TALL, "tall"),
        (ShapeSupport::SQUARE, "square"),
        (ShapeSupport::WIDE, "wide"),
    ]
    .into_iter()
    .filter(|(f, _)| s.contains(*f))
    .map(|(_, n)| n)
    .collect()
}

/// A shape.
#[must_use]
pub fn shape(s: AdapterShape) -> &'static str {
    match s {
        AdapterShape::Probe => "probe",
        AdapterShape::Linear => "linear",
        AdapterShape::LaneStructure => "lane-structure",
    }
}

/// A decode kind.
#[must_use]
pub fn decode(d: DecodeKind) -> &'static str {
    match d {
        DecodeKind::Pick => "pick",
        DecodeKind::Sum => "sum",
        DecodeKind::LaneSumPick => "lane-sum-pick",
    }
}

/// What `pp_R` holds.
#[must_use]
pub fn pp_r(p: PpRClass) -> String {
    match p {
        PpRClass::Seeds => "seeds".into(),
        PpRClass::SeedsPlusInts => "seeds and integers".into(),
        PpRClass::Map { bits_per_key } => format!("a map, about {bits_per_key} bits per key"),
    }
}

/// Probes per key, as a rule.
#[must_use]
pub fn probes(p: ProbeRule) -> String {
    match p {
        ProbeRule::Fixed(n) => n.to_string(),
        ProbeRule::Param(name) => name.to_string(),
        ProbeRule::Formula(text, _) => text.to_string(),
    }
}

/// The segment length, as a rule.
#[must_use]
pub fn tau(t: TauRule) -> String {
    match t {
        TauRule::Const(c) => c.to_string(),
        TauRule::Formula(text, _) => text.to_string(),
        TauRule::NotWindowed => "-".to_string(),
    }
}

/// A parameter's type.
#[must_use]
pub fn param_ty(t: ParamTy) -> &'static str {
    match t {
        ParamTy::Int => "int",
        ParamTy::Float => "float",
        ParamTy::Bool => "bool",
        ParamTy::Str => "string",
    }
}

/// A parameter's default.
#[must_use]
pub fn param_default(d: ParamDefault) -> String {
    match d {
        ParamDefault::Required => "required".into(),
        ParamDefault::Int(v) => v.to_string(),
        ParamDefault::Float(v) => v.to_string(),
        ParamDefault::Bool(v) => v.to_string(),
        ParamDefault::Str(v) => v.to_string(),
    }
}

/// The rows of a parameter table: name, type, default, range, doc.
#[must_use]
pub fn param_rows(specs: &[ParamSpec]) -> Vec<Vec<String>> {
    specs
        .iter()
        .map(|p| {
            vec![
                p.name.to_string(),
                param_ty(p.ty).to_string(),
                param_default(p.default),
                p.range
                    .map_or("-".to_string(), |(lo, hi)| format!("{lo}..={hi}")),
                p.doc.to_string(),
            ]
        })
        .collect()
}

/// The comma list of names, or `-`.
#[must_use]
pub fn names(v: &[&str]) -> String {
    if v.is_empty() {
        "-".to_string()
    } else {
        v.join(",")
    }
}
