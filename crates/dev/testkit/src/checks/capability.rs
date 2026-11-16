//! Capability checks: `Partite` (P1), `Windowed` (W1, W2), `UnitWindowed` (U1), `PickDecode` (K1),
//! `SumDecode` (S1, S2) and `Mergeable` (M1).
use super::adapter::{build, cells_of};
use super::*;
use crate::kv::SyntheticKv;
use crate::stats::claim_not_refuted;
use crate::{kp_ensure, kp_try};
use keyword_pir_core::rand_core::Rng;

fn keys(n: usize, m: usize) -> impl Iterator<Item = Vec<u8>> {
    (0..n).flat_map(move |i| {
        [
            SyntheticKv::key(i % m.max(1)),
            SyntheticKv::absent_key(i as u64),
        ]
    })
}

/// P1: `parts == probes()`; probe `j` lies in part `j` for present and absent keys; the part lengths sum to the
/// number of built cells and equal the built parts.
pub fn partite<A: Partite>(a: &A, k: &Knobs) -> Check {
    const PROP: &str = "partite";
    let m = k.store_m();
    let b = kp_try!(
        k,
        PROP,
        FailureKind::PartiteProbe,
        0,
        build(a, k, m, k.seed_u64(PROP, 0), 1)
    );
    let pp = &b.enc.public;
    let geo = a.geometry(pp);
    kp_ensure!(
        k,
        PROP,
        FailureKind::PartiteProbe,
        0,
        geo.parts() == a.probes(),
        "parts {} != probes {}",
        geo.parts(),
        a.probes()
    );
    let built: Vec<u64> = b.enc.db.parts().iter().map(CellArray::len).collect();
    kp_ensure!(
        k,
        PROP,
        FailureKind::PartiteSizes,
        0,
        built == geo.part_lens,
        "geometry {:?} != built parts {built:?}",
        geo.part_lens
    );
    kp_ensure!(
        k,
        PROP,
        FailureKind::PartiteSizes,
        0,
        built.iter().sum::<u64>() == b.enc.db.total_cells(),
        "part sizes do not sum to the cell count"
    );
    for j in 0..u32::try_from(a.probes()).unwrap_or(0) {
        kp_ensure!(
            k,
            PROP,
            FailureKind::PartiteSizes,
            0,
            a.part_len(pp, j) == geo.part_lens[j as usize],
            "part_len({j}) disagrees with geometry"
        );
    }
    let mut probes = Vec::new();
    for key in keys(2500.min(m * 10), m) {
        a.locate(pp, &key, &mut probes);
        for (j, p) in probes.iter().enumerate() {
            kp_ensure!(
                k,
                PROP,
                FailureKind::PartiteProbe,
                0,
                p.part as usize == j,
                "probe {j} lies in part {}",
                p.part
            );
        }
    }
    PASS
}

/// W1: one part; `N == S * tau`; `S >= d`; the `d` probes lie in `d` consecutive distinct segments, in
/// increasing segment order and inside the array; the window parameters in `pp` agree with `probes()`. (The
/// offset inside a segment is not a separate check: segments are `pos / tau`, so it is below `tau` by
/// construction.)
pub fn windowed<A: Windowed>(a: &A, k: &Knobs) -> Check {
    const PROP: &str = "windowed";
    let m = k.store_m();
    let b = kp_try!(
        k,
        PROP,
        FailureKind::WindowShape,
        0,
        build(a, k, m, k.seed_u64(PROP, 0), 1)
    );
    let pp = &b.enc.public;
    let win = a.window(pp);
    let geo = a.geometry(pp);
    kp_ensure!(
        k,
        PROP,
        FailureKind::WindowShape,
        0,
        geo.parts() == 1,
        "a windowed adapter has {} parts",
        geo.parts()
    );
    kp_ensure!(
        k,
        PROP,
        FailureKind::WindowShape,
        0,
        geo.part_lens[0] == win.segments * win.tau,
        "N = {} != S*tau = {}",
        geo.part_lens[0],
        win.segments * win.tau
    );
    kp_ensure!(
        k,
        PROP,
        FailureKind::WindowShape,
        0,
        win.segments >= u64::from(win.d),
        "S = {} < d = {}",
        win.segments,
        win.d
    );
    kp_ensure!(
        k,
        PROP,
        FailureKind::WindowShape,
        0,
        win.d as usize == a.probes(),
        "window d {} != probes {}",
        win.d,
        a.probes()
    );
    let mut probes = Vec::new();
    for key in keys(1500.min(m * 10), m) {
        a.locate(pp, &key, &mut probes);
        let mut segs: Vec<u64> = probes.iter().map(|p| p.pos / win.tau).collect();
        segs.sort_unstable();
        let consecutive = segs.windows(2).all(|w| w[1] == w[0] + 1);
        kp_ensure!(
            k,
            PROP,
            FailureKind::WindowShape,
            0,
            consecutive && segs.len() == win.d as usize,
            "probe segments {segs:?} are not d consecutive distinct segments"
        );
        kp_ensure!(
            k,
            PROP,
            FailureKind::WindowShape,
            0,
            probes
                .iter()
                .all(|p| p.part == 0 && p.pos / win.tau < win.segments),
            "a probe is outside the single array"
        );
        let in_order = probes
            .windows(2)
            .all(|w| w[0].pos / win.tau < w[1].pos / win.tau);
        kp_ensure!(
            k,
            PROP,
            FailureKind::WindowShape,
            0,
            in_order,
            "probes are not in increasing segment order"
        );
    }
    PASS
}

/// W2: perturbing a window slot whose coefficient is 0 does not change `decode`. An adapter whose coefficients
/// are all 1 (every `Mergeable` one) has no such slot among the keys tried: the property is then recorded as
/// skipped ([`Knobs::note_skip`]) rather than passed in silence.
pub fn windowed_w2<A: Windowed + SumDecode>(a: &A, k: &Knobs) -> Check {
    const PROP: &str = "windowed_w2";
    let m = k.store_m();
    let b = kp_try!(
        k,
        PROP,
        FailureKind::W2,
        0,
        build(a, k, m, k.seed_u64(PROP, 0), 1)
    );
    let pp = &b.enc.public;
    let (mut probes, mut coef) = (Vec::new(), vec![0u16; a.probes()]);
    let mut zero_slots = 0u32;
    for i in 0..m.min(300) {
        let key = SyntheticKv::key(i);
        a.locate(pp, &key, &mut probes);
        a.coefficients(pp, &key, &mut coef);
        let Some(cells) = cells_of(&b.enc.db, &probes) else {
            continue;
        };
        let base = a.decode(pp, &key, &cells);
        for j in (0..coef.len()).filter(|&j| coef[j] == 0) {
            zero_slots += 1;
            let mask = k.space().mask();
            let mut variants: Vec<Vec<u16>> = Vec::new();
            variants.push(cells[j].iter().map(|v| v.wrapping_add(1) & mask).collect());
            variants.push(vec![0; cells[j].len()]);
            variants.push(
                cells[j]
                    .iter()
                    .enumerate()
                    .map(|(e, _)| u16::from(e == 0))
                    .collect(),
            );
            for v in variants {
                let mut changed = cells.clone();
                changed[j] = &v;
                kp_ensure!(
                    k,
                    PROP,
                    FailureKind::W2,
                    0,
                    a.decode(pp, &key, &changed) == base,
                    "decode of key {i} depends on slot {j} whose coefficient is 0"
                );
            }
        }
    }
    if zero_slots == 0 {
        k.note_skip(
            PROP,
            "no zero coefficient among the first 300 keys: W2 not exercised",
        );
    }
    PASS
}

/// U1: `tau == 1` and the window positions of every key are a permutation of `[s, s + d)`.
pub fn unit_windowed<A: UnitWindowed>(a: &A, k: &Knobs) -> Check {
    const PROP: &str = "unit_windowed";
    let m = k.store_m();
    let b = kp_try!(
        k,
        PROP,
        FailureKind::UnitWindow,
        0,
        build(a, k, m, k.seed_u64(PROP, 0), 1)
    );
    let pp = &b.enc.public;
    let win = a.window(pp);
    kp_ensure!(
        k,
        PROP,
        FailureKind::UnitWindow,
        0,
        win.tau == 1,
        "tau = {} but the adapter claims UnitWindowed",
        win.tau
    );
    let mut probes = Vec::new();
    for key in keys(1000.min(m * 10), m) {
        a.locate(pp, &key, &mut probes);
        let mut pos: Vec<u64> = probes.iter().map(|p| p.pos).collect();
        pos.sort_unstable();
        let s = pos[0];
        kp_ensure!(
            k,
            PROP,
            FailureKind::UnitWindow,
            0,
            pos.iter().enumerate().all(|(i, &p)| p == s + i as u64),
            "positions {pos:?} are not a permutation of [s, s+d)"
        );
    }
    PASS
}

/// The cells of `probes` with every fingerprint field set to zero, assuming `slots` payloads of `codec.width()`
/// elements per cell.
fn zero_fp(codec: &PayloadCodec, cells: &[&[u16]]) -> Vec<Vec<u16>> {
    let w = codec.width() as usize;
    cells
        .iter()
        .map(|c| {
            let mut out = c.to_vec();
            for slot in out.chunks_mut(w) {
                if slot.len() == w {
                    let mut v = vec![0u8; codec.value_bytes() as usize];
                    codec.value_into(slot, &mut v);
                    let _ = codec.encode(0, &v, slot);
                }
            }
            out
        })
        .collect()
}

/// True if the key's own fingerprint is zero: a slot of its cells holds the key's value next to a zero
/// fingerprint field. The record of a present key is `(fp(k), value)`, so this is the only way for `fp(k) = 0`
/// to show without the adapter's hash.
fn own_fp_is_zero(codec: &PayloadCodec, cells: &[&[u16]], value: &[u8]) -> bool {
    let w = codec.width() as usize;
    let mut v = vec![0u8; codec.value_bytes() as usize];
    cells.iter().any(|c| {
        c.chunks(w).filter(|s| s.len() == w).any(|slot| {
            codec.value_into(slot, &mut v);
            codec.fingerprint(slot) == 0 && v == value
        })
    })
}

/// K1: zeroing every fingerprint field makes `decode` return `None`, for every key whose own fingerprint is
/// nonzero (a key with `fp(k) = 0` legitimately matches a zeroed slot, which happens with probability `2^-f` for
/// adapters that do not avoid 0; those keys are left out of this half, and at least one key must remain); the
/// false-positive rate on absent keys does not refute the bound derived from `candidate_slots(pp)` (measured on
/// the `small_f` instance).
pub fn pick_decode<A: PickDecode>(a: &A, small: Option<&A>, k: &Knobs) -> Check {
    const PROP: &str = "pick_decode";
    let m = k.store_m();
    let b = kp_try!(
        k,
        PROP,
        FailureKind::PickFp,
        0,
        build(a, k, m, k.seed_u64(PROP, 0), 1)
    );
    let pp = &b.enc.public;
    let mut probes = Vec::new();
    let mut checked = 0usize;
    for i in 0..m.min(300) {
        let key = SyntheticKv::key(i);
        a.locate(pp, &key, &mut probes);
        let Some(cells) = cells_of(&b.enc.db, &probes) else {
            continue;
        };
        let codec = a.codec(pp);
        if own_fp_is_zero(&codec, &cells, &b.kv.value(i)) {
            continue;
        }
        checked += 1;
        let zeroed = zero_fp(&codec, &cells);
        let refs: Vec<&[u16]> = zeroed.iter().map(Vec::as_slice).collect();
        kp_ensure!(
            k,
            PROP,
            FailureKind::PickFp,
            0,
            a.decode(pp, &key, &refs).is_none(),
            "decode of key {i} returned a value with every fingerprint zeroed"
        );
    }
    kp_ensure!(
        k,
        PROP,
        FailureKind::PickFp,
        0,
        checked > 0,
        "no key with a nonzero fingerprint was available for the zeroed-fingerprint half"
    );
    let Some(s) = small.or((a.fingerprint_bits() <= 20).then_some(a)) else {
        k.note_skip(PROP, "rate half: f > 20 and no small_f instance");
        return PASS;
    };
    let bs = kp_try!(
        k,
        PROP,
        FailureKind::K1Rate,
        1,
        build(s, k, m, k.seed_u64(PROP, 1), 1)
    );
    let n = k.absent_keys();
    let mut hits = 0u64;
    for i in 0..n {
        if super::adapter::lookup(s, &bs.enc.public, &bs.enc.db, &SyntheticKv::absent_key(i))
            .is_some()
        {
            hits += 1;
        }
    }
    let f = f64::from(s.fingerprint_bits());
    let claim = s.candidate_slots(&bs.enc.public) as f64 * (-f).exp2();
    claim_not_refuted("pick_decode_rate", hits, n, claim)
        .map_err(|e| k.stamp(FailureKind::K1Rate, PROP, 1, e))?;
    PASS
}

fn all_coefficients<A: SumDecode>(a: &A, pp: &A::Public, key: &[u8]) -> Vec<u16> {
    let mut c = vec![0u16; a.probes()];
    a.coefficients(pp, key, &mut c);
    c
}

/// S1, S2: `coefficients` is a function of `(pp, key)` of length `d`; `decode(k, cells)` equals
/// `check(k, sum_j coef_j * cell_j mod 2^kappa)` on random cells, not only on true cells; random garbage is
/// accepted at about `2^-f` (Clopper-Pearson on the `small_f` instance).
pub fn sum_decode<A: SumDecode>(a: &A, small: Option<&A>, k: &Knobs) -> Check {
    const PROP: &str = "sum_decode";
    let m = k.store_m();
    let b = kp_try!(
        k,
        PROP,
        FailureKind::SumDecode,
        0,
        build(a, k, m, k.seed_u64(PROP, 0), 1)
    );
    let pp = &b.enc.public;
    let mut rng = k.rng(PROP, 0);
    let (w, d) = (a.geometry(pp).cell_width as usize, a.probes());
    let mask = u64::from(k.space().mask());
    let mut probes = Vec::new();
    for i in 0..m.min(300) {
        let key = SyntheticKv::key(i);
        let c1 = all_coefficients(a, pp, &key);
        let c2 = all_coefficients(a, pp, &key);
        kp_ensure!(
            k,
            PROP,
            FailureKind::Coefficients,
            0,
            c1 == c2 && c1.len() == d,
            "coefficients are not a function of (pp, key)"
        );
        a.locate(pp, &key, &mut probes);
        let Some(cells) = cells_of(&b.enc.db, &probes) else {
            continue;
        };
        let random: Vec<Vec<u16>> = (0..d)
            .map(|_| {
                (0..w)
                    .map(|_| u16::try_from(rng.next_u64() & mask).unwrap_or(0))
                    .collect()
            })
            .collect();
        for set in [cells.iter().map(|c| c.to_vec()).collect::<Vec<_>>(), random] {
            let refs: Vec<&[u16]> = set.iter().map(Vec::as_slice).collect();
            let mut merged = vec![0u16; w];
            for (c, cell) in c1.iter().zip(&set) {
                for (x, v) in merged.iter_mut().zip(cell) {
                    *x = x.wrapping_add(c.wrapping_mul(*v)) & k.space().mask();
                }
            }
            kp_ensure!(
                k,
                PROP,
                FailureKind::SumDecode,
                0,
                a.decode(pp, &key, &refs) == a.check(pp, &key, &merged),
                "decode(k, cells) != check(k, sum_j coef_j cell_j) for key {i}"
            );
        }
    }
    let Some(s) = small.or((a.fingerprint_bits() <= 20).then_some(a)) else {
        k.note_skip(PROP, "garbage-rate half: f > 20 and no small_f instance");
        return PASS;
    };
    let bs = kp_try!(
        k,
        PROP,
        FailureKind::SumDecode,
        1,
        build(s, k, 50, k.seed_u64(PROP, 1), 1)
    );
    let n = k.absent_keys();
    let (ws, ds) = (s.geometry(&bs.enc.public).cell_width as usize, s.probes());
    // The garbage cells of case 1 come from case 1's seed, not from the stream that case 0 left behind.
    let mut rng = k.rng(PROP, 1);
    let mut hits = 0u64;
    let key = SyntheticKv::key(0);
    for _ in 0..n {
        let set: Vec<Vec<u16>> = (0..ds)
            .map(|_| {
                (0..ws)
                    .map(|_| u16::try_from(rng.next_u64() & mask).unwrap_or(0))
                    .collect()
            })
            .collect();
        let refs: Vec<&[u16]> = set.iter().map(Vec::as_slice).collect();
        if s.decode(&bs.enc.public, &key, &refs).is_some() {
            hits += 1;
        }
    }
    // Random cells pass if any of the cell's slots carries a matching fingerprint, so a bucket adapter's rate is
    // `b_max 2^-f`, not `2^-f`: the claim is the adapter's own `xi_R` (as in A4), which equals `2^-f` for one slot.
    let claim = s.bounds(&bs.enc.public).log2_xi.log2().exp2();
    claim_not_refuted("sum_decode_garbage_rate", hits, n, claim)
        .map_err(|e| k.stamp(FailureKind::SumDecode, PROP, 1, e))?;
    PASS
}

/// S2 (suite level): at least one key has a coefficient other than 1, so the adapter is a non-uniform subject
/// (D43a) and a stale `Mergeable` flag cannot hide: the twin of M1 for adapters declared **not** `Mergeable`.
pub fn not_mergeable_has_nonunit<A: SumDecode>(a: &A, k: &Knobs) -> Check {
    const PROP: &str = "not_mergeable_has_nonunit";
    let b = kp_try!(
        k,
        PROP,
        FailureKind::MergeNotOne,
        0,
        build(a, k, 100, k.seed_u64(PROP, 0), 1)
    );
    let found = keys(200, 100).any(|key| {
        all_coefficients(a, &b.enc.public, &key)
            .iter()
            .any(|&c| c != 1)
    });
    kp_ensure!(
        k,
        PROP,
        FailureKind::MergeNotOne,
        0,
        found,
        "every coefficient is 1: the adapter should be Mergeable (D26)"
    );
    PASS
}

/// M1: all coefficients are 1 for every key; `merge` is the coordinatewise sum mod `p` (`HomomorphicReduction` sums the
/// answers and never calls `merge`, D16); `decode == check . merge`; `merge` is a function of the cells alone;
/// `slot_aligned()` is false for every v1 adapter.
pub fn mergeable<A: Mergeable>(a: &A, k: &Knobs) -> Check {
    const PROP: &str = "mergeable";
    let m = k.store_m();
    let b = kp_try!(
        k,
        PROP,
        FailureKind::MergeNotOne,
        0,
        build(a, k, m, k.seed_u64(PROP, 0), 1)
    );
    let pp = &b.enc.public;
    kp_ensure!(
        k,
        PROP,
        FailureKind::MergeNotOne,
        0,
        !a.slot_aligned(),
        "slot_aligned() is true for a v1 adapter"
    );
    let mut probes = Vec::new();
    for key in keys(300.min(m * 10), m) {
        kp_ensure!(
            k,
            PROP,
            FailureKind::MergeNotOne,
            0,
            all_coefficients(a, pp, &key).iter().all(|&c| c == 1),
            "a coefficient of key {} is not 1",
            crate::data::hex(&key)
        );
        a.locate(pp, &key, &mut probes);
        let Some(cells) = cells_of(&b.enc.db, &probes) else {
            continue;
        };
        let w = a.geometry(pp).cell_width as usize;
        let (mut m1, mut m2) = (vec![0u16; w], vec![0u16; w]);
        a.merge(pp, &cells, &mut m1);
        a.merge(pp, &cells, &mut m2);
        kp_ensure!(
            k,
            PROP,
            FailureKind::MergeKey,
            0,
            m1 == m2,
            "merge is not a function of the cells"
        );
        // Sigma_hom adds the answers and applies `check`: a `merge` that is not the sum decodes wrongly there.
        let mask = a.codec(pp).space().mask();
        let mut sum = vec![0u16; w];
        for cell in &cells {
            for (s, v) in sum.iter_mut().zip(*cell) {
                *s = s.wrapping_add(*v) & mask;
            }
        }
        kp_ensure!(
            k,
            PROP,
            FailureKind::MergeNotOne,
            0,
            m1 == sum,
            "merge is not the coordinatewise sum mod p (key {})",
            crate::data::hex(&key)
        );
        kp_ensure!(
            k,
            PROP,
            FailureKind::MergeNotOne,
            0,
            a.decode(pp, &key, &cells) == a.check(pp, &key, &m1),
            "decode != check . merge"
        );
    }
    PASS
}
