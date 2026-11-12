//! Review round compose-2: the client states hold the key and the first probe position in wiping containers
//! (#174), and the further checks of this round (strict mock, security smoke, #48, #36).
mod support;
use keyword_pir_compose::*;
use keyword_pir_core::*;
use keyword_pir_testkit::toys::*;
use keyword_pir_testkit::*;
use support::*;
use zeroize::Zeroizing;

// ---- #174 -----------------------------------------------------------------------------------------------------

fn wiped_key(_: &Zeroizing<Vec<u8>>) {}
fn wiped_pos(_: &Zeroizing<u64>) {}

/// The four state types keep the keyword (and Sigma_hom's `first_pos`) in `Zeroizing` containers, and the
/// states still recover.
#[test]
fn the_reduction_states_wipe_the_key_and_the_first_position() {
    let key = SyntheticKv::key(5);

    let red = GenericReduction::new(MockPir::new(8), ToyBff::default());
    let (kv, mut s) = setup(&red, 100, 1);
    let (q, st) = red
        .query(&s.public, &mut s.client, &key, &mut rng(2))
        .unwrap();
    wiped_key(&st.key);
    assert_eq!(&st.key[..], &key[..]);
    let a = red.answer(&s.public, &s.server, &q).unwrap();
    let got = red.recover(&s.public, &mut s.client, st, &a).unwrap();
    assert_eq!(got.as_deref(), Some(&kv.value(5)[..]));

    let red = PartiteReduction::new(MockPir::new(8), Interleave::new(ToyBff::default()));
    let (_, mut s) = setup(&red, 100, 1);
    let (_, st) = red
        .query(&s.public, &mut s.client, &key, &mut rng(2))
        .unwrap();
    wiped_key(&st.key);

    let red =
        HomomorphicReduction::new(MockPir::new(8), Interleave::new(ToyBff::default())).unwrap();
    let (_, mut s) = setup(&red, 100, 1);
    let (_, st) = red
        .query(&s.public, &mut s.client, &key, &mut rng(2))
        .unwrap();
    wiped_key(&st.key);
    wiped_pos(&st.first_pos);

    let red = LinearReduction::new(MockPir::new(8), OneLane::new(ToyBff::default())).unwrap();
    let (_, mut s) = setup(&red, 100, 1);
    let (_, st) = red
        .query(&s.public, &mut s.client, &key, &mut rng(2))
        .unwrap();
    wiped_key(&st.key);
}

// ---- #267 -----------------------------------------------------------------------------------------------------

/// The homogeneity test takes histograms of any length (the smoke test bins rows by the table size, so a larger
/// toy no longer panics), and still rejects two different laws.
#[test]
fn homogeneity_takes_any_bin_count() {
    use keyword_pir_testkit::smoke::chi2_homogeneity_p;
    let flat = vec![50u64; 600];
    let mut ramp: Vec<u64> = (0..600).map(|i| 25 + (i as u64 % 50)).collect();
    assert!(chi2_homogeneity_p(&flat, &flat) > 0.99);
    assert!(chi2_homogeneity_p(&flat, &[50u64; 256]).is_finite());
    ramp[0] = 5000;
    assert!(chi2_homogeneity_p(&flat, &ramp) < 1e-9);
}

// ---- #48 ------------------------------------------------------------------------------------------------------

/// A reduction (`$inner`) that mutates the client state before it recovers: `$body` receives `&mut $st`.
macro_rules! mutant {
    ($name:ident, $inner:ty, |$st:ident| $body:expr) => {
        struct $name($inner);

        impl KeywordPir for $name {
            type Public = <$inner as KeywordPir>::Public;
            type ClientPriv = <$inner as KeywordPir>::ClientPriv;
            type ServerDb = <$inner as KeywordPir>::ServerDb;
            type Query = <$inner as KeywordPir>::Query;
            type QueryState = <$inner as KeywordPir>::QueryState;
            type Answer = <$inner as KeywordPir>::Answer;
            fn name(&self) -> String {
                self.0.name()
            }
            fn kind(&self) -> ConstructionKind {
                self.0.kind()
            }
            fn plan(&self, store: &StoreShape) -> Result<KeywordPlan> {
                self.0.plan(store)
            }
            fn setup<R: keyword_pir_core::rand_core::CryptoRng + ?Sized>(
                &self,
                kv: &dyn KvSource,
                ctx: &mut BuildCtx,
                rng: &mut R,
            ) -> Result<KeywordSetup<Self>> {
                let s = self.0.setup(kv, ctx, rng)?;
                Ok(KeywordSetup {
                    public: s.public,
                    client: s.client,
                    server: s.server,
                    report: s.report,
                })
            }
            fn client_init(&self, pp: &Self::Public) -> Result<Self::ClientPriv> {
                self.0.client_init(pp)
            }
            fn query<R: keyword_pir_core::rand_core::CryptoRng + ?Sized>(
                &self,
                pp: &Self::Public,
                cpriv: &mut Self::ClientPriv,
                key: &[u8],
                rng: &mut R,
            ) -> Result<(Self::Query, Self::QueryState)> {
                self.0.query(pp, cpriv, key, rng)
            }
            fn answer(
                &self,
                pp: &Self::Public,
                db: &Self::ServerDb,
                q: &Self::Query,
            ) -> Result<Self::Answer> {
                self.0.answer(pp, db, q)
            }
            fn recover(
                &self,
                pp: &Self::Public,
                cpriv: &mut Self::ClientPriv,
                mut st: Self::QueryState,
                a: &Self::Answer,
            ) -> Result<Option<Vec<u8>>> {
                {
                    let $st = &mut st;
                    $body
                }
                self.0.recover(pp, cpriv, st, a)
            }
            fn bounds(&self, pp: &Self::Public) -> Result<Bounds> {
                self.0.bounds(pp)
            }
            fn cost(&self, pp: &Self::Public) -> Result<CostReport> {
                self.0.cost(pp)
            }
        }
    };
}

// A pick decoder: a sum decoder such as the Bff adds the three cells, and a cyclic rotation of the pads cancels in
// that sum, so the Bff would not see the rotation.
type Gen = GenericReduction<MockPir, ToyCuckoo>;
type Hom = HomomorphicReduction<MockPir, Interleave<ToyBff>>;

mutant!(GenericRotatesStates, Gen, |st| st.states.rotate_left(1));
mutant!(HomRotatesStates, Hom, |st| st.states.rotate_left(1));
mutant!(GenericHonest, Gen, |_st| ());
mutant!(HomHonest, Hom, |_st| ());

/// How many of the first 40 keys a reduction recovers.
fn recovered<K: KeywordPir>(red: &K) -> usize {
    let (kv, mut s) = setup(red, 60, 7);
    (0..40usize)
        .filter(|&i| {
            ask(red, &mut s, &SyntheticKv::key(i), &mut rng(100 + i as u64))
                .ok()
                .flatten()
                .as_deref()
                == Some(&kv.value(i)[..])
        })
        .count()
}

/// The strict mock binds a state to its own query and instance (#48): states handed to the wrong probe, or in the
/// wrong order to `recover_sum`, give garbage, which the plain mock hid (it read only the lane of the state).
#[test]
fn the_strict_mock_catches_states_handed_to_the_wrong_probe() {
    let strict = || MockPir::new(8);
    let honest = GenericHonest(GenericReduction::new(strict(), ToyCuckoo::default()));
    assert_eq!(recovered(&honest), 40, "control");
    let rotated = GenericRotatesStates(GenericReduction::new(strict(), ToyCuckoo::default()));
    assert!(recovered(&rotated) < 5, "{}", recovered(&rotated));
    let hom = || HomomorphicReduction::new(strict(), Interleave::new(ToyBff::default())).unwrap();
    assert_eq!(recovered(&HomHonest(hom())), 40, "control");
    assert!(recovered(&HomRotatesStates(hom())) < 5);
    // The lenient mock is what let these through.
    let lenient = MockPir::new(8).with_strict(false);
    let rotated = GenericRotatesStates(GenericReduction::new(lenient, ToyCuckoo::default()));
    assert_eq!(
        recovered(&rotated),
        40,
        "the plain mock reads only the lane"
    );
}
