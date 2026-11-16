//! `keyword-pir-bench list`: the recipes and their variants, as a table, as JSON, or as bash arrays for
//! `scripts/lib.sh` (D36: the shell reads the recipes through this command and mirrors nothing).

use keyword_pir_recipe::Sweep;
use serde_json::json;

use crate::catalog::{Catalog, T2_EXCLUDE, Variant};
use crate::error::BenchError;

/// The output format of `list`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// Aligned text, one variant per line.
    Table,
    /// A JSON array.
    Json,
    /// Bash 3.2 array assignments and nothing else.
    Sh,
}

/// The variant lists the reproduce script runs (`REPRODUCIBILITY.md`, section 3).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lists {
    /// Table II: 23 variants on VM A (21 before D113).
    pub t2: Vec<String>,
    /// Table III: 12 variants on VM B.
    pub t3: Vec<String>,
    /// Setup times: 4 variants.
    pub setup: Vec<String>,
    /// Dev recipes that need no feature (`dev-s`, `dev-f`).
    pub dev: Vec<String>,
    /// MockPir smoke recipes (feature `mock`).
    pub mock: Vec<String>,
    /// Base ids of the paper keyword recipes.
    pub paper_recipes: Vec<String>,
}

fn names(v: &[Variant]) -> Vec<String> {
    v.iter().map(|x| x.id.to_string()).collect()
}

/// Compute the lists from the recipes.
///
/// # Errors
/// [`BenchError::Recipe`] / [`BenchError::UnknownRecipe`] if a recipe does not resolve.
pub fn lists(c: &Catalog) -> Result<Lists, BenchError> {
    let mut l = Lists::default();
    for (i, e) in c.entries().iter().enumerate() {
        let vs = c.variants_of(i)?;
        let Some(first) = vs.first() else { continue };
        let tags = &first.resolved.tags;
        let has = |t: &str| tags.iter().any(|x| x == t);
        if first.resolved.sweep.is_some() {
            if let Some(Sweep::Setup(s)) = &first.resolved.sweep {
                for r in &s.recipes {
                    for vb in &s.value_bytes {
                        l.setup.push(format!("{r}@{vb}"));
                    }
                }
            }
            continue;
        }
        if has("paper") {
            l.paper_recipes.push(e.recipe.base_id().to_string());
        }
        if has("table2") {
            l.t2.extend(names(&vs).into_iter().filter(|v| v != T2_EXCLUDE));
        }
        if has("table3") {
            l.t3.extend(names(&vs));
        }
        if has("dev") && !has("mock") {
            l.dev.extend(names(&vs));
        }
        if has("mock") {
            l.mock.extend(names(&vs));
        }
    }
    Ok(l)
}

fn array(name: &str, items: &[String]) -> String {
    format!("{name}=({})\n", items.join(" "))
}

/// The `sh` format: nothing but array assignments.
#[must_use]
pub fn render_sh(l: &Lists) -> String {
    let mut s = String::new();
    s.push_str(&array("KWPIR_T2_VARIANTS", &l.t2));
    s.push_str(&array("KWPIR_T3_VARIANTS", &l.t3));
    s.push_str(&array("KWPIR_SETUP_VARIANTS", &l.setup));
    s.push_str(&array("KWPIR_DEV_VARIANTS", &l.dev));
    s.push_str(&array("KWPIR_MOCK_VARIANTS", &l.mock));
    s.push_str(&array("KWPIR_PAPER_RECIPES", &l.paper_recipes));
    s
}

/// Render `list` in `format`.
///
/// # Errors
/// As [`lists`].
pub fn render(c: &Catalog, format: Format) -> Result<String, BenchError> {
    if format == Format::Sh {
        return Ok(render_sh(&lists(c)?));
    }
    let mut rows = Vec::new();
    for (i, _) in c.entries().iter().enumerate() {
        for v in c.variants_of(i)? {
            let r = &v.resolved;
            rows.push((
                v.id.to_string(),
                r.construction.map_or("sweep", |k| k.as_str()).to_string(),
                r.pir.as_ref().map_or("-", |p| p.kind.as_str()).to_string(),
                r.canonical_expr().unwrap_or_else(|| "-".into()),
                r.store.m,
                r.store.value_bytes,
                keyword_pir_zoo::has_arm(r),
                r.tags.clone(),
                r.tables.clone(),
                r.expect_failure.clone(),
            ));
        }
    }
    match format {
        Format::Json => {
            let v: Vec<_> = rows
                .iter()
                .map(|(id, cons, pir, expr, m, vb, arm, tags, tables, ef)| {
                    json!({
                        "variant": id, "construction": cons, "pir": pir, "adapter": expr,
                        "m": m, "value_bytes": vb, "typed_arm": arm, "tags": tags,
                        "tables": tables, "expect_failure": ef,
                    })
                })
                .collect();
            serde_json::to_string_pretty(&v)
                .map(|mut s| {
                    s.push('\n');
                    s
                })
                .map_err(|e| BenchError::Recipe {
                    message: e.to_string(),
                })
        }
        _ => {
            let w = rows.iter().map(|r| r.0.len()).max().unwrap_or(0);
            let mut out = String::new();
            for (id, cons, pir, expr, m, vb, arm, tags, _, ef) in &rows {
                let vb = vb.map_or("-".to_string(), |x| x.to_string());
                let arm = if *arm { "typed" } else { "-" };
                let ef = ef
                    .as_deref()
                    .map_or(String::new(), |c| format!(" expect-failure={c}"));
                out.push_str(&format!(
                    "{id:<w$}  {cons:<11} {pir:<6} m={m} vb={vb} {arm:<5} [{}]{ef}  {expr}\n",
                    tags.join(",")
                ));
            }
            Ok(out)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The counts of `REPRODUCIBILITY.md` section 3 (Table II grown by D113): 23 Table II, 12 Table III and 4 setup variants.
    #[test]
    fn the_lists_have_the_counts_of_the_paper_run() {
        let l = lists(&Catalog::load(None).unwrap()).unwrap();
        assert_eq!(l.t2.len(), 23, "{:?}", l.t2);
        assert_eq!(l.t3.len(), 12, "{:?}", l.t3);
        assert_eq!(l.setup.len(), 4);
        assert!(l.t2.contains(&"lanepir-s@1024".to_string()));
        assert!(!l.t2.contains(&"lanepir-f@1024".to_string()));
        assert!(l.t2.contains(&"kpir-kvs-f@1024,d4".to_string()));
        assert_eq!(l.dev, ["dev-f", "dev-s"].map(|x| format!("{x}@32")));
        assert_eq!(l.mock.len(), 4);
        assert!(!l.paper_recipes.iter().any(|r| r == "ibff-hom-s"));
    }

    #[test]
    fn sh_is_only_array_assignments() {
        let l = lists(&Catalog::load(None).unwrap()).unwrap();
        let sh = render_sh(&l);
        assert_eq!(sh.lines().count(), 6);
        for line in sh.lines() {
            assert!(line.starts_with("KWPIR_") && line.ends_with(')'), "{line}");
            assert!(line.contains("=("));
        }
    }

    #[test]
    fn table_and_json_list_every_variant() {
        let c = Catalog::load(None).unwrap();
        let table = render(&c, Format::Table).unwrap();
        assert!(table.contains("ibff-hom-s@256,d3"));
        assert!(table.contains("expect-failure=E-ALIGN"));
        let json: serde_json::Value =
            serde_json::from_str(&render(&c, Format::Json).unwrap()).unwrap();
        let arr = json.as_array().unwrap();
        assert_eq!(arr.len(), table.lines().count());
        assert!(arr.iter().all(|x| x["variant"].is_string()));
    }
}
