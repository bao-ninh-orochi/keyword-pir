//! [`RespireShape`]: what the `IndexPir` wrapper needs of a shape type beyond the vendored [`Respire`] trait.
//!
//! The vendored scheme has no wire format and no key wiping. This module adds both for the concrete
//! `RespireImpl<..>` (through the vendored `respire_impl!` macro), so that the generic wrapper in `pir.rs` never
//! names a ring type:
//!
//! - **Query** (`encode_query`/`decode_query`): for each of the two seeded encodings, the 32-byte seed and the
//!   coefficients modulo `Q1` packed at `ceil(log2 Q1)` bits (`RLWE_COUNT` of the first, `GSW_COUNT` of the
//!   second). No counts are sent: both are constants of the shape type.
//! - **Answer** (`encode_answer`/`decode_answer`): the `D2` coefficients modulo `Q2` and the `D2` coefficients
//!   modulo `Q3` of the single ring element, one bit stream at `ceil(log2 Q2)` and `ceil(log2 Q3)` bits.
//!   This is the byte count of the vendored `params_response_one_size(1)`.
//! - **Evaluation keys** (`encode_eval_keys`): the public parameters as built, every matrix in full (the uniform
//!   parts are not replaced by PRG seeds: neither upstream nor the vendored scheme implements that), each ring
//!   element as its coefficients modulo `Q1` (or `Q2`) at `ceil(log2 q)` bits. Its length is
//!   [`eval_key_bytes`], the `Sizes::upload` of the wrapper.
//!
//! Decoders check every length before allocating and every coefficient against its modulus, and reject non-zero
//! padding bits: there is exactly one encoding of each value.
use crate::bits::{BitReader, BitWriter, bytes_of_bits, packed_len, take_stream};
use crate::respire::math::int_mod::IntMod;
use crate::respire::math::int_mod_cyclo::IntModCyclo;
use crate::respire::math::int_mod_cyclo_crt_eval::IntModCycloCRTEval;
use crate::respire::math::int_mod_cyclo_eval::IntModCycloEval;
use crate::respire::math::matrix::Matrix;
use crate::respire::math::ring_elem::RingElement;
use crate::respire::math::utils::{ceil_log, floor_log};
use crate::respire::scheme::{Respire, RespireImpl, RespireParamsExpanded, respire_impl};
use keyword_pir_core::wire::take;
use keyword_pir_core::{Error, Result};
use zeroize::Zeroize;

/// A Respire shape that the `IndexPir` wrapper can drive: [`Respire`] plus the wire codec and the key wipe, with the
/// thread-safety the framework's associated types need.
pub trait RespireShape:
    Respire<
        QueryKey: Send + 'static,
        PublicParams: Send + Sync + 'static,
        Database: Send + Sync + 'static,
        QueryOne: Send + Sync + 'static,
        AnswerOneCompressed: Send + Sync + 'static,
    > + Send
    + Sync
    + 'static
{
    /// Append the wire form of a query.
    fn encode_query(q: &Self::QueryOne, out: &mut Vec<u8>);
    /// Read a query: exactly [`query_bytes`] bytes, every coefficient below `Q1`.
    fn decode_query(input: &mut &[u8]) -> Result<Self::QueryOne>;
    /// Append the wire form of an answer.
    fn encode_answer(a: &Self::AnswerOneCompressed, out: &mut Vec<u8>);
    /// Read an answer: exactly [`answer_bytes`] bytes, every coefficient below its modulus.
    fn decode_answer(input: &mut &[u8]) -> Result<Self::AnswerOneCompressed>;
    /// Append the serialization of the evaluation keys (the one-time upload).
    fn encode_eval_keys(pp: &Self::PublicParams, out: &mut Vec<u8>);
    /// Overwrite the client key with zeros.
    fn wipe_key(key: &mut Self::QueryKey);
}

/// Bits of one coefficient modulo `q`.
fn bits_of(q: u64) -> u32 {
    u32::try_from(ceil_log(2, q)).unwrap_or(u32::MAX)
}

/// Wire bytes of a query: two 32-byte seeds and the packed coefficients of the two encodings
/// (the vendored `params_query_one_size()` plus 64).
pub fn query_bytes<S: Respire>() -> u64 {
    let p = S::params();
    let b = bits_of(p.Q1);
    64 + packed_len(S::RLWE_COUNT as u64, b) + packed_len(S::GSW_COUNT as u64, b)
}

/// Wire bytes of an answer (the vendored `params_response_one_size(1)`).
pub fn answer_bytes<S: Respire>() -> u64 {
    let p = S::params();
    bytes_of_bits(p.D2 as u64 * u64::from(bits_of(p.Q2) + bits_of(p.Q3)))
}

/// Ring elements of the evaluation keys: `(modulo Q1, modulo Q2)`. Automorphism keys (`2 T` elements per round,
/// short and long, `log2 D1` rounds), the RLWE-to-GSW key (`2 M`), the vectorisation keys (`N_VEC (1 + N_VEC) T`)
/// and the compression key (`(1 + N_VEC) T_COMPRESS`, modulo `Q2`).
pub fn eval_key_elems(p: &RespireParamsExpanded) -> (u64, u64) {
    let rounds = floor_log(2, p.D1 as u64) as u64;
    let q1 = rounds * (2 * p.T_PROJ_SHORT as u64 + 2 * p.T_PROJ_LONG as u64)
        + 2 * p.M_RLWE_TO_GSW as u64
        + (p.N_VEC * (1 + p.N_VEC) * p.T_VECTORIZE) as u64;
    let q2 = ((1 + p.N_VEC) * p.T_COMPRESS) as u64;
    (q1, q2)
}

/// Bytes of the serialized evaluation keys, from the formula of [`eval_key_elems`].
pub fn eval_key_bytes(p: &RespireParamsExpanded) -> u64 {
    let (q1, q2) = eval_key_elems(p);
    q1 * packed_len(p.D1 as u64, bits_of(p.Q1)) + q2 * packed_len(p.D1 as u64, bits_of(p.Q2))
}

/// An identifier of the shape type: FNV-1a over the numbers that define it. Two shapes that differ in any ring,
/// modulus, gadget length, error width or database dimension have different identifiers (up to a 64-bit collision).
pub fn shape_id<S: Respire>() -> u64 {
    let p = S::params();
    let fields: [u64; 26] = [
        p.Q1,
        p.Q1A,
        p.Q1B,
        p.D1 as u64,
        p.D2 as u64,
        p.D3 as u64,
        p.DIM1 as u64,
        p.NU2 as u64,
        p.P,
        p.Q2,
        p.Q3,
        p.T_GSW as u64,
        p.T_PROJ_SHORT as u64,
        p.T_PROJ_LONG as u64,
        p.T_RLWE_TO_GSW as u64,
        p.T_VECTORIZE as u64,
        p.T_COMPRESS as u64,
        p.BATCH_SIZE as u64,
        p.N_VEC as u64,
        p.ERROR_WIDTH_MILLIONTHS,
        p.ERROR_WIDTH_VEC_MILLIONTHS,
        p.ERROR_WIDTH_COMPRESS_MILLIONTHS,
        p.SECRET_BOUND,
        p.SECRET_WIDTH_VEC_MILLIONTHS,
        p.SECRET_WIDTH_COMPRESS_MILLIONTHS,
        p.Z_GSW,
    ];
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for f in fields {
        for byte in f.to_le_bytes() {
            h ^= u64::from(byte);
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    h
}

respire_impl!(RespireShape, {
    fn encode_query(q: &<Self as Respire>::QueryOne, out: &mut Vec<u8>) {
        let b = bits_of(Q1);
        for (seed, coeffs) in [&q.0, &q.1] {
            out.extend_from_slice(seed);
            let mut w = BitWriter::new(out);
            for &c in coeffs {
                w.push(u64::from(c), b);
            }
            w.finish();
        }
    }

    fn decode_query(input: &mut &[u8]) -> Result<<Self as Respire>::QueryOne> {
        let b = bits_of(Q1);
        let mut part = |count: usize| -> Result<([u8; 32], Vec<IntMod<Q1>>)> {
            let seed: [u8; 32] = take(input, 32)?
                .try_into()
                .map_err(|_| Error::Wire { what: "seed" })?;
            let raw = take_stream(input, packed_len(count as u64, b))?;
            let mut r = BitReader::new(raw);
            let mut coeffs = Vec::with_capacity(count);
            for _ in 0..count {
                coeffs.push(IntMod::<Q1>::from(r.pull(b, Q1)?));
            }
            r.finish()?;
            Ok((seed, coeffs))
        };
        let rlwe = part(Self::RLWE_COUNT)?;
        let gsw = part(Self::GSW_COUNT)?;
        Ok((rlwe, gsw))
    }

    fn encode_answer(a: &<Self as Respire>::AnswerOneCompressed, out: &mut Vec<u8>) {
        let (b2, b3) = (bits_of(Q2), bits_of(Q3));
        let mut w = BitWriter::new(out);
        for c in &a.0.coeff {
            w.push(u64::from(*c), b2);
        }
        for ring in &a.1 {
            for c in &ring.coeff {
                w.push(u64::from(*c), b3);
            }
        }
        w.finish();
    }

    fn decode_answer(input: &mut &[u8]) -> Result<<Self as Respire>::AnswerOneCompressed> {
        let (b2, b3) = (bits_of(Q2), bits_of(Q3));
        let raw = take_stream(input, bytes_of_bits(D2 as u64 * u64::from(b2 + b3)))?;
        let mut r = BitReader::new(raw);
        let mut c_r = IntModCyclo::<D2, Q2>::zero();
        for c in &mut c_r.coeff {
            *c = IntMod::<Q2>::from(r.pull(b2, Q2)?);
        }
        let mut c_m = IntModCyclo::<D2, Q3>::zero();
        for c in &mut c_m.coeff {
            *c = IntMod::<Q3>::from(r.pull(b3, Q3)?);
        }
        r.finish()?;
        Ok((c_r, vec![c_m]))
    }

    fn encode_eval_keys(pp: &<Self as Respire>::PublicParams, out: &mut Vec<u8>) {
        let ((short, long), rlwe_to_gsw, (compress_a, compress_b), vectorize) = pp;
        for (m, _) in short {
            Self::put_q1(out, m);
        }
        for (m, _) in long {
            Self::put_q1(out, m);
        }
        Self::put_q1(out, rlwe_to_gsw);
        for (a, b) in vectorize {
            Self::put_q1(out, a);
            Self::put_q1(out, b);
        }
        Self::put_q2(out, compress_a);
        Self::put_q2(out, compress_b);
    }

    fn wipe_key(key: &mut <Self as Respire>::QueryKey) {
        key.0.zeroize();
        key.1.zeroize();
        key.2.zeroize();
    }
});

respire_impl!({
    /// A matrix of ring elements modulo `Q1`, row by row, each as `D1` coefficients modulo `Q1`.
    fn put_q1<const R: usize, const C: usize>(
        out: &mut Vec<u8>,
        m: &Matrix<R, C, IntModCycloCRTEval<D1, Q1A, Q1B>>,
    ) {
        let b = bits_of(Q1);
        for i in 0..R {
            for j in 0..C {
                let coeffs = IntModCyclo::<D1, Q1>::from(&m[(i, j)]);
                let mut w = BitWriter::new(out);
                for &c in &coeffs.coeff {
                    w.push(u64::from(c), b);
                }
                w.finish();
            }
        }
    }

    /// A matrix of ring elements modulo `Q2`, row by row, each as `D1` coefficients modulo `Q2`.
    fn put_q2<const R: usize, const C: usize>(
        out: &mut Vec<u8>,
        m: &Matrix<R, C, IntModCycloEval<D1, Q2>>,
    ) {
        let b = bits_of(Q2);
        for i in 0..R {
            for j in 0..C {
                let coeffs = IntModCyclo::<D1, Q2>::from(&m[(i, j)]);
                let mut w = BitWriter::new(out);
                for &c in &coeffs.coeff {
                    w.push(u64::from(c), b);
                }
                w.finish();
            }
        }
    }
});
