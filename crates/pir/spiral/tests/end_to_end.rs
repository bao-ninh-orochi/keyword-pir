//! End to end at the smallest parameter set of the vendored tests (`FAST_SPEC` of
//! `spiral/util.rs`: `n = 2`, `κ = 8`, `ν1 = 6`, `ν2 = 2`, gadgets 8/4/8/8, `q2` of 20 bits):
//! client key generation, a query for an index, the server's answer, and the decode equals the
//! record. Unhappy paths: wire bytes of the wrong length, and bytes of the right length with
//! garbage in them, are errors or wrong answers but never panics (the test profile has overflow
//! checks on).

mod common;

use common::{decode, finalize, keygen, partial, query, records};
use keyword_pir_core::Error;
use keyword_pir_core::rand_core::SeedableRng;
use keyword_pir_spiral::db::SpiralDb;
use keyword_pir_spiral::params::{SpiralConfig, SpiralParams};
use keyword_pir_spiral::spiral::client::{PublicParameters, Query};
use rand::RngExt;
use rand_chacha::ChaCha20Rng;

const CFG: SpiralConfig = SpiralConfig {
    n: 2,
    kappa: 8,
    dim0: 64,
    nu2: 2,
    t_gsw: 8,
    t_conv: 4,
    t_exp_left: 8,
    t_exp_right: 8,
    q2_bits: 20,
};
const WIDTH: u32 = 8192; // half an item: n^2 * 4096 = 16384

struct World {
    params: SpiralParams,
    cells: Vec<u16>,
    db: SpiralDb,
    key: keyword_pir_spiral::spiral::client::Client,
    pp: PublicParameters,
}

fn world() -> World {
    let params = SpiralParams::new(CFG).unwrap();
    let rows = params.config().num_items() as u32; // 256
    let mut rng = ChaCha20Rng::seed_from_u64(77);
    let cells: Vec<u16> = (0..rows * WIDTH)
        .map(|_| rng.random_range(0..256u32) as u16)
        .collect();
    let db =
        SpiralDb::from_records(&params, &records(8, rows, WIDTH, cells.clone()).unwrap()).unwrap();
    let (key, pp) = keygen(&params, &mut rng);
    World {
        params,
        cells,
        db,
        key,
        pp,
    }
}

#[test]
fn a_query_for_an_index_decodes_to_the_record() {
    let w = world();
    let mut rng = ChaCha20Rng::seed_from_u64(78);
    for row in [0u32, 1, 3, 4, 100, 255] {
        let q = query(&w.params, &w.key, row, &mut rng).unwrap();
        let part = partial(&w.params, &w.pp, &w.db, &q).unwrap();
        let answer = finalize(&w.params, &w.pp, &part).unwrap();
        assert_eq!(answer.len(), w.params.vendored().response_bytes());
        let got = decode(&w.params, &w.key, WIDTH, &answer).unwrap();
        let lo = row as usize * WIDTH as usize;
        let want: Vec<u32> = w.cells[lo..lo + WIDTH as usize]
            .iter()
            .map(|&c| u32::from(c))
            .collect();
        assert_eq!(got, want, "row {row}");
    }
}

#[test]
fn serialized_query_and_public_parameters_round_trip_and_answer_the_same() {
    let w = world();
    let mut rng = ChaCha20Rng::seed_from_u64(79);
    let q = query(&w.params, &w.key, 42, &mut rng).unwrap();
    let pv = w.params.vendored();
    let q_bytes = q.serialize();
    assert_eq!(q_bytes.len(), pv.query_bytes());
    let pp_bytes = w.pp.serialize();
    assert_eq!(pp_bytes.len(), pv.setup_bytes());
    let q2 = Query::deserialize(pv, &q_bytes).unwrap();
    let pp2 = PublicParameters::deserialize(pv, &pp_bytes).unwrap();
    let part = partial(&w.params, &pp2, &w.db, &q2).unwrap();
    let answer = finalize(&w.params, &pp2, &part).unwrap();
    let got = decode(&w.params, &w.key, WIDTH, &answer).unwrap();
    let lo = 42 * WIDTH as usize;
    let want: Vec<u32> = w.cells[lo..lo + WIDTH as usize]
        .iter()
        .map(|&c| u32::from(c))
        .collect();
    assert_eq!(got, want);
}

#[test]
fn wrong_length_wire_bytes_are_errors() {
    let w = world();
    let pv = w.params.vendored();
    let mut rng = ChaCha20Rng::seed_from_u64(80);
    let q_bytes = query(&w.params, &w.key, 5, &mut rng).unwrap().serialize();
    let pp_bytes = w.pp.serialize();
    let part = partial(
        &w.params,
        &w.pp,
        &w.db,
        &Query::deserialize(pv, &q_bytes).unwrap(),
    )
    .unwrap();
    let answer = finalize(&w.params, &w.pp, &part).unwrap();

    let shape = |e: Error| matches!(e, Error::ShapeMismatch { .. });
    for bytes in [&q_bytes[..0], &q_bytes[..q_bytes.len() - 1], &q_bytes[1..]] {
        assert!(shape(Query::deserialize(pv, bytes).err().unwrap()));
    }
    let mut longer = q_bytes.clone();
    longer.push(0);
    assert!(shape(Query::deserialize(pv, &longer).err().unwrap()));
    for bytes in [&pp_bytes[..0], &pp_bytes[..pp_bytes.len() - 1]] {
        assert!(shape(
            PublicParameters::deserialize(pv, bytes).err().unwrap()
        ));
    }
    for bytes in [&answer[..0], &answer[..answer.len() - 1], &answer[1..]] {
        assert!(shape(
            decode(&w.params, &w.key, WIDTH, bytes).err().unwrap()
        ));
    }
    // A row past the shape.
    assert!(matches!(
        query(&w.params, &w.key, 256, &mut rng),
        Err(Error::IndexOutOfRange { .. })
    ));
}

#[test]
fn garbled_wire_bytes_of_the_right_length_never_panic() {
    let w = world();
    let pv = w.params.vendored();
    let mut rng = ChaCha20Rng::seed_from_u64(81);

    // A query whose ciphertext bytes (everything after the seed) are all ones.
    let mut q_bytes = query(&w.params, &w.key, 9, &mut rng).unwrap().serialize();
    for b in &mut q_bytes[32..] {
        *b = 0xff;
    }
    let q = Query::deserialize(pv, &q_bytes).unwrap();
    // Either an error or a (wrong) answer; the point is that nothing panics.
    if let Ok(part) = partial(&w.params, &w.pp, &w.db, &q) {
        let _ = finalize(&w.params, &w.pp, &part);
    }

    // Public parameters with garbage after the seed.
    let mut pp_bytes = w.pp.serialize();
    for b in &mut pp_bytes[32..] {
        *b = 0xff;
    }
    if let Ok(pp) = PublicParameters::deserialize(pv, &pp_bytes) {
        let q = query(&w.params, &w.key, 9, &mut rng).unwrap();
        if let Ok(part) = partial(&w.params, &pp, &w.db, &q) {
            let _ = finalize(&w.params, &pp, &part);
        }
    }

    // Random garbage after the seed, several times, in the query and in the public parameters.
    for round in 0..4u64 {
        let mut junk = ChaCha20Rng::seed_from_u64(900 + round);
        let mut q_bytes = query(&w.params, &w.key, 9, &mut rng).unwrap().serialize();
        let mut pp_bytes = w.pp.serialize();
        for b in &mut q_bytes[32..] {
            *b = junk.random::<u8>();
        }
        for b in pp_bytes[32..].iter_mut().step_by(7) {
            *b = junk.random::<u8>();
        }
        let q = Query::deserialize(pv, &q_bytes).unwrap();
        let pp = PublicParameters::deserialize(pv, &pp_bytes).unwrap();
        if let Ok(part) = partial(&w.params, &pp, &w.db, &q) {
            let _ = finalize(&w.params, &pp, &part);
        }
    }

    // A response of garbage decodes to something (or errors), never panics.
    let junk = vec![0xffu8; pv.response_bytes()];
    let _ = decode(&w.params, &w.key, WIDTH, &junk);
}
