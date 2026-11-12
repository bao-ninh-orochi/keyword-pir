//! D51: `payload_len` is the sum over leaves, `encoded_len` adds the documented framing and equals the
//! length of the encoding; decoding is exact (no trailing bytes, no truncation).

use keyword_pir_core::wire::{LEAF_COUNT_BYTES, VEC_COUNT_BYTES, get_u32s, put_u32s, take};
use keyword_pir_core::{Error, Wire, wire_struct};

#[derive(Debug, PartialEq)]
struct Leafy(Vec<u32>);

impl Wire for Leafy {
    fn payload_len(&self) -> usize {
        4 * self.0.len()
    }
    fn encoded_len(&self) -> usize {
        LEAF_COUNT_BYTES + 4 * self.0.len()
    }
    fn encode_into(&self, out: &mut Vec<u8>) {
        put_u32s(out, &self.0);
    }
    fn decode(input: &mut &[u8]) -> keyword_pir_core::Result<Self> {
        get_u32s(input).map(Leafy)
    }
}

#[derive(Debug, PartialEq)]
struct Outer {
    id: u64,
    leaf: Leafy,
    tag: [u8; 3],
    rows: Vec<(u16, u32)>,
}
wire_struct!(Outer {
    id,
    leaf,
    tag,
    rows
});

fn check<T: Wire + PartialEq + std::fmt::Debug>(v: &T) {
    let bytes = v.to_bytes();
    assert_eq!(
        bytes.len(),
        v.encoded_len(),
        "encoded_len is the real length"
    );
    assert!(v.payload_len() <= v.encoded_len());
    assert_eq!(&T::from_bytes(&bytes).unwrap(), v);
    // trailing bytes
    let mut extra = bytes.clone();
    extra.push(0);
    assert!(matches!(T::from_bytes(&extra), Err(Error::Wire { .. })));
    // every proper prefix is rejected (no panic, a typed error)
    for cut in 0..bytes.len() {
        assert!(
            T::from_bytes(&bytes[..cut]).is_err(),
            "prefix of {cut} bytes decoded"
        );
    }
}

#[test]
fn integers_unit_and_arrays_have_no_framing() {
    assert_eq!(1u8.payload_len(), 1);
    assert_eq!(1u16.payload_len(), 2);
    assert_eq!(1u32.payload_len(), 4);
    assert_eq!(1u64.payload_len(), 8);
    assert_eq!(().encoded_len(), 0);
    check(&1u8);
    check(&0xABCDu16);
    check(&0xDEAD_BEEFu32);
    check(&u64::MAX);
    check(&[1u8, 2, 3, 4]);
    check(&());
}

#[test]
fn leaf_vector_adds_a_u32_count() {
    let v = Leafy(vec![1, 2, 3]);
    assert_eq!(v.payload_len(), 12);
    assert_eq!(v.encoded_len(), 16);
    check(&v);
    check(&Leafy(vec![]));
}

#[test]
fn vec_adds_a_u64_count_and_sums_payloads() {
    let v = vec![Leafy(vec![1, 2]), Leafy(vec![3])];
    assert_eq!(v.payload_len(), 12);
    assert_eq!(v.encoded_len(), VEC_COUNT_BYTES + (4 + 8) + (4 + 4));
    check(&v);
    let plain: Vec<u32> = vec![1, 2, 3];
    assert_eq!(plain.payload_len(), 12);
    assert_eq!(plain.encoded_len(), 8 + 12);
    check(&plain);
    check(&Vec::<u8>::new());
}

#[test]
fn tuples_concatenate() {
    let t = (1u8, 2u16, Leafy(vec![5]), vec![7u8, 8]);
    assert_eq!(t.payload_len(), 1 + 2 + 4 + 2);
    assert_eq!(t.encoded_len(), 1 + 2 + (4 + 4) + (8 + 2));
    check(&t);
    check(&(9u64,));
    check(&(1u8, 2u8));
    check(&(1u8, 2u8, 3u8));
}

#[test]
fn named_structs_concatenate() {
    let o = Outer {
        id: 5,
        leaf: Leafy(vec![9, 9]),
        tag: [1, 2, 3],
        rows: vec![(1, 2), (3, 4)],
    };
    assert_eq!(o.payload_len(), 8 + 8 + 3 + 12);
    assert_eq!(o.encoded_len(), 8 + (4 + 8) + 3 + (8 + 12));
    check(&o);
}

#[test]
fn hostile_counts_are_rejected_without_allocating() {
    // a leaf vector claiming 2^32 - 1 elements with 4 bytes behind it
    let mut b: &[u8] = &[0xff, 0xff, 0xff, 0xff, 0, 0, 0, 0];
    assert!(get_u32s(&mut b).is_err());
    // a Vec claiming 2^64 - 1 elements
    let mut bytes = u64::MAX.to_le_bytes().to_vec();
    bytes.extend_from_slice(&[1, 2, 3]);
    assert!(Vec::<u8>::from_bytes(&bytes).is_err());
    // zero-width elements would loop 2^64 times
    let bytes = u64::MAX.to_le_bytes();
    assert!(Vec::<()>::from_bytes(&bytes).is_err());
}

#[test]
fn zero_width_vectors_encode_but_do_not_round_trip() {
    // documented limitation of `Wire for Vec<T>` (T must consume a byte): the guard is one-sided
    let v = vec![(), ()];
    let bytes = v.to_bytes();
    assert_eq!(bytes, 2u64.to_le_bytes());
    assert!(matches!(
        Vec::<()>::from_bytes(&bytes),
        Err(keyword_pir_core::Error::Wire { .. })
    ));
}

#[test]
fn take_splits_and_rejects_short_input() {
    let mut s: &[u8] = &[1, 2, 3];
    assert_eq!(take(&mut s, 2).unwrap(), &[1, 2]);
    assert_eq!(s, &[3]);
    assert!(take(&mut s, 2).is_err());
    assert_eq!(s, &[3], "a failed take consumes nothing");
}
