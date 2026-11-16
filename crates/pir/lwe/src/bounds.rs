// PORTED-FROM: LanePIR crates/lanepir-lwe/src/bounds.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: same closed forms in log2, with `rho` widened to `u64` (a merged bound sums `rho_j`).
// `log2_lapir_failure` takes the column count (`w` for delta_Pi, `omega` for delta_lin). The
// sub-Gaussian ternary form is now the canonical `3*Delta^2/(16*rho*p^2)` (interleaved-bff-pir
// `ibff-frodo` bounds.rs @ 7e440a7) and the centered `3*Delta^2/(4*rho*p^2)`, returned as
// `Option` (none for Gaussian). New: `log2_failure`/`_alt`, `log2_merged_failure`/`_alt` (the
// ibff `log2_merged_failure`, generic in (error, centering)), `bound_forms` (labelled
// `PirBounds`), `max_kappa` (replaces `max_plaintext_bits`, geometry closure over `PlainSpace`,
// judges delta_lin). `log2_add` is deleted (core's `Log2Prob::union` replaces it). Tests: the
// `log2_add` ones are dropped, the `max_plaintext_bits` ones are ported to `max_kappa`, and the
// design tables (tall rows, merged, LanePIR-F, sub-Gaussian) are added. FrodoPIR's default is
// centered (D116; LanePIR: canonical). The ternary paper form is the Bernstein tail of the CANS
// 2026 paper (D117; LanePIR: Hoeffding), `M = p` canonical and `p/2` centered, labelled
// `"bernstein"`. The Frodo cases that pin LanePIR's own Hoeffding numbers use a test-local
// `lanepir_hoeffding` reference helper instead of the crate form; the canonical Bernstein values are
// pinned next to them, and `kappa_10_fails_all_four_configs` is now `kappa_10_separates_the_shapes`
// (the S shapes fail at 10, the centered F shapes pass at 10 and fail at 11).

//! Per-column failure-probability tails (SimplePIR's Appendix C and the Bernstein
//! form, D117), the union bound over
//! `ω` columns, and plaintext-bit selection.
//!
//! # Purpose
//!
//! The correctness clause of `prop:lin` holds "whenever every entry of `eᵀD` lies
//! in `(−Δ/2, Δ/2)`", an event whose failure
//! probability `δ_Π` is bounded per column and then unions over
//! all `ω = Lw` columns (not just the `w` columns of one record — an
//! LA-PIR must decode the whole answer vector). This module is that
//! bound, evaluated in log2 throughout so it never calls `exp()`
//! directly: `exp` underflows to exactly `0` past argument magnitude
//! `≈ 745`, which would silently turn a merely-tiny probability into a
//! reported zero. Every formula here instead stays in the exponent
//! (`log2(2·e^{−E}) = 1 − E/ln 2`), which is exact for any `E` an `f64`
//! can represent.
//!
//! # Design / architecture
//!
//! - `log2_column_failure` evaluates the tail bound `2·exp(−E)` for one
//!   column, where `E` depends on the error distribution and centering
//!   (four closed forms: the SimplePIR Gaussian tails of Appendix C and the Bernstein
//!   tail of the CANS 2026 paper, in the module-level table below).
//! - `log2_lapir_failure` unions the per-column bound over `cols` columns
//!   (`log2 cols + log2_column_failure`, capped at `0` since a probability
//!   cannot exceed `1`): `cols = w` gives `δ_Π` of one record, `cols = ω`
//!   gives `δ_lin`, the whole-vector failure probability of `prop:lin`.
//! - `log2_merged_failure` is `δ_hom` of a homomorphic merge (Prop. 2): one
//!   query on the stacked `Σ_j ρ_j` rows, over the slot's `w` columns.
//! - The `*_alt` functions are the labelled sub-Gaussian form reported next
//!   to the paper form (D21). `bound_forms` packages both as `PirBounds`.
//! - `max_kappa` tries `κ` from `MAX_PLAINTEXT_BITS` down to `1`, because
//!   `ω = Lw` and `w` itself depends on `κ` (a smaller `κ` needs more `Z_p`
//!   cells per record) — the caller supplies that dependency as a
//!   `κ ↦ MatrixShape` geometry closure. It judges `δ_lin` (over `ω`).
//!
//! # The column-failure exponents (`E`, with `Δ = 2^{32−κ}`, `p =
//! 2^κ`, `ρ` rows)
//!
//! | `ErrorDist` × `Centering` | `E` | Source |
//! |---|---|---|
//! | Gaussian σ, Centered | `Δ²/(2σ²p²ρ)` | SimplePIR Appendix C: `πT²` with `s = σ√(2π)`, `‖col‖² ≤ ρ(p/2)²` |
//! | Gaussian σ, Canonical | `Δ²/(8σ²p²ρ)` | `‖col‖² ≤ ρp²` |
//! | Ternary, Canonical | `t²/(2V + (2/3)·M·t)` with `M = p` | Bernstein (CANS 2026 paper, IKPIR `pir_params.rs`) |
//! | Ternary, Centered | the same with `M = p/2` | Bernstein, `|D_i| ≤ p/2` |
//!
//! The Bernstein parameters are `t = Δ/2`, `M` the cell bound (`p` canonical, `p/2` centered) and
//! `V = (2/3)·ρ·M²` (a ternary `e_i` has variance `2/3`, so `Var(Σ e_i D_i) ≤ V`). It is the
//! paper form for a ternary error (D117). LanePIR's own `bounds.rs` used the weaker Hoeffding
//! tail `Δ²/(8ρp²)` (canonical) there; this module no longer prints it.
//!
//! The sub-Gaussian forms (an extension, not a paper bound; paper note N2),
//! from `E[e^{λe}] ≤ e^{λ²/3}` for a ternary `e`:
//!
//! | `ErrorDist` × `Centering` | `E` |
//! |---|---|
//! | Ternary, Canonical | `3Δ²/(16ρp²)` (`X = Σ e_i D_i`, `0 ≤ D_i < p`, `P(|X| ≥ Δ/2) ≤ 2·exp(−3Δ²/(16ρp²))`) |
//! | Ternary, Centered | `3Δ²/(4ρp²)` |
//! | Gaussian | none (the Gaussian form above already is the sub-Gaussian tail) |
//!
//! # Related files
//!
//! `scheme.rs` (`ErrorDist`, `LweScheme::ERROR`/`DEFAULT_CENTERING` feed
//! these functions' `err`/`centering` arguments), `params.rs`
//! (`MAX_PLAINTEXT_BITS`), `src/engine_tests/lemma_1.rs` and `tests/noise_margin.rs`
//! (empirical cross-checks against these bounds), `docs/math/prop-lin.md`.

use crate::params::{Centering, MAX_PLAINTEXT_BITS, Q_BITS};
use crate::scheme::ErrorDist;
use keyword_pir_core::{BoundForm, Error, Log2Prob, MatrixShape, PirBounds, PlainSpace, Result};

/// `ln 2`, for converting a natural-log exponent into log2.
const LN_2: f64 = std::f64::consts::LN_2;

fn delta_and_p(plaintext_bits: u32) -> (f64, f64) {
    let delta = 2f64.powi((Q_BITS - plaintext_bits) as i32);
    let p = 2f64.powi(plaintext_bits as i32);
    (delta, p)
}

/// The Bernstein exponent `E = t²/(2V + (2/3)·M·t)` with `t = Δ/2`, `M` the cell bound (`p`
/// canonical, `p/2` centered) and `V = (2/3)·ρ·M²`: `P(|Σ e_i D_i| ≥ t) ≤ 2·exp(−E)` for a ternary
/// `e` (variance `2/3`, `|e_i D_i| ≤ M`).
fn bernstein_exponent(delta: f64, p: f64, rho: f64, centering: Centering) -> f64 {
    let m = match centering {
        Centering::Canonical => p,
        Centering::Centered => p / 2.0,
    };
    let t = delta / 2.0;
    let v = (2.0 / 3.0) * rho * m * m;
    t * t / (2.0 * v + (2.0 / 3.0) * m * t)
}

/// `log2` of one column's failure tail, `log2(2·exp(−E))`, for the four
/// `(ErrorDist, Centering)` combinations this workspace uses (module
/// docs table above).
///
/// # Arguments
///
/// - `err`            — the scheme's error distribution.
/// - `centering`       — how the database's cells are represented.
/// - `rho`             — `ρ`, the number of rows the noise term sums
///   over.
/// - `plaintext_bits`  — `κ` (`p = 2^κ`, `Δ = 2^{32−κ}`).
///
/// # Returns
///
/// `log2(2·exp(−E))`, computed as `1 − E/ln 2` — exact for any `E`,
/// including values far past where `exp(−E)` would underflow to `0`.
///
/// # Complexity
///
/// `O(1)`.
pub fn log2_column_failure(
    err: ErrorDist,
    centering: Centering,
    rho: u64,
    plaintext_bits: u32,
) -> f64 {
    let (delta, p) = delta_and_p(plaintext_bits);
    // u64 -> f64 rounds above 2^53 rows; the exponent moves by < 2^-52 relative.
    let rho_f = rho as f64;
    let delta_sq = delta * delta;
    let p_sq = p * p;
    let e = match (err, centering) {
        (ErrorDist::Gaussian { sigma }, Centering::Centered) => {
            delta_sq / (2.0 * sigma * sigma * p_sq * rho_f)
        }
        (ErrorDist::Gaussian { sigma }, Centering::Canonical) => {
            delta_sq / (8.0 * sigma * sigma * p_sq * rho_f)
        }
        (ErrorDist::Ternary, centering) => bernstein_exponent(delta, p, rho_f, centering),
    };
    1.0 - e / LN_2
}

/// The labelled sub-Gaussian column tail (`log2(2·exp(−E))`) for a ternary error:
/// canonical `E = 3Δ²/(16ρp²)`, centered `E = 3Δ²/(4ρp²)`. `None` for a Gaussian
/// error (its paper form already is the sub-Gaussian tail).
///
/// **Not** a bound the paper proves (paper note N2); reported next to the paper form.
///
/// # Complexity
///
/// `O(1)`.
pub fn log2_column_failure_subgaussian(
    err: ErrorDist,
    centering: Centering,
    rho: u64,
    plaintext_bits: u32,
) -> Option<f64> {
    if !matches!(err, ErrorDist::Ternary) {
        return None;
    }
    let (delta, p) = delta_and_p(plaintext_bits);
    let k = match centering {
        Centering::Canonical => 3.0 / 16.0,
        Centering::Centered => 3.0 / 4.0,
    };
    let e = k * delta * delta / (rho as f64 * p * p);
    Some(1.0 - e / LN_2)
}

/// The failure probability of `cols` columns over `rho` rows, `log2`, unioning
/// [`log2_column_failure`]: `cols = w` is `δ_Π`, `cols = ω` is `δ_lin`.
///
/// # Returns
///
/// `min(0, log2 cols + log2_column_failure(...))` — capped at `0` since a
/// probability is never above `1`.
///
/// # Complexity
///
/// `O(1)`.
pub fn log2_lapir_failure(
    err: ErrorDist,
    centering: Centering,
    rho: u64,
    cols: u32,
    plaintext_bits: u32,
) -> f64 {
    let per_col = log2_column_failure(err, centering, rho, plaintext_bits);
    let union = f64::from(cols).log2() + per_col;
    union.min(0.0)
}

/// [`log2_lapir_failure`] with the sub-Gaussian column tail; `None` for a Gaussian error.
pub fn log2_lapir_failure_subgaussian(
    err: ErrorDist,
    centering: Centering,
    rho: u64,
    cols: u32,
    plaintext_bits: u32,
) -> Option<f64> {
    let per_col = log2_column_failure_subgaussian(err, centering, rho, plaintext_bits)?;
    Some((f64::from(cols).log2() + per_col).min(0.0))
}

fn checked(v: f64) -> Result<Log2Prob> {
    Log2Prob::new(v)
}

/// `δ` over `cols` columns of `rho` rows (paper form) as a [`Log2Prob`].
///
/// # Errors
///
/// [`Error::InvalidParams`] if `cols == 0` or `rho == 0`, or the value is NaN (only a corrupted
/// parameter set can produce one).
pub fn log2_failure(
    err: ErrorDist,
    centering: Centering,
    rho: u64,
    cols: u32,
    plaintext_bits: u32,
) -> Result<Log2Prob> {
    if cols == 0 || rho == 0 {
        return Err(Error::invalid(
            "bounds need at least one row and one column",
        ));
    }
    checked(log2_lapir_failure(
        err,
        centering,
        rho,
        cols,
        plaintext_bits,
    ))
}

/// The sub-Gaussian counterpart of [`log2_failure`]; `Ok(None)` for a Gaussian error.
///
/// # Errors
///
/// As [`log2_failure`].
pub fn log2_failure_alt(
    err: ErrorDist,
    centering: Centering,
    rho: u64,
    cols: u32,
    plaintext_bits: u32,
) -> Result<Option<Log2Prob>> {
    if cols == 0 || rho == 0 {
        return Err(Error::invalid(
            "bounds need at least one row and one column",
        ));
    }
    log2_lapir_failure_subgaussian(err, centering, rho, cols, plaintext_bits)
        .map(checked)
        .transpose()
}

/// `δ_hom` of a homomorphic merge (Prop. 2, paper form): the failure of ONE query on the stacked
/// `N = Σ_j ρ_j` rows, over the slot's `w` columns. The `ρ_j` may differ; only their sum matters.
///
/// # Errors
///
/// As [`log2_failure`].
pub fn log2_merged_failure(
    err: ErrorDist,
    centering: Centering,
    part_rows: &[u32],
    width: u32,
    plaintext_bits: u32,
) -> Result<Log2Prob> {
    let n: u64 = part_rows.iter().map(|&r| u64::from(r)).sum();
    log2_failure(err, centering, n, width, plaintext_bits)
}

/// The sub-Gaussian counterpart of [`log2_merged_failure`]; `Ok(None)` for a Gaussian error.
///
/// # Errors
///
/// As [`log2_failure`].
pub fn log2_merged_failure_alt(
    err: ErrorDist,
    centering: Centering,
    part_rows: &[u32],
    width: u32,
    plaintext_bits: u32,
) -> Result<Option<Log2Prob>> {
    let n: u64 = part_rows.iter().map(|&r| u64::from(r)).sum();
    log2_failure_alt(err, centering, n, width, plaintext_bits)
}

/// Label of the paper form: `"bernstein"` (ternary, D117) or `"gaussian"`.
pub fn paper_label(err: ErrorDist) -> &'static str {
    match err {
        ErrorDist::Ternary => "bernstein",
        ErrorDist::Gaussian { .. } => "gaussian",
    }
}

/// Label of the sub-Gaussian form in a [`PirBounds`]: [`keyword_pir_core::BoundLabel::SubGaussian`] under its report
/// name (a construction maps a `PirBounds` name back by name; a test pins the two together). The additive hooks
/// report the typed label itself.
pub const ALT_LABEL: &str = keyword_pir_core::BoundLabel::SubGaussian.name();

/// Both bound forms of a `rho × (lanes·width)` arrangement: `delta` over `width` columns,
/// `delta_lin` over `ω = lanes·width`.
///
/// # Errors
///
/// [`Error::InvalidParams`] on a zero dimension or `ω > u32::MAX`.
pub fn bound_forms(
    err: ErrorDist,
    centering: Centering,
    rho: u32,
    width: u32,
    lanes: u32,
    plaintext_bits: u32,
) -> Result<PirBounds> {
    let omega = width
        .checked_mul(lanes)
        .ok_or_else(|| Error::invalid("lanes * width overflows u32"))?;
    let rho = u64::from(rho);
    let paper = BoundForm {
        label: paper_label(err),
        delta: log2_failure(err, centering, rho, width, plaintext_bits)?,
        delta_lin: log2_failure(err, centering, rho, omega, plaintext_bits)?,
    };
    let alt = match (
        log2_failure_alt(err, centering, rho, width, plaintext_bits)?,
        log2_failure_alt(err, centering, rho, omega, plaintext_bits)?,
    ) {
        (Some(delta), Some(delta_lin)) => Some(BoundForm {
            label: ALT_LABEL,
            delta,
            delta_lin,
        }),
        _ => None,
    };
    Ok(PirBounds { paper, alt })
}

/// Largest `κ` for which `δ_lin` (paper form, over `ω`) stays at or below `target`,
/// trying `κ` from [`MAX_PLAINTEXT_BITS`] down to `1`.
///
/// # Arguments
///
/// - `geometry` — `κ ↦ Some(shape)` for the arrangement at that `κ` (`ω = Lw` depends on `κ`
///   since a smaller plaintext modulus needs more `Z_p` cells per record), or `None` if `κ`
///   is not a valid geometry (e.g. would need `w = 0`). Zero-sized shapes are skipped too.
///
/// # Returns
///
/// `Some(space)` for the largest such `κ`, or `None` if no `κ ∈ 1..=MAX_PLAINTEXT_BITS` meets
/// `target`.
///
/// # Complexity
///
/// `O(MAX_PLAINTEXT_BITS)` calls to `geometry` and [`log2_lapir_failure`].
pub fn max_kappa(
    err: ErrorDist,
    centering: Centering,
    target: Log2Prob,
    geometry: impl Fn(PlainSpace) -> Option<MatrixShape>,
) -> Option<PlainSpace> {
    for kappa in (1..=MAX_PLAINTEXT_BITS).rev() {
        let Ok(space) = PlainSpace::pow2(kappa) else {
            continue;
        };
        let Some(shape) = geometry(space) else {
            continue;
        };
        let Ok(omega) = u32::try_from(shape.omega()) else {
            continue;
        };
        if shape.rows == 0 || omega == 0 {
            continue;
        }
        let v = log2_lapir_failure(err, centering, u64::from(shape.rows), omega, kappa);
        if v <= target.log2() {
            return Some(space);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    //! `appendix_c_numbers_match_paper` pins the four `\est` values
    //! the LanePIR paper's parameter appendix computes for its `m = 10^6`
    //! geometry; `kappa_10_separates_the_shapes`
    //! pins that one plaintext bit further misses the `2^-41` target for the S shapes and for
    //! LanePIR's own Hoeffding form, while the Bernstein form (D117) on centered cells (D116) passes
    //! the F shapes at `κ = 10` and fails them at `κ = 11`;
    //! `log2_never_underflows_at_huge_exponents` pins that this
    //! module's log-domain-only approach stays finite and informative far
    //! past where `exp()` would flatten to `0`. LanePIR's FrodoPIR stored
    //! canonical cells and proved the Hoeffding tail, so its numbers are pinned with
    //! `lanepir_hoeffding` (a test-local copy of that ported form, which the crate no longer
    //! prints); the crate's own form is the Bernstein tail (D117).

    use super::*;
    use crate::scheme::{Frodo, LweScheme, Simple};

    /// LanePIR's own ternary column tail (the form its `bounds.rs` proved, kept here only to
    /// pin the ported LanePIR-appendix numbers): Hoeffding, `E = Δ²/(8ρp²)` canonical and
    /// `Δ²/(2ρp²)` centered, unioned over `cols` columns.
    fn lanepir_hoeffding(centering: Centering, rho: u64, cols: u32, kappa: u32) -> f64 {
        let (delta, p) = delta_and_p(kappa);
        let k = match centering {
            Centering::Canonical => 8.0,
            Centering::Centered => 2.0,
        };
        let e = delta * delta / (k * rho as f64 * p * p);
        ((1.0 - e / LN_2) + f64::from(cols).log2()).min(0.0)
    }

    /// (ρ, ω) for the four paper shapes at `m = 10^6`, `κ = 9`
    /// (the LanePIR paper's parameter table; these are its `κ = 9` widths).
    const S_256: (u64, u32) = (15_500, 15_510);
    const S_1024: (u64, u32) = (30_600, 30_294);
    const F_256: (u64, u32) = (255_000, 940);
    const F_1024: (u64, u32) = (255_000, 3_672);

    #[test]
    fn appendix_c_numbers_match_paper() {
        let simple_cases = [(S_256, -290.07), (S_1024, -138.60)];
        for ((rho, omega), expected) in simple_cases {
            let got = log2_lapir_failure(Simple::ERROR, Simple::DEFAULT_CENTERING, rho, omega, 9);
            assert!(
                (got - expected).abs() < 0.01,
                "simple rho={rho} omega={omega}: got {got}, expected {expected}"
            );
        }

        // LanePIR's own Frodo numbers (Hoeffding, canonical cells), and the Bernstein values the
        // crate prints for the same shapes (canonical, then the centered default).
        let frodo_cases = [
            (F_256, -178.96, -269.38, -1092.70),
            (F_1024, -176.996, -267.41, -1090.74),
        ];
        for ((rho, omega), hoeffding, canonical, centered) in frodo_cases {
            let got = lanepir_hoeffding(Centering::Canonical, rho, omega, 9);
            assert!(
                (got - hoeffding).abs() < 0.01,
                "frodo rho={rho} omega={omega}: got {got}, expected {hoeffding}"
            );
            let got = log2_lapir_failure(Frodo::ERROR, Centering::Canonical, rho, omega, 9);
            assert!(
                (got - canonical).abs() < 0.01,
                "bernstein canonical rho={rho} omega={omega}: got {got}, expected {canonical}"
            );
            let got = log2_lapir_failure(Frodo::ERROR, Frodo::DEFAULT_CENTERING, rho, omega, 9);
            assert!(
                (got - centered).abs() < 0.01,
                "bernstein centered rho={rho} omega={omega}: got {got}, expected {centered}"
            );
        }
    }

    /// At `κ = 10` the S shapes miss the `δ ≤ 2^{-41}` target SimplePIR's Appendix C sets, and so does
    /// LanePIR's own Hoeffding form on the F shapes (canonical cells). The paper form for Frodo
    /// (Bernstein, D117) on the centered default cells (D116) passes the F shapes at `κ = 10`
    /// (about -59.7 and -57.8) and fails them at `κ = 11`; on canonical cells it fails at 10.
    #[test]
    fn kappa_10_separates_the_shapes() {
        let target = -41.0;
        for &(rho, omega) in &[S_256, S_1024] {
            let simple =
                log2_lapir_failure(Simple::ERROR, Simple::DEFAULT_CENTERING, rho, omega, 10);
            assert!(
                simple > target,
                "simple rho={rho} omega={omega}: {simple} <= {target}"
            );
        }
        for &(rho, omega) in &[F_256, F_1024] {
            let hoeffding = lanepir_hoeffding(Centering::Canonical, rho, omega, 10);
            assert!(
                hoeffding > target,
                "hoeffding rho={rho} omega={omega}: {hoeffding}"
            );
            let canonical = log2_lapir_failure(Frodo::ERROR, Centering::Canonical, rho, omega, 10);
            assert!(
                canonical > target,
                "canonical rho={rho} omega={omega}: {canonical}"
            );
            let at10 = log2_lapir_failure(Frodo::ERROR, Frodo::DEFAULT_CENTERING, rho, omega, 10);
            assert!(
                at10 <= target,
                "centered rho={rho} omega={omega}: {at10} > {target}"
            );
            let at11 = log2_lapir_failure(Frodo::ERROR, Frodo::DEFAULT_CENTERING, rho, omega, 11);
            assert!(
                at11 > target,
                "centered rho={rho} omega={omega}: {at11} <= {target}"
            );
        }
        let (e256, e1024) = (
            log2_lapir_failure(Frodo::ERROR, Centering::Centered, F_256.0, F_256.1, 10),
            log2_lapir_failure(Frodo::ERROR, Centering::Centered, F_1024.0, F_1024.1, 10),
        );
        assert!((e256 + 59.75).abs() < 0.01, "{e256}");
        assert!((e1024 + 57.78).abs() < 0.01, "{e1024}");
    }

    fn shape(space: PlainSpace, rows: u64, omega: u32, lanes: u32) -> Option<MatrixShape> {
        let _ = omega;
        Some(MatrixShape {
            rows: u32::try_from(rows).unwrap(),
            lanes,
            width: omega / lanes,
            space,
        })
    }

    fn target(v: f64) -> Log2Prob {
        Log2Prob::new(v).unwrap()
    }

    /// `max_kappa` recovers `κ = 9` at the paper's own geometry (the value the parameter table
    /// pins), since `κ = 10` just failed the target above.
    #[test]
    fn max_kappa_selects_nine_at_paper_geometry() {
        let geometry = |space: PlainSpace| {
            // ω = L*w with L = 66 and w the 256 B record width at this κ.
            let w = (256u32 * 8).div_ceil(space.kappa());
            Some(MatrixShape {
                rows: 15_500,
                lanes: 66,
                width: w,
                space,
            })
        };
        let got = max_kappa(
            Simple::ERROR,
            Simple::DEFAULT_CENTERING,
            target(-41.0),
            geometry,
        );
        assert_eq!(got.map(PlainSpace::kappa), Some(9));
    }

    /// `geometry` returning `None` (an invalid κ) is skipped, not treated as success.
    #[test]
    fn max_kappa_skips_none_geometries() {
        let got = max_kappa(
            Frodo::ERROR,
            Frodo::DEFAULT_CENTERING,
            target(-41.0),
            |space| {
                if space.kappa() > 9 {
                    None
                } else {
                    shape(space, F_256.0, F_256.1, 4)
                }
            },
        );
        assert_eq!(got.map(PlainSpace::kappa), Some(9));
    }

    #[test]
    fn max_kappa_returns_none_when_every_geometry_is_invalid() {
        let got = max_kappa(
            Frodo::ERROR,
            Frodo::DEFAULT_CENTERING,
            target(-41.0),
            |_| None,
        );
        assert_eq!(got, None);
        let got_zero = max_kappa(
            Frodo::ERROR,
            Frodo::DEFAULT_CENTERING,
            target(-41.0),
            |space| {
                Some(MatrixShape {
                    rows: 0,
                    lanes: 1,
                    width: 0,
                    space,
                })
            },
        );
        assert_eq!(got_zero, None);
    }

    /// A target more negative than even `κ = 1` (the most forgiving point, largest `Δ`) can
    /// reach is genuinely unreachable.
    #[test]
    fn max_kappa_returns_none_when_target_is_out_of_reach() {
        let got = max_kappa(
            Frodo::ERROR,
            Frodo::DEFAULT_CENTERING,
            target(-1e18),
            |space| {
                Some(MatrixShape {
                    rows: 1,
                    lanes: 1,
                    width: 1,
                    space,
                })
            },
        );
        assert_eq!(got, None);
    }

    /// Huge `ρ` (hence tiny `E`, near-zero failure) and tiny `ρ` = 1 at
    /// `κ = 1` (huge `E`) both stay finite, monotone, and never report a
    /// value above `0` (a valid log2-probability) or `NaN`/`inf`.
    #[test]
    fn log2_never_underflows_at_huge_exponents() {
        for &kappa in &[1u32, 9, 16] {
            for &rho in &[1u64, 8192, u64::from(crate::params::MAX_LWE_DIM)] {
                let v = log2_column_failure(ErrorDist::Ternary, Centering::Canonical, rho, kappa);
                assert!(v.is_finite(), "kappa={kappa} rho={rho} v={v}");
                assert!(v <= 1.0, "kappa={kappa} rho={rho} v={v} exceeds log2(2)=1");
            }
        }
        // A pathologically small rho=1, kappa=1 gives the largest E this
        // module can be asked to evaluate; it must not be NaN or -inf.
        let extreme = log2_column_failure(
            ErrorDist::Gaussian { sigma: 6.4 },
            Centering::Centered,
            1,
            1,
        );
        assert!(extreme.is_finite());
    }

    /// The tall-row table (N = 1.13e6 stacked rows, κ = 9, canonical Frodo
    /// cells; the centered default is pinned in `lwe_tests.rs`). The paper form is the Bernstein
    /// tail (D117); LanePIR's Hoeffding values (-34.0 and -32.0) stay above it.
    #[test]
    fn tall_table_matches_design() {
        let n = 1_130_000u32;
        let cases = [
            (235u32, -34.0, -55.15, -55.4),
            (232, -34.0, -55.17, -55.4),
            (918, -32.0, -53.19, -53.4),
            (914, -32.0, -53.19, -53.4),
        ];
        for (w, hoeffding, bernstein, sub) in cases {
            let b = bound_forms(Frodo::ERROR, Centering::Canonical, n, w, 1, 9).unwrap();
            assert_eq!(b.paper.label, "bernstein");
            assert!(
                (b.paper.delta.log2() - bernstein).abs() < 0.05,
                "w={w}: {:?}",
                b.paper
            );
            let h = lanepir_hoeffding(Centering::Canonical, u64::from(n), w, 9);
            assert!((h - hoeffding).abs() < 0.05, "w={w}: {h}");
            assert!(b.paper.delta.log2() < h, "Bernstein is the stronger tail");
            assert_eq!(
                b.paper.delta, b.paper.delta_lin,
                "one lane: delta == delta_lin"
            );
            let alt = b.alt.unwrap();
            assert_eq!(alt.label, "subgaussian");
            assert!((alt.delta.log2() - sub).abs() < 0.05, "w={w}: {alt:?}");
        }
        // kpir-kvs-f: d = 4 probes add at most two bits.
        let b = bound_forms(Frodo::ERROR, Centering::Canonical, n, 918, 1, 9).unwrap();
        let four = b.paper.delta.times(4).log2();
        assert!((four + 51.19).abs() < 0.05, "{four}");
    }

    /// Sigma_hom on the tall shape at κ = 8, w = 1032, rho = N (also as four parts summing to N),
    /// canonical cells, Bernstein.
    #[test]
    fn merged_failure_depends_on_the_sum_only() {
        let whole =
            log2_merged_failure(Frodo::ERROR, Centering::Canonical, &[1_130_000], 1032, 8).unwrap();
        assert!((whole.log2() + 1002.45).abs() < 0.05, "{whole:?}");
        let parts = log2_merged_failure(
            Frodo::ERROR,
            Centering::Canonical,
            &[282_500, 282_500, 282_500, 282_500],
            1032,
            8,
        )
        .unwrap();
        assert_eq!(whole, parts);
        let uneven =
            log2_merged_failure(Frodo::ERROR, Centering::Canonical, &[1, 1_129_999], 1032, 8)
                .unwrap();
        assert_eq!(whole, uneven);
        let alt =
            log2_merged_failure_alt(Frodo::ERROR, Centering::Canonical, &[1_130_000], 1032, 8)
                .unwrap()
                .unwrap();
        assert!(alt < whole);
    }

    /// LanePIR-F: delta_lin over omega = 3672 and delta over w = 918 at rho = 255 000, kappa = 9.
    /// LanePIR's canonical Hoeffding values (the ported LanePIR-appendix numbers), then the Bernstein
    /// values of the crate's paper form on canonical and on centered cells.
    #[test]
    fn lanepir_f_values() {
        assert!(
            (lanepir_hoeffding(Centering::Canonical, 255_000, 3_672, 9) + 176.996).abs() < 0.01
        );
        assert!((lanepir_hoeffding(Centering::Canonical, 255_000, 918, 9) + 178.996).abs() < 0.01);
        let b = bound_forms(Frodo::ERROR, Centering::Canonical, 255_000, 918, 4, 9).unwrap();
        assert!((b.paper.delta_lin.log2() + 267.41).abs() < 0.01);
        assert!((b.paper.delta.log2() + 269.41).abs() < 0.01);
        let b = bound_forms(Frodo::ERROR, Centering::Centered, 255_000, 918, 4, 9).unwrap();
        assert!((b.paper.delta_lin.log2() + 1090.74).abs() < 0.01);
        assert!((b.paper.delta.log2() + 1092.74).abs() < 0.01);
    }

    #[test]
    fn gaussian_has_no_alt_form() {
        let b = bound_forms(Simple::ERROR, Simple::DEFAULT_CENTERING, 30_607, 918, 33, 9).unwrap();
        assert_eq!(b.paper.label, "gaussian");
        assert!(b.alt.is_none());
    }

    /// Centered cells at kappa = 10, rho = 255 000, omega = 3672: the Bernstein paper form reaches
    /// -57.8 (so -40 passes, D117) and the labelled sub-Gaussian form -58.3, a little tighter.
    /// LanePIR's Hoeffding tail would read -34.6 and miss -40.
    #[test]
    fn centered_ternary_forms_at_kappa_10() {
        let b = log2_lapir_failure(Frodo::ERROR, Centering::Centered, 255_000, 3_672, 10);
        let s =
            log2_lapir_failure_subgaussian(Frodo::ERROR, Centering::Centered, 255_000, 3_672, 10)
                .unwrap();
        let h = lanepir_hoeffding(Centering::Centered, 255_000, 3_672, 10);
        assert!((b + 57.78).abs() < 0.01, "{b}");
        assert!((s + 58.35).abs() < 0.01, "{s}");
        assert!((h + 34.6).abs() < 0.1, "{h}");
        assert!(s < b && b < h);
    }

    #[test]
    fn zero_dimensions_are_rejected() {
        assert!(log2_failure(Frodo::ERROR, Centering::Canonical, 0, 1, 9).is_err());
        assert!(log2_failure(Frodo::ERROR, Centering::Canonical, 1, 0, 9).is_err());
        assert!(bound_forms(Frodo::ERROR, Centering::Canonical, 1, u32::MAX, 2, 9).is_err());
    }

    /// The report name of the second form is the name of `BoundLabel::SubGaussian`, and both paper names
    /// denote the paper form (#112): the constructions map the strings back to the typed label by name.
    #[test]
    fn form_labels_match_the_typed_bound_labels() {
        use keyword_pir_core::BoundLabel;
        assert_eq!(ALT_LABEL, BoundLabel::SubGaussian.name());
        for err in [ErrorDist::Ternary, ErrorDist::Gaussian { sigma: 3.2 }] {
            assert_eq!(
                BoundLabel::from_name(paper_label(err)),
                Some(BoundLabel::Paper)
            );
        }
    }
}
