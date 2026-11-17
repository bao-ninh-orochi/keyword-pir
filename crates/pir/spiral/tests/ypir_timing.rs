//! YPIR+SP timings and size accounting. The test prints single-thread timings (run it with `cargo test --release
//! -p keyword-pir-spiral --test ypir_timing -- --nocapture`; set `YPIR_TIMING_ROWS` and `YPIR_TIMING_INSTANCES` for a
//! larger shape, the default is the smallest) and asserts nothing about time, only the sizes: they are the design
//! figures of the T2 report (query `7 rho` bytes, keys 473,088 bytes, response 12,288 bytes per instance).

mod ypir_common;

use std::time::Instant;

use keyword_pir_spiral::ypir::client::{YpirClient, pack_query};
use keyword_pir_spiral::ypir::modswitch;
use keyword_pir_spiral::ypir::packing::pack_many_lwes;
use keyword_pir_spiral::ypir::params::{PT_MODULUS, SEED_0, q_prime_1, q_prime_2};
use ypir_common::{random_server, rng};

fn env_usize(name: &str, default: usize) -> usize {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

#[test]
fn timings_and_sizes() {
    let rows = env_usize("YPIR_TIMING_ROWS", 2048);
    let instances = env_usize("YPIR_TIMING_INSTANCES", 1);
    let (server, params) = random_server(rows, instances, PT_MODULUS, 99);

    let t = Instant::now();
    let hint = server.answer_hint_ring(SEED_0, 2048).unwrap();
    let t_hint = t.elapsed();
    drop(hint);

    let t = Instant::now();
    let offline = server.perform_offline_precomputation_simplepir().unwrap();
    let t_offline = t.elapsed();

    let mut r = rng(100);
    let t = Instant::now();
    let client = YpirClient::new(&params, &mut r);
    let q = client.query(rows / 3, &mut r).unwrap();
    let t_client_query = t.elapsed();
    let packed = pack_query(&params, &q.b);

    let t = Instant::now();
    let intermediate = server.answer_query(&packed).unwrap();
    let t_first = t.elapsed();

    let t = Instant::now();
    let cts = pack_many_lwes(
        &params,
        &offline.precomp,
        &intermediate,
        instances,
        &q.pack_pub_params_row_1s,
        &offline.y_constants,
    )
    .unwrap();
    let t_pack = t.elapsed();

    let t = Instant::now();
    let response: Vec<Vec<u8>> = cts
        .iter()
        .map(|ct| modswitch::switch(&ct.raw(), q_prime_1(), q_prime_2(&params)).unwrap())
        .collect();
    let t_switch = t.elapsed();

    let t = Instant::now();
    let decoded = client.decode_response(&response).unwrap();
    let t_decode = t.elapsed();
    let want: Vec<u64> = server
        .get_row(rows / 3)
        .iter()
        .map(|x| u64::from(*x))
        .collect();
    assert_eq!(decoded, want);

    // sizes: b words are 56-bit residues, the keys are 11 x 3 polynomials of 2048 56-bit words (one word of the
    // condensed form is two 28-bit limbs), the response is one 12,288-byte ciphertext per instance
    let query_bytes = (q.b.len() * 56).div_ceil(8);
    let key_words: usize = q.pack_pub_params_row_1s.iter().map(|c| c.data.len()).sum();
    let key_bytes = (key_words * 56).div_ceil(8);
    let response_bytes: usize = response.iter().map(Vec::len).sum();
    assert_eq!(query_bytes, 7 * rows);
    assert_eq!(key_bytes, 473_088);
    assert_eq!(response_bytes, 12_288 * instances);

    println!(
        "ypir-sp timing (single thread): rows {rows}, instances {instances}, db {} MB",
        rows * instances * 2048 * 2 / 1_000_000
    );
    println!(
        "  offline: hint of one instance {t_hint:?}, hint + packing precomputation of all {t_offline:?}"
    );
    println!("  client: keys + query {t_client_query:?}, decode {t_decode:?}");
    println!("  online: first pass {t_first:?}, packing {t_pack:?}, modulus switch {t_switch:?}");
    println!("  sizes: query {query_bytes} B, keys {key_bytes} B, response {response_bytes} B");
}

#[test]
#[ignore = "heavy: N = 10^6 cells of 256 B at c = 4 (rho = 18432, a 302 MB database, 403 MB of tables); run alone"]
fn scale_one_million_cells_of_256_bytes() {
    // T2 4.4: rho 18,432, c 4: query 129,024 B, keys 473,088 B, response 49,152 B
    let (server, params) = random_server(18_432, 4, PT_MODULUS, 101);
    let offline = server.perform_offline_precomputation_simplepir().unwrap();
    let mut r = rng(102);
    let client = YpirClient::new(&params, &mut r);
    let q = client.query(12_345, &mut r).unwrap();
    let response = server
        .perform_online_computation_simplepir(
            &pack_query(&params, &q.b),
            &offline,
            &q.pack_pub_params_row_1s,
        )
        .unwrap();
    assert_eq!((q.b.len() * 56).div_ceil(8), 129_024);
    assert_eq!(response.iter().map(Vec::len).sum::<usize>(), 49_152);
    let want: Vec<u64> = server
        .get_row(12_345)
        .iter()
        .map(|x| u64::from(*x))
        .collect();
    assert_eq!(client.decode_response(&response).unwrap(), want);
}
