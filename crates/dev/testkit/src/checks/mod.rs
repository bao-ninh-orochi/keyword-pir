//! The checks: one generic function per property, `checks::<area>::<property>(&X, &Knobs) -> Check`.
//!
//! The conformance macros are one-line wrappers around these functions; the matrix test, the bench self-check
//! and the negative controls call the same functions, so there is one definition of "correct" (design `08`
//! section 0). Law ids in comments are prefixed because 04, 05 and 08 reuse letters: `PIR-I*` (index PIR laws
//! of 04 section 7.1), `ADD-A*`, `LIN-N*`, `ADP-A*` (05 section 1.8), `ALN-A*` (06 section 4), and the
//! unprefixed `P1, W1, W2, U1, K1, S1, S2, M1, L1-L3, T1-T4` of 05 section 1.8 for the capability traits.
use crate::data::{below, no_panic, random_cells};
use crate::knobs::{Check, Failure, FailureKind, Knobs};
use keyword_pir_core::rand_core::CryptoRng;
use keyword_pir_core::*;
use rand_chacha::ChaCha20Rng;

pub mod adapter;
pub mod additive;
pub mod capability;
pub mod compiler;
pub mod index_pir;
pub mod keyword;
pub mod lane_structure;
pub mod linear;
pub mod linear_adapter;

/// Elements per cell of the PIR test databases.
pub(crate) const W: u32 = 3;

/// One built PIR instance and its source cells.
pub(crate) struct Inst<P: IndexPir> {
    pub pp: P::Public,
    pub cp: P::ClientPriv,
    pub db: P::ServerDb,
    pub src: CellArray,
}

/// `Setup` on `src` with build seed `seed`, `threads` and client randomness `rng`.
pub(crate) fn setup_inst<P: IndexPir, R: CryptoRng + ?Sized>(
    p: &P,
    src: CellArray,
    seed: u64,
    threads: usize,
    rng: &mut R,
) -> Result<Inst<P>> {
    let mut ctx = BuildCtx::new(Seed::from_u64(seed)).with_threads(threads);
    let s = p.setup(src.clone(), &mut ctx, rng)?;
    Ok(Inst {
        pp: s.public,
        cp: s.client,
        db: s.server,
        src,
    })
}

/// `d` independent instances kept as parallel vectors, so that `&pp` of one and `&mut cpriv` of another can be
/// borrowed together (design 04 section 7.2).
pub(crate) struct Multi<P: IndexPir> {
    pub pps: Vec<P::Public>,
    pub cps: Vec<P::ClientPriv>,
    pub dbs: Vec<P::ServerDb>,
    pub srcs: Vec<CellArray>,
}

/// Indices to test in a database of `n` cells packed `lanes` per row: the ends, the middle, every row boundary
/// and random ones.
pub(crate) fn sample_indices<R: CryptoRng + ?Sized>(
    k: &Knobs,
    n: u64,
    lanes: u32,
    rng: &mut R,
) -> Vec<u64> {
    let mut v: Vec<u64> = vec![0, 1, n.saturating_sub(1), n / 2];
    let l = u64::from(lanes.max(1));
    for r in 0..4u64 {
        v.extend([r * l, (r * l).saturating_sub(1), r * l + 1]);
    }
    for _ in 0..k.indices_per_size() {
        v.push(below(rng, n));
    }
    v.retain(|&i| i < n);
    v.sort_unstable();
    v.dedup();
    // A stateful PIR serves only `budget` queries per client: thin the sample, evenly spread over the sorted
    // indices (both ends stay), instead of exhausting the budget before the check ends. The count follows the
    // tier through `indices_per_size`.
    if let Some(budget) = k.stateful.and_then(|b| usize::try_from(b).ok()) {
        if v.len() > budget {
            let len = v.len();
            v = (0..budget)
                .map(|j| {
                    v[(j * (len - 1))
                        .checked_div(budget.saturating_sub(1))
                        .unwrap_or(0)]
                })
                .collect();
        }
    }
    v
}

pub(crate) fn bytes_differ<T: Wire>(a: &T, b: &T) -> bool {
    a.to_bytes() != b.to_bytes()
}

/// Wire identities of one value: framing length, round trip, truncated and extended input, and the shapes
/// that must never panic or allocate by the declared length.
#[doc(hidden)]
pub fn wire_laws<T: Wire>(x: &T) -> core::result::Result<(), String> {
    let b = x.to_bytes();
    if b.len() != x.encoded_len() {
        return Err(format!(
            "encoded_len {} != bytes {}",
            x.encoded_len(),
            b.len()
        ));
    }
    let y = T::from_bytes(&b).map_err(|e| format!("decode of own bytes: {e}"))?;
    if y.to_bytes() != b {
        return Err("encode(decode(b)) != b".into());
    }
    if !b.is_empty() && T::from_bytes(&b[..b.len() - 1]).is_ok() {
        return Err("a truncated message decoded".into());
    }
    let mut longer = b.clone();
    longer.push(0);
    if T::from_bytes(&longer).is_ok() {
        return Err("a message with trailing bytes decoded".into());
    }
    for bad in [
        vec![],
        vec![0xFF; 16],
        (1u64 << 40).to_le_bytes().to_vec(),
        [(1u64 << 40).to_le_bytes().to_vec(), vec![1, 2, 3]].concat(),
        (u32::MAX).to_le_bytes().to_vec(),
    ] {
        if no_panic(|| T::from_bytes(&bad)).is_none() {
            return Err("decode of hostile bytes panicked".into());
        }
    }
    Ok(())
}

/// Flip each byte and every single bit of the first `limit` bytes and decode: used to produce malformed `Public` values.
pub(crate) fn mutants<T: Wire>(x: &T, limit: usize, rng: &mut ChaCha20Rng) -> Vec<T> {
    let b = x.to_bytes();
    let mut out = Vec::new();
    let mut cands: Vec<Vec<u8>> = vec![vec![0; b.len()], vec![0xFF; b.len()]];
    for i in 0..b.len().min(limit) {
        let mut m = b.clone();
        m[i] ^= 0xFF;
        cands.push(m);
    }
    for i in 0..b.len().min(limit) {
        for bit in 0..8 {
            let mut m = b.clone();
            m[i] ^= 1 << bit;
            cands.push(m);
        }
    }
    for _ in 0..16 {
        let mut m = b.clone();
        if !m.is_empty() {
            let i = usize::try_from(below(rng, m.len() as u64)).unwrap_or(0);
            m[i] = u8::try_from(below(rng, 256)).unwrap_or(0);
        }
        cands.push(m);
    }
    for c in cands {
        if let Ok(v) = T::from_bytes(&c) {
            out.push(v);
        }
    }
    out
}

/// `Ok` for a passing check.
pub(crate) const PASS: Check = Ok(());
