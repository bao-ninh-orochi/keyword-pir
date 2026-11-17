//! The wire types of [`YpirSp`](crate::ypir::pir::YpirSp) and the checks that run before anything is allocated or
//! computed from them.
//!
//! - **Public** (`YpirSpPublic`): `kappa`, `log2 d`, the shape (`cells`, `width`) and the two public seeds (derived from
//!   the build seed), 84 bytes. `Wire::decode` validates the ranges; the PIR checks that it was made for itself
//!   (`kappa`, ring degree) and sizes the layout against `Limits`.
//! - **Query** (`YpirSpQuery`): `u32` count of `b` words, `u32` count of key words, then the words, 7 bytes each. A
//!   `b` word is a residue below `q`; a key word is two 28-bit limbs (`lo | hi << 28`), each below its prime. Both are
//!   checked at decode (the moduli are constants of the crate), the counts are checked against the instance by the PIR
//!   (`answer`), and the reads are bounded by the input before anything is reserved. The framing is the 8 bytes of
//!   the counts; `payload_len` is the 7-byte words.
//! - **Answer** (`YpirSpAnswer`): `u32` length, then `c` switched ciphertexts of `6 d` bytes; the length is bounded and
//!   a multiple of 48 at decode, exact against the instance in `recover`, and every first-row field is checked below
//!   `q'_2` by `modswitch::recover`.

use keyword_pir_core::wire::take;
use keyword_pir_core::{Error, Result, Wire};

use crate::ypir::layout::{PUBLIC_BYTES, WORD_BYTES};
use crate::ypir::params::YPIR_LATTICE;

/// The largest answer `decode` accepts: `6 d c` with `d = 4096`, `c = 4096` (`layout::MAX_INSTANCES`).
pub const MAX_ANSWER_BYTES: u64 = 6 * 4096 * 4096;

/// `pp`: `kappa`, the ring degree, the shape, the two public seeds. Self-describing; no key material.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YpirSpPublic {
    pub(crate) kappa: u32,
    pub(crate) log2_d: u32,
    pub(crate) cells: u64,
    pub(crate) width: u32,
    pub(crate) seed_a: [u8; 32],
    pub(crate) seed_k: [u8; 32],
}

impl Wire for YpirSpPublic {
    fn payload_len(&self) -> usize {
        PUBLIC_BYTES as usize
    }
    fn encoded_len(&self) -> usize {
        PUBLIC_BYTES as usize
    }
    fn encode_into(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.kappa.to_le_bytes());
        out.extend_from_slice(&self.log2_d.to_le_bytes());
        out.extend_from_slice(&self.cells.to_le_bytes());
        out.extend_from_slice(&self.width.to_le_bytes());
        out.extend_from_slice(&self.seed_a);
        out.extend_from_slice(&self.seed_k);
    }
    fn decode(input: &mut &[u8]) -> Result<Self> {
        let kappa = u32::decode(input)?;
        let log2_d = u32::decode(input)?;
        let cells = u64::decode(input)?;
        let width = u32::decode(input)?;
        let seed_a = <[u8; 32]>::decode(input)?;
        let seed_k = <[u8; 32]>::decode(input)?;
        if !(1..=16).contains(&kappa) {
            return Err(Error::invalid("ypir public: kappa must be in 1..=16"));
        }
        if !(6..=12).contains(&log2_d) {
            return Err(Error::invalid(
                "ypir public: log2 of the ring degree must be in 6..=12",
            ));
        }
        if cells == 0 || width == 0 {
            return Err(Error::invalid("empty database shape in a ypir public"));
        }
        Ok(YpirSpPublic {
            kappa,
            log2_d,
            cells,
            width,
            seed_a,
            seed_k,
        })
    }
}

/// `qu`: the `b` words and the condensed packing-key words (`lo | hi << 32`, each limb below its prime).
#[derive(Clone, PartialEq, Eq)]
pub struct YpirSpQuery {
    pub(crate) b: Vec<u64>,
    pub(crate) keys: Vec<u64>,
}

impl std::fmt::Debug for YpirSpQuery {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("YpirSpQuery")
            .field("b_words", &self.b.len())
            .field("key_words", &self.keys.len())
            .finish()
    }
}

/// Bytes of the count header of a query.
const QUERY_HEADER: usize = 8;

impl Wire for YpirSpQuery {
    fn payload_len(&self) -> usize {
        WORD_BYTES as usize * (self.b.len() + self.keys.len())
    }
    fn encoded_len(&self) -> usize {
        QUERY_HEADER + self.payload_len()
    }
    fn encode_into(&self, out: &mut Vec<u8>) {
        let nb = u32::try_from(self.b.len()).expect(
            "invariant: a query has at most u32::MAX rows (producers are bounded by Limits)",
        );
        let nk = u32::try_from(self.keys.len())
            .expect("invariant: a query has at most u32::MAX key words");
        out.extend_from_slice(&nb.to_le_bytes());
        out.extend_from_slice(&nk.to_le_bytes());
        for w in &self.b {
            out.extend_from_slice(&w.to_le_bytes()[..7]);
        }
        for w in &self.keys {
            let packed = (w & 0xffff_ffff) | ((w >> 32) << 28);
            out.extend_from_slice(&packed.to_le_bytes()[..7]);
        }
    }
    fn decode(input: &mut &[u8]) -> Result<Self> {
        let nb = u64::from(u32::decode(input)?);
        let nk = u64::from(u32::decode(input)?);
        let q = YPIR_LATTICE.modulus();
        let word = |chunk: &[u8]| {
            let mut a = [0u8; 8];
            a[..7].copy_from_slice(chunk);
            u64::from_le_bytes(a)
        };
        // `take` fails on a truncated input, so what is reserved below is bounded by the input
        let nb_bytes =
            usize::try_from(nb * WORD_BYTES).map_err(|_| Error::Wire { what: "count" })?;
        let b_bytes = take(input, nb_bytes)?;
        let mut b = Vec::with_capacity(b_bytes.len() / 7);
        for chunk in b_bytes.chunks_exact(7) {
            let v = word(chunk);
            if v >= q {
                return Err(Error::ValueOutOfRange {
                    what: "ypir query coefficient",
                    value: v,
                    modulus: q,
                });
            }
            b.push(v);
        }
        let nk_bytes =
            usize::try_from(nk * WORD_BYTES).map_err(|_| Error::Wire { what: "count" })?;
        let k_bytes = take(input, nk_bytes)?;
        let mut keys = Vec::with_capacity(k_bytes.len() / 7);
        for chunk in k_bytes.chunks_exact(7) {
            let v = word(chunk);
            let (lo, hi) = (v & ((1 << 28) - 1), v >> 28);
            if lo >= YPIR_LATTICE.moduli[0] {
                return Err(Error::ValueOutOfRange {
                    what: "ypir packing key limb",
                    value: lo,
                    modulus: YPIR_LATTICE.moduli[0],
                });
            }
            if hi >= YPIR_LATTICE.moduli[1] {
                return Err(Error::ValueOutOfRange {
                    what: "ypir packing key limb",
                    value: hi,
                    modulus: YPIR_LATTICE.moduli[1],
                });
            }
            keys.push(lo | (hi << 32));
        }
        Ok(YpirSpQuery { b, keys })
    }
}

/// `ans`: `c` switched ciphertexts of `6 d` bytes behind a `u32` length.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YpirSpAnswer {
    pub(crate) bytes: Vec<u8>,
}

impl Wire for YpirSpAnswer {
    fn payload_len(&self) -> usize {
        self.bytes.len()
    }
    fn encoded_len(&self) -> usize {
        4 + self.bytes.len()
    }
    fn encode_into(&self, out: &mut Vec<u8>) {
        let n = u32::try_from(self.bytes.len())
            .expect("invariant: an answer is at most MAX_ANSWER_BYTES long");
        out.extend_from_slice(&n.to_le_bytes());
        out.extend_from_slice(&self.bytes);
    }
    fn decode(input: &mut &[u8]) -> Result<Self> {
        let n = u64::from(u32::decode(input)?);
        if n > MAX_ANSWER_BYTES || n % 48 != 0 {
            return Err(Error::Wire {
                what: "answer length",
            });
        }
        let bytes = take(input, usize::try_from(n).unwrap_or(0))?;
        Ok(YpirSpAnswer {
            bytes: bytes.to_vec(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn public() -> YpirSpPublic {
        YpirSpPublic {
            kappa: 9,
            log2_d: 7,
            cells: 64,
            width: 3,
            seed_a: [1; 32],
            seed_k: [2; 32],
        }
    }

    #[test]
    fn public_round_trips_and_validates() {
        let p = public();
        let b = p.to_bytes();
        assert_eq!(b.len() as u64, PUBLIC_BYTES);
        assert_eq!(YpirSpPublic::from_bytes(&b).unwrap(), p);
        // kappa 0 and 17, log2 d 5 and 13, cells 0, width 0
        for (at, val) in [(0usize, 0u32), (0, 17), (4, 5), (4, 13), (16, 0)] {
            let mut m = b.clone();
            m[at..at + 4].copy_from_slice(&val.to_le_bytes());
            assert!(YpirSpPublic::from_bytes(&m).is_err(), "field at {at}");
        }
        let mut m = b.clone();
        m[8..16].copy_from_slice(&0u64.to_le_bytes());
        assert!(YpirSpPublic::from_bytes(&m).is_err());
        assert!(YpirSpPublic::from_bytes(&b[..b.len() - 1]).is_err());
        assert!(YpirSpPublic::from_bytes(&[b.clone(), vec![0]].concat()).is_err());
    }

    fn query() -> YpirSpQuery {
        YpirSpQuery {
            b: vec![0, 1, YPIR_LATTICE.modulus() - 1],
            keys: vec![
                0,
                (YPIR_LATTICE.moduli[0] - 1) | ((YPIR_LATTICE.moduli[1] - 1) << 32),
            ],
        }
    }

    #[test]
    fn query_round_trips_with_the_documented_sizes() {
        let q = query();
        let bytes = q.to_bytes();
        assert_eq!(q.payload_len(), 7 * 5);
        assert_eq!(bytes.len(), q.encoded_len());
        assert_eq!(q.encoded_len(), 8 + 35);
        assert_eq!(YpirSpQuery::from_bytes(&bytes).unwrap(), q);
    }

    #[test]
    fn query_decode_checks_counts_and_ranges() {
        let bytes = query().to_bytes();
        // truncation and trailing bytes
        assert!(YpirSpQuery::from_bytes(&bytes[..bytes.len() - 1]).is_err());
        assert!(YpirSpQuery::from_bytes(&[bytes.clone(), vec![0]].concat()).is_err());
        // a count far beyond the input is a truncation error, not an allocation
        for count in [u32::MAX, 1 << 28, 1 << 20] {
            let mut m = bytes.clone();
            m[..4].copy_from_slice(&count.to_le_bytes());
            assert!(YpirSpQuery::from_bytes(&m).is_err());
            let mut m = bytes.clone();
            m[4..8].copy_from_slice(&count.to_le_bytes());
            assert!(YpirSpQuery::from_bytes(&m).is_err());
        }
        // a b word equal to q
        let mut m = bytes.clone();
        m[8..15].copy_from_slice(&YPIR_LATTICE.modulus().to_le_bytes()[..7]);
        assert!(matches!(
            YpirSpQuery::from_bytes(&m),
            Err(Error::ValueOutOfRange { .. })
        ));
        // a key word whose first limb is the prime itself, and one whose second limb is
        let base = 8 + 21;
        for (lo, hi) in [(YPIR_LATTICE.moduli[0], 0), (0, YPIR_LATTICE.moduli[1])] {
            let mut m = bytes.clone();
            m[base..base + 7].copy_from_slice(&(lo | (hi << 28)).to_le_bytes()[..7]);
            assert!(matches!(
                YpirSpQuery::from_bytes(&m),
                Err(Error::ValueOutOfRange { .. })
            ));
        }
        assert!(YpirSpQuery::from_bytes(&[]).is_err());
    }

    #[test]
    fn answer_decode_bounds_the_length() {
        let a = YpirSpAnswer { bytes: vec![0; 96] };
        let b = a.to_bytes();
        assert_eq!(b.len(), 4 + 96);
        assert_eq!(YpirSpAnswer::from_bytes(&b).unwrap(), a);
        for claimed in [u32::MAX, MAX_ANSWER_BYTES as u32 + 48, 12, 47] {
            let mut m = claimed.to_le_bytes().to_vec();
            m.extend(vec![0u8; 96]);
            assert!(YpirSpAnswer::from_bytes(&m).is_err());
        }
        let mut m = 4800u32.to_le_bytes().to_vec();
        m.extend(vec![0u8; 16]);
        assert!(YpirSpAnswer::from_bytes(&m).is_err());
    }
}
