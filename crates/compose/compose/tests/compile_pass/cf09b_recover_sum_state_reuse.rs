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
    let part = p.answer_partial(&public, &server, &q).unwrap();
    let ans = p.aggregate(&[&public], vec![part]).unwrap();
    let states = vec![st];
    let _ = p.recover_sum(&[&public], &mut [&mut client], states, &ans, 0);
    let (_, st2) = p.query(&public, &mut client, 1, &mut rng).unwrap();
    let _ = p.recover_sum(&[&public], &mut [&mut client], vec![st2], &ans, 0);
}
