//! `PayloadCodec` round trip over the whole parameter range (proptest).

use keyword_pir_core::{PayloadCodec, PlainSpace, Wire};
use proptest::prelude::*;

fn params() -> impl Strategy<Value = (u32, u32, u32)> {
    (1u32..=64, 0u32..=48, 1u32..=16)
}

proptest! {
    #[test]
    fn roundtrip(
        (f, vb, kappa) in params(),
        fp in any::<u64>(),
        seed in any::<u64>(),
    ) {
        let space = PlainSpace::pow2(kappa).unwrap();
        let c = PayloadCodec::new(f, vb, space).unwrap();
        let value: Vec<u8> = (0..vb)
            .map(|i| u8::try_from((u64::from(i) * 31 + seed) % 256).unwrap())
            .collect();
        let mut cells = vec![0u16; c.width() as usize];
        c.encode(fp, &value, &mut cells).unwrap();
        prop_assert!(cells.iter().all(|&x| u32::from(x) < space.modulus()));
        let want = if f == 64 { fp } else { fp & ((1u64 << f) - 1) };
        prop_assert_eq!(c.fingerprint(&cells), want);
        let mut back = vec![0u8; vb as usize];
        c.value_into(&cells, &mut back);
        prop_assert_eq!(back, value);
        // padding lives only in the last cell and is zero
        let pad = c.padding_bits();
        prop_assert!(pad < kappa);
        if let Some(last) = cells.last() {
            prop_assert_eq!(u32::from(*last) >> (kappa - pad), 0);
        }
    }

    #[test]
    fn width_formula((f, vb, kappa) in params()) {
        let c = PayloadCodec::new(f, vb, PlainSpace::pow2(kappa).unwrap()).unwrap();
        let bits = u64::from(f) + 8 * u64::from(vb);
        prop_assert_eq!(u64::from(c.width()), bits.div_ceil(u64::from(kappa)));
    }

    #[test]
    fn wire_roundtrip((f, vb, kappa) in params()) {
        let c = PayloadCodec::new(f, vb, PlainSpace::pow2(kappa).unwrap()).unwrap();
        prop_assert_eq!(PayloadCodec::from_bytes(&c.to_bytes()).unwrap(), c);
    }

    #[test]
    fn decode_never_panics_on_short_or_dirty_cells(
        (f, vb, kappa) in params(),
        cells in proptest::collection::vec(any::<u16>(), 0..64),
    ) {
        let c = PayloadCodec::new(f, vb, PlainSpace::pow2(kappa).unwrap()).unwrap();
        let _ = c.fingerprint(&cells);
        let mut out = vec![0u8; vb as usize];
        c.value_into(&cells, &mut out);
    }
}
