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
    let a1 = p.answer_partial(&public, &server, &q).unwrap();
    let a2 = p.answer_partial(&public, &server, &q).unwrap();
    let _ = p.aggregate(&[&public, &public], vec![a1, a2]);
    let _ = st;
}
