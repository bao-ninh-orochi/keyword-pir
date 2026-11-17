//! Test support for the YPIR+SP tests: a random database, one full query (client keys and query, server online,
//! decode) against a prepared server.
#![allow(dead_code)] // each test file uses a part of it

use keyword_pir_core::Limits;
use keyword_pir_core::rand_core::{Rng, SeedableRng};
use keyword_pir_spiral::spiral::params::Params;
use keyword_pir_spiral::ypir::client::{YpirClient, pack_query};
use keyword_pir_spiral::ypir::params::{YpirShape, build_params};
use keyword_pir_spiral::ypir::server::{OfflinePrecomputedValues, YpirServer};
use rand_chacha::ChaCha20Rng;

pub fn rng(seed: u64) -> ChaCha20Rng {
    ChaCha20Rng::seed_from_u64(seed)
}

/// A server over uniformly random digits below `p` and the parameters it was built with.
pub fn random_server(rows: usize, instances: usize, p: u64, seed: u64) -> (YpirServer, Params) {
    let shape = YpirShape::new(rows, instances, &Limits::DEFAULT).unwrap();
    let params = build_params(&shape, p, 3).unwrap();
    let mut r = rng(seed);
    let db: Vec<u16> = (0..rows * shape.cols())
        .map(|_| (u64::from(r.next_u32()) % p) as u16)
        .collect();
    (YpirServer::new(&params, &shape, db).unwrap(), params)
}

/// One query for `index`: a fresh client (fresh secret and keys, P9), the server's online step, and the client's
/// decoding. Returns the decoded row and the response bytes.
pub fn query_once(
    server: &YpirServer,
    offline: &OfflinePrecomputedValues,
    index: usize,
    seed: u64,
) -> (Vec<u64>, Vec<Vec<u8>>, YpirClient) {
    let params = server.params();
    let mut r = rng(seed);
    let client = YpirClient::new(params, &mut r);
    let q = client.query(index, &mut r).unwrap();
    let response = server
        .perform_online_computation_simplepir(
            &pack_query(params, &q.b),
            offline,
            &q.pack_pub_params_row_1s,
        )
        .unwrap();
    let decoded = client.decode_response(&response).unwrap();
    (decoded, response, client)
}
