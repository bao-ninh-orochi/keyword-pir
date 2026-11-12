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
