//! Erased wire values: [`ErasedWire`], [`Msg`] and [`DynPublic`] (`04` section 9, D51, D62).
//!
//! A message is either a typed object (no encode and decode on the dyn path) or, when it comes from a transport,
//! raw bytes that the typed side decodes lazily. Both have the same self-delimiting wire form
//!
//! ```text
//! u64 payload_len  ||  u64 byte_len  ||  inner encoding (byte_len bytes)
//! ```
//!
//! so a `Vec<Msg>` round-trips. `payload_len` is the paper's measured size of the typed value and is identical to
//! the typed path; the erased form adds exactly [`FRAMING_BYTES`] bytes of framing to `encoded_len`.
use keyword_pir_core::wire::take;
use keyword_pir_core::{Error, Result, Wire};
use std::any::Any;
use std::fmt;
use std::ops::Deref;
use std::sync::Arc;

/// Bytes of framing that the erased wire form adds to the inner encoding: two `u64` lengths.
pub const FRAMING_BYTES: usize = 16;

/// Object-safe view of a [`Wire`] value that also supports downcasting.
///
/// Implemented for every `T: Wire + Any + Send + Sync` by a blanket impl. Because [`Msg`] is itself `Wire`, it is
/// `ErasedWire` too, so `msg.payload_len()` is ambiguous (E0034): write `Wire::payload_len(&msg)`.
pub trait ErasedWire: Any + Send + Sync {
    /// [`Wire::payload_len`] of the value.
    fn payload_len(&self) -> usize;
    /// [`Wire::encoded_len`] of the value (inner encoding, no erased framing).
    fn encoded_len(&self) -> usize;
    /// [`Wire::encode_into`] of the value (inner encoding, no erased framing).
    fn encode_into(&self, out: &mut Vec<u8>);
    /// The value as `&dyn Any`, for downcasting to its concrete type.
    fn as_any(&self) -> &dyn Any;
}

impl<T: Wire + Any + Send + Sync> ErasedWire for T {
    fn payload_len(&self) -> usize {
        Wire::payload_len(self)
    }
    fn encoded_len(&self) -> usize {
        Wire::encoded_len(self)
    }
    fn encode_into(&self, out: &mut Vec<u8>) {
        Wire::encode_into(self, out);
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// A borrowed or freshly decoded value.
pub(crate) enum Held<'a, T> {
    Ref(&'a T),
    Own(T),
}

impl<T> Deref for Held<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        match self {
            Held::Ref(r) => r,
            Held::Own(v) => v,
        }
    }
}

fn u64_of(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

fn usize_of(n: u64) -> usize {
    usize::try_from(n).unwrap_or(usize::MAX)
}

/// Write the erased frame around an inner encoding.
fn put_frame(out: &mut Vec<u8>, payload: usize, inner_len: usize) {
    out.extend_from_slice(&u64_of(payload).to_le_bytes());
    out.extend_from_slice(&u64_of(inner_len).to_le_bytes());
}

/// Read the erased frame; the byte count is validated against the remaining input **before** allocating.
fn get_frame<'a>(input: &mut &'a [u8]) -> Result<(u64, &'a [u8])> {
    let payload = u64::decode(input)?;
    let n = usize::try_from(u64::decode(input)?).map_err(|_| Error::Wire {
        what: "message length",
    })?;
    Ok((payload, take(input, n)?))
}

/// Decode `T` from `bytes` and check the declared `payload` against the decoded value.
fn decode_checked<T: Wire>(payload: u64, bytes: &[u8]) -> Result<T> {
    let v = T::from_bytes(bytes)?;
    if u64_of(v.payload_len()) != payload {
        return Err(Error::Wire {
            what: "payload_len header does not match the value",
        });
    }
    Ok(v)
}

/// A query or answer: a typed object, or raw bytes from a transport (decoded lazily by the typed side).
pub enum Msg {
    /// A typed object of the wrapped PIR; never re-encoded on the dyn path.
    Typed(Box<dyn ErasedWire>),
    /// Inner encoding of a typed object plus its paper `payload_len`.
    Raw {
        /// `payload_len` of the typed value (no framing).
        payload: u64,
        /// The inner encoding.
        bytes: Vec<u8>,
    },
}

impl Msg {
    /// Wrap a typed value.
    pub fn typed<T: Wire + Any + Send + Sync>(t: T) -> Msg {
        Msg::Typed(Box::new(t))
    }

    /// The inner encoding (without the erased frame).
    pub fn inner_bytes(&self) -> Vec<u8> {
        match self {
            Msg::Typed(t) => {
                let mut v = Vec::with_capacity(t.encoded_len());
                t.encode_into(&mut v);
                v
            }
            Msg::Raw { bytes, .. } => bytes.clone(),
        }
    }

    /// The same message in transport form: [`Msg::Raw`].
    pub fn to_raw(&self) -> Msg {
        Msg::Raw {
            payload: u64_of(Wire::payload_len(self)),
            bytes: self.inner_bytes(),
        }
    }

    /// Borrow the typed object. A raw message is a [`Error::Mismatch`]: big objects are never re-decoded.
    pub(crate) fn borrow<T: Any>(&self) -> Result<&T> {
        match self {
            Msg::Typed(t) => t.as_any().downcast_ref::<T>().ok_or(Error::Mismatch {
                what: "message of another PIR",
            }),
            Msg::Raw { .. } => Err(Error::Mismatch {
                what: "raw bytes where a typed message is required",
            }),
        }
    }

    /// Borrow the typed object, or decode it from raw bytes (queries and answers: cheap per call).
    pub(crate) fn decoded<T: Wire + Any>(&self) -> Result<Held<'_, T>> {
        match self {
            Msg::Typed(_) => self.borrow::<T>().map(Held::Ref),
            Msg::Raw { payload, bytes } => decode_checked::<T>(*payload, bytes).map(Held::Own),
        }
    }
}

impl fmt::Debug for Msg {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Msg::Typed(t) => write!(f, "Msg::Typed({} payload bytes)", t.payload_len()),
            Msg::Raw { payload, bytes } => {
                write!(
                    f,
                    "Msg::Raw({payload} payload bytes, {} encoded)",
                    bytes.len()
                )
            }
        }
    }
}

impl Wire for Msg {
    fn payload_len(&self) -> usize {
        match self {
            Msg::Typed(t) => t.payload_len(),
            Msg::Raw { payload, .. } => usize_of(*payload),
        }
    }
    fn encoded_len(&self) -> usize {
        FRAMING_BYTES
            + match self {
                Msg::Typed(t) => t.encoded_len(),
                Msg::Raw { bytes, .. } => bytes.len(),
            }
    }
    fn encode_into(&self, out: &mut Vec<u8>) {
        match self {
            Msg::Typed(t) => {
                put_frame(out, t.payload_len(), t.encoded_len());
                t.encode_into(out);
            }
            Msg::Raw { payload, bytes } => {
                put_frame(out, usize_of(*payload), bytes.len());
                out.extend_from_slice(bytes);
            }
        }
    }
    fn decode(input: &mut &[u8]) -> Result<Self> {
        let (payload, bytes) = get_frame(input)?;
        Ok(Msg::Raw {
            payload,
            bytes: bytes.to_vec(),
        })
    }
}

/// A `Public` of the erased layer (PIR or adapter): decoded, validated and cached **once** at the boundary (P4).
///
/// `Wire::decode` is context-free and yields [`DynPublic::Raw`]; a raw public is rejected by every call
/// (`Mismatch`) and must first be bound with `DynPir::bind_public` (or the adapter's), because re-parsing a
/// multi-megabyte hint on every `answer` would dominate the cost. Cloning shares the parsed object.
#[derive(Clone)]
pub enum DynPublic {
    /// Decoded and validated; the typed object is shared.
    Bound {
        /// The typed `Public`.
        parsed: Arc<dyn ErasedWire>,
        /// Its `payload_len`.
        payload: u64,
    },
    /// Inner encoding from a transport; not yet bound.
    Raw {
        /// `payload_len` the sender declared.
        payload: u64,
        /// The inner encoding.
        bytes: Vec<u8>,
    },
}

impl DynPublic {
    /// Wrap a typed, already validated value.
    pub fn bound<T: Wire + Any + Send + Sync>(t: T) -> DynPublic {
        DynPublic::Bound {
            payload: u64_of(Wire::payload_len(&t)),
            parsed: Arc::new(t),
        }
    }

    /// True for [`DynPublic::Bound`].
    pub fn is_bound(&self) -> bool {
        matches!(self, DynPublic::Bound { .. })
    }

    /// The inner encoding (what `DynPir::bind_public` accepts).
    pub fn inner_bytes(&self) -> Vec<u8> {
        match self {
            DynPublic::Bound { parsed, .. } => {
                let mut v = Vec::with_capacity(parsed.encoded_len());
                parsed.encode_into(&mut v);
                v
            }
            DynPublic::Raw { bytes, .. } => bytes.clone(),
        }
    }

    /// Borrow the typed value: [`Error::Mismatch`] when unbound or of another type.
    pub fn borrow<T: Any>(&self) -> Result<&T> {
        match self {
            DynPublic::Bound { parsed, .. } => {
                parsed.as_any().downcast_ref::<T>().ok_or(Error::Mismatch {
                    what: "public parameters of another PIR or adapter",
                })
            }
            DynPublic::Raw { .. } => Err(Error::Mismatch {
                what: "unbound public parameters: call bind_public first",
            }),
        }
    }
}

impl fmt::Debug for DynPublic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DynPublic::Bound { payload, .. } => {
                write!(f, "DynPublic::Bound({payload} payload bytes)")
            }
            DynPublic::Raw { payload, bytes } => {
                write!(
                    f,
                    "DynPublic::Raw({payload} payload bytes, {} encoded)",
                    bytes.len()
                )
            }
        }
    }
}

impl Wire for DynPublic {
    fn payload_len(&self) -> usize {
        match self {
            DynPublic::Bound { payload, .. } | DynPublic::Raw { payload, .. } => usize_of(*payload),
        }
    }
    fn encoded_len(&self) -> usize {
        FRAMING_BYTES
            + match self {
                DynPublic::Bound { parsed, .. } => parsed.encoded_len(),
                DynPublic::Raw { bytes, .. } => bytes.len(),
            }
    }
    fn encode_into(&self, out: &mut Vec<u8>) {
        match self {
            DynPublic::Bound { parsed, payload } => {
                put_frame(out, usize_of(*payload), parsed.encoded_len());
                parsed.encode_into(out);
            }
            DynPublic::Raw { payload, bytes } => {
                put_frame(out, usize_of(*payload), bytes.len());
                out.extend_from_slice(bytes);
            }
        }
    }
    fn decode(input: &mut &[u8]) -> Result<Self> {
        let (payload, bytes) = get_frame(input)?;
        Ok(DynPublic::Raw {
            payload,
            bytes: bytes.to_vec(),
        })
    }
}

/// Bind `bytes` as a `T`: decode, run `validate` on the value, and wrap it.
pub(crate) fn bind_as<T: Wire + Any + Send + Sync>(
    bytes: &[u8],
    validate: impl FnOnce(&T) -> Result<()>,
) -> Result<DynPublic> {
    let v = T::from_bytes(bytes)?;
    validate(&v)?;
    Ok(DynPublic::bound(v))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_roundtrip_and_lengths() {
        let m = Msg::typed(vec![1u16, 2, 3]);
        let mut out = Vec::new();
        Wire::encode_into(&m, &mut out);
        assert_eq!(out.len(), Wire::encoded_len(&m));
        assert_eq!(Wire::encoded_len(&m), FRAMING_BYTES + 8 + 6);
        assert_eq!(Wire::payload_len(&m), 6);
        let back = Msg::from_bytes(&out).unwrap();
        assert_eq!(Wire::payload_len(&back), 6);
        assert_eq!(&*back.decoded::<Vec<u16>>().unwrap(), &vec![1u16, 2, 3]);
        assert!(Msg::from_bytes(&out[..out.len() - 1]).is_err());
    }
}
