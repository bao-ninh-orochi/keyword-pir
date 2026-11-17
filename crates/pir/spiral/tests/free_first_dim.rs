//! Claim: processing only the real first-dimension rows
//! (`dim0 ≤ 2^ν1`) gives the same decoded answers as the same database
//! zero-padded to `2^ν1` rows (P2), with the same keys, public parameters
//! and queries — only the server's work and the database buffer shrink.
//!
//! Technique: `n = 2`, `κ = 5`, `ν2 = 3`, the development gadgets; the free
//! shape has `dim0 = 100` (`ν1 = 7`, `800` items), the P2 shape `dim0 = 128`
//! (`1024` items). The very same `800` random records are set up under both
//! (the P2 copy explicitly zero-padded to `1024` rows). Keys are generated
//! from equal rng seeds, so the public parameters and the queries are
//! byte-identical (checked), and every queried row decodes under both
//! shapes to the stored record. The vendored layer's own test
//! (`free_first_dim_decodes_like_zero_padded_p2`, `spiral/server.rs`) pins the
//! same equality at the polynomial level.

mod common;

use common::{decode, finalize, keygen, partial, query, records};
use keyword_pir_core::rand_core::SeedableRng;
use keyword_pir_spiral::db::SpiralDb;
use keyword_pir_spiral::params::{SpiralConfig, SpiralParams};
use keyword_pir_testkit::Tier;
use rand::RngExt;
use rand_chacha::ChaCha20Rng;

const P: u32 = 32; // p = 2^kappa, kappa = 5
const WIDTH: u32 = 8192; // half an item: n^2 * 4096 = 16384

fn config(dim0: u32) -> SpiralConfig {
    SpiralConfig {
        n: 2,
        kappa: 5,
        dim0,
        nu2: 3,
        t_gsw: 7,
        t_conv: 3,
        t_exp_left: 4,
        t_exp_right: 8,
        q2_bits: 19,
    }
}

#[test]
fn free_first_dimension_decodes_like_the_zero_padded_power_of_two_shape() {
    let fd = SpiralParams::new(config(100)).unwrap();
    let p2 = SpiralParams::new(config(128)).unwrap();
    assert_eq!(fd.vendored().g(), p2.vendored().g(), "same expansion depth");
    assert_eq!(fd.config().num_items(), 800);
    assert_eq!(p2.config().num_items(), 1024);

    let mut rng = ChaCha20Rng::seed_from_u64(5);
    let cells: Vec<u16> = (0..800 * WIDTH)
        .map(|_| rng.random_range(0..P) as u16)
        .collect();
    let mut padded = cells.clone();
    padded.resize((1024 * WIDTH) as usize, 0);
    let rm_fd = records(5, 800, WIDTH, cells.clone()).unwrap();
    let rm_p2 = records(5, 1024, WIDTH, padded).unwrap();
    let db_fd = SpiralDb::from_records(&fd, &rm_fd).unwrap();
    let db_p2 = SpiralDb::from_records(&p2, &rm_p2).unwrap();
    // The free database holds exactly 100/128 of the words.
    assert_eq!(db_fd.bytes() * 128, db_p2.bytes() * 100);

    // Equal seeds: the same key, the same public parameters.
    let (key_fd, pp_fd) = keygen(&fd, &mut ChaCha20Rng::seed_from_u64(6));
    let (key_p2, pp_p2) = keygen(&p2, &mut ChaCha20Rng::seed_from_u64(6));
    assert_eq!(
        pp_fd.serialize(),
        pp_p2.serialize(),
        "public parameters unchanged"
    );

    let w = WIDTH as usize;
    // Six rows at the Small and Heavy tiers (`KWPIR_TESTKIT_PROFILE`); by default the three that cover the cases
    // (row 1 in the first first-dimension block, row 8 in the second, the last row), each run on both shapes (about
    // 0.5 s per row and shape in the test profile). The databases, keys and the assertions are the same.
    let rows: &[u32] = match Tier::from_env() {
        Tier::Tiny => &[1, 8, 799],
        Tier::Small | Tier::Heavy => &[0, 1, 7, 8, 399, 799],
    };
    for &row in rows {
        let one = |params: &SpiralParams, key, db, pp| {
            let q = query(
                params,
                key,
                row,
                &mut ChaCha20Rng::seed_from_u64(1000 + u64::from(row)),
            )
            .unwrap();
            let serialized = q.serialize();
            let part = partial(params, pp, db, &q).unwrap();
            let answer = finalize(params, pp, &part).unwrap();
            let got = decode(params, key, WIDTH, &answer).unwrap();
            (serialized, got)
        };
        let (q_fd, got_fd) = one(&fd, &key_fd, &db_fd, &pp_fd);
        let (q_p2, got_p2) = one(&p2, &key_p2, &db_p2, &pp_p2);
        assert_eq!(q_fd, q_p2, "queries unchanged, row {row}");
        let want: Vec<u32> = cells[row as usize * w..(row as usize + 1) * w]
            .iter()
            .map(|&c| u32::from(c))
            .collect();
        assert_eq!(got_fd, want, "free first dimension, row {row}");
        assert_eq!(got_p2, want, "zero-padded P2, row {row}");
    }
}
