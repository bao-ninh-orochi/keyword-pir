//! The wire types of [`SpiralPir`](crate::SpiralPir) and the checks that run before a byte string reaches a
//! vendored deserializer.
//!
//! The vendored `Query::deserialize` and `PublicParameters::deserialize` accept any bytes of the right length
//! and read each `u64` coefficient without a range check, and `Client::decode_response_raw` trusts the
//! `q2`-bit entries of an answer. The wrapper therefore checks first, without editing the vendored bodies:
//!
//! - **Query** (`SpiralQuery`): context-free, because a query is `seed || one polynomial` whatever the
//!   parameters (`layout::query_bytes`). `Wire::decode` takes exactly that many bytes and requires every
//!   coefficient to be below `q`.
//! - **Public** (`SpiralPublic`): `Wire::decode` validates the configuration (`SpiralConfig::validate`) and the
//!   shape fields; the capacity of the template and the allocation limit are checked by `plan_for`, which knows
//!   the PIR.
//! - **Answer** (`SpiralAnswer`): its length depends on `(n, kappa, q2_bits)`, which only the `Public` knows, so
//!   `Wire::decode` bounds the length (`layout::MAX_ANSWER_BYTES`, a multiple of 8) and `recover` runs
//!   [`check_answer`] (exact length, every first-row entry below `q2`) before decoding.
//! - **Evaluation keys**: [`check_key_bytes`] (exact length, every coefficient below `q`). The PIR never reads
//!   keys from the wire (`setup` simulates the upload, D144); a deployment that does must call it before
//!   `PublicParameters::deserialize`.

use keyword_pir_core::num::u64_of;
use keyword_pir_core::wire::take;
use keyword_pir_core::{Error, Result, Wire};

use crate::layout::{self, MAX_ANSWER_BYTES, Q, SEED_BYTES};
use crate::params::SpiralConfig;
use crate::spiral::params::Q2_VALUES;
use crate::spiral::util::read_arbitrary_bits;

/// The vendored encoding is native-endian; the wire format promises little-endian.
#[cfg(not(target_endian = "little"))]
compile_error!(
    "keyword-pir-spiral needs a little-endian target (the vendored encoding is native-endian)"
);

/// `Ok` if every 8-byte word of `words` is a `u64` below `q`.
fn check_words_below_q(what: &'static str, words: &[u8]) -> Result<()> {
    for chunk in words.chunks_exact(8) {
        let v = u64::from_ne_bytes([
            chunk[0], chunk[1], chunk[2], chunk[3], chunk[4], chunk[5], chunk[6], chunk[7],
        ]);
        if v >= Q {
            return Err(Error::ValueOutOfRange {
                what,
                value: v,
                modulus: Q,
            });
        }
    }
    Ok(())
}

fn check_len(what: &'static str, got: usize, expected: u64) -> Result<()> {
    if u64_of(got) == expected {
        Ok(())
    } else {
        Err(Error::ShapeMismatch {
            what,
            expected,
            got: u64_of(got),
        })
    }
}

/// Check the serialized evaluation keys of `cfg`: exact length and every coefficient below `q`. Run it before
/// `PublicParameters::deserialize`.
///
/// # Errors
///
/// [`Error::ShapeMismatch`] for a wrong length, [`Error::ValueOutOfRange`] for a coefficient `>= q`.
pub fn check_key_bytes(cfg: &SpiralConfig, bytes: &[u8]) -> Result<()> {
    check_len(
        "serialized public parameters",
        bytes.len(),
        layout::setup_bytes(cfg),
    )?;
    check_words_below_q(
        "public parameter coefficient",
        &bytes[SEED_BYTES as usize..],
    )
}

/// Check an encoded answer of `cfg` before `Client::decode_response_raw`: exact length (`response_bytes`), every
/// `q2_bits`-bit entry of the first row below `q2`. There is no padding: the entries fill `d * (n q2_bits +
/// n^2 (kappa + 2))` bits, a multiple of 64. The entries of the other rows have `log2(4p)` bits, so every bit pattern is below their modulus `4p`.
///
/// # Errors
///
/// [`Error::ShapeMismatch`] or [`Error::ValueOutOfRange`].
pub fn check_answer(cfg: &SpiralConfig, bytes: &[u8]) -> Result<()> {
    check_len("answer", bytes.len(), layout::response_bytes(cfg))?;
    let q2_bits = cfg.q2_bits as usize;
    let q2 = Q2_VALUES[q2_bits];
    let n = cfg.n as usize;
    let ring = crate::params::POLY_LEN;
    for i in 0..n * ring {
        let v = read_arbitrary_bits(bytes, i * q2_bits, q2_bits);
        if v >= q2 {
            return Err(Error::ValueOutOfRange {
                what: "answer entry",
                value: v,
                modulus: q2,
            });
        }
    }
    Ok(())
}

/// `pp`: the template configuration, the shape of the database and a seed-derived salt. Self-describing. It holds
/// no key material (D144): the evaluation keys live in the server's `DB~`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpiralPublic {
    pub(crate) config: SpiralConfig,
    pub(crate) cells: u64,
    pub(crate) width: u32,
    pub(crate) salt: u64,
}

/// Payload bytes of [`SpiralPublic`]: nine `u32` of the configuration, cells 8, width 4, salt 8.
pub const PUBLIC_BYTES: u64 = 9 * 4 + 8 + 4 + 8;

impl Wire for SpiralPublic {
    fn payload_len(&self) -> usize {
        PUBLIC_BYTES as usize
    }
    fn encoded_len(&self) -> usize {
        PUBLIC_BYTES as usize
    }
    fn encode_into(&self, out: &mut Vec<u8>) {
        let c = &self.config;
        for v in [
            c.n,
            c.kappa,
            c.dim0,
            c.nu2,
            c.t_gsw,
            c.t_conv,
            c.t_exp_left,
            c.t_exp_right,
            c.q2_bits,
        ] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(&self.cells.to_le_bytes());
        out.extend_from_slice(&self.width.to_le_bytes());
        out.extend_from_slice(&self.salt.to_le_bytes());
    }
    fn decode(input: &mut &[u8]) -> Result<Self> {
        let mut f = [0u32; 9];
        for v in &mut f {
            *v = u32::decode(input)?;
        }
        let config = SpiralConfig {
            n: f[0],
            kappa: f[1],
            dim0: f[2],
            nu2: f[3],
            t_gsw: f[4],
            t_conv: f[5],
            t_exp_left: f[6],
            t_exp_right: f[7],
            q2_bits: f[8],
        };
        config.validate()?;
        let cells = u64::decode(input)?;
        let width = u32::decode(input)?;
        let salt = u64::decode(input)?;
        if cells == 0 || width == 0 {
            return Err(Error::invalid("empty database shape in a spiral public"));
        }
        if u64::from(width) > config.item_coefficients() {
            return Err(Error::ShapeMismatch {
                what: "cell width (n^2 * ring-degree elements at most)",
                expected: config.item_coefficients(),
                got: u64::from(width),
            });
        }
        Ok(SpiralPublic {
            config,
            cells,
            width,
            salt,
        })
    }
}

/// `qu`: a seed and one polynomial modulo `q`, `32800` bytes (`Params::query_bytes`), no framing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpiralQuery {
    pub(crate) bytes: Vec<u8>,
}

impl Wire for SpiralQuery {
    fn payload_len(&self) -> usize {
        self.bytes.len()
    }
    fn encoded_len(&self) -> usize {
        self.bytes.len()
    }
    fn encode_into(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.bytes);
    }
    fn decode(input: &mut &[u8]) -> Result<Self> {
        let n = layout::query_bytes() as usize;
        let bytes = take(input, n)?;
        check_words_below_q("query coefficient", &bytes[SEED_BYTES as usize..])?;
        Ok(SpiralQuery {
            bytes: bytes.to_vec(),
        })
    }
}

/// `ans`: the encoded response (`Params::response_bytes`) behind a `u32` length.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpiralAnswer {
    pub(crate) bytes: Vec<u8>,
}

impl Wire for SpiralAnswer {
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
        if n > MAX_ANSWER_BYTES || n % 8 != 0 {
            return Err(Error::Wire {
                what: "answer length",
            });
        }
        let bytes = take(input, usize::try_from(n).unwrap_or(0))?;
        Ok(SpiralAnswer {
            bytes: bytes.to_vec(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> SpiralConfig {
        SpiralConfig {
            n: 1,
            kappa: 8,
            dim0: 4,
            nu2: 2,
            t_gsw: 8,
            t_conv: 4,
            t_exp_left: 8,
            t_exp_right: 28,
            q2_bits: 20,
        }
    }

    #[test]
    fn public_round_trips_and_validates() {
        let p = SpiralPublic {
            config: cfg(),
            cells: 7,
            width: 3,
            salt: 9,
        };
        let b = p.to_bytes();
        assert_eq!(b.len() as u64, PUBLIC_BYTES);
        assert_eq!(SpiralPublic::from_bytes(&b).unwrap(), p);
        // kappa = 0, n = 5, width 0, cells 0, width beyond an item: errors, never panics.
        for (at, val) in [(4usize, 0u32), (0, 5), (0, 0), (8, 0)] {
            let mut m = b.clone();
            m[at..at + 4].copy_from_slice(&val.to_le_bytes());
            assert!(SpiralPublic::from_bytes(&m).is_err(), "field at {at}");
        }
        let mut m = b.clone();
        m[36..44].copy_from_slice(&0u64.to_le_bytes());
        assert!(SpiralPublic::from_bytes(&m).is_err());
        let mut m = b.clone();
        m[44..48].copy_from_slice(&4097u32.to_le_bytes());
        assert!(matches!(
            SpiralPublic::from_bytes(&m),
            Err(Error::ShapeMismatch { .. })
        ));
        assert!(SpiralPublic::from_bytes(&b[..b.len() - 1]).is_err());
    }

    #[test]
    fn query_decode_checks_length_and_range() {
        let n = layout::query_bytes() as usize;
        let ok = vec![0u8; n];
        assert!(SpiralQuery::from_bytes(&ok).is_ok());
        assert!(SpiralQuery::from_bytes(&ok[..n - 1]).is_err());
        assert!(SpiralQuery::from_bytes(&[ok.clone(), vec![0]].concat()).is_err());
        let mut bad = ok.clone();
        bad[40..48].copy_from_slice(&Q.to_ne_bytes());
        assert!(matches!(
            SpiralQuery::from_bytes(&bad),
            Err(Error::ValueOutOfRange { .. })
        ));
        // The seed is any 32 bytes; the largest legal coefficient is q - 1.
        let mut last = ok;
        last[..32].fill(0xFF);
        last[n - 8..].copy_from_slice(&(Q - 1).to_ne_bytes());
        assert!(SpiralQuery::from_bytes(&last).is_ok());
    }

    #[test]
    fn answer_decode_bounds_the_length() {
        let a = SpiralAnswer { bytes: vec![0; 64] };
        let b = a.to_bytes();
        assert_eq!(b.len(), 4 + 64);
        assert_eq!(SpiralAnswer::from_bytes(&b).unwrap(), a);
        for claimed in [u32::MAX, MAX_ANSWER_BYTES as u32 + 8, 12] {
            let mut m = claimed.to_le_bytes().to_vec();
            m.extend(vec![0u8; 16]);
            assert!(SpiralAnswer::from_bytes(&m).is_err());
        }
        // A claimed length longer than the input is a truncation error, not an allocation.
        let mut m = 4096u32.to_le_bytes().to_vec();
        m.extend(vec![0u8; 16]);
        assert!(SpiralAnswer::from_bytes(&m).is_err());
    }

    #[test]
    fn answer_check_finds_length_and_range() {
        let c = cfg();
        let len = layout::response_bytes(&c) as usize;
        let ok = vec![0u8; len];
        check_answer(&c, &ok).unwrap();
        assert!(matches!(
            check_answer(&c, &ok[..len - 8]),
            Err(Error::ShapeMismatch { .. })
        ));
        // First entry: q2_bits = 20 bits, all ones is above the 20-bit prime q2.
        let mut big = ok.clone();
        big[..3].copy_from_slice(&[0xFF, 0xFF, 0x0F]);
        assert!(matches!(
            check_answer(&c, &big),
            Err(Error::ValueOutOfRange { .. })
        ));
        // Entries of the other rows are free (every pattern is below 4p).
        let mut rest = ok;
        rest[len / 2] = 0xFF;
        check_answer(&c, &rest).unwrap();
    }

    #[test]
    fn key_check_finds_length_and_range() {
        let c = cfg();
        let n = layout::setup_bytes(&c) as usize;
        let ok = vec![0u8; n];
        check_key_bytes(&c, &ok).unwrap();
        assert!(check_key_bytes(&c, &ok[1..]).is_err());
        let mut bad = ok;
        bad[n - 8..].copy_from_slice(&u64::MAX.to_ne_bytes());
        assert!(matches!(
            check_key_bytes(&c, &bad),
            Err(Error::ValueOutOfRange { .. })
        ));
    }
}
