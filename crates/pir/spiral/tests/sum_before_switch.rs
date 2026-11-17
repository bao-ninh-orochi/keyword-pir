//! Claim (the caveat of the Spiral lemma): the `d` answers must
//! be summed **before** the final modulus switch. Summing pre-switch keeps the
//! decoding error at the level of one answer; summing finished (switched)
//! answers pays the switch's rounding noise `d` times and the error rate
//! grows with `d`.
//!
//! Technique: stress parameters, where the rounding term
//! dominates (the smallest `q2` the ring admits, 16 bits, and `p = 1024`): `n = 2`, `ν1 = 9`, `ν2 = 1`, `κ = 10`,
//! `t_gsw/conv/left/right = 9/5/9/11`; `1024` random items of
//! `n²·4096 = 16384` coefficients per database; two seeded trials of `d = 4`
//! queries to `4` different databases under one key (`2 · 16384` decoded
//! coefficients per `d'`). For each prefix `d' = 1..4` the same partial
//! answers are (a) summed coefficientwise modulo
//! `q`, packed and switched once (`aggregate`, the merge) and (b) switched one
//! by one, the *encoded* answers added (modulo `q2` for the first row, `4p`
//! for the others) and decoded as one ciphertext (the negative control). Count
//! the decode mismatches against `Σ items mod p`. The pre-switch count must
//! stay at the `d' = 1` level (it is the single rounding's error), the
//! post-switch count must grow and be far larger at `d' = 4`. Measured with
//! the fixed seeds (mismatches out of 32768 coefficients, `d' = 1..4`):
//! pre-switch `[173, 143, 161, 174]`, post-switch `[173, 1562, 3390, 5318]`. The
//! estimator's view of the same gap is `noise::log2_failure_at`.
//!
//! The assertions use wide margins around the measured, seed-determined
//! counts so that a platform's float rounding cannot flip them.

mod common;

use common::{aggregate, keygen, partial, query, records};
use keyword_pir_core::rand_core::SeedableRng;
use keyword_pir_spiral::db::SpiralDb;
use keyword_pir_spiral::noise::{self, Model, SumPoint};
use keyword_pir_spiral::params::{SpiralConfig, SpiralParams};
use keyword_pir_spiral::spiral::arith::rescale;
use keyword_pir_spiral::spiral::client::PublicParameters;
use keyword_pir_spiral::spiral::params::{Params, Q2_VALUES};
use keyword_pir_spiral::spiral::poly::PolyMatrix;
use keyword_pir_spiral::spiral::server::{PartialAnswer, pack};
use keyword_pir_spiral::spiral::util::write_arbitrary_bits;
use keyword_pir_testkit::Tier;
use rand::RngExt;
use rand_chacha::ChaCha20Rng;

/// `p = 2^KAPPA`: the plaintext modulus of the stress parameters.
const KAPPA: u32 = 10;

const CFG: SpiralConfig = SpiralConfig {
    n: 2,
    kappa: KAPPA,
    dim0: 512,
    nu2: 1,
    t_gsw: 9,
    t_conv: 5,
    t_exp_left: 9,
    t_exp_right: 11,
    q2_bits: 16,
};

/// The negative control: switch every partial answer on its own (`pack`,
/// then rescale the first row to `q2` and the others to `4p`), add the
/// *switched* answers, and bit-pack the sum exactly as `encode` does.
fn encode_post_switch_sum(
    params: &Params,
    pp: &PublicParameters,
    partials: &[PartialAnswer],
) -> Vec<u8> {
    let q1 = 4 * params.pt_modulus;
    let q1_bits = (64 - (q1 - 1).leading_zeros()) as usize;
    let q2 = Q2_VALUES[params.q2_bits as usize];
    let q2_bits = params.q2_bits as usize;
    let (n, sz) = (params.n, params.poly_len);
    let mut first = vec![0u64; n * sz];
    let mut rest = vec![0u64; n * n * sz];
    for partial in partials {
        let packed = pack(params, &partial[0], &pp.v_packing).raw();
        let f = packed.submatrix(0, 0, 1, packed.cols);
        let r = packed.submatrix(1, 0, packed.rows - 1, packed.cols);
        for (acc, &x) in first.iter_mut().zip(&f.data) {
            *acc = (*acc + rescale(x, params.modulus, q2)) % q2;
        }
        for (acc, &x) in rest.iter_mut().zip(&r.data) {
            *acc = (*acc + rescale(x, params.modulus, q1)) % q1;
        }
    }
    let mut out = vec![0u8; params.response_bytes()];
    let mut off = 0;
    for &v in &first {
        write_arbitrary_bits(&mut out, v, off, q2_bits);
        off += q2_bits;
    }
    for &v in &rest {
        write_arbitrary_bits(&mut out, v, off, q1_bits);
        off += q1_bits;
    }
    out
}

fn mismatches(got: &[u32], want: &[u32]) -> usize {
    got.iter().zip(want).filter(|(a, b)| a != b).count()
}

#[test]
fn pre_switch_sum_stays_at_the_single_answer_level_post_switch_sum_grows_with_d() {
    const D: usize = 4;
    // The databases of the full configuration hold 1024 items (`dim0 = 512`), and each answer of a trial runs on
    // one of them (about 1.9 s in the test profile). The default tier runs the same stress parameters on 256 items
    // (`dim0 = 128`); the Small and Heavy tiers (`KWPIR_TESTKIT_PROFILE`) run the full shape. Seeds and assertions
    // are the same, and the rounding term the claim is about does not depend on `dim0`.
    let (dim0, trials) = Tier::from_env().pick((128, 2), (512, 2), (512, 2));
    let params = SpiralParams::new(SpiralConfig { dim0, ..CFG }).unwrap();
    let width = params.config().item_coefficients() as u32; // 16384
    let rows = params.config().num_items() as u32; // 1024 (256 by default)
    let mut rng = ChaCha20Rng::seed_from_u64(2026);

    let mut cells = Vec::new();
    let mut dbs = Vec::new();
    for _ in 0..D {
        let c: Vec<u16> = (0..rows * width)
            .map(|_| rng.random_range(0..1u32 << KAPPA) as u16)
            .collect();
        let rm = records(KAPPA, rows, width, c.clone()).unwrap();
        dbs.push(SpiralDb::from_records(&params, &rm).unwrap());
        cells.push(c);
    }
    let (key, pp) = keygen(&params, &mut rng);

    let mut pre = [0usize; D];
    let mut post = [0usize; D];
    for _ in 0..trials {
        let picked: Vec<u32> = (0..D).map(|_| rng.random_range(0..rows)).collect();
        let queries: Vec<_> = picked
            .iter()
            .map(|&row| query(&params, &key, row, &mut rng).unwrap())
            .collect();
        let partials: Vec<PartialAnswer> = (0..D)
            .map(|j| partial(&params, &pp, &dbs[j], &queries[j]))
            .collect::<Result<_, _>>()
            .unwrap();

        for d in 1..=D {
            let w = width as usize;
            let want: Vec<u32> = (0..w)
                .map(|t| {
                    (0..d)
                        .map(|j| u32::from(cells[j][picked[j] as usize * w + t]))
                        .sum::<u32>()
                        % (1 << KAPPA)
                })
                .collect();

            let merged = aggregate(&params, &pp, &partials[..d]).unwrap();
            let got = key.decode_response_raw(&merged).unwrap();
            let got: Vec<u32> = got.data.iter().map(|&x| x as u32).collect();
            pre[d - 1] += mismatches(&got, &want);

            let bytes = encode_post_switch_sum(params.vendored(), &pp, &partials[..d]);
            let got = key.decode_response_raw(&bytes).unwrap();
            let got: Vec<u32> = got.data.iter().map(|&x| x as u32).collect();
            post[d - 1] += mismatches(&got, &want);
        }
    }

    let symbols = trials * (width as usize);
    eprintln!("symbols per d: {symbols}; pre-switch mismatches {pre:?}; post-switch {post:?}");

    // d = 1: the two points coincide (one answer, one switch).
    assert_eq!(
        pre[0], post[0],
        "with one answer both are the same ciphertext"
    );
    // Pre-switch: the error stays at the single-answer level (measured 143 to
    // 174 per 32768 coefficients at every d; allow a wide factor).
    let base = pre[0].max(8);
    for d in 1..D {
        assert!(
            pre[d] <= 8 * base,
            "pre-switch mismatches grew with d: {pre:?}"
        );
    }
    // Post-switch: grows with d and is far above the pre-switch count at
    // d = 4 (measured: 5318 against 174).
    assert!(
        post.windows(2).all(|w| w[0] <= w[1]),
        "post-switch mismatches must grow with d: {post:?}"
    );
    assert!(
        post[D - 1] >= 10 * pre[D - 1].max(base),
        "post-switch {post:?} vs pre-switch {pre:?}"
    );

    // The estimator tells the same story at these parameters: pre-switch
    // summing is almost free in d, post-switch summing is not.
    let pre4 = noise::log2_failure(&CFG, 4, Model::Rust);
    let post4 = noise::log2_failure_at(&CFG, 4, Model::Rust, SumPoint::PostSwitch);
    assert!(post4 > pre4);
}
