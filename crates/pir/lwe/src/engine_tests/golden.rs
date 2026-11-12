//! Golden digests of the engine against `lanepir-lwe` @ 13b6a5a (PR-10 acceptance, prep S1 section 7).
//!
//! The matrix seed is fed RAW to the engine entry points (`engine::setup`), bypassing
//! `ctx.seed().derive("lwe/matrix")`: a SHAKE-derived seed gives a different `A` and `H` by design,
//! so this test is the oracle for the kernel, the ChaCha20 expansion, the samplers and the lift,
//! not a goal of bit-compatibility with LanePIR (U6).
//!
//! Every digest is SHA-256 over the buffer as little-endian `u32` words. The lifted `D`, the public
//! matrix `A` and the hint `H` were produced by LanePIR @ 13b6a5a and independently recomputed in
//! Python (RFC 8439 ChaCha20 plus numpy; `tests/kat/golden_verify.py`, which also recomputes the
//! centered FrodoPIR set), so those digests do not depend on any Rust crate version. The query,
//! answer and sampler known-answer values come from LanePIR's Rust code (the same lineage as the code
//! under test), and the centered-FrodoPIR answer digest was taken from this crate when it was pinned:
//! they pin behaviour, they are not independent recomputations.
//!
//! The lifted `D`, the hint and the answer depend on the cell representation, so every check passes
//! the one the values were made with (`LANEPIR_FRODO`, `LANEPIR_SIMPLE`): LanePIR stored FrodoPIR
//! cells canonical and SimplePIR cells centered. keyword-pir's FrodoPIR centers by default (D116);
//! `default_frodo_centering_keeps_the_query_and_the_row` runs that default against the same values.

use keyword_pir_core::{CellMatrix, Limits, PlainSpace};
use rand_chacha::ChaCha20Rng;
use rand_core::SeedableRng;
use sha2::{Digest, Sha256};

use crate::engine::{self, QueryVector};
use crate::matrix::{self, Database};
use crate::params::{Centering, LweParams};
use crate::scheme::{Frodo, LweScheme, Simple};

const KAPPA: u32 = 9;
const THREADS: usize = 4;

/// The representation of LanePIR's FrodoPIR cells, which the Frodo golden values were made with.
const LANEPIR_FRODO: Centering = Centering::Canonical;
/// The representation of LanePIR's SimplePIR cells, which the Simple golden values were made with.
const LANEPIR_SIMPLE: Centering = Centering::Centered;

fn raw_seed() -> [u8; 32] {
    let mut s = [0u8; 32];
    for (i, b) in s.iter_mut().enumerate() {
        *b = u8::try_from(i).unwrap();
    }
    s
}

/// The database cell `(i, j)`, canonical in `Z_p`, all arithmetic in wrapping `u64`.
fn db_cell(i: u32, j: u32, p: u32) -> u16 {
    let (i, j) = (u64::from(i), u64::from(j));
    let v = i
        .wrapping_mul(2_654_435_761)
        .wrapping_add(j.wrapping_mul(40_503))
        .wrapping_add((i * j).wrapping_mul(97));
    u16::try_from((v ^ (v >> 7)) % u64::from(p)).unwrap()
}

fn digest(words: &[u32]) -> String {
    let mut h = Sha256::new();
    for w in words {
        h.update(w.to_le_bytes());
    }
    h.finalize().iter().fold(String::new(), |mut s, b| {
        use std::fmt::Write;
        let _ = write!(s, "{b:02x}");
        s
    })
}

struct Expected {
    d: &'static str,
    a: &'static str,
    h: &'static str,
}

fn matrix_for(rho: u32, lanes: u32, w: u32) -> CellMatrix {
    let p = 1u32 << KAPPA;
    let omega = lanes * w;
    let cells: Vec<u16> = (0..rho)
        .flat_map(|i| (0..omega).map(move |j| db_cell(i, j, p)))
        .collect();
    CellMatrix::new(PlainSpace::pow2(KAPPA).unwrap(), rho, lanes, w, cells).unwrap()
}

fn check<S: LweScheme>(
    centering: Centering,
    rho: u32,
    lanes: u32,
    w: u32,
    n: u32,
    want: &Expected,
) {
    let lwe = LweParams::from_bits(n, KAPPA, centering).unwrap();
    let limits = Limits::DEFAULT;
    let seed = raw_seed();
    let lift = || Database::lift(matrix_for(rho, lanes, w), lwe, &limits).unwrap();

    let reference = engine::setup::<S>(lift(), seed, &limits).unwrap();
    let parallel =
        engine::setup_parallel_with_threads::<S>(lift(), seed, &limits, THREADS).unwrap();

    assert_eq!(digest(reference.db.lifted_cells()), want.d, "lifted D");
    assert_eq!(digest(reference.matrix.as_slice()), want.a, "A");
    assert_eq!(digest(reference.hint.as_slice()), want.h, "H (reference)");
    assert_eq!(
        digest(parallel.db.lifted_cells()),
        want.d,
        "lifted D (parallel)"
    );
    assert_eq!(digest(parallel.matrix.as_slice()), want.a, "A (parallel)");
    assert_eq!(digest(parallel.hint.as_slice()), want.h, "H (parallel)");

    // The standalone twins too (expand and hint separately, as `LwePir::setup` calls them).
    let a_par = matrix::expand_public_matrix_parallel_with_threads(&seed, rho, n, &limits, THREADS)
        .unwrap();
    assert_eq!(digest(a_par.as_slice()), want.a);
    let h_par = matrix::compute_hint_parallel_with_threads(
        &reference.matrix,
        &reference.db,
        &Limits::DEFAULT,
        THREADS,
    )
    .unwrap();
    assert_eq!(digest(h_par.as_slice()), want.h);
}

#[test]
fn primary_set_frodo() {
    check::<Frodo>(
        LANEPIR_FRODO,
        256,
        8,
        8,
        1566,
        &Expected {
            d: "a0cb744d89070fd52184825b53e935c0894d27a8ef2aa69efe47d7ca84d130ff",
            a: "503b4e42802d703bf8cf9d3173c9b3426ac8712229f66199c23863d250a9cbf9",
            h: "c0f9bf93536f62f30c39ef7703dfa8a6cf3b3ba6323b788a693948f8250f5d3d",
        },
    );
}

#[test]
fn primary_set_simple() {
    check::<Simple>(
        LANEPIR_SIMPLE,
        256,
        8,
        8,
        1275,
        &Expected {
            d: "c204616225f860c68094684c81c47ee504b23f0c428f6ee19157e073aa3ed9a8",
            a: "164037856edb041899beab7938f19339162bbfffe5bdb5a32d3c764c3d4d226a",
            h: "fe1f07ae822aec9e30b157895565669dcbfaf75350dba3ddc48ffe5719bc83f7",
        },
    );
}

#[test]
fn tiny_set_frodo() {
    check::<Frodo>(
        LANEPIR_FRODO,
        64,
        2,
        8,
        64,
        &Expected {
            d: "222e88a6d84eb51aa64ab4bc993375b7810994c7786e2b6ac97efc0081ceecbb",
            a: "aaeea026b15285ee0655ae9f515a10acadf28d3f60f67584acf01c400ad349f2",
            h: "269dd388b36b6253dd1182ab63b4fa85ea605470d0ae11be611c3cecb2aa7699",
        },
    );
}

#[test]
fn tiny_set_simple() {
    check::<Simple>(
        LANEPIR_SIMPLE,
        64,
        2,
        8,
        64,
        &Expected {
            d: "b1eabdac753c05d7108f46be01cd6118f1cf9ef0fed9df659081275c27799f1f",
            a: "aaeea026b15285ee0655ae9f515a10acadf28d3f60f67584acf01c400ad349f2",
            h: "b36aa38cfcd76160b65d698a96b12609c278f3adaebbc1a4591c97eb0a51535e",
        },
    );
}

/// The query and answer known-answer values pin the sampler law and the RNG consumption order
/// (secret first, then error), which a hint digest alone does not touch.
fn query_kat<S: LweScheme>(centering: Centering, n: u32, query: &str, answer: &str) {
    let lwe = LweParams::from_bits(n, KAPPA, centering).unwrap();
    let limits = Limits::DEFAULT;
    let db = Database::lift(matrix_for(256, 8, 8), lwe, &limits).unwrap();
    let setup = engine::setup::<S>(db, raw_seed(), &limits).unwrap();
    let mut rng = ChaCha20Rng::from_seed([0x01; 32]);
    let (qu, st) =
        engine::query(&setup.params, &setup.matrix, QueryVector::Unit(5), &mut rng).unwrap();
    let ans = engine::answer(&setup.db, &qu).unwrap();
    let rec = engine::recover(&setup.params, &setup.hint, &st, &ans).unwrap();
    let p = 1u32 << KAPPA;
    let want: Vec<u32> = (0..64).map(|j| u32::from(db_cell(5, j, p))).collect();
    assert_eq!(rec, want, "recover returns row 5");
    assert_eq!(digest(qu.as_slice()), query);
    assert_eq!(digest(ans.as_slice()), answer);
}

#[test]
fn query_kat_frodo() {
    query_kat::<Frodo>(
        LANEPIR_FRODO,
        1566,
        "a5393cd866708644872bb6f8508cdcfd0e6b27371520ee7d3ebbd365ab6c8dea",
        "4135eef6cbe39efacb8a747c2cfb1f694505d606de2265e67483adf8e938a80f",
    );
}

/// FrodoPIR's default representation (centered, D116) on the `query_kat` instance: the query is the
/// golden one (it does not involve the database), while the lifted `D`, the hint and the answer
/// differ from the canonical golden values, and `recover` still returns row 5. The centered `D`
/// equals the SimplePIR primary `D` (same lift) and the centered `A` and `H` are pinned to the values
/// `tests/kat/golden_verify.py` recomputes (F-LWEB-03).
#[test]
fn default_frodo_centering_keeps_the_query_and_the_row() {
    assert_eq!(Frodo::DEFAULT_CENTERING, Centering::Centered);
    let lwe = LweParams::from_bits(1566, KAPPA, Frodo::DEFAULT_CENTERING).unwrap();
    let limits = Limits::DEFAULT;
    let db = Database::lift(matrix_for(256, 8, 8), lwe, &limits).unwrap();
    let setup = engine::setup::<Frodo>(db, raw_seed(), &limits).unwrap();
    assert_eq!(
        digest(setup.db.lifted_cells()),
        "c204616225f860c68094684c81c47ee504b23f0c428f6ee19157e073aa3ed9a8",
        "centered D (equal to the SimplePIR primary D, which is centered too)"
    );
    assert_eq!(
        digest(setup.matrix.as_slice()),
        "503b4e42802d703bf8cf9d3173c9b3426ac8712229f66199c23863d250a9cbf9",
        "A does not depend on the representation"
    );
    assert_eq!(
        digest(setup.hint.as_slice()),
        "a527c1bf383e9fc70d79620ea814a773d3fb0067bda2cb1de41e7c7a4d052843",
        "centered H (the hint follows the representation)"
    );
    let mut rng = ChaCha20Rng::from_seed([0x01; 32]);
    let (qu, st) =
        engine::query(&setup.params, &setup.matrix, QueryVector::Unit(5), &mut rng).unwrap();
    assert_eq!(
        digest(qu.as_slice()),
        "a5393cd866708644872bb6f8508cdcfd0e6b27371520ee7d3ebbd365ab6c8dea",
        "the query is the canonical golden query"
    );
    let ans = engine::answer(&setup.db, &qu).unwrap();
    assert_eq!(
        digest(ans.as_slice()),
        "cdec081a1c0f17bd1fef9e141efebba6240ee6ac7cdf5d8a6e888b06b0883e0e",
        "centered answer (differs from the canonical golden answer 4135eef6...)"
    );
    let rec = engine::recover(&setup.params, &setup.hint, &st, &ans).unwrap();
    let p = 1u32 << KAPPA;
    let want: Vec<u32> = (0..64).map(|j| u32::from(db_cell(5, j, p))).collect();
    assert_eq!(rec, want, "recover returns row 5");
}

#[test]
fn query_kat_simple() {
    query_kat::<Simple>(
        LANEPIR_SIMPLE,
        1275,
        "8755585fa1796ce91bc69f13172312c273aea6c18975fc87bc4532a9797d03e6",
        "8049e92db00240ac4c14fa7cf23c1d179fa7c3dec4b0a17e38c0a6f76e3b4b41",
    );
}

fn sampler_kat<S: LweScheme>(secret: &str, error: &str) {
    let mut rng = ChaCha20Rng::from_seed([0x5A; 32]);
    let mut sec = vec![0u32; 4096];
    let mut err = vec![0u32; 4096];
    S::sample_secret(&mut rng, &mut sec);
    S::sample_error(&mut rng, &mut err);
    assert_eq!(digest(&sec), secret);
    assert_eq!(digest(&err), error);
}

#[test]
fn sampler_kat_frodo() {
    sampler_kat::<Frodo>(
        "0c1a2e644dbb69700b4586342fb844e1ba4f77ef468a7d85c7ed34c8db6a944e",
        "0122220d2904c34935cdc7bd0b61594e2d0c115f294ba9f61904ff9af8722c6b",
    );
}

#[test]
fn sampler_kat_simple() {
    sampler_kat::<Simple>(
        "06ce853cb1709d136dfdfa976a8c9d898d2b55c29ba72b1ad53fd8008b90fd7d",
        "94726fbe4db8db8d19cf0589650003b580379bae15da845cb1b9011d5737d4e4",
    );
}
