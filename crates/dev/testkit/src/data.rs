//! Test data and naive reference computations shared by the checks.
use keyword_pir_core::rand_core::{Rng, SeedableRng};
use keyword_pir_core::{CellArray, CellMatrix, PayloadCodec, PlainSpace, QueryVector, Result};
use rand_chacha::ChaCha20Rng;
use std::panic::{AssertUnwindSafe, catch_unwind};

/// The test RNG of a `u64` seed: `ChaCha20Rng::seed_from_u64(seed)`.
#[must_use]
pub fn rng(seed: u64) -> ChaCha20Rng {
    ChaCha20Rng::seed_from_u64(seed)
}

/// The test RNG of a one-byte tag: `ChaCha20Rng::from_seed([tag; 32])`.
#[must_use]
pub fn rng_from_byte(tag: u8) -> ChaCha20Rng {
    ChaCha20Rng::from_seed([tag; 32])
}

/// A payload codec of `f` fingerprint bits and `value_bytes`-byte values over `Z_{2^kappa}`, for tests.
///
/// # Panics
/// On parameters the codec rejects (`kappa` outside `1..=16`, `f` outside `1..=64`, ...): a test bug.
#[must_use]
pub fn codec(f: u32, value_bytes: u32, kappa: u32) -> PayloadCodec {
    PayloadCodec::new(
        f,
        value_bytes,
        PlainSpace::pow2(kappa).expect("kappa in 1..=16"),
    )
    .expect("codec parameters")
}

/// A uniform value in `0..n` (`n > 0`); the modulo bias is irrelevant for test data.
pub fn below<R: Rng + ?Sized>(rng: &mut R, n: u64) -> u64 {
    rng.next_u64() % n.max(1)
}

/// `n` cells of `width` uniform elements.
pub fn random_cells<R: Rng + ?Sized>(
    space: PlainSpace,
    width: u32,
    n: u64,
    rng: &mut R,
) -> Result<CellArray> {
    let total = usize::try_from(n * u64::from(width)).unwrap_or(0);
    let mask = u64::from(space.mask());
    let data = (0..total)
        .map(|_| u16::try_from(rng.next_u64() & mask).unwrap_or(0))
        .collect();
    CellArray::new(space, width, data)
}

/// `n` cells whose elements are all `value` (`0` or the maximum `p - 1`).
pub fn const_cells(space: PlainSpace, width: u32, n: u64, value: u16) -> Result<CellArray> {
    let total = usize::try_from(n * u64::from(width)).unwrap_or(0);
    CellArray::new(space, width, vec![value & space.mask(); total])
}

/// `x` as a dense vector of length `rows`; entries outside the support are zero.
pub fn dense(x: &QueryVector, rows: u32) -> Vec<u16> {
    let mut d = vec![0u16; rows as usize];
    match x {
        QueryVector::Unit(r) => {
            if let Some(v) = d.get_mut(*r as usize) {
                *v = 1;
            }
        }
        QueryVector::Sparse(s) => {
            for &(r, c) in s {
                if let Some(v) = d.get_mut(r as usize) {
                    *v = c;
                }
            }
        }
        QueryVector::Dense(v) => {
            for (a, b) in d.iter_mut().zip(v) {
                *a = *b;
            }
        }
        _ => {}
    }
    d
}

/// The reference product `x . DB mod 2^kappa` over all `omega` columns. Core has no `apply`; the testkit keeps
/// its own naive loop.
pub fn naive_product(x: &QueryVector, db: &CellMatrix) -> Vec<u16> {
    let mask = u32::from(db.space().mask());
    let omega = usize::try_from(db.omega()).unwrap_or(0);
    let mut acc = vec![0u32; omega];
    for (r, c) in dense(x, db.rows()).into_iter().enumerate() {
        if c == 0 {
            continue;
        }
        let row = u32::try_from(r).ok().and_then(|r| db.row(r)).unwrap_or(&[]);
        for (a, &v) in acc.iter_mut().zip(row) {
            *a = a.wrapping_add(u32::from(c).wrapping_mul(u32::from(v)));
        }
    }
    acc.into_iter()
        .map(|a| u16::try_from(a & mask).unwrap_or(0))
        .collect()
}

/// Run `f`, turning a panic into `None` (checks report a panic as their own failure kind).
pub fn no_panic<T>(f: impl FnOnce() -> T) -> Option<T> {
    catch_unwind(AssertUnwindSafe(f)).ok()
}

/// Lowercase hex.
pub fn hex(b: &[u8]) -> String {
    use std::fmt::Write;
    let mut s = String::with_capacity(2 * b.len());
    for x in b {
        let _ = write!(s, "{x:02x}");
    }
    s
}

/// `a + b` for cells over `Z_{2^kappa}`.
pub fn add_cells(space: PlainSpace, a: &[u16], b: &[u16]) -> Vec<u16> {
    a.iter()
        .zip(b)
        .map(|(x, y)| x.wrapping_add(*y) & space.mask())
        .collect()
}
