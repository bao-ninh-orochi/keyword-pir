//! YPIR+SP end to end at small shapes: the client's fresh secret and keys, the server's silent preprocessing, the
//! first pass, the packing and the modulus switch, and the client's decoding, against the database rows.

mod ypir_common;

use keyword_pir_core::Error;
use keyword_pir_spiral::spiral::poly::PolyMatrix;
use keyword_pir_spiral::ypir::client::{YpirClient, pack_query};
use keyword_pir_spiral::ypir::packing::Condensed;
use keyword_pir_spiral::ypir::params::PT_MODULUS;
use ypir_common::{query_once, random_server, rng};

fn round_trip(rows: usize, instances: usize, seed: u64) {
    let (server, _params) = random_server(rows, instances, PT_MODULUS, seed);
    let offline = server.perform_offline_precomputation_simplepir().unwrap();
    // block edges, the first and last row, and a few interior rows
    let mut indices = vec![0usize, 1, 2047, rows - 1, rows / 2];
    if rows > 2048 {
        indices.extend([2048, 2049, rows - 2048, rows - 2049]);
    }
    indices.sort_unstable();
    indices.dedup();
    for (n, idx) in indices.into_iter().enumerate() {
        let (decoded, response, _c) = query_once(&server, &offline, idx, seed * 100 + n as u64);
        assert_eq!(response.len(), instances);
        assert!(response.iter().all(|ct| ct.len() == 12_288));
        let want: Vec<u64> = server.get_row(idx).iter().map(|x| u64::from(*x)).collect();
        assert_eq!(
            decoded, want,
            "rows {rows} instances {instances} index {idx}"
        );
    }
}

#[test]
fn rows_2048_one_instance() {
    round_trip(2048, 1, 1);
}

#[test]
fn rows_2048_two_instances() {
    round_trip(2048, 2, 2);
}

#[test]
fn rows_4096_one_instance() {
    round_trip(4096, 1, 3);
}

#[test]
fn rows_4096_two_instances() {
    round_trip(4096, 2, 4);
}

#[test]
fn rows_3x2048_one_instance() {
    // three blocks: not a power of two (the reference pads to four; the free first dimension does not)
    round_trip(3 * 2048, 1, 5);
}

#[test]
fn rows_3x2048_two_instances() {
    round_trip(3 * 2048, 2, 6);
}

#[test]
fn rows_5x2048_one_instance() {
    round_trip(5 * 2048, 1, 7);
}

#[test]
fn two_queries_to_one_server_use_independent_secrets() {
    // P9: the server's tables are client independent; each query has its own secret and keys
    let (server, _p) = random_server(2048, 1, PT_MODULUS, 8);
    let offline = server.perform_offline_precomputation_simplepir().unwrap();
    let (d1, r1, c1) = query_once(&server, &offline, 100, 1000);
    let (d2, r2, c2) = query_once(&server, &offline, 100, 2000);
    assert_eq!(d1, d2);
    assert_ne!(c1.sk_reg().data, c2.sk_reg().data);
    assert_ne!(r1, r2);
    // a response does not decode under the other query's secret (the rows are random digits)
    assert_ne!(c1.decode_response(&r2).unwrap(), d1);
}

#[test]
fn setup_is_a_pure_function_of_the_database() {
    // S1: the offline tables of two runs are equal (no ambient entropy)
    let (server, _p) = random_server(2048, 1, PT_MODULUS, 9);
    let a = server.perform_offline_precomputation_simplepir().unwrap();
    let b = server.perform_offline_precomputation_simplepir().unwrap();
    assert_eq!(a.precomp.len(), b.precomp.len());
    for (x, y) in a.precomp.iter().zip(&b.precomp) {
        assert_eq!(x.0.as_slice(), y.0.as_slice());
        assert_eq!(x.1, y.1);
        assert_eq!(x.2, y.2);
    }
    for (x, y) in a.fake_pack_pub_params.iter().zip(&b.fake_pack_pub_params) {
        assert_eq!(x.as_slice(), y.as_slice());
    }
}

#[test]
fn table_size_is_the_design_figure() {
    // T2 4.4: 2047 nodes x 3 digits x 2048 words x 8 bytes = 100,614,144 bytes per instance
    let (server, _p) = random_server(2048, 1, PT_MODULUS, 10);
    let offline = server.perform_offline_precomputation_simplepir().unwrap();
    let bytes: usize = offline.precomp[0].1.iter().map(|c| c.data.len() * 8).sum();
    assert_eq!(bytes, 100_614_144);
}

// ---- adversarial inputs: errors, never panics -------------------------------------------------------------------

fn good_online() -> (
    keyword_pir_spiral::ypir::server::YpirServer,
    keyword_pir_spiral::ypir::server::OfflinePrecomputedValues,
    Vec<u64>,
    Vec<Condensed>,
) {
    let (server, _p) = random_server(2048, 1, PT_MODULUS, 11);
    let offline = server.perform_offline_precomputation_simplepir().unwrap();
    let mut r = rng(77);
    let client = YpirClient::new(server.params(), &mut r);
    let q = client.query(5, &mut r).unwrap();
    let packed = pack_query(server.params(), &q.b);
    (server, offline, packed, q.pack_pub_params_row_1s)
}

#[test]
fn online_rejects_malformed_queries() {
    let (server, offline, packed, keys) = good_online();
    assert!(
        server
            .perform_online_computation_simplepir(&packed, &offline, &keys)
            .is_ok()
    );
    // wrong query length
    for n in [0usize, 1, 2047, 2049, 4096] {
        let bad = vec![0u64; n];
        let e = server
            .perform_online_computation_simplepir(&bad, &offline, &keys)
            .err()
            .unwrap();
        assert!(matches!(e, Error::ShapeMismatch { .. }), "{e:?}");
    }
    // wrong number of keys
    let e = server
        .perform_online_computation_simplepir(&packed, &offline, &keys[..10])
        .err()
        .unwrap();
    assert!(matches!(e, Error::ShapeMismatch { .. }), "{e:?}");
    assert!(
        server
            .perform_online_computation_simplepir(&packed, &offline, &[])
            .is_err()
    );
    // a key with the wrong number of gadget digits
    let mut bad = keys.clone();
    bad[3].cols = 2;
    bad[3].data.truncate(2 * 2048);
    assert!(
        server
            .perform_online_computation_simplepir(&packed, &offline, &bad)
            .is_err()
    );
    // a key whose data does not match its shape
    let mut bad = keys.clone();
    bad[0].data.pop();
    assert!(
        server
            .perform_online_computation_simplepir(&packed, &offline, &bad)
            .is_err()
    );
    // a limb that is not a residue (the first limb, the second limb)
    let mut bad = keys.clone();
    bad[7].data[100] = u64::from(u32::MAX);
    let e = server
        .perform_online_computation_simplepir(&packed, &offline, &bad)
        .err()
        .unwrap();
    assert!(matches!(e, Error::ValueOutOfRange { .. }), "{e:?}");
    let mut bad = keys.clone();
    bad[7].data[100] = u64::MAX;
    let e = server
        .perform_online_computation_simplepir(&packed, &offline, &bad)
        .err()
        .unwrap();
    assert!(matches!(e, Error::ValueOutOfRange { .. }), "{e:?}");
}

#[test]
fn online_does_not_panic_on_arbitrary_query_words() {
    // the packed words are CRT pairs; any u64 is accepted (the first pass is overflow free for any input)
    let (server, offline, _packed, keys) = good_online();
    let mut r = rng(78);
    use keyword_pir_core::rand_core::Rng;
    let junk: Vec<u64> = (0..2048).map(|_| r.next_u64()).collect();
    let out = server
        .perform_online_computation_simplepir(&junk, &offline, &keys)
        .unwrap();
    assert_eq!(out.len(), 1);
    let max = vec![u64::MAX; 2048];
    assert!(
        server
            .perform_online_computation_simplepir(&max, &offline, &keys)
            .is_ok()
    );
}

#[test]
fn online_rejects_the_precomputation_of_another_database() {
    let (server, _offline, packed, keys) = good_online();
    let (_other, other_offline, _, _) = {
        let (s, _p) = random_server(2048, 2, PT_MODULUS, 12);
        let o = s.perform_offline_precomputation_simplepir().unwrap();
        (s, o, 0, 0)
    };
    let e = server
        .perform_online_computation_simplepir(&packed, &other_offline, &keys)
        .err()
        .unwrap();
    assert!(matches!(e, Error::Mismatch { .. }), "{e:?}");
}

#[test]
fn server_rejects_a_bad_database() {
    use keyword_pir_core::Limits;
    use keyword_pir_spiral::ypir::params::{YpirShape, build_params};
    use keyword_pir_spiral::ypir::server::YpirServer;
    let shape = YpirShape::new(2048, 1, &Limits::DEFAULT).unwrap();
    let params = build_params(&shape, PT_MODULUS, 3).unwrap();
    // wrong length
    assert!(YpirServer::new(&params, &shape, vec![0u16; 5]).is_err());
    // a digit equal to p
    let mut db = vec![0u16; 2048 * 2048];
    db[17] = PT_MODULUS as u16;
    let e = YpirServer::new(&params, &shape, db).err().unwrap();
    assert!(matches!(e, Error::ValueOutOfRange { .. }), "{e:?}");
    // parameters of another shape
    let other = YpirShape::new(4096, 1, &Limits::DEFAULT).unwrap();
    let e = YpirServer::new(&params, &other, vec![0u16; 4096 * 2048])
        .err()
        .unwrap();
    assert!(matches!(e, Error::Mismatch { .. }), "{e:?}");
}

#[test]
fn client_decode_never_panics_on_garbage_of_the_right_length() {
    let (server, _p) = random_server(2048, 1, PT_MODULUS, 13);
    let mut r = rng(79);
    let client = YpirClient::new(server.params(), &mut r);
    use keyword_pir_core::rand_core::Rng;
    for _ in 0..20 {
        let mut ct = vec![0u8; 12_288];
        r.fill_bytes(&mut ct);
        // random bytes usually hold a first-row field >= q'_2: an error; either way no panic
        let _ = client.decode_response(&[ct]);
    }
    // values below the moduli decode to some digits
    let ct = vec![0u8; 12_288];
    let out = client.decode_response(&[ct]).unwrap();
    assert_eq!(out.len(), 2048);
}
