//! Claim (the RLWE lemma, Respire instance): `d` answers of the same key and
//! public parameters, summed *before Compress* and compressed once, decode to the
//! coefficientwise sum of the `d` queried records mod `p`, wherever the records
//! sit in their ring elements; the unmerged answers decode to their own records.
//!
//! Technique: the development set (`d = 3` and, for the lemma's `d`, `d = 4`) at its
//! own shape, and each of the four paper parameter sets at a toy shape (`DIM1 = 24`,
//! `nu2 = 3`; the sets, not the shapes, are what varies, including `D3 = 2048` and the
//! narrow compression noise of the `l = 1024` sets). Random full-range records, fixed
//! seeds, one shared key and public-parameter set per run. *Position condition*: a
//! Respire record sits at one of `D1/D3` positions `gamma` of its ring element; the
//! private rotation moves it to position `0`, so tuples of records at different `gamma`
//! merge with no layout constraint: the queried records are chosen to cover equal and
//! different `gamma`. (`d = 4` on the development set is outside its own `2^-40` target,
//! `log2 delta = -31.2`; the seeded runs decode, and the `d = 4` paper sets are tested on
//! their own parameters.)
//!
//! Phase 1 drives the vendored scheme directly (`answer_one`, `answer_sum_compress`,
//! `extract_one`); the `AdditivePir` wrapper that ibff's version of this file used is phase 2.

mod common;

use common::{DEV_PART, Set, below};
use keyword_pir_core::rand_core::SeedableRng;
use keyword_pir_respire::respire;
use keyword_pir_respire::respire::scheme::{Respire, RespireParamsExpanded};
use keyword_pir_testkit::Tier;
use rand_chacha::ChaCha20Rng;

/// The databases of one key: `d` databases of `DB_SIZE` records of `width` coefficients each.
struct Fixture<S: Respire> {
    key: S::QueryKey,
    pp: S::PublicParams,
    dbs: Vec<S::Database>,
    data: Vec<Vec<Vec<u32>>>,
    width: usize,
}

fn fixture<S: Respire>(rng: &mut ChaCha20Rng, d: usize, width: usize) -> Fixture<S> {
    let (key, pp) = S::setup(rng);
    let mut dbs = vec![];
    let mut data = vec![];
    for _ in 0..d {
        let records: Vec<Vec<u32>> = (0..S::DB_SIZE)
            .map(|_| (0..width).map(|_| below(rng, 32) as u32).collect())
            .collect();
        dbs.push(S::encode_db(|i| S::record_from_coeffs(&records[i])));
        data.push(records);
    }
    Fixture {
        key,
        pp,
        dbs,
        data,
        width,
    }
}

impl<S: Respire> Fixture<S> {
    /// Query `rows[j]` of database `j` for every `j`; check the merged answer and every
    /// unmerged answer.
    fn check(&self, rng: &mut ChaCha20Rng, rows: &[usize]) {
        let w = self.width;
        let partials: Vec<_> = rows
            .iter()
            .enumerate()
            .map(|(j, &row)| {
                let q = S::query_one(&self.key, row, rng).unwrap();
                S::answer_one(&self.pp, &self.dbs[j], &q).unwrap()
            })
            .collect();

        // Merged: sum before Compress, compress once.
        let merged = S::answer_sum_compress(&self.pp, &partials).unwrap();
        let out = S::extract_one(&self.key, &merged).unwrap();
        let got = S::record_to_coeffs(&out[0], w);
        assert_eq!(got.len(), w);
        for (t, &g) in got.iter().enumerate() {
            let want = rows
                .iter()
                .enumerate()
                .map(|(j, &r)| self.data[j][r][t])
                .sum::<u32>()
                % 32;
            assert_eq!(g, want, "merged, rows {rows:?}, coefficient {t}");
        }

        // Unmerged: each answer decodes to its own record (same partial answers).
        for (j, (p, &r)) in partials.iter().zip(rows).enumerate() {
            let answer = S::answer_compress_chunk(&self.pp, std::slice::from_ref(p));
            let out = S::extract_one(&self.key, &answer).unwrap();
            assert_eq!(
                S::record_to_coeffs(&out[0], w),
                self.data[j][r],
                "unmerged, database {j}, row {r}"
            );
        }
    }

    fn random_rows(&self, rng: &mut ChaCha20Rng, d: usize) -> Vec<usize> {
        (0..d)
            .map(|_| below(rng, S::DB_SIZE as u64) as usize)
            .collect()
    }
}

/// A record at position `gamma` of ring element `poly`: row `poly * (D1/D3) + gamma`.
fn row_at<S: Respire>(poly: usize, gamma: usize) -> usize {
    poly * S::PACK_RATIO_DB + gamma
}

type Dev = respire!(DEV_PART);

#[test]
fn merged_sum_decodes_for_the_dev_set_at_d3_and_d4() {
    let mut rng = ChaCha20Rng::seed_from_u64(31);
    // 4 random index tuples per `d` at the Small and Heavy tiers (`KWPIR_TESTKIT_PROFILE`), 2 by default (a tuple
    // runs `d` answers of the development shape, about 0.3 s each in the test profile). The first tuples of the
    // full run, the same seed and the same assertion.
    let tuples = Tier::from_env().pick(2, 4, 4);
    for d in [3usize, 4] {
        let fx = fixture::<Dev>(&mut rng, d, 423);
        for _ in 0..tuples {
            let rows = fx.random_rows(&mut rng, d);
            fx.check(&mut rng, &rows);
        }
    }
}

#[test]
fn the_position_condition_is_automatic_records_at_any_gamma_merge() {
    let mut rng = ChaCha20Rng::seed_from_u64(32);
    let prd = Dev::PACK_RATIO_DB;
    assert_eq!(
        prd, 4,
        "four records share a ring element in the dev preset"
    );
    let fx = fixture::<Dev>(&mut rng, 3, 423);
    // gamma patterns: all equal, all different, mixed, extremes.
    let patterns: [[usize; 3]; 6] = [
        [0, 0, 0],
        [1, 1, 1],
        [0, 1, 2],
        [3, 2, 1],
        [2, 2, 3],
        [3, 0, 3],
    ];
    // All six patterns and all four shifts at the Small and Heavy tiers (`KWPIR_TESTKIT_PROFILE`); by default the
    // first three patterns (equal at 0, equal at 1, all different) and the shifts 0 and 1, which cover equal and
    // different `gamma` and a rotation of the tuple (about 0.4 s per check in the test profile).
    let (n_patterns, n_shifts) = Tier::from_env().pick((3, 2), (6, prd), (6, prd));
    for gammas in patterns.into_iter().take(n_patterns) {
        let rows: Vec<usize> = gammas
            .iter()
            .map(|&g| row_at::<Dev>(below(&mut rng, 1024) as usize, g))
            .collect();
        assert_eq!(rows.iter().map(|r| r % prd).collect::<Vec<_>>(), gammas);
        fx.check(&mut rng, &rows);
    }
    // The same three records, rotated through every gamma shift of the whole tuple.
    let base: Vec<usize> = (0..3).map(|_| below(&mut rng, 1024) as usize).collect();
    for shift in 0..n_shifts {
        let rows: Vec<usize> = base
            .iter()
            .enumerate()
            .map(|(j, &a)| row_at::<Dev>(a, (j + shift) % prd))
            .collect();
        fx.check(&mut rng, &rows);
    }
}

macro_rules! paper_set_test {
    ($name:ident, $set:expr, $d:expr, $width:expr) => {
        #[test]
        fn $name() {
            const SET: Set = $set;
            const PARAMS: RespireParamsExpanded = SET.params(24, 3);
            type Toy = respire!(PARAMS);
            let mut rng = ChaCha20Rng::seed_from_u64(33);
            let fx = fixture::<Toy>(&mut rng, $d, $width);
            for _ in 0..3 {
                let rows = fx.random_rows(&mut rng, $d);
                fx.check(&mut rng, &rows);
            }
            // The first and the last record of the shape, together.
            let edge: Vec<usize> = (0..$d)
                .map(|j| if j % 2 == 0 { 0 } else { Toy::DB_SIZE - 1 })
                .collect();
            fx.check(&mut rng, &edge);
            assert!(Toy::PACK_RATIO_DB == 1 || Toy::PACK_RATIO_DB == 4);
        }
    };
}

paper_set_test!(
    merged_sum_decodes_for_the_l256_d3_set,
    common::L256_D3,
    3,
    423
);
paper_set_test!(
    merged_sum_decodes_for_the_l256_d4_set,
    common::L256_D4,
    4,
    423
);
paper_set_test!(
    merged_sum_decodes_for_the_l1024_d3_set,
    common::L1024_D3,
    3,
    1652
);
paper_set_test!(
    merged_sum_decodes_for_the_l1024_d4_set,
    common::L1024_D4,
    4,
    1652
);

#[test]
fn one_key_and_one_public_parameter_set_serve_every_database_and_query() {
    // `fixture` draws one key and one `pp` and encodes `d` databases; the queries are
    // independent encryptions under that key. Two queries for the same row differ (fresh
    // randomness per query) yet decode the same record.
    let mut rng = ChaCha20Rng::seed_from_u64(34);
    let fx = fixture::<Dev>(&mut rng, 3, 423);
    let mut seen = vec![];
    for _ in 0..2 {
        let q = Dev::query_one(&fx.key, 7, &mut rng).unwrap();
        // The query carries a fresh seed for each of its two seeded encodings.
        seen.push(q.0.0);
    }
    assert_ne!(seen[0], seen[1], "query seeds repeat");
    fx.check(&mut rng, &[7, 7, 7]);
}
