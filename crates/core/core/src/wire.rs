//! The wire format of everything that crosses the client/server boundary (D8, D51).
//!
//! `Wire` has two lengths. [`Wire::payload_len`] is the measured size and equals the paper's formula with no
//! framing. [`Wire::encoded_len`] is the actual byte count and adds the documented framing:
//!
//! - a **leaf vector** (the `u32` data of an LWE query, answer or hint) is a `u32` element count followed by the
//!   elements: `encoded_len = 4 + payload_len`;
//! - `Vec<T: Wire>` is a `u64` count followed by the elements (`T` must be at least one byte wide, or the vector
//!   does not decode);
//! - tuples and named structs are the concatenation of their fields.
//!
//! All integers are little-endian. `payload_len` of every composite is the **sum** of its parts.
use crate::error::{Error, Result};

/// Wire form of a public or transmitted value.
pub trait Wire: Sized {
    /// Paper bytes: the sum over leaves, no framing.
    fn payload_len(&self) -> usize;
    /// The exact length of [`Wire::encode_into`]'s output, framing included.
    fn encoded_len(&self) -> usize;
    /// Append the encoding to `out`.
    fn encode_into(&self, out: &mut Vec<u8>);
    /// Consume one object from the front of `input`. Context-free: length checks against `pp` happen in the PIR.
    fn decode(input: &mut &[u8]) -> Result<Self>;
    /// Encode into a fresh vector of capacity `encoded_len`.
    fn to_bytes(&self) -> Vec<u8> {
        let mut v = Vec::with_capacity(self.encoded_len());
        self.encode_into(&mut v);
        v
    }
    /// Decode a whole buffer; trailing bytes are an [`Error::Wire`].
    fn from_bytes(mut bytes: &[u8]) -> Result<Self> {
        let v = Self::decode(&mut bytes)?;
        if bytes.is_empty() {
            Ok(v)
        } else {
            Err(Error::Wire {
                what: "trailing bytes",
            })
        }
    }
}

// ---- framing constants and cursor helpers ----

/// Framing of a leaf vector: a `u32` element count.
pub const LEAF_COUNT_BYTES: usize = 4;
/// Upper bound, in bytes, on what [`Vec::decode`] reserves before it has decoded a single element.
pub const PREALLOC_BYTES: usize = 1 << 20;

/// Elements `Vec<T>::decode` may reserve up front for a claimed count `n` and `remaining` input bytes: at most one
/// element per remaining byte and at most [`PREALLOC_BYTES`] of memory, whatever the element size. Growth beyond
/// follows really decoded elements.
fn prealloc_elems<T>(n: u64, remaining: usize) -> usize {
    usize::try_from(n)
        .unwrap_or(usize::MAX)
        .min(remaining)
        .min(PREALLOC_BYTES / size_of::<T>().max(1))
}

/// Framing of a `Vec<T: Wire>`: a `u64` element count.
pub const VEC_COUNT_BYTES: usize = 8;

/// Split `n` bytes off the front of `input`; [`Error::Wire`] when truncated.
pub fn take<'a>(input: &mut &'a [u8], n: usize) -> Result<&'a [u8]> {
    if input.len() < n {
        return Err(Error::Wire {
            what: "truncated input",
        });
    }
    let (head, tail) = input.split_at(n);
    *input = tail;
    Ok(head)
}

/// Write a leaf vector: `u32` count, then the elements.
///
/// # Panics
///
/// When `v` has more than `u32::MAX` elements (16 GiB). Every producer is bounded by `Limits` far below that and
/// `Wire::encode_into` cannot fail, so this is an internal invariant, not caller input; silently truncating
/// would emit a message whose length disagrees with `encoded_len`.
pub fn put_u32s(out: &mut Vec<u8>, v: &[u32]) {
    let n = u32::try_from(v.len()).expect(
        "invariant: a leaf vector has at most u32::MAX elements (producers are bounded by Limits)",
    );
    out.extend_from_slice(&n.to_le_bytes());
    for x in v {
        out.extend_from_slice(&x.to_le_bytes());
    }
}

/// Read a leaf vector. The count is validated against the remaining bytes **before** allocating.
pub fn get_u32s(input: &mut &[u8]) -> Result<Vec<u32>> {
    let n = u32::from_le_bytes(
        take(input, LEAF_COUNT_BYTES)?
            .try_into()
            .map_err(|_| Error::Wire { what: "count" })?,
    );
    let n = usize::try_from(n).map_err(|_| Error::Wire { what: "count" })?;
    let bytes = n.checked_mul(4).ok_or(Error::Wire {
        what: "count overflow",
    })?;
    let raw = take(input, bytes)?;
    Ok(raw
        .chunks_exact(4)
        .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect())
}

macro_rules! wire_int {
    ($($t:ty),*) => {$(
        impl Wire for $t {
            fn payload_len(&self) -> usize { size_of::<$t>() }
            fn encoded_len(&self) -> usize { size_of::<$t>() }
            fn encode_into(&self, out: &mut Vec<u8>) { out.extend_from_slice(&self.to_le_bytes()); }
            fn decode(input: &mut &[u8]) -> Result<Self> {
                let b = take(input, size_of::<$t>())?;
                let mut a = [0u8; size_of::<$t>()];
                a.copy_from_slice(b);
                Ok(<$t>::from_le_bytes(a))
            }
        }
    )*};
}
wire_int!(u8, u16, u32, u64);

impl Wire for () {
    fn payload_len(&self) -> usize {
        0
    }
    fn encoded_len(&self) -> usize {
        0
    }
    fn encode_into(&self, _: &mut Vec<u8>) {}
    fn decode(_: &mut &[u8]) -> Result<Self> {
        Ok(())
    }
}

impl<const N: usize> Wire for [u8; N] {
    fn payload_len(&self) -> usize {
        N
    }
    fn encoded_len(&self) -> usize {
        N
    }
    fn encode_into(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(self);
    }
    fn decode(input: &mut &[u8]) -> Result<Self> {
        let mut a = [0u8; N];
        a.copy_from_slice(take(input, N)?);
        Ok(a)
    }
}

/// A `u64` count followed by the elements.
///
/// `T` must consume at least one byte per element. For a zero-width `T` (`()`, `[u8; 0]`, a struct of those)
/// `encode_into` succeeds, but `decode` rejects the result with [`Error::Wire`], because a 9-byte message could
/// otherwise ask for 2^64 iterations. Such a vector therefore does not round-trip.
impl<T: Wire> Wire for Vec<T> {
    fn payload_len(&self) -> usize {
        self.iter().map(Wire::payload_len).sum()
    }
    fn encoded_len(&self) -> usize {
        VEC_COUNT_BYTES + self.iter().map(Wire::encoded_len).sum::<usize>()
    }
    fn encode_into(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&u64::try_from(self.len()).unwrap_or(u64::MAX).to_le_bytes());
        for x in self {
            x.encode_into(out);
        }
    }
    fn decode(input: &mut &[u8]) -> Result<Self> {
        let n = u64::decode(input)?;
        // Never pre-allocate from an untrusted count (ONR-005): cap by the remaining bytes and by PREALLOC_BYTES.
        let mut v = Vec::with_capacity(prealloc_elems::<T>(n, input.len()));
        for _ in 0..n {
            let before = input.len();
            v.push(T::decode(input)?);
            if input.len() == before {
                // A zero-width element would let a 9-byte message request 2^64 iterations.
                return Err(Error::Wire {
                    what: "zero-width vector element",
                });
            }
        }
        Ok(v)
    }
}

macro_rules! wire_tuple {
    ($(($($T:ident $i:tt),+)),+) => {$(
        impl<$($T: Wire),+> Wire for ($($T,)+) {
            fn payload_len(&self) -> usize { 0 $(+ self.$i.payload_len())+ }
            fn encoded_len(&self) -> usize { 0 $(+ self.$i.encoded_len())+ }
            fn encode_into(&self, out: &mut Vec<u8>) { $(self.$i.encode_into(out);)+ }
            fn decode(input: &mut &[u8]) -> Result<Self> { Ok(($($T::decode(input)?,)+)) }
        }
    )+};
}
wire_tuple!((A 0), (A 0, B 1), (A 0, B 1, C 2), (A 0, B 1, C 2, D 3));

/// Implement [`Wire`] for a plain, non-generic struct from its field list (fields in wire order).
///
/// Generic structs write the impl by hand.
#[macro_export]
macro_rules! wire_struct {
    ($t:ty { $($f:ident),* $(,)? }) => {
        impl $crate::Wire for $t {
            fn payload_len(&self) -> usize { 0 $( + $crate::Wire::payload_len(&self.$f) )* }
            fn encoded_len(&self) -> usize { 0 $( + $crate::Wire::encoded_len(&self.$f) )* }
            fn encode_into(&self, out: &mut Vec<u8>) { $( $crate::Wire::encode_into(&self.$f, out); )* }
            fn decode(input: &mut &[u8]) -> $crate::Result<Self> {
                Ok(Self { $( $f: $crate::Wire::decode(input)? ),* })
            }
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, PartialEq)]
    struct S {
        a: u32,
        b: Vec<u16>,
        c: [u8; 3],
    }
    wire_struct!(S { a, b, c });

    #[test]
    fn prealloc_is_capped_in_bytes_not_elements() {
        // A huge claimed count with plenty of input: bounded by PREALLOC_BYTES / size_of.
        assert_eq!(prealloc_elems::<u8>(u64::MAX, usize::MAX), PREALLOC_BYTES);
        assert_eq!(
            prealloc_elems::<Vec<u8>>(u64::MAX, usize::MAX),
            PREALLOC_BYTES / size_of::<Vec<u8>>()
        );
        // Bounded by the claimed count and by the remaining input when those are smaller.
        assert_eq!(prealloc_elems::<Vec<u8>>(5, 1000), 5);
        assert_eq!(prealloc_elems::<Vec<u8>>(1000, 7), 7);
        // Zero-sized elements do not divide by zero.
        assert_eq!(prealloc_elems::<()>(10, 10), 10);
        // The reservation itself stays within the budget.
        let v = Vec::<Vec<u8>>::with_capacity(prealloc_elems::<Vec<u8>>(u64::MAX, usize::MAX));
        assert!(v.capacity() * size_of::<Vec<u8>>() <= PREALLOC_BYTES);
    }

    #[test]
    fn roundtrip_and_lengths() {
        let s = S {
            a: 7,
            b: vec![1, 2, 3],
            c: [9, 8, 7],
        };
        let bytes = s.to_bytes();
        assert_eq!(bytes.len(), s.encoded_len());
        assert_eq!(s.payload_len(), 4 + 6 + 3);
        assert_eq!(s.encoded_len(), 4 + 8 + 6 + 3);
        assert_eq!(S::from_bytes(&bytes).unwrap(), s);
        assert!(S::from_bytes(&[bytes.as_slice(), &[0]].concat()).is_err());
        assert!(S::from_bytes(&bytes[..bytes.len() - 1]).is_err());
    }

    #[test]
    fn leaf_vectors_validate_before_allocating() {
        let mut out = vec![];
        put_u32s(&mut out, &[1, 2, 3]);
        assert_eq!(out.len(), LEAF_COUNT_BYTES + 12);
        let mut cur = out.as_slice();
        assert_eq!(get_u32s(&mut cur).unwrap(), vec![1, 2, 3]);
        assert!(cur.is_empty());
        let mut lie: &[u8] = &[0xff, 0xff, 0xff, 0xff, 1, 2, 3, 4];
        assert!(get_u32s(&mut lie).is_err());
    }

    #[test]
    fn vec_and_tuple() {
        let v = vec![(1u32, 2u64), (3, 4)];
        let b = v.to_bytes();
        assert_eq!(b.len(), 8 + 2 * 12);
        assert_eq!(v.payload_len(), 24);
        assert_eq!(Vec::<(u32, u64)>::from_bytes(&b).unwrap(), v);
        // a lying count and a zero-width element must not hang or allocate
        let lie = u64::MAX.to_le_bytes();
        assert!(Vec::<u32>::from_bytes(&lie).is_err());
        assert!(Vec::<()>::from_bytes(&lie).is_err());
    }
}
