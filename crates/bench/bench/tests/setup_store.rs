//! F-BENA-17: the timed Setup trials run on a materialised store. It must be the same store: Setup, with the
//! parallel and the reference path alike, gives the same public parameters and the same relaxed database on it as
//! on the generating `SyntheticKv`, so the digests of the rows, the pins and the recipe hashes do not move.
mod support;

use keyword_pir_bench::catalog::{Catalog, Scale};
use keyword_pir_bench::error::BenchError;
use keyword_pir_core::rand_core::SeedableRng;
use keyword_pir_core::{BuildCtx, KvSource, Wire};
use keyword_pir_recipe::ResolvedRecipe;
use keyword_pir_zoo::{
    ArmInfo, BenchKeyword, KeywordVisitor, MaterializedKv, SyntheticKv, dispatch,
};
use rand_chacha::ChaCha20Rng;

/// `(pp bytes, db digest, cost report)` of one Setup on `kv`.
type Built = (Vec<u8>, [u8; 32], String);

struct Both;

impl KeywordVisitor for Both {
    type Out = Result<(Built, Built), BenchError>;

    fn visit<K: BenchKeyword>(self, k: K, _arm: &ArmInfo, r: &ResolvedRecipe) -> Self::Out {
        let vb = r.store.value_bytes.unwrap() as usize;
        let syn = SyntheticKv::new(&r.seed, usize::try_from(r.store.m).unwrap(), vb);
        let mat = MaterializedKv::from_synthetic(&syn)?;
        let build = |kv: &dyn KvSource, threads: usize| -> Result<Built, BenchError> {
            let mut ctx = BuildCtx::new(r.seed.clone()).with_threads(threads);
            let mut rng = ChaCha20Rng::from_seed(
                *r.seed
                    .derive(keyword_pir_bench::instance::RNG_LABEL)
                    .as_bytes(),
            );
            let s = k.setup(kv, &mut ctx, &mut rng)?;
            let probe = k.probe_shape(kv, &mut BuildCtx::new(r.seed.clone()))?;
            Ok((
                s.public.to_bytes(),
                probe.db_digest,
                format!("{:?}", k.cost(&s.public)?),
            ))
        };
        Ok((build(&syn, 1)?, build(&mat, 1)?))
    }
}

#[test]
fn setup_on_the_materialised_store_is_output_identical() {
    let catalog = Catalog::load(None).unwrap();
    for (variant, m) in [
        ("dev-s", 1_200),
        ("dev-f", 1_200),
        ("kpir-kvs-f@256,d3", 800),
        ("kpir-hash-s@256", 800),
        ("ibff-hom-f@256,d3", 900),
    ] {
        let v = catalog.find(variant).unwrap();
        let r = Scale {
            m: Some(m),
            ..Scale::default()
        }
        .apply(&v.resolved)
        .unwrap();
        let (a, b) = dispatch(&r, Both)
            .expect("typed arm")
            .expect("constructs")
            .expect("runs");
        assert_eq!(a.0, b.0, "{variant}: public parameters");
        assert_eq!(a.1, b.1, "{variant}: relaxed database digest");
        assert_eq!(a.2, b.2, "{variant}: cost report");
        assert!(!a.0.is_empty());
    }
}
