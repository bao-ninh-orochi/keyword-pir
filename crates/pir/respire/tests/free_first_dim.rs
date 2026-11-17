//! Claim: processing only the `DIM1` real first-dimension rows is
//! output-identical to the zero-padded power-of-two first dimension `2^ν1`, and the query
//! is smaller.
//!
//! Technique: the development parameter set at two shapes of the same fold depth, `FD`
//! (`DIM1 = 56`) and `P2` (`DIM1 = 64`, the same records followed by 8 · 2^ν2 zero ring
//! elements). (1) The first-dimension product of random expanded queries is *bit-identical*
//! (the zero rows contribute nothing). (2) The two shapes share one key and one set of public
//! parameters (neither depends on the first dimension) and decode every record identically
//! end to end. (3) The FD query and the noise estimate are smaller.

mod common;

use common::{DEV, below};
use keyword_pir_core::rand_core::SeedableRng;
use keyword_pir_respire::respire;
use keyword_pir_respire::respire::math::matrix::Matrix;
use keyword_pir_respire::respire::math::rand_sampled::RandUniformSampled;
use keyword_pir_respire::respire::scheme::{Respire, RespireParamsExpanded};
use rand_chacha::ChaCha20Rng;

/// The development set at `DIM1 = dim1`, `nu2 = 4`.
const fn dev(dim1: usize) -> RespireParamsExpanded {
    DEV.params(dim1, 4)
}

const FD: RespireParamsExpanded = dev(56);
const P2: RespireParamsExpanded = dev(64);
type Rfd = respire!(FD);
type Rp2 = respire!(P2);

fn random_record(rng: &mut ChaCha20Rng) -> <Rfd as Respire>::Record {
    let coeffs: Vec<u64> = (0..512).map(|_| below(rng, 32)).collect();
    coeffs.into()
}

#[test]
fn first_dimension_product_is_identical_to_the_zero_padded_one() {
    let mut rng = ChaCha20Rng::seed_from_u64(24);
    let records: Vec<_> = (0..Rfd::DB_SIZE).map(|_| random_record(&mut rng)).collect();
    let zero = <Rp2 as Respire>::Record::from(vec![0u64; 512]);
    let db_fd = Rfd::encode_db(|i| records[i].clone());
    let db_p2 = Rp2::encode_db(|i| records.get(i).cloned().unwrap_or_else(|| zero.clone()));
    // Rows 56..64 of the padded database are zero ring elements; the extra query slots hold
    // arbitrary ciphertexts and must not matter.
    assert_eq!(Rfd::PACKED_DIM1_SIZE, 56);
    assert_eq!(Rp2::PACKED_DIM1_SIZE, 64);
    let rlwes: Vec<Matrix<2, 1, _>> = (0..64).map(|_| Matrix::rand_uniform(&mut rng)).collect();
    let fd = Rfd::answer_first_dim(&db_fd, &rlwes[..56]);
    let p2 = Rp2::answer_first_dim(&db_p2, &rlwes);
    assert_eq!(fd.len(), 16);
    assert_eq!(fd, p2, "FD first dimension differs from the zero-padded P2");
}

#[test]
fn both_shapes_decode_the_same_records_under_one_key() {
    let mut rng = ChaCha20Rng::seed_from_u64(25);
    let (qk, pp) = Rfd::setup(&mut rng);
    let records: Vec<_> = (0..Rfd::DB_SIZE).map(|_| random_record(&mut rng)).collect();
    let zero = <Rp2 as Respire>::Record::from(vec![0u64; 512]);
    let db_fd = Rfd::encode_db(|i| records[i].clone());
    let db_p2 = Rp2::encode_db(|i| records.get(i).cloned().unwrap_or_else(|| zero.clone()));
    // Keys and public parameters are the same types for both shapes.
    for t in 0..6 {
        // Include the first and the last real record.
        let idx = match t {
            0 => 0,
            1 => Rfd::DB_SIZE - 1,
            _ => below(&mut rng, Rfd::DB_SIZE as u64) as usize,
        };
        let q_fd = Rfd::query_one(&qk, idx, &mut rng).unwrap();
        let q_p2 = Rp2::query_one(&qk, idx, &mut rng).unwrap();
        assert_eq!(q_fd.0.1.len(), 56);
        assert_eq!(q_p2.0.1.len(), 64);
        let a_fd = Rfd::answer_one(&pp, &db_fd, &q_fd).unwrap();
        let a_p2 = Rp2::answer_one(&pp, &db_p2, &q_p2).unwrap();
        let r_fd = Rfd::extract_one(&qk, &Rfd::answer_compress_chunk(&pp, &[a_fd])).unwrap();
        let r_p2 = Rp2::extract_one(&qk, &Rp2::answer_compress_chunk(&pp, &[a_p2])).unwrap();
        assert_eq!(r_fd.len(), 1);
        assert_eq!(r_fd[0], records[idx], "FD, record {idx}");
        assert_eq!(r_fd[0], r_p2[0], "FD != P2, record {idx}");
    }
}

#[test]
fn free_first_dimension_shrinks_the_query_and_the_noise() {
    assert!(Rfd::params_query_one_size() < Rp2::params_query_one_size());
    assert_eq!(
        Rp2::params_query_one_size() - Rfd::params_query_one_size(),
        8 * 56 / 8
    );
    // Fewer first-dimension rows: less noise, never more.
    assert!(Rfd::params_error_rate_estimate() < Rp2::params_error_rate_estimate());
    // For a power of two the shape is upstream's: NU1 is the derived ceil(log2 DIM1).
    assert_eq!(Rp2::NU1, 6);
    assert_eq!(Rfd::NU1, 6);
}
