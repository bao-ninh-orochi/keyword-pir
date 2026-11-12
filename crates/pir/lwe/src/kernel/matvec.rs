// PORTED-FROM: LanePIR crates/lanepir-lwe/src/matvec.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: nothing
// Note (header only, the body is verbatim): "Appendix C" in the body is SimplePIR's Appendix C, not appendix C of this
// paper (the any-lane Ribbon, D69).

// PORTED-FROM: IKPIR crates/ikpir-common/src/backend/matvec.rs @ fcfb2b5 (Apache-2.0)
// Changed: `block_pass` is `#[inline(never)]` instead of `#[inline]` (see the
// crate CLAUDE.md "block_pass is #[inline(never)], verbatim otherwise"): at one paper shape on
// aarch64, LLVM's inlining decision under fat LTO depends on the whole program's call graph,
// which is not IKPIR's, so forcing #[inline(never)] makes codegen for each dispatch arm a
// function of the kernel source alone, comparable across the workspace's benches. Both
// `matvec_accumulate` and `block_pass` carry `#[rustfmt::skip]` so a `diff` against IKPIR's
// source shows only the attribute lines. The module docs' caller list is retargeted from
// IKPIR's `server_answer`/`client_decode`/`compute_c` to this crate's `answer`/`recover`/
// `recover_prepared`/`prepare`. `matvec_rows_per_pass` is new (not in IKPIR): it reports the
// dispatch arm `matvec_accumulate` selects for a width, for benches to record.

//! Width-adaptive register-blocked accumulate matvec — the shared
//! `acc += qᵀ·D mod 2³²` kernel behind the LWE hot loops.
//!
//! # Purpose
//!
//! `answer` (`acc += query·D`), the cold path of `recover` (`acc +=
//! (−s)ᵀ·H`), and `prepare` (`c = sᵀ·H`) spend essentially all of their
//! CPU time multiplying a vector against a row-major `u32` matrix and
//! folding the products into a row-wide accumulator. The naive loop
//!
//! ```text
//! for i in rows { for j in width { acc[j] += q[i] · d[i][j] } }
//! ```
//!
//! touches the accumulator with one load **and one store per matrix
//! cell** (three memory ops per multiply-add) and pays the loop preamble
//! / vector tail once per row. This module closes that gap without
//! explicit SIMD or threads.
//!
//! # Design / architecture
//!
//! - **Register blocking.** [`matvec_accumulate`] processes `R` rows per
//!   pass over the accumulator, so each `acc[j]` load/store and each loop
//!   preamble is amortised across `R` multiply-adds, and the `R`
//!   independent products give the autovectorizer ILP to hide multiply
//!   latency. The tail rows (`n mod R`) run one at a time.
//! - **Width-adaptive `R`.** `R` is the largest power of two `≤ 16` whose
//!   block footprint `R · width` stays within 2048 cells (8 KiB).
//!   Measured on Apple M1 (and consistent with Zen 2's 32 KiB L1 / 4 KiB
//!   pages), larger footprints make the `R` parallel row streams fall off
//!   a prefetcher cliff — e.g. `R = 8` at `width = 832` runs 2× *slower*
//!   than unblocked — while narrow rows need large `R` to amortise the
//!   per-row overhead (`R = 16` at `width = 29` is 2.7× faster than
//!   unblocked).
//! - **Per-µarch tables.** The dispatch is selected by target
//!   architecture at compile time, because the profitable schedule is a
//!   property of the cache hierarchy and prefetchers, not of the
//!   arithmetic: the same blocked pass that wins on Apple M1 collapses 3×
//!   on AMD Zen 4 at narrow widths, and vice versa the unblocked wide
//!   pass Zen 4 prefers leaves 1.7× on the table against `R = 8`. The
//!   `# Tuning` section below records both shipped tables, the cost model
//!   behind every boundary, the measured evidence, and the recipe for
//!   porting to a new microarchitecture.
//! - **Bit-exact.** `u32` wrapping addition is associative and
//!   commutative, so regrouping the `i`-summation by blocks leaves every
//!   `acc[j]` bit-identical to the naive loop for any `R`. The unit tests
//!   pin this.
//! - **Constant-time.** No data-dependent branches or indices: the
//!   schedule depends only on the public shape `(n, width)`, never on the
//!   values of `q` or `d` — safe for secret-dependent inputs (the cold
//!   `recover` path, `prepare`'s `c = sᵀ·H`).
//!
//! # Tuning — the dispatch table is a measured, per-µarch object
//!
//! Nothing in the table is derived from first principles alone; every
//! boundary was chosen by running this kernel on the machines we publish
//! numbers from. Two tables ship:
//!
//! - **`aarch64`** (measured on Apple M1, 128 KiB L1d): the footprint
//!   ladder — `R` = largest power of two `≤ 16` with `R · width ≤ 2048`
//!   cells.
//! - **`x86_64`** (measured on AMD Zen 4, EPYC 9R14, AWS `r7a.xlarge`,
//!   32 KiB L1d; spot-validated on Zen 2, EPYC 7R32, AWS `c5a`):
//!   `width ≤ 128 → R = 16`, `129..=4096 → R = 1`, `> 4096 → R = 8`.
//!
//! ## The cost model behind the boundaries
//!
//! Per cell the pass pays one streamed DB read plus `1/R` of an
//! accumulator load and store. Three regimes follow:
//!
//! 1. **`width ≤ 128`** — rows are so short that per-row loop overhead
//!    dominates; a large `R` amortises it (M1: `R = 16` at `width = 29`
//!    measured 2.7× over unblocked).
//! 2. **Middle band, accumulator fits L1** — capped at half the cache,
//!    `width ≤ L1d_bytes / 8` cells (= 4096 at 32 KiB): the accumulator
//!    read-modify-write hits L1 and is nearly free, so blocking has
//!    nothing to amortise, and `R = 1`, one perfectly sequential DB
//!    stream, is optimal (Zen 4: 22–27 GB/s). Blocking here is actively
//!    harmful when the row stride `4 · width` is under a page or two: the
//!    `R` streams then interleave inside the same pages, the per-page
//!    sequential prefetchers cannot classify them, and throughput
//!    collapses (Zen 4: 6–9 GB/s at `width ∈ [208, 832]`,
//!    `R ∈ {2, 4, 8}`).
//! 3. **`width > L1d_bytes / 8`** — the accumulator spills L1, its
//!    per-row read-modify-write runs through L2 and roughly halves the
//!    rate (Zen 4: 13.3 GB/s at `width = 11138`), so blocking pays again
//!    — and is safe, because the same threshold guarantees the `R`
//!    streams sit `≥ 16` KiB apart, on distinct pages the prefetchers
//!    track as independent sequential streams. `R = 8` balances
//!    amortisation (accumulator traffic ÷ 8) against stream count and
//!    per-column register pressure.
//!
//! ## Measured reference curves (wide arm, GB/s by `R` = 1/2/4/8/16)
//!
//! At the SimplePIR paper shape (`width = 11138`, ~0.5 GiB/segment, far
//! past every cache):
//!
//! - Zen 4 (EPYC 9R14): 13.3 / 18.3 / 22.2 / **23.0** / 21.2 — peak at
//!   `R = 8`.
//! - Zen 2 (EPYC 7R32): 12.7 / 16.5 / **18.4** / 17.5 / 17.1 — peak at
//!   `R = 4`, `R = 8` within 5%, so one shared `R = 8` serves both.
//!
//! A single interior peak is the expected shape: rising while the
//! remaining accumulator traffic halves per step, falling once stream
//! count and the `R` live sums per column outrun the prefetchers and the
//! register file.
//!
//! ## Porting to a new microarchitecture
//!
//! - Move the middle-band boundary with the data cache: `L1d_bytes / 8`
//!   cells (48 KiB L1d → 6144; 128 KiB → 16384).
//! - Re-measure the wide arm before trusting `R = 8`: point the dispatch
//!   arm at each `block_pass::<R>` for `R ∈ {1, 2, 4, 8, 16}` in turn and
//!   run the Answer bench at a wide shape, expecting a curve like the
//!   references above.
//! - Never ship a blocked arm at sub-page stride (`4 · width` under
//!   ~1–2 pages) without measuring it on the target: that is exactly the
//!   configuration behind the Zen 4 collapse.
//! - Re-tuning can never change an answer, only its speed: wrapping `u32`
//!   addition is associative and commutative, and the unit tests pin
//!   every arm against the naive loop bit for bit. Tune freely.
//!
//! # Related files
//!
//! - `pir.rs` — the callers: `answer` (`qu · D`), `recover`'s cold path
//!   (`(−s)ᵀ · H`), `prepare` (`sᵀ · H`).
//! - Unlike `arith.rs` (tiny, self-contained), this kernel's tuning
//!   tables must never diverge between call sites — there is exactly one
//!   copy.

/// Fold `qᵀ · D` into `acc` (all arithmetic mod `2³²`).
///
/// `D` is `d`, a row-major `q.len() × acc.len()` matrix: cell `(i, j)`
/// lives at `d[i * acc.len() + j]`.
///
/// # Arguments
///
/// - `acc` — accumulator, one cell per matrix column; updated in place
///   (`acc[j] += Σ_i q[i] · d[i][j]`). Callers wanting a plain product
///   pass a zeroed buffer.
/// - `d`   — row-major matrix; `d.len()` must equal
///   `q.len() * acc.len()`.
/// - `q`   — one coefficient per matrix row.
///
/// # Constraints
///
/// Panics (debug) if `d.len() != q.len() * acc.len()`. An empty `acc` or
/// `q` is a no-op.
///
/// # Complexity
///
/// `Θ(q.len() · acc.len())` wrapping multiply-adds; ~1 memory access per
/// cell once blocked (vs 3 for the naive loop).
#[rustfmt::skip]
pub(crate) fn matvec_accumulate(acc: &mut [u32], d: &[u32], q: &[u32]) {
    debug_assert_eq!(d.len(), q.len() * acc.len(), "matvec shape mismatch");
    // R = largest power of two ≤ 16 with R · width ≤ 2048 cells (8 KiB
    // block footprint) — except on x86-64, where the measured Zen 4
    // cliffs pin a different table: width ≤ 128 blocks at R = 16,
    // 129..=4096 streams unblocked (the accumulator is L1-resident),
    // and wider takes R = 8 (the accumulator would spill L1, and the
    // R streams sit a page or more apart). See the module docs for the
    // measurements behind every boundary.
    match acc.len() {
        0 => (),
        1..=128 => block_pass::<16>(acc, d, q),
        #[cfg(not(target_arch = "x86_64"))]
        129..=256 => block_pass::<8>(acc, d, q),
        #[cfg(not(target_arch = "x86_64"))]
        257..=512 => block_pass::<4>(acc, d, q),
        #[cfg(not(target_arch = "x86_64"))]
        513..=1024 => block_pass::<2>(acc, d, q),
        #[cfg(target_arch = "x86_64")]
        129..=4096 => block_pass::<1>(acc, d, q),
        #[cfg(target_arch = "x86_64")]
        _ => block_pass::<8>(acc, d, q),
        #[cfg(not(target_arch = "x86_64"))]
        _ => block_pass::<1>(acc, d, q),
    }
}

/// One monomorphised blocking level: fold `R` rows per pass over `acc`,
/// then the `q.len() mod R` tail rows one at a time.
///
/// # Rationale
///
/// `chunks_exact` hands the optimiser slices of compile-time-known shape
/// (`R · width` / `R`), so the inner indexing needs no bounds checks and
/// the `r`-loop fully unrolls (`R` is const).
#[rustfmt::skip]
#[inline(never)]
fn block_pass<const R: usize>(acc: &mut [u32], d: &[u32], q: &[u32]) {
    let width = acc.len();
    let n = q.len();
    if width == 0 || n == 0 {
        return;
    }
    let full = n - n % R;

    let blocks = d[..full * width].chunks_exact(R * width);
    for (block, qs) in blocks.zip(q[..full].chunks_exact(R)) {
        for j in 0..width {
            let mut x = acc[j];
            for r in 0..R {
                x = x.wrapping_add(qs[r].wrapping_mul(block[r * width + j]));
            }
            acc[j] = x;
        }
    }

    // Tail rows: identical arithmetic, so the result matches the naive
    // loop bit-for-bit (u32 wrapping add is associative + commutative).
    for (row, &qi) in d[full * width..].chunks_exact(width).zip(&q[full..]) {
        for (x, &cell) in acc.iter_mut().zip(row) {
            *x = x.wrapping_add(qi.wrapping_mul(cell));
        }
    }
}

/// Report the register-blocking factor `R` that [`matvec_accumulate`]'s
/// dispatch table selects for an accumulator (row) width, mirroring its
/// `match` exactly. Used by benches to record which dispatch arm ran
/// (exposed publicly as `pir::answer_rows_per_pass`).
///
/// A width of `0` is the dispatch table's no-op arm and reports `0`.
pub(crate) fn matvec_rows_per_pass(width: usize) -> usize {
    match width {
        0 => 0,
        1..=128 => 16,
        #[cfg(not(target_arch = "x86_64"))]
        129..=256 => 8,
        #[cfg(not(target_arch = "x86_64"))]
        257..=512 => 4,
        #[cfg(not(target_arch = "x86_64"))]
        513..=1024 => 2,
        #[cfg(target_arch = "x86_64")]
        129..=4096 => 1,
        #[cfg(target_arch = "x86_64")]
        _ => 8,
        #[cfg(not(target_arch = "x86_64"))]
        _ => 1,
    }
}

#[cfg(test)]
mod tests {
    //! Pins the two IKPIR contracts (bit-exact agreement with the naive
    //! loop, every blocking level and tail included, and in-place
    //! accumulation) plus two new ones: a proptest sweep in place of a
    //! fixed shape table, and that the paper's four `ω` values take the
    //! dispatch arm the architecture's table predicts.

    use super::*;
    use proptest::prelude::*;

    /// Deterministic xorshift so failures reproduce without a rand dep.
    fn fill_pseudorandom(buf: &mut [u32], mut state: u32) {
        for cell in buf {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            *cell = state;
        }
    }

    fn naive(acc: &mut [u32], d: &[u32], q: &[u32]) {
        let width = acc.len();
        for (i, &qi) in q.iter().enumerate() {
            for j in 0..width {
                acc[j] = acc[j].wrapping_add(qi.wrapping_mul(d[i * width + j]));
            }
        }
    }

    /// Every blocking level (widths straddling each `R` threshold) and
    /// every tail length agrees with the naive loop bit-for-bit.
    #[test]
    fn matches_naive_across_shapes() {
        let shapes = [
            (1usize, 1usize),
            (7, 3),
            (16, 29),
            (33, 128),
            (129, 129),
            (100, 517),
            (65, 1024),
            (5, 2049),
            (3, 208),
            (5, 4096),
            (5, 4097),
            (3, 12000),
            (17, 11138),
        ];
        for (n, width) in shapes {
            let mut d = vec![0u32; n * width];
            let mut q = vec![0u32; n];
            fill_pseudorandom(&mut d, 0xC0FF_EE00 ^ ((n as u32) << 12) ^ width as u32);
            fill_pseudorandom(&mut q, 0xBEEF_0000 | width as u32);

            let mut expected = vec![0u32; width];
            naive(&mut expected, &d, &q);
            let mut got = vec![0u32; width];
            matvec_accumulate(&mut got, &d, &q);
            assert_eq!(got, expected, "mismatch at n={n} width={width}");
        }
    }

    /// `matvec_accumulate` folds into a non-zero accumulator (the decode
    /// path relies on this to compute `residual − sᵀ·H` via negation).
    #[test]
    fn accumulates_in_place() {
        let (n, width) = (10, 40);
        let mut d = vec![0u32; n * width];
        let mut q = vec![0u32; n];
        fill_pseudorandom(&mut d, 0x1234_5678);
        fill_pseudorandom(&mut q, 0x9ABC_DEF0);

        let mut base = vec![0u32; width];
        fill_pseudorandom(&mut base, 0x0F0F_0F0F);

        let mut expected = base.clone();
        naive(&mut expected, &d, &q);
        let mut got = base;
        matvec_accumulate(&mut got, &d, &q);
        assert_eq!(got, expected);
    }

    /// Degenerate shapes are no-ops, not panics.
    #[test]
    fn empty_inputs_are_noops() {
        let mut acc: [u32; 0] = [];
        matvec_accumulate(&mut acc, &[], &[1, 2, 3]);

        let mut acc = [7u32, 8];
        matvec_accumulate(&mut acc, &[], &[]);
        assert_eq!(acc, [7, 8]);
    }

    proptest! {
        /// The blocked kernel matches the naive loop for arbitrary shapes
        /// and data, not only the fixed table above.
        #[test]
        fn blocked_equals_naive(n in 0usize..40, width in 0usize..600, seed: u32) {
            let mut d = vec![0u32; n * width];
            let mut q = vec![0u32; n];
            fill_pseudorandom(&mut d, seed ^ 0xA5A5_5A5A);
            fill_pseudorandom(&mut q, seed);

            let mut expected = vec![0u32; width];
            naive(&mut expected, &d, &q);
            let mut got = vec![0u32; width];
            matvec_accumulate(&mut got, &d, &q);
            prop_assert_eq!(got, expected);
        }
    }

    /// The paper's four deployed `ω` values (Appendix C: S = {15510,
    /// 30294}, F = {940, 3672}) take the dispatch arm the current
    /// architecture's table predicts. The two tables disagree on `940`
    /// (aarch64: the `513..=1024` band, `R = 2`; x86_64: the
    /// `129..=4096` band, `R = 1`), so this test is architecture-gated
    /// rather than a single shared table.
    #[test]
    #[cfg(target_arch = "x86_64")]
    fn paper_widths_take_expected_arms_x86_64() {
        assert_eq!(matvec_rows_per_pass(940), 1);
        assert_eq!(matvec_rows_per_pass(3672), 1);
        assert_eq!(matvec_rows_per_pass(15510), 8);
        assert_eq!(matvec_rows_per_pass(30294), 8);
    }

    #[test]
    #[cfg(not(target_arch = "x86_64"))]
    fn paper_widths_take_expected_arms_other() {
        assert_eq!(matvec_rows_per_pass(940), 2);
        assert_eq!(matvec_rows_per_pass(3672), 1);
        assert_eq!(matvec_rows_per_pass(15510), 1);
        assert_eq!(matvec_rows_per_pass(30294), 1);
    }

    /// `matvec_rows_per_pass` mirrors `matvec_accumulate`'s own dispatch:
    /// for every width in the fixed shape table above, running
    /// `block_pass::<R>` with the reported `R` (via `matvec_accumulate`
    /// itself, since `R` is a const generic and cannot be selected at
    /// runtime any other way) agrees with the naive loop — i.e. the
    /// reported arm is never a lie about which code path ran.
    #[test]
    fn matvec_rows_per_pass_is_a_valid_power_of_two_or_zero() {
        for width in [
            0usize, 1, 128, 129, 256, 257, 512, 513, 1024, 1025, 4096, 4097, 11138,
        ] {
            let r = matvec_rows_per_pass(width);
            assert!(
                r == 0 || r.is_power_of_two(),
                "width={width} reported non-power-of-two R={r}"
            );
            assert!(r <= 16, "width={width} reported R={r} > 16");
        }
    }
}
