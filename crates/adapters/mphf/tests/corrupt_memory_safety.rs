//! The test profile keeps `debug_assertions` on, and `ph` / `bitm` guard their unchecked reads with
//! `debug_assert!`. So a panic message other than the known `unreachable!` of an absent PHast key means that a
//! validated stream let an evaluator index outside its arrays. This binary holds one test so that it can own the
//! process-wide panic hook.
use keyword_pir_core::{Adapter, BuildCtx, PayloadCodec, PlainSpace, Seed, VecKv, Wire};
use keyword_pir_mphf::{Mphf, MphfAlgo, MphfPublic};
use std::sync::{Arc, Mutex};

#[test]
fn flipped_streams_trigger_no_out_of_bounds_assertion() {
    let messages: Arc<Mutex<Vec<String>>> = Arc::default();
    let sink = Arc::clone(&messages);
    std::panic::set_hook(Box::new(move |info| {
        if let Ok(mut v) = sink.lock() {
            v.push(info.to_string());
        }
    }));
    let mut evaluated = 0usize;
    for algo in [MphfAlgo::Phast, MphfAlgo::Fmph] {
        for m in [1u64, 2, 9, 64, 300] {
            let kv = VecKv::new(
                2,
                (0..m)
                    .map(|i| (format!("key-{i}").into_bytes(), vec![i as u8, 1]))
                    .collect(),
            )
            .unwrap();
            let a = Mphf::new(algo, 16).unwrap();
            let c = PayloadCodec::new(16, 2, PlainSpace::pow2(9).unwrap()).unwrap();
            let enc = a
                .encode(&kv, &c, &mut BuildCtx::new(Seed::from_u64(m)))
                .unwrap();
            let bytes = enc.public.to_bytes();
            let start = 1 + 8 + 32 + 16 + 8; // the serialized function
            for bit in start * 8..bytes.len() * 8 {
                let mut b = bytes.clone();
                b[bit / 8] ^= 1 << (bit % 8);
                let Ok(pp) = MphfPublic::from_bytes(&b) else {
                    continue;
                };
                let mut probes = Vec::new();
                for i in 0..200u64 {
                    a.locate(&pp, format!("key-{i}").as_bytes(), &mut probes);
                    evaluated += 1;
                }
            }
        }
    }
    let _ = std::panic::take_hook();
    let seen = messages.lock().unwrap();
    let bad: Vec<_> = seen
        .iter()
        .filter(|s| !s.contains("entered unreachable code"))
        .collect();
    assert!(evaluated > 1000);
    assert!(bad.is_empty(), "unexpected panics: {bad:#?}");
}
