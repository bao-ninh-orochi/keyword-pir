//! `Sizes` of `SpiralPir` against the real buffers and the real serialization (law: every payload equals the
//! wire payload), and the key model of D144: `Public` holds no key, the upload is the seed-compressed
//! evaluation keys, and they reach the server through `setup`.
use keyword_pir_core::rand_core::SeedableRng;
use keyword_pir_core::{BuildCtx, CellArray, IndexPir, PirSetup, Seed, Wire};
use keyword_pir_spiral::spiral::client::PublicParameters;
use keyword_pir_spiral::spiral::params::Params;
use keyword_pir_spiral::wire::check_key_bytes;
use keyword_pir_spiral::{SpiralConfig, SpiralPir};
use keyword_pir_testkit::data::random_cells;
use rand_chacha::ChaCha20Rng;

fn setup(
    pir: &SpiralPir,
    cells: u64,
    width: u32,
    seed: u64,
    client: u64,
) -> (PirSetup<SpiralPir>, CellArray) {
    let mut r = ChaCha20Rng::seed_from_u64(seed);
    let db = random_cells(pir.plain_space(), width, cells, &mut r).unwrap();
    let mut rng = ChaCha20Rng::seed_from_u64(client);
    let s = pir
        .setup(
            db.clone(),
            &mut BuildCtx::new(Seed::from_u64(seed)),
            &mut rng,
        )
        .unwrap();
    (s, db)
}

#[test]
fn every_size_equals_the_real_buffer_or_wire_length() {
    let pir = SpiralPir::tiny();
    // 1, 2 and 7 items of 4096 coefficients (Lambda = 1365 cells of 3 elements), and 1 item of 512 cells of 8.
    for (cells, width) in [(1u64, 3u32), (1366, 3), (8191, 3), (300, 8)] {
        let (mut s, _) = setup(&pir, cells, width, 1, 2);
        let plan = pir.plan_for(&s.public).unwrap();
        let (q, st) = pir
            .query(
                &s.public,
                &mut s.client,
                0,
                &mut ChaCha20Rng::seed_from_u64(3),
            )
            .unwrap();
        let a = pir.answer(&s.public, &s.server, &q).unwrap();
        let _ = pir.recover(&s.public, &mut s.client, st, &a).unwrap();
        assert_eq!(plan.sizes.query, q.payload_len() as u64, "query {cells}");
        assert_eq!(plan.sizes.query, q.encoded_len() as u64);
        assert_eq!(plan.sizes.answer, a.payload_len() as u64, "answer {cells}");
        assert_eq!(plan.sizes.answer + 4, a.encoded_len() as u64);
        assert_eq!(plan.sizes.public, s.public.payload_len() as u64);
        assert_eq!(plan.sizes.public, s.public.to_bytes().len() as u64);
        assert_eq!(plan.sizes.hint, 0);
        assert_eq!(
            plan.sizes.client_resident,
            s.client.resident_bytes(),
            "client {cells}"
        );
        assert_eq!(
            plan.sizes.server_resident,
            s.server.resident_bytes(),
            "server {cells}"
        );
        // The one-time upload is the seed-compressed serialization of the evaluation keys.
        let upload = s.server.upload_bytes();
        assert_eq!(plan.sizes.upload, upload.len() as u64, "upload {cells}");
    }
}

#[test]
fn the_named_sets_plan_the_upload_the_vendored_source_computes() {
    for (pir, cells, width) in [
        (SpiralPir::l256(), 5_000u64, 302u32),
        (SpiralPir::l1024(), 30, 1180),
    ] {
        let plan = pir
            .plan(&keyword_pir_core::DbShape {
                cells,
                width,
                space: pir.plain_space(),
            })
            .unwrap();
        let (mut s, _) = setup(&pir, cells, width, 4, 5);
        assert_eq!(plan.sizes.upload, s.server.upload_bytes().len() as u64);
        assert_eq!(plan.sizes.server_resident, s.server.resident_bytes());
        assert_eq!(plan.sizes.client_resident, s.client.resident_bytes());
        // One query and one answer at the real size.
        let (q, _) = pir
            .query(
                &s.public,
                &mut s.client,
                0,
                &mut ChaCha20Rng::seed_from_u64(6),
            )
            .unwrap();
        let a = pir.answer(&s.public, &s.server, &q).unwrap();
        assert_eq!(plan.sizes.query, q.payload_len() as u64);
        assert_eq!(plan.sizes.answer, a.payload_len() as u64);
    }
}

#[test]
fn the_upload_survives_the_wire_and_answers_the_same() {
    use keyword_pir_spiral::SpiralConfig;
    let pir = SpiralPir::tiny();
    // 1366 cells of 3 elements: 2 items, so the shape is `dim0 = 1`, `nu2 = 1`.
    let (mut s, _) = setup(&pir, 1366, 3, 7, 8);
    let upload = s.server.upload_bytes();
    let plan = pir.plan_for(&s.public).unwrap();
    let cfg = SpiralConfig {
        dim0: 1,
        nu2: 1,
        ..*pir.config()
    };
    check_key_bytes(&cfg, &upload).unwrap();
    assert_eq!(upload.len() as u64, plan.sizes.upload);
    // Deserializing and serializing again gives the same bytes: the seed-compressed form is canonical.
    let params = vendored(&cfg);
    let keys = PublicParameters::deserialize(&params, &upload).unwrap();
    assert_eq!(keys.serialize(), upload);
    // `Answer` is a function of `(pp, DB~, query)`.
    let (q, _) = pir
        .query(
            &s.public,
            &mut s.client,
            1400,
            &mut ChaCha20Rng::seed_from_u64(9),
        )
        .unwrap();
    assert_eq!(
        pir.answer(&s.public, &s.server, &q).unwrap(),
        pir.answer(&s.public, &s.server, &q).unwrap()
    );
}

fn vendored(cfg: &SpiralConfig) -> Params {
    keyword_pir_spiral::params::SpiralParams::new(*cfg)
        .unwrap()
        .vendored()
        .clone()
}

/// D144: `Public` is a function of `(config, db, seed)`: the setup rng changes the keys and nothing in it.
#[test]
fn public_holds_no_key_material() {
    let pir = SpiralPir::tiny();
    let (a, _) = setup(&pir, 683, 3, 10, 1);
    let (b, _) = setup(&pir, 683, 3, 10, 2);
    assert_eq!(a.public.to_bytes(), b.public.to_bytes());
    assert_ne!(a.server.upload_bytes(), b.server.upload_bytes());
    assert_eq!(a.public.to_bytes().len(), 56);
    // The salt follows the seed, nothing else does.
    let (c, _) = setup(&pir, 683, 3, 11, 1);
    assert_ne!(a.public.to_bytes(), c.public.to_bytes());
}
