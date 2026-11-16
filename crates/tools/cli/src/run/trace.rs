//! `trace`: the adapter tree and the construction trace of one key.

use super::job::*;
use super::scheme::*;
use super::sidecar::*;
use super::store::*;
use crate::args::{TRACE_DEFAULT_M, TraceArgs, TraceFormat};
use crate::{CmdResult, Ctx, Failure, Output};
use keyword_pir_catalogue::{AdapterValue, assemble_adapter, to_registry_expr};
use keyword_pir_core::rand_core::SeedableRng;
use keyword_pir_core::{BuildCtx, PayloadCodec, PlainSpace};
use keyword_pir_erased::TraceTree;
use keyword_pir_recipe::ResolvedRecipe;
use keyword_pir_registry::Registry;
use keyword_pir_zoo::SyntheticKv;
use rand_chacha::ChaCha20Rng;
use serde_json::{Map, Value, json};
use std::fmt::Write as _;

pub(super) fn trace_scheme<S: Scheme>(
    s: &S,
    r: &ResolvedRecipe,
    store: &SyntheticKv,
    key: &[u8],
    server: bool,
) -> Result<TraceTree, Failure> {
    let mut ctx = BuildCtx::new(r.seed.clone());
    let mut rng = ChaCha20Rng::seed_from_u64(TRACE_RNG_SEED);
    let b = s.setup(store, &mut ctx, &mut rng)?;
    let mut tree = s.describe(&b.pp, server.then_some(&b.db), key)?;
    let c = s.cost(&b.pp)?;
    tree = tree
        .field("n_cells", c.n_cells)
        .field("expansion", format!("{:.4}", c.expansion));
    Ok(tree)
}

/// The adapter alone, built with the recipe's seed: where the key's probes land, and what the client decodes.
fn adapter_tree(
    reg: &Registry,
    r: &ResolvedRecipe,
    store: &SyntheticKv,
    key: &[u8],
    server: bool,
) -> Result<TraceTree, Failure> {
    let expr = to_registry_expr(
        r.adapter
            .as_ref()
            .ok_or_else(|| Failure::usage("a sweep has no adapter"))?,
    )?;
    let value = assemble_adapter(reg, &expr).map_err(|e| Failure::incompatible(e.to_string()))?;
    let p = r
        .pir
        .as_ref()
        .ok_or_else(|| Failure::usage("a sweep has no PIR"))?;
    let space = PlainSpace::pow2(p.kappa)?;
    let vb = r.store.value_bytes.unwrap_or(0);
    let ctx = BuildCtx::new(r.seed.clone());
    match value {
        AdapterValue::Probe(a) => {
            use keyword_pir_core::Adapter;
            let codec = PayloadCodec::new(a.fingerprint_bits(), vb, space)?;
            let mut child = ctx.child(keyword_pir_core::seed::labels::ADAPTER);
            let enc = a.erased().encode(store, &codec, &mut child)?;
            let geo = a.erased().geometry(&enc.public)?;
            let mut probes = Vec::new();
            a.erased().locate(&enc.public, key, &mut probes)?;
            let mut t = TraceTree::new("adapter (alone, the recipe's seed)")
                .field("name", a.erased().name())
                .field("probes", probes.len())
                .field("parts", geo.part_lens.len())
                .field("cell_width_elements", geo.cell_width)
                .field("capabilities", a.caps().names().join(","));
            let mut coeffs = vec![0u16; probes.len()];
            let sums = a
                .caps()
                .contains(keyword_pir_erased::AdapterCaps::SUM_DECODE)
                && a.erased()
                    .coefficients(&enc.public, key, &mut coeffs)
                    .is_ok();
            for (j, pr) in probes.iter().enumerate() {
                let len = geo.part_lens.get(pr.part as usize).copied().unwrap_or(0);
                let mut c = TraceTree::new(format!("probe {j}"))
                    .field("part", pr.part)
                    .field("position", pr.pos)
                    .field("part_cells", len);
                if sums {
                    c = c.field("decode_coefficient", coeffs[j]);
                }
                t = t.child(c);
            }
            if server {
                t = t.field("server_cells", geo.part_lens.iter().sum::<u64>());
            }
            Ok(t)
        }
        AdapterValue::Linear(l) => {
            use keyword_pir_core::LinearAdapter;
            let codec = PayloadCodec::new(l.fingerprint_bits(), vb, space)?;
            let mut child = ctx.child(keyword_pir_core::seed::labels::ADAPTER);
            let enc = l.erased().encode(store, &codec, &mut child)?;
            let g = l.erased().geometry(&enc.public)?;
            let q = l.erased().locate(&enc.public, key)?;
            let support = match &q {
                keyword_pir_core::QueryVector::Unit(row) => format!("unit vector at row {row}"),
                keyword_pir_core::QueryVector::Sparse(v) => format!("sparse, {} rows", v.len()),
                keyword_pir_core::QueryVector::Dense(v) => {
                    format!("dense, {} coefficients", v.len())
                }
                _ => "unknown".to_string(),
            };
            let mut t = TraceTree::new("adapter (alone, the recipe's seed)")
                .field("name", l.erased().name())
                .field("rows", g.rows)
                .field("lanes", g.lanes)
                .field("cell_width_elements", g.cell_width)
                .field("query_vector", support);
            if let keyword_pir_core::QueryVector::Unit(row) = q {
                t = t.child(TraceTree::new("query support").field("row", row));
            }
            if server {
                t = t.field(
                    "server_matrix_elements",
                    u64::from(g.rows) * u64::from(g.lanes) * u64::from(g.cell_width),
                );
            }
            Ok(t)
        }
        AdapterValue::Lane(..) => Err(Failure::usage("a bare lane structure is not a composition")),
    }
}

fn tree_json(t: &TraceTree) -> Value {
    let mut fields = Map::new();
    for (k, v) in &t.fields {
        fields.insert(k.clone(), Value::String(v.clone()));
    }
    json!({
        "node": t.node,
        "fields": fields,
        "children": t.children.iter().map(tree_json).collect::<Vec<_>>(),
    })
}

fn tree_ascii(t: &TraceTree, depth: usize, out: &mut String) {
    let pad = "  ".repeat(depth);
    let _ = writeln!(out, "{pad}{}", t.node);
    for (k, v) in &t.fields {
        let _ = writeln!(out, "{pad}  {k}: {v}");
    }
    for c in &t.children {
        tree_ascii(c, depth + 1, out);
    }
}

/// `trace`.
///
/// # Errors
/// A [`Failure`] with its exit code: usage (4) for a bad argument, incompatible (2) for a refused combination, internal (1) otherwise.
pub fn trace(ctx: &Ctx, a: &TraceArgs) -> CmdResult {
    let key = parse_key(&a.key)?;
    let r = prepare(
        ctx,
        &a.variant,
        a.m,
        Some(TRACE_DEFAULT_M),
        a.allow_insecure,
    )?;
    let store = synthetic_store(&r)?;
    let job = Job::Trace {
        recipe: &r,
        store: &store,
        key: &key,
        server: a.server,
    };
    let Done::Trace(mut tree) = execute_job(&ctx.reg, &r, &job)? else {
        return Err(Failure::internal("trace produced a run"));
    };
    let adapter = adapter_tree(&ctx.reg, &r, &store, &key, a.server)?;
    tree.children.push(adapter);
    let present = store_has(&store, &key);
    tree.fields
        .push(("key_in_store".to_string(), present.to_string()));
    let text = match a.format {
        TraceFormat::Json => format!(
            "{}\n",
            serde_json::to_string_pretty(&tree_json(&tree)).unwrap_or_default()
        ),
        TraceFormat::Ascii => {
            let mut s = String::new();
            tree_ascii(&tree, 0, &mut s);
            s
        }
    };
    Ok(Output::ok(text))
}

fn store_has(store: &SyntheticKv, key: &[u8]) -> bool {
    store.index_of(key).is_some()
}
