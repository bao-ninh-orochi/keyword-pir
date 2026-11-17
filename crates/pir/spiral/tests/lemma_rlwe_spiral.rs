//! Claim: the paper's *Lemma (Spiral merge)*. The server adds the `d`
//! pre-switch answers of `d` queries (same key, same public parameters,
//! `d` different databases) and switches once; the one answer decodes to the
//! coefficientwise sum of the `d` queried rows modulo `p`, with per-lane error
//! `E₁ = (E − (d−1)·|ϱ|)/d` (the merged noise is `d` times the main term plus
//! one packing and one rounding); the sum is meaningful only because the
//! `d` cells sit at equal coefficient positions (position condition).
//!
//! Technique: the development parameters of the interleaved-bff-pir preset `dev-spiral-l256-d3` (`n = 2`, `κ = 5`,
//! `merge` shape `dim0 = 128`, `ν2 = 1`: 256 items of `n²·4096 = 16384`
//! coefficients at the crate's ring degree, `d = 4096`), fixed seeds, random databases filled to the width
//! `Λ·w = 8037` of the preset at `d = 2048` (half an item here). Hard equalities: for many random index tuples at `d = 3`
//! and `d = 4` the merged answer decodes to `Σ_j row_j mod p` at *every*
//! coefficient; `recover_each` returns each row; one key and one public-
//! parameter set serve all databases; the merged answer is exactly one
//! answer long. The failure bound of the `Rust` estimator at these parameters is `≈ 2^-378` at
//! `d = 4` (the exact gadget digit, `d = 4096`; `noise::log2_failure`): any decode error would be a bug, not
//! noise.

mod common;

use common::{aggregate, decode, finalize, keygen, partial, query, records};
use keyword_pir_core::Error;
use keyword_pir_core::rand_core::SeedableRng;
use keyword_pir_spiral::db::SpiralDb;
use keyword_pir_spiral::params::{SpiralConfig, SpiralParams};
use keyword_pir_testkit::Tier;
use rand::RngExt;
use rand_chacha::ChaCha20Rng;

const P: u32 = 32;

/// The `merge` shape of the development preset `dev-spiral-l256-d3` of interleaved-bff-pir
/// (`presets.rs` there): `dim0 = 128`, `nu2 = 1`, gadgets 7/3/4/8, `q2` of 19 bits.
const DEV_MERGE: SpiralConfig = SpiralConfig {
    n: 2,
    kappa: 5,
    dim0: 128,
    nu2: 1,
    t_gsw: 7,
    t_conv: 3,
    t_exp_left: 4,
    t_exp_right: 8,
    q2_bits: 19,
};

/// `Λ · w = 19 · 423` cells of the preset's record (half an item at `d = 4096`).
const WIDTH: u32 = 8037;

struct Setup {
    params: SpiralParams,
    width: u32,
    rows: u32,
    cells: Vec<Vec<u16>>,
    dbs: Vec<SpiralDb>,
}

fn setup(d: usize, rng: &mut ChaCha20Rng) -> Setup {
    let params = SpiralParams::new(DEV_MERGE).unwrap();
    let width = WIDTH;
    let rows = params.config().num_items() as u32; // 256: a full database
    let mut cells = Vec::new();
    let mut dbs = Vec::new();
    for _ in 0..d {
        let c: Vec<u16> = (0..rows * width)
            .map(|_| rng.random_range(0..P) as u16)
            .collect();
        let rm = records(5, rows, width, c.clone()).unwrap();
        dbs.push(SpiralDb::from_records(&params, &rm).unwrap());
        cells.push(c);
    }
    Setup {
        params,
        width,
        rows,
        cells,
        dbs,
    }
}

#[test]
fn merged_answer_decodes_to_the_sum_of_the_rows_for_many_index_tuples() {
    // 6 random index tuples per `d` at the Small and Heavy tiers (`KWPIR_TESTKIT_PROFILE`), 2 by default (each
    // tuple runs `d` answers on databases of 256 items, about 0.5 s each in the test profile). The databases and the
    // key are drawn first, so the first two tuples are the first two of the six; the assertion is the same.
    let trials = Tier::from_env().pick(2, 6, 6);
    for d in [3usize, 4] {
        let mut rng = ChaCha20Rng::seed_from_u64(100 + d as u64);
        let s = setup(d, &mut rng);
        let (key, pp) = keygen(&s.params, &mut rng);
        assert_eq!(
            s.params.vendored().setup_bytes() as u64,
            pp.serialize().len() as u64
        );
        let one_answer = s.params.vendored().response_bytes();

        let w = s.width as usize;
        for trial in 0..trials {
            let rows: Vec<u32> = (0..d).map(|_| rng.random_range(0..s.rows)).collect();
            let queries: Vec<_> = rows
                .iter()
                .map(|&row| query(&s.params, &key, row, &mut rng).unwrap())
                .collect();
            let partials: Vec<_> = (0..d)
                .map(|j| partial(&s.params, &pp, &s.dbs[j], &queries[j]))
                .collect::<Result<_, _>>()
                .unwrap();
            let merged = aggregate(&s.params, &pp, &partials).unwrap();
            assert_eq!(
                merged.len(),
                one_answer,
                "one merged answer is one answer long"
            );
            let got = decode(&s.params, &key, s.width, &merged).unwrap();
            assert_eq!(got.len(), w);
            for (t, &g) in got.iter().enumerate() {
                let want: u32 = (0..d)
                    .map(|j| u32::from(s.cells[j][rows[j] as usize * w + t]))
                    .sum::<u32>()
                    % P;
                assert_eq!(g, want, "d = {d}, trial {trial}, coefficient {t}");
            }
        }
    }
}

#[test]
fn each_answer_returns_its_queried_row_under_the_same_key_and_public_parameters() {
    let d = 3usize;
    let mut rng = ChaCha20Rng::seed_from_u64(7);
    let s = setup(d, &mut rng);
    let (key, pp) = keygen(&s.params, &mut rng);
    let rows = [3u32, 200, 255];
    let queries: Vec<_> = rows
        .iter()
        .map(|&row| query(&s.params, &key, row, &mut rng).unwrap())
        .collect();
    let w = s.width as usize;
    for j in 0..d {
        let part = partial(&s.params, &pp, &s.dbs[j], &queries[j]).unwrap();
        let answer = finalize(&s.params, &pp, &part).unwrap();
        let got = decode(&s.params, &key, s.width, &answer).unwrap();
        let want: Vec<u32> = s.cells[j][rows[j] as usize * w..(rows[j] as usize + 1) * w]
            .iter()
            .map(|&c| u32::from(c))
            .collect();
        assert_eq!(got, want, "row {j}");
    }
}

#[test]
fn queries_are_fresh_and_malformed_inputs_are_errors() {
    let mut rng = ChaCha20Rng::seed_from_u64(9);
    let s = setup(2, &mut rng);
    let (key, pp) = keygen(&s.params, &mut rng);
    let q1 = query(&s.params, &key, 1, &mut rng).unwrap();
    let q2 = query(&s.params, &key, 1, &mut rng).unwrap();
    assert_ne!(
        q1.serialize(),
        q2.serialize(),
        "the same row must not give the same query twice"
    );

    // An item at or past the shape is an index error.
    assert!(matches!(
        query(&s.params, &key, 256, &mut rng),
        Err(Error::IndexOutOfRange { .. })
    ));

    // A key from another parameter set is rejected, not mis-used.
    let other = SpiralParams::new(SpiralConfig {
        dim0: 64,
        ..*s.params.config()
    })
    .unwrap();
    let (other_key, _) = keygen(&other, &mut rng);
    assert!(matches!(
        query(&s.params, &other_key, 1, &mut rng),
        Err(Error::Mismatch { .. })
    ));
    let part = partial(&s.params, &pp, &s.dbs[0], &q1).unwrap();
    let answer = finalize(&s.params, &pp, &part).unwrap();
    assert!(matches!(
        decode(&other, &key, s.width, &answer),
        Err(Error::ShapeMismatch { .. } | Error::Mismatch { .. })
    ));

    // An empty batch of partial answers is an error.
    assert!(aggregate(&s.params, &pp, &[]).is_err());
    // A truncated answer is a length error, not a panic.
    assert!(matches!(
        decode(&s.params, &key, s.width, &answer[1..]),
        Err(Error::ShapeMismatch { .. })
    ));
}

#[test]
fn setup_rejects_records_that_do_not_fit_the_parameter_set() {
    let params = SpiralParams::new(DEV_MERGE).unwrap();
    let mk = |kappa: u32, rows: u32, width: u32| {
        records(kappa, rows, width, vec![0; (rows * width) as usize]).unwrap()
    };
    let bad = |rm| SpiralDb::from_records(&params, &rm).err().unwrap();
    // A matrix over another modulus.
    assert!(matches!(bad(mk(6, 2, 3)), Error::Mismatch { .. }));
    // More rows than `dim0 * 2^nu2`.
    assert!(matches!(bad(mk(5, 257, 3)), Error::ShapeMismatch { .. }));
    // A row wider than an item (`n^2 * 4096`).
    assert!(matches!(bad(mk(5, 2, 16385)), Error::ShapeMismatch { .. }));
    // Fewer rows than the shape holds is fine (zero items are added).
    assert!(SpiralDb::from_records(&params, &mk(5, 5, 16384)).is_ok());
}

/// `ϱ = q mod p` (the deterministic error of one wrap of `Δ·Σ m_j` past `q`)
/// is `1` for every supported plaintext modulus, so the `(d − 1)·|ϱ|` term of
/// the lemma is at most `d − 1` and negligible next to the noise.
#[test]
fn the_ring_modulus_is_one_modulo_every_supported_plaintext_modulus() {
    for kappa in 1..=16u32 {
        let params = SpiralParams::new(SpiralConfig { kappa, ..DEV_MERGE }).unwrap();
        let q = params.vendored().modulus;
        assert_eq!(q % (1u64 << kappa), 1, "kappa = {kappa}");
    }
}
