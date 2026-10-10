use keyword_pir_core::rand_core::SeedableRng;
use keyword_pir_core::*;
use keyword_pir_testkit::MockPir;

fn main() {
    let p = MockPir::new(8);
    let src = CellArray::new(p.plain_space(), 1, vec![1, 2, 3, 4]).unwrap();
    let mut rng = rand_chacha::ChaCha20Rng::seed_from_u64(1);
    let mut ctx = BuildCtx::new(Seed::from_u64(1));
    let PirSetup { public, mut client, server } = p.setup(src, &mut ctx, &mut rng).unwrap();
    let (q, st) = p.query(&public, &mut client, 0, &mut rng).unwrap();
    let a = p.answer(&public, &server, &q).unwrap();
    let _ = p.recover(&public, &mut client, st, &a);
    let (q2, st2) = p.query(&public, &mut client, 1, &mut rng).unwrap();
    let a2 = p.answer(&public, &server, &q2).unwrap();
    let _ = p.recover(&public, &mut client, st2, &a2);
}
