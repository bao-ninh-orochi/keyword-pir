//! Checked newtypes of the erased adapters (D33a, D63): `try_new` accepts exactly the right capability sets, the
//! delegation equals the typed adapter, and degraded calls never panic.
mod common;
use common::*;
use keyword_pir_core::*;
use keyword_pir_erased::*;

/// All the capability subsets a builder can declare on `Direct` (which implements every marker trait).
fn declare(
    partite: bool,
    windowed: bool,
    unit: bool,
    pick: bool,
    sum: bool,
    merge: bool,
) -> DynAdapter {
    let mut b = erase_adapter(Direct);
    if partite {
        b = b.partite();
    }
    if windowed {
        b = b.windowed();
    }
    if unit {
        b = b.unit_windowed();
    }
    if pick {
        b = b.pick_decode();
    }
    if sum {
        b = b.sum_decode();
    }
    if merge {
        b = b.mergeable();
    }
    b.finish()
}

type Make = fn(DynAdapter) -> Result<AdapterCaps>;

fn newtypes() -> Vec<(&'static str, AdapterCaps, Make)> {
    macro_rules! row {
        ($t:ident) => {
            (
                stringify!($t),
                $t::REQUIRED,
                (|a| $t::try_new(a).map(|_| $t::REQUIRED)) as Make,
            )
        };
    }
    vec![
        row!(DynPartite),
        row!(DynPartitePick),
        row!(DynPartiteMergeable),
        row!(DynWindowed),
        row!(DynWindowedPick),
        row!(DynWindowedSum),
        row!(DynWindowedMergeable),
        row!(DynUnitWindowedPick),
        row!(DynUnitWindowedSum),
        row!(DynSum),
        row!(DynMergeable),
    ]
}

#[test]
fn every_newtype_accepts_exactly_the_right_capability_sets() {
    let list = newtypes();
    assert_eq!(
        list.len(),
        11,
        "D63 lists 12 adapter newtypes with DynAdapter itself"
    );
    let mut accepted = 0;
    for bits in 0..64u32 {
        let f = |i: u32| bits & (1 << i) != 0;
        let a = declare(f(0), f(1), f(2), f(3), f(4), f(5));
        let caps = a.caps();
        // implied flags are set by the builder
        assert_eq!(caps.contains(AdapterCaps::WINDOWED), f(1) || f(2));
        assert_eq!(caps.contains(AdapterCaps::SUM_DECODE), f(4) || f(5));
        for (name, required, make) in &list {
            let got = make(a.clone());
            if caps.contains(*required) {
                assert_eq!(got.unwrap(), *required, "{name} on {:?}", caps.names());
                accepted += 1;
            } else {
                let missing = caps.first_missing(*required).unwrap();
                match got {
                    Err(Error::Unsupported { capability }) => {
                        assert_eq!(capability, missing, "{name} on {:?}", caps.names());
                    }
                    other => panic!("{name} on {:?}: {other:?}", caps.names()),
                }
            }
        }
    }
    assert!(
        accepted > 11,
        "the accepting side is exercised, not only the rejecting one"
    );
    // the plain DynAdapter needs no check
    let plain = declare(false, false, false, false, false, false);
    assert!(plain.caps().is_empty());
    assert_eq!(
        DynSum::try_new(plain).unwrap_err().kind(),
        ErrorKind::Unsupported
    );
}

#[test]
fn newtypes_implement_the_marker_traits() {
    fn adapter<A: Adapter>() {}
    fn partite<A: Partite>() {}
    fn windowed<A: Windowed>() {}
    fn unit<A: UnitWindowed>() {}
    fn pick<A: PickDecode>() {}
    fn sum<A: SumDecode>() {}
    fn merge<A: Mergeable>() {}
    adapter::<DynAdapter>();
    partite::<DynPartite>();
    partite::<DynPartitePick>();
    pick::<DynPartitePick>();
    partite::<DynPartiteMergeable>();
    merge::<DynPartiteMergeable>();
    windowed::<DynWindowed>();
    windowed::<DynWindowedPick>();
    pick::<DynWindowedPick>();
    windowed::<DynWindowedSum>();
    sum::<DynWindowedSum>();
    windowed::<DynWindowedMergeable>();
    merge::<DynWindowedMergeable>();
    unit::<DynUnitWindowedPick>();
    pick::<DynUnitWindowedPick>();
    unit::<DynUnitWindowedSum>();
    sum::<DynUnitWindowedSum>();
    sum::<DynSum>();
    merge::<DynMergeable>();
}

fn all_caps() -> DynAdapter {
    declare(true, true, true, true, true, true)
}

#[test]
fn delegation_equals_the_typed_adapter() {
    let kv = kv(6);
    let codec = PayloadCodec::new(16, 2, sp(9)).unwrap();
    let e = DynWindowedMergeable::try_new(all_caps()).unwrap();
    let p = DynUnitWindowedPick::try_new(all_caps()).unwrap();
    let t = Direct;
    let te = t
        .encode(&kv, &codec, &mut BuildCtx::new(Seed::from_u64(0)))
        .unwrap();
    let ee = e
        .encode(&kv, &codec, &mut BuildCtx::new(Seed::from_u64(0)))
        .unwrap();
    assert_eq!(ee.db, te.db);
    assert_eq!(ee.public.inner_bytes(), te.public.to_bytes());
    assert_eq!(Wire::payload_len(&ee.public), Wire::payload_len(&te.public));
    assert_eq!(ee.report, te.report);
    assert_eq!(
        (e.name(), e.probes(), e.fingerprint_bits()),
        (t.name(), t.probes(), t.fingerprint_bits())
    );
    assert_eq!(e.cell_width(&codec), t.cell_width(&codec));
    assert_eq!(e.codec(&ee.public), t.codec(&te.public));
    assert_eq!(e.geometry(&ee.public), t.geometry(&te.public));
    assert_eq!(e.part_len(&ee.public, 0), t.part_len(&te.public, 0));
    assert_eq!(e.bounds(&ee.public), t.bounds(&te.public));
    assert_eq!(e.window(&ee.public), t.window(&te.public));
    let shape = StoreShape {
        m: 6,
        value_bytes: 2,
    };
    assert_eq!(e.plan(shape, &codec), t.plan(shape, &codec));
    let (mut pt, mut pe) = (Vec::new(), Vec::new());
    for i in 0..6u64 {
        let key = i.to_le_bytes();
        t.locate(&te.public, &key, &mut pt);
        e.locate(&ee.public, &key, &mut pe);
        assert_eq!(pt, pe);
        let cell = ee.db.cell(&pe[0]).unwrap();
        assert_eq!(
            e.decode(&ee.public, &key, &[cell]),
            t.decode(&te.public, &key, &[cell])
        );
        assert_eq!(
            e.decode(&ee.public, &key, &[cell]),
            Some(vec![u8::try_from(i % 31).unwrap(); 2])
        );
        let (mut ct, mut ce) = ([0u16; 1], [0u16; 1]);
        t.coefficients(&te.public, &key, &mut ct);
        e.coefficients(&ee.public, &key, &mut ce);
        assert_eq!(ct, ce);
        let (mut mt, mut me) = (vec![0u16; cell.len()], vec![0u16; cell.len()]);
        t.merge(&te.public, &[cell], &mut mt);
        e.merge(&ee.public, &[cell], &mut me);
        assert_eq!(mt, me);
        assert_eq!(
            e.check(&ee.public, &key, &me),
            t.check(&te.public, &key, &mt)
        );
    }
    assert_eq!(p.candidate_slots(&ee.public), t.candidate_slots(&te.public));
    assert_eq!(p.window(&ee.public), t.window(&te.public));
    assert_eq!(e.slot_aligned(), t.slot_aligned());
    // the newtype and the base adapter are interchangeable for the typed traits
    let base = DynAdapter::clone(e.dyn_adapter());
    assert_eq!(base.name(), e.name());
}

#[test]
fn bind_public_and_degraded_calls() {
    let kv = kv(4);
    let codec = PayloadCodec::new(16, 2, sp(9)).unwrap();
    let a = all_caps();
    let enc = a
        .encode(&kv, &codec, &mut BuildCtx::new(Seed::from_u64(0)))
        .unwrap();
    let inner = enc.public.inner_bytes();
    let bound = a.bind_public(&inner).unwrap();
    assert_eq!(bound.inner_bytes(), inner);
    let raw = DynPublic::from_bytes(&enc.public.to_bytes()).unwrap();
    assert!(!raw.is_bound());
    assert!(a.bind(&raw).unwrap().is_bound());
    for bad in [&inner[..inner.len() - 1], &[][..], &[7u8; 5][..]] {
        assert!(matches!(
            a.bind_public(bad).unwrap_err().kind(),
            ErrorKind::Wire | ErrorKind::Mismatch
        ));
    }
    // an unbound public degrades: no probes, bottom, empty geometry, trivial bounds; nothing panics
    let mut probes = vec![Probe { part: 9, pos: 9 }];
    a.locate(&raw, b"k", &mut probes);
    assert!(probes.is_empty());
    assert_eq!(a.decode(&raw, b"k", &[&[0u16][..]]), None);
    assert_eq!(a.geometry(&raw).parts(), 0);
    assert_eq!(a.part_len(&raw, 0), 0);
    assert_eq!(a.bounds(&raw).log2_delta, Log2Prob::ONE);
    let m = DynMergeable::try_new(a.clone()).unwrap();
    let mut out = [9u16; 1];
    m.merge(&raw, &[&[1u16][..]], &mut out);
    assert_eq!(out, [0]);
    m.coefficients(&raw, b"k", &mut out);
    assert_eq!(out, [0]);
    assert_eq!(m.check(&raw, b"k", &[1]), None);
    let w = DynWindowed::try_new(a).unwrap();
    assert_eq!(w.window(&raw).segments, 0);
    // the codec of a degraded call is a valid constant
    assert_eq!(w.codec(&raw).space().kappa(), 1);
}

#[test]
fn capability_calls_without_the_capability_are_unsupported() {
    let plain = declare(false, false, false, false, false, false);
    let kv = kv(2);
    let codec = PayloadCodec::new(16, 2, sp(9)).unwrap();
    let enc = plain
        .encode(&kv, &codec, &mut BuildCtx::new(Seed::from_u64(0)))
        .unwrap();
    let e = plain.erased();
    for r in [
        e.window(&enc.public).map(drop),
        e.candidate_slots(&enc.public).map(drop),
        e.coefficients(&enc.public, b"k", &mut [0]),
        e.check(&enc.public, b"k", &[0]).map(drop),
        e.merge(&enc.public, &[], &mut []),
    ] {
        assert_eq!(r.unwrap_err().kind(), ErrorKind::Unsupported);
    }
    assert!(!e.slot_aligned());
    assert_eq!(AdapterCaps::PARTITE.first_missing(AdapterCaps::NONE), None);
    assert_eq!(
        (AdapterCaps::PARTITE | AdapterCaps::MERGEABLE).names(),
        ["partite", "mergeable"]
    );
    assert!(format!("{plain:?}").contains("direct"));
}
