//! Shared helpers of the catalogue tests: the registry with the zoo, a tiny deterministic store, and the
//! round-trip of an assembled keyword PIR.
#![allow(dead_code)]
use keyword_pir_catalogue::{assemble, build_pir, builtin, register_recipes};
use keyword_pir_core::rand_core::SeedableRng;
use keyword_pir_core::{BuildCtx, Caps, ConstructionKind, ErrorKind, Seed, VecKv};
use keyword_pir_registry::{Cell, ExprNode, ParamMap, Registry, Verdict};
use keyword_pir_testkit::Tier;
use rand_chacha::ChaCha20Rng;

/// `builtin()` plus the zoo triples of the embedded recipes.
pub fn registry() -> Registry {
    let mut r = builtin();
    let recipes = keyword_pir_zoo::load_embedded().expect("embedded recipes parse");
    register_recipes(&mut r, &recipes).expect("embedded recipes register");
    r
}

pub fn key(i: usize) -> Vec<u8> {
    (i as u64).to_le_bytes().to_vec()
}

pub fn absent(j: usize) -> Vec<u8> {
    (0x8000_0000_0000_0000u64 + j as u64).to_le_bytes().to_vec()
}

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

pub fn store(m: usize, value_bytes: usize) -> VecKv {
    VecKv::new(
        value_bytes,
        (0..m).map(|i| (key(i), value(i, value_bytes))).collect(),
    )
    .expect("distinct keys")
}

/// Tiny PIR parameters: `n = 64` keeps the toy bounds far below 2^-30. `rms24` has no LWE dimension (its defaults);
/// `spiral` has none either: its `tiny` preset, whose bound is below 2^-60 at these sizes; `respire` has a fixed
/// plaintext space and no `tiny` preset: its smallest one is `dev` (4096 records, below 2^-60 at these sizes). `ypir` has
/// a `tiny` ring (degree 128): a setup of the reference ring costs about a second, the tiny one milliseconds.
pub fn tiny_pir(r: &Registry, id: &str) -> keyword_pir_erased::DynPir {
    let p = match id {
        "spiral" => ParamMap::new().with("preset", "tiny"),
        "respire" => ParamMap::new().with("preset", "dev"),
        "ypir" => ParamMap::new().with("kappa", 9i64).with("preset", "tiny"),
        "rms24" => ParamMap::new().with("kappa", 9i64),
        _ => ParamMap::new().with("kappa", 9i64).with("n", 64i64),
    };
    build_pir(r, id, &p).expect("build the PIR")
}

/// A client-keyed PIR (`Caps::CLIENT_KEYS`, D144): every setup draws evaluation keys and costs seconds, so only the
/// cells of `KEYED_ROUNDTRIP` also round-trip a store (see `agree`).
pub fn is_keyed(r: &Registry, pir: &str) -> bool {
    r.pir(pir)
        .is_some_and(|e| e.caps.contains(Caps::CLIENT_KEYS))
}

/// Build `(kind, pir, expr)` with `assemble` and round-trip a tiny store: present keys decode, absent keys give
/// bottom.
pub fn assemble_and_roundtrip(
    r: &Registry,
    kind: ConstructionKind,
    pir: &str,
    expr: &ExprNode,
) -> Result<(), String> {
    const M: usize = 600;
    const VB: usize = 16;
    let k = assemble(r, kind, tiny_pir(r, pir), expr).map_err(|e| format!("assemble: {e}"))?;
    let kv = store(M, VB);
    let mut ctx = BuildCtx::new(Seed::from_u64(7));
    let mut rng = ChaCha20Rng::seed_from_u64(1);
    let mut s = match k.setup(&kv, &mut ctx, &mut rng) {
        Ok(s) => s,
        // A client-keyed shape holds a record in one ring element (`respire`: `D3` elements): an adapter whose
        // cells are wider (hashbins at a high mean load) is refused with a typed width error at setup. The matrix
        // cannot know the cell width (those cells are `ok*`), so this is a capacity limit of the shape, not a
        // disagreement. Only a keyed PIR and only a shape mismatch about a width get this pass.
        Err(e)
            if is_keyed(r, pir)
                && e.kind() == ErrorKind::ShapeMismatch
                && e.to_string().contains("width") =>
        {
            return Ok(());
        }
        Err(e) => return Err(format!("setup: {e}")),
    };
    for i in [0usize, 1, M / 3, M / 2, M - 1] {
        let (q, st) = k
            .query(&s.public, &mut s.client, &key(i), &mut rng)
            .map_err(|e| format!("query {i}: {e}"))?;
        let a = k
            .answer(&s.public, &*s.server, &q)
            .map_err(|e| format!("answer {i}: {e}"))?;
        let got = k
            .recover(&s.public, &mut s.client, st, &a)
            .map_err(|e| format!("recover {i}: {e}"))?;
        if got.as_deref() != Some(value(i, VB).as_slice()) {
            return Err(format!("present key {i} did not decode"));
        }
    }
    for j in 0..3 {
        let (q, st) = k
            .query(&s.public, &mut s.client, &absent(j), &mut rng)
            .map_err(|e| format!("query absent {j}: {e}"))?;
        let a = k
            .answer(&s.public, &*s.server, &q)
            .map_err(|e| format!("answer absent {j}: {e}"))?;
        let got = k
            .recover(&s.public, &mut s.client, st, &a)
            .map_err(|e| format!("recover absent {j}: {e}"))?;
        if got.is_some() {
            return Err(format!("absent key {j} decoded to a value"));
        }
    }
    Ok(())
}

/// Layer 4 on one cell. A valid cell (`ok`, `ok*`, `cond`) must build and round-trip; a `no` cell must fail with
/// the matrix's own code.
pub fn agree(
    r: &Registry,
    kind: ConstructionKind,
    pir: &str,
    expr: &ExprNode,
    v: &Verdict,
) -> Result<(), String> {
    let at = format!("{kind:?} x {pir} x {expr}");
    match v.cell {
        Cell::No => {
            let code = v.code.expect("a no cell has a code");
            match assemble(r, kind, tiny_pir(r, pir), expr) {
                Ok(_) => Err(format!(
                    "{at}: the matrix says no {code}, the erased build succeeded"
                )),
                Err(e) if e.code == Some(code) => Ok(()),
                Err(e) => Err(format!(
                    "{at}: the matrix says no {code}, the erased build says {e}"
                )),
            }
        }
        _ if is_keyed(r, pir) && !keyed_roundtrips(pir, kind, expr) => {
            // A client-keyed setup costs seconds (one key generation per cell), and every valid cell of such a PIR
            // would add minutes to every pull request: the cell must still assemble (its classification is
            // checked), and the representative cells of `KEYED_ROUNDTRIP` also round-trip.
            assemble(r, kind, tiny_pir(r, pir), expr)
                .map(|_| ())
                .map_err(|e| format!("{at} ({v}): assemble: {e}"))
        }
        _ => assemble_and_roundtrip(r, kind, pir, expr).map_err(|e| format!("{at} ({v}): {e}")),
    }
}

/// The valid cells of a client-keyed PIR (`spiral`, `respire`) that also build a store and round-trip it: the cheap
/// representatives of the generic and partite constructions (about 16 s for `spiral` and 12 s for `respire`), spelled
/// as `auto` resolves them (`f=64`). Every other valid cell is only assembled. A keyed PIR has neither an additive
/// nor a linear answer yet, so its `homomorphic` and `linear` cells are refusals, which `agree` checks by code for
/// every cell. For `respire` the `hashbins` cell stops at the width check of `setup` (cells wider than `D3`).
///
/// `KEYED_ROUNDTRIP` runs at the Small and Heavy tiers (`KWPIR_TESTKIT_PROFILE`). The default tier runs the cheapest
/// generic and partite cell of each keyed PIR (`KEYED_ROUNDTRIP_TINY`, about 4.6 s for `spiral` and 7.8 s for
/// `respire` in the test profile; the `respire` cell of `interleave(pla)` alone takes 22 s), and every other valid
/// cell is only assembled, as at every tier.
const KEYED_ROUNDTRIP: &[(ConstructionKind, &str)] = &[
    (ConstructionKind::Generic, "bff{arity=3,f=64}"),
    (ConstructionKind::Generic, "hashbins{f=64,mean_load=65}"),
    (
        ConstructionKind::Partite,
        "scf{arity=2,bucket=4,f=64,sizing=pow2_load(0.96)}",
    ),
    (ConstructionKind::Partite, "mphf{algo=phast,f=64}"),
    (ConstructionKind::Partite, "interleave(pla{eps=4,f=64})"),
    (ConstructionKind::Partite, "interleave(pla)"),
];

const KEYED_ROUNDTRIP_TINY: &[(&str, ConstructionKind, &str)] = &[
    (
        "spiral",
        ConstructionKind::Generic,
        "hashbins{f=64,mean_load=65}",
    ),
    (
        "spiral",
        ConstructionKind::Partite,
        "interleave(pla{eps=4,f=64})",
    ),
    ("respire", ConstructionKind::Generic, "bff{arity=3,f=64}"),
    (
        "respire",
        ConstructionKind::Partite,
        "mphf{algo=phast,f=64}",
    ),
];

fn keyed_roundtrips(pir: &str, kind: ConstructionKind, expr: &ExprNode) -> bool {
    let e = expr.to_string();
    match Tier::from_env() {
        Tier::Tiny => KEYED_ROUNDTRIP_TINY
            .iter()
            .any(|(p, k, row)| *p == pir && *k == kind && e == *row),
        Tier::Small | Tier::Heavy => KEYED_ROUNDTRIP
            .iter()
            .any(|(k, row)| *k == kind && e == *row),
    }
}
