//! `Erase<K>`: the keyword-level erased object returns the typed construction's bytes.
#![allow(clippy::unit_arg)]
mod common;
use common::*;
use keyword_pir_core::rand_core::SeedableRng;
use keyword_pir_core::*;
use keyword_pir_erased::{Erase, ErasedKeywordPir, Msg};
use rand_chacha::ChaCha20Rng;

#[test]
fn erase_matches_the_typed_construction() {
    let typed = ToyKeyword { pir: pir(1) };
    let erased: Box<dyn ErasedKeywordPir> = Box::new(Erase(ToyKeyword { pir: pir(1) }));
    let kv = kv(9);
    let mut t = typed
        .setup(
            &kv,
            &mut BuildCtx::new(Seed::from_u64(4)),
            &mut ChaCha20Rng::seed_from_u64(1),
        )
        .unwrap();
    let mut e = erased
        .setup(
            &kv,
            &mut BuildCtx::new(Seed::from_u64(4)),
            &mut ChaCha20Rng::seed_from_u64(1),
        )
        .unwrap();
    assert_eq!(e.public.inner_bytes(), t.public.to_bytes());
    assert_eq!(erased.name(), typed.name());
    assert_eq!(erased.kind(), typed.kind());
    assert_eq!(
        erased.bounds(&e.public).unwrap(),
        typed.bounds(&t.public).unwrap()
    );
    assert_eq!(
        erased
            .plan(&StoreShape {
                m: 1,
                value_bytes: 1
            })
            .unwrap_err()
            .kind(),
        ErrorKind::Unsupported
    );
    assert_eq!(
        erased.cost(&e.public).unwrap_err().kind(),
        ErrorKind::Unsupported
    );

    for i in 0..9u64 {
        let key = i.to_le_bytes();
        let (qt, stt) = typed
            .query(
                &t.public,
                &mut t.client,
                &key,
                &mut ChaCha20Rng::seed_from_u64(i),
            )
            .unwrap();
        let (qe, ste) = erased
            .query(
                &e.public,
                &mut e.client,
                &key,
                &mut ChaCha20Rng::seed_from_u64(i),
            )
            .unwrap();
        assert_eq!(qe.inner_bytes(), qt.to_bytes());
        let at = typed.answer(&t.public, &t.server, &qt).unwrap();
        let ae = erased.answer(&e.public, &*e.server, &qe).unwrap();
        assert_eq!(ae.inner_bytes(), at.to_bytes());
        let want = typed.recover(&t.public, &mut t.client, stt, &at).unwrap();
        assert_eq!(
            erased.recover(&e.public, &mut e.client, ste, &ae).unwrap(),
            want
        );
        assert_eq!(want, Some(vec![u8::try_from(i % 31).unwrap(); 2]));
    }
    // bind once from the inner encoding; a corrupt one is rejected (bounds must be computable)
    let inner = e.public.inner_bytes();
    assert!(erased.bind_public(&inner).unwrap().is_bound());
    assert!(erased.bind_public(&inner[..inner.len() - 1]).is_err());
    let mut bad = inner.clone();
    let last = bad.len() - 1;
    bad[last] ^= 0xff; // kappa lives at the end of the PIR public
    assert_eq!(
        erased.bind_public(&bad).unwrap_err().kind(),
        ErrorKind::Mismatch
    );
    // foreign client state and server db are Mismatch, not panics
    let key = 1u64.to_le_bytes();
    let mut alien: keyword_pir_erased::ClientBox = Box::new(1u8);
    assert_eq!(
        erased
            .query(
                &e.public,
                &mut alien,
                &key,
                &mut ChaCha20Rng::seed_from_u64(0)
            )
            .unwrap_err()
            .kind(),
        ErrorKind::Mismatch
    );
    let (q, _) = erased
        .query(
            &e.public,
            &mut e.client,
            &key,
            &mut ChaCha20Rng::seed_from_u64(0),
        )
        .unwrap();
    assert_eq!(
        erased.answer(&e.public, &1u8, &q).unwrap_err().kind(),
        ErrorKind::Mismatch
    );
    // raw transport bytes are decoded lazily
    let raw: Msg = q.to_raw();
    assert!(erased.answer(&e.public, &*e.server, &raw).is_ok());
    assert_eq!(
        erased.client_init(&e.public).unwrap_err().kind(),
        ErrorKind::Unsupported
    );
}

#[test]
fn trace_describes_the_construction() {
    let erased = Erase(ToyKeyword { pir: pir(1) });
    let kv = kv(3);
    let e = erased
        .setup(
            &kv,
            &mut BuildCtx::new(Seed::from_u64(0)),
            &mut ChaCha20Rng::seed_from_u64(0),
        )
        .unwrap();
    let client = erased.trace(&e.public, None, b"abc").unwrap();
    assert_eq!(client.node, "toy-keyword");
    assert!(
        client
            .fields
            .contains(&("probes".to_string(), "1".to_string()))
    );
    assert!(!client.fields.iter().any(|(k, _)| k == "server_view"));
    let server = erased.trace(&e.public, Some(&*e.server), b"abc").unwrap();
    assert!(
        server
            .fields
            .contains(&("server_view".to_string(), "attached".to_string()))
    );
    assert_eq!(
        erased
            .trace(&e.public, Some(&1u8), b"abc")
            .unwrap_err()
            .kind(),
        ErrorKind::Mismatch
    );
}
