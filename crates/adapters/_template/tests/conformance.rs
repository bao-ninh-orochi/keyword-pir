//! The testkit's adapter suites on the template. A real adapter keeps the macro lines for the capabilities it
//! declares and nothing else; a capability without a line is untested.
use keyword_pir_template_adapter::TemplateAdapter;
use keyword_pir_testkit::*;

fn adapter() -> TemplateAdapter {
    TemplateAdapter::new(16, 64).unwrap()
}

adapter_conformance!(
    adapter,
    adapter(),
    small_f = TemplateAdapter::new(16, 8).unwrap(),
    mismatch = TemplateAdapter::new(8, 64).unwrap(),
    empty_store_ok = true
);
pick_decode_conformance!(
    pick_decode,
    adapter(),
    small_f = TemplateAdapter::new(16, 8).unwrap()
);

#[test]
fn rejects_bad_parameters() {
    assert!(TemplateAdapter::new(0, 64).is_err());
    assert!(TemplateAdapter::new(16, 0).is_err());
    assert!(TemplateAdapter::new(16, 65).is_err());
    assert!(TemplateAdapter::new(4097, 64).is_err());
}

fn store(n: usize, vb: usize) -> keyword_pir_core::VecKv {
    let pairs = (0..n)
        .map(|i| {
            (
                format!("key-{i}").into_bytes(),
                vec![u8::try_from(i % 251).unwrap(); vb],
            )
        })
        .collect();
    keyword_pir_core::VecKv::new(vb, pairs).unwrap()
}

fn codec(f: u32, vb: u32) -> keyword_pir_core::PayloadCodec {
    keyword_pir_core::PayloadCodec::new(f, vb, keyword_pir_core::PlainSpace::pow2(9).unwrap())
        .unwrap()
}

/// The template teaches the unit of `Limits` (`u32` words, two `u16` cells per word) and the order: every
/// allocation is checked before it is made, the duplicate set included.
#[test]
fn limits_count_words_and_come_before_the_duplicate_set() {
    use keyword_pir_core::{Adapter, BuildCtx, ErrorKind, Limits, Seed};
    let a = adapter();
    let c = codec(64, 4);
    let kv = store(100, 4);
    // the cells of 100 keys: n_bins * capacity * w elements, half as many words
    let n_bins = a.n_bins(100);
    let elems = n_bins * u64::from(a.cell_width(&c));
    let build = |max: u64| {
        a.encode(
            &kv,
            &c,
            &mut BuildCtx::new(Seed::from_u64(1)).with_limits(Limits {
                max_buffer_words: max,
            }),
        )
    };
    // the ceiling is in words, summed over what is live: the cells take half as many words as elements, and the
    // duplicate set about 8 per key
    let need = elems.div_ceil(2) + 800;
    assert!(build(need).is_ok());
    assert_eq!(
        build(need - 1).err().map(|e| e.kind()),
        Some(ErrorKind::TooLarge)
    );
    // elements counted as words would have refused one that fits
    assert!(elems.div_ceil(2) < elems);
    // a store with a repeated key is refused for its size before the duplicate pass runs
    let mut ctx = BuildCtx::new(Seed::from_u64(1)).with_limits(Limits {
        max_buffer_words: 8,
    });
    let dup = DupKv(store(100, 4));
    assert_eq!(
        a.encode(&dup, &c, &mut ctx).err().map(|e| e.kind()),
        Some(ErrorKind::TooLarge)
    );
}

struct DupKv(keyword_pir_core::VecKv);

impl keyword_pir_core::KvSource for DupKv {
    fn len(&self) -> usize {
        self.0.len()
    }
    fn value_len(&self) -> usize {
        self.0.value_len()
    }
    fn key_into(&self, index: usize, out: &mut Vec<u8>) -> keyword_pir_core::Result<()> {
        self.0
            .key_into(if index + 1 == self.0.len() { 3 } else { index }, out)
    }
    fn value_into(&self, index: usize, out: &mut [u8]) -> keyword_pir_core::Result<()> {
        self.0.value_into(index, out)
    }
}

#[test]
fn bad_inputs_are_typed_errors() {
    use keyword_pir_core::{Adapter, BuildCtx, ErrorKind, Seed};
    let a = adapter();
    let ctx = || BuildCtx::new(Seed::from_u64(1));
    // a value length that differs from the codec's is a ShapeMismatch (as in every baseline)
    let err = a.encode(&store(10, 5), &codec(64, 4), &mut ctx()).err();
    assert_eq!(err.map(|e| e.kind()), Some(ErrorKind::ShapeMismatch));
    // a fingerprint width that differs from the adapter's, and a duplicate key, are InvalidParams
    let err = a.encode(&store(10, 4), &codec(32, 4), &mut ctx()).err();
    assert_eq!(err.map(|e| e.kind()), Some(ErrorKind::InvalidParams));
    let err = a
        .encode(&DupKv(store(50, 4)), &codec(64, 4), &mut ctx())
        .err();
    assert_eq!(err.map(|e| e.kind()), Some(ErrorKind::InvalidParams));
}

/// `Public` from an untrusted server is validated once, in `Wire::decode` (CLAUDE.md section 4): a geometry that
/// `encode` never produces is an `Error::Wire`, and a built one round-trips.
#[test]
fn public_decode_validates_the_geometry() {
    use keyword_pir_core::{Adapter, BuildCtx, ErrorKind, Seed, Wire};
    let a = adapter();
    let enc = a
        .encode(
            &store(50, 4),
            &codec(64, 4),
            &mut BuildCtx::new(Seed::from_u64(1)),
        )
        .unwrap();
    let bytes = enc.public.to_bytes();
    assert_eq!(bytes.len(), 60);
    let back = <TemplateAdapter as Adapter>::Public::decode(&mut bytes.as_slice()).unwrap();
    assert_eq!(back, enc.public);
    let kind_of = |b: &[u8]| {
        <TemplateAdapter as Adapter>::Public::decode(&mut &b[..])
            .err()
            .map(|e| e.kind())
    };
    // seed 0..32, n_bins 32..40, capacity 40..44, codec 44..60
    let mut zero_bins = bytes.clone();
    zero_bins[32..40].fill(0);
    assert_eq!(kind_of(&zero_bins), Some(ErrorKind::Wire));
    for bad in [0u32, 4097, u32::MAX] {
        let mut b = bytes.clone();
        b[40..44].copy_from_slice(&bad.to_le_bytes());
        assert_eq!(kind_of(&b), Some(ErrorKind::Wire), "capacity {bad}");
    }
    assert_eq!(kind_of(&bytes[..59]), Some(ErrorKind::Wire));
}
