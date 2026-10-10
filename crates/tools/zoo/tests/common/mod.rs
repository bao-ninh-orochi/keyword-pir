//! Shared helpers of the zoo tests: a deterministic key-value source, the toy scale and the end-to-end visitor.
#![allow(dead_code)]

use keyword_pir_core::rand_core::SeedableRng;
use keyword_pir_core::{BuildCtx, KvSource, Result, StoreShape, VecKv, Wire};
use keyword_pir_recipe::{Recipe, ResolvedRecipe};
use keyword_pir_zoo::{ArmInfo, BenchKeyword, KeywordVisitor};
use rand_chacha::ChaCha20Rng;

/// Present key `i` of the toy store.
pub fn key(i: usize) -> Vec<u8> {
    (i as u64).to_le_bytes().to_vec()
}

/// An absent key.
pub fn absent(j: usize) -> Vec<u8> {
    (0x8000_0000_0000_0000u64 + j as u64).to_le_bytes().to_vec()
}

/// Value `i` of the toy store.
pub fn value(i: usize, len: usize) -> Vec<u8> {
    let mut x = (i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 24) as u8
        })
        .collect()
}

/// A store of `m` pairs.
pub fn store(m: usize, value_bytes: usize) -> VecKv {
    VecKv::new(
        value_bytes,
        (0..m).map(|i| (key(i), value(i, value_bytes))).collect(),
    )
    .expect("distinct keys")
}

/// The embedded recipe `base` at its default variant, rescaled to the toy store.
pub fn toy(base: &str, m: u64, value_bytes: u32) -> ResolvedRecipe {
    let text = keyword_pir_zoo::embedded_text(base).expect("embedded recipe");
    let recipe = Recipe::parse_named(base, text).expect("parses");
    let mut r = recipe.resolve_default().expect("resolves");
    r = r.with_store_m(m).expect("m > 0");
    r.store.value_bytes = Some(value_bytes);
    r
}

/// What one end-to-end run observed.
#[derive(Debug)]
pub struct Observed {
    /// Present keys that decoded to their value.
    pub present_ok: usize,
    /// Absent keys that gave `None`.
    pub absent_bot: usize,
    /// Measured payload bytes of one query, one answer.
    pub wire_query: u64,
    /// Measured payload bytes of one answer.
    pub wire_answer: u64,
    /// `pp.payload_len()`.
    pub wire_public: u64,
    /// Planned and built cost columns.
    pub plan_query: u64,
    /// Planned answer bytes.
    pub plan_answer: u64,
    /// Planned hint bytes.
    pub plan_hint: u64,
    /// Built hint bytes.
    pub built_query: u64,
    /// Built answer bytes.
    pub built_answer: u64,
    /// Built hint bytes.
    pub built_hint: u64,
    /// Built public bytes outside the hint: PIR public, adapter seed, map.
    pub built_other_public: u64,
    /// Planned and built expansion.
    pub plan_expansion: f64,
    /// Built expansion.
    pub built_expansion: f64,
    /// Whether the arm offers an aggregation probe.
    pub has_agg: bool,
    /// Whether `probe_shape` (adapter alone) agrees with the built cost report.
    pub probe_matches_built: bool,
    /// Construction name.
    pub name: String,
}

/// Run the recipe end to end on the real PIR it names.
pub struct EndToEnd {
    /// Present keys to check.
    pub present: usize,
    /// Absent keys to check.
    pub absent: usize,
}

impl KeywordVisitor for EndToEnd {
    type Out = Result<Observed>;

    fn visit<K: BenchKeyword>(self, k: K, _arm: &ArmInfo, recipe: &ResolvedRecipe) -> Self::Out {
        let m = usize::try_from(recipe.store.m).expect("m");
        let vb = recipe.store.value_bytes.expect("value bytes");
        let kv = store(m, vb as usize);
        let mut ctx = BuildCtx::new(recipe.seed.clone());
        let mut rng = ChaCha20Rng::from_seed([7u8; 32]);
        let plan = k.plan(&StoreShape {
            m: m as u64,
            value_bytes: vb,
        })?;
        let setup = k.setup(&kv as &dyn KvSource, &mut ctx, &mut rng)?;
        let (pp, mut cpriv, db) = (setup.public, setup.client, setup.server);
        let built = k.cost(&pp)?;
        let mut pctx = BuildCtx::new(recipe.seed.clone());
        let probe = k.probe_shape(&kv as &dyn KvSource, &mut pctx)?;
        let probe_matches_built = probe.n_cells == built.n_cells
            && probe.rho == built.rho
            && probe.lanes == built.lanes
            && probe.w == built.w
            && probe.map_bytes == built.client_map_bytes
            && (probe.expansion - built.expansion).abs() < 1e-9;
        let (mut present_ok, mut absent_bot) = (0, 0);
        let (mut wq, mut wa) = (0, 0);
        let mut has_agg = false;
        let step = (m / self.present.max(1)).max(1);
        for t in 0..self.present {
            let i = (t * step).min(m - 1);
            let (q, st) = k.query(&pp, &mut cpriv, &key(i), &mut rng)?;
            wq = q.payload_len() as u64;
            let a = k.answer(&pp, &db, &q)?;
            wa = a.payload_len() as u64;
            has_agg |= k.agg_probe(&pp, &db, &q).is_some();
            if k.recover(&pp, &mut cpriv, st, &a)?.as_deref()
                == Some(value(i, vb as usize).as_slice())
            {
                present_ok += 1;
            }
        }
        for j in 0..self.absent {
            let (q, st) = k.query(&pp, &mut cpriv, &absent(j), &mut rng)?;
            let a = k.answer(&pp, &db, &q)?;
            if k.recover(&pp, &mut cpriv, st, &a)?.is_none() {
                absent_bot += 1;
            }
        }
        Ok(Observed {
            present_ok,
            absent_bot,
            wire_query: wq,
            wire_answer: wa,
            wire_public: pp.payload_len() as u64,
            plan_query: plan.cost.query_bytes,
            plan_answer: plan.cost.answer_bytes,
            plan_hint: plan.cost.hint_bytes,
            built_query: built.query_bytes,
            built_answer: built.answer_bytes,
            built_hint: built.hint_bytes,
            built_other_public: built.pir_public_bytes
                + built.adapter_seed_bytes
                + built.client_map_bytes,
            plan_expansion: plan.cost.expansion,
            built_expansion: built.expansion,
            has_agg,
            probe_matches_built,
            name: k.name(),
        })
    }
}
