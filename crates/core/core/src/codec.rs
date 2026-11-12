// PORTED-FROM: LanePIR crates/lanepir-keyword/src/codec.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: `RecordCodec` renamed `PayloadCodec` (04 section 6, D56): kappa comes from `PlainSpace`, cells are `u16`, a single `encode`, errors are core `Error`, `Wire` form added (16 bytes, width revalidated). The bit-stream rule, width formula and accessors keep their behaviour; the fingerprint width is stored as the hash crate's validated `FingerprintBits` (`fp_bits`).

//! `PayloadCodec`: the LanePIR `RecordCodec` rules (D6, D56).
//!
//! The payload `fp(k) || v` is a bit stream: the low `f` bits of the fingerprint, LSB first, then every value byte,
//! LSB first within the byte, then zero padding up to `w*kappa` bits. Cell `j` holds stream bits
//! `[j*kappa, (j+1)*kappa)`, LSB first. `w = ceil((f + 8*l) / kappa)`. Pinned: `(f=64, 256 B, kappa=9)` gives
//! `w = 235` and `(64, 1024 B, 9)` gives `w = 918`.
use crate::cells::PlainSpace;
use crate::error::{Error, Result};
use crate::wire::{Wire, take};
use keyword_pir_hash::FingerprintBits;

/// Packs `fp(k) || v` into `w` elements of `Z_{2^kappa}`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PayloadCodec {
    f: FingerprintBits,
    value_bytes: u32,
    space: PlainSpace,
    w: u32,
}

impl PayloadCodec {
    /// `1 <= f <= 64`; `kappa` comes from `space`. Constructions call
    /// `PayloadCodec::new(adapter.fingerprint_bits(), u32::try_from(kv.value_len())?, pir.plain_space())`.
    pub fn new(fingerprint_bits: u32, value_bytes: u32, space: PlainSpace) -> Result<Self> {
        let f = FingerprintBits::new(fingerprint_bits)
            .map_err(|_| Error::invalid("fingerprint bits must be in 1..=64"))?;
        let bits = u64::from(fingerprint_bits) + 8 * u64::from(value_bytes);
        let w64 = bits.div_ceil(u64::from(space.kappa()));
        let w = u32::try_from(w64).map_err(|_| Error::TooLarge {
            what: "payload width in elements",
            words: w64,
            max: u64::from(u32::MAX),
        })?;
        Ok(PayloadCodec {
            f,
            value_bytes,
            space,
            w,
        })
    }

    /// Elements per payload `w`.
    #[must_use]
    pub fn width(&self) -> u32 {
        self.w
    }

    /// Fingerprint bits `f`.
    #[must_use]
    pub fn fingerprint_bits(&self) -> u32 {
        self.f.get()
    }

    /// Fingerprint bits `f`, as the validated width the hash crate's infallible `fingerprint_with` takes.
    #[must_use]
    pub fn fp_bits(&self) -> FingerprintBits {
        self.f
    }

    /// Value bytes `l`.
    #[must_use]
    pub fn value_bytes(&self) -> u32 {
        self.value_bytes
    }

    /// The element space.
    #[must_use]
    pub fn space(&self) -> PlainSpace {
        self.space
    }

    /// Zero padding bits `w*kappa - (f + 8l)`, always `< kappa`; they live only in the final cell.
    #[must_use]
    pub fn padding_bits(&self) -> u32 {
        let total = u64::from(self.w) * u64::from(self.space.kappa());
        u32::try_from(total - u64::from(self.f.get()) - 8 * u64::from(self.value_bytes))
            .unwrap_or(u32::MAX)
    }

    /// Pack `fp` (low `f` bits) and `value` into `out`; `out.len() == w`, `value.len() == value_bytes`.
    pub fn encode(&self, fp: u64, value: &[u8], out: &mut [u16]) -> Result<()> {
        if out.len() != self.w as usize {
            return Err(Error::ShapeMismatch {
                what: "payload cells",
                expected: u64::from(self.w),
                got: len64(out.len()),
            });
        }
        if value.len() != self.value_bytes as usize {
            return Err(Error::ShapeMismatch {
                what: "payload value",
                expected: u64::from(self.value_bytes),
                got: len64(value.len()),
            });
        }
        let kappa = self.space.kappa();
        let mask = u128::from(self.space.mask());
        let mut acc: u128 = 0;
        let mut nbits: u32 = 0;
        let mut cells = out.iter_mut();
        let mut emit = |acc: &mut u128, nbits: &mut u32, flush: bool| {
            while *nbits >= kappa || (flush && *nbits > 0) {
                if let Some(c) = cells.next() {
                    *c = u16::try_from(*acc & mask).unwrap_or(0);
                }
                *acc >>= kappa;
                *nbits = nbits.saturating_sub(kappa);
            }
        };
        let fp = if self.f.get() == 64 {
            fp
        } else {
            fp & ((1u64 << self.f.get()) - 1)
        };
        acc |= u128::from(fp);
        nbits += self.f.get();
        emit(&mut acc, &mut nbits, false);
        for &b in value {
            acc |= u128::from(b) << nbits;
            nbits += 8;
            emit(&mut acc, &mut nbits, false);
        }
        emit(&mut acc, &mut nbits, true);
        for c in cells {
            *c = 0;
        }
        Ok(())
    }

    fn bits(&self, cells: &[u16], start: u64, n: u32) -> u64 {
        let k = u64::from(self.space.kappa());
        let mask = u64::from(self.space.mask());
        let (mut out, mut got, mut pos) = (0u64, 0u32, start);
        while got < n {
            let off = u32::try_from(pos % k).unwrap_or(0);
            let take = (self.space.kappa() - off).min(n - got);
            let cell = usize::try_from(pos / k)
                .ok()
                .and_then(|i| cells.get(i))
                .copied()
                .map_or(0, u64::from)
                & mask;
            out |= ((cell >> off) & ((1u64 << take) - 1)) << got;
            got += take;
            pos += u64::from(take);
        }
        out
    }

    /// The fingerprint (low `f` bits). Never panics: missing high-order bits read as zero.
    #[must_use]
    pub fn fingerprint(&self, cells: &[u16]) -> u64 {
        self.bits(cells, 0, self.f.get())
    }

    /// The value bytes; `out.len() == value_bytes`. Never panics: missing high-order bits read as zero.
    pub fn value_into(&self, cells: &[u16], out: &mut [u8]) {
        for (j, b) in out.iter_mut().enumerate() {
            let start = u64::from(self.f.get()) + 8 * u64::try_from(j).unwrap_or(0);
            *b = u8::try_from(self.bits(cells, start, 8)).unwrap_or(0);
        }
    }
}

fn len64(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

/// 16 bytes: `f`, `value_bytes`, `kappa`, `w` as `u32` LE. Decoding revalidates `w`.
/// `payload_len == encoded_len == 16`.
impl Wire for PayloadCodec {
    fn payload_len(&self) -> usize {
        16
    }
    fn encoded_len(&self) -> usize {
        16
    }
    fn encode_into(&self, out: &mut Vec<u8>) {
        for x in [self.f.get(), self.value_bytes, self.space.kappa(), self.w] {
            out.extend_from_slice(&x.to_le_bytes());
        }
    }
    fn decode(input: &mut &[u8]) -> Result<Self> {
        let raw = take(input, 16)?;
        let word = |i: usize| {
            u32::from_le_bytes([raw[4 * i], raw[4 * i + 1], raw[4 * i + 2], raw[4 * i + 3]])
        };
        let (f, vb, kappa, w) = (word(0), word(1), word(2), word(3));
        let c = PayloadCodec::new(
            f,
            vb,
            PlainSpace::pow2(kappa).map_err(|_| Error::Wire {
                what: "codec kappa",
            })?,
        )
        .map_err(|_| Error::Wire {
            what: "codec parameters",
        })?;
        if c.w != w {
            return Err(Error::Wire {
                what: "codec width does not match its parameters",
            });
        }
        Ok(c)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn codec(f: u32, vb: u32, k: u32) -> PayloadCodec {
        PayloadCodec::new(f, vb, PlainSpace::pow2(k).unwrap()).unwrap()
    }

    #[test]
    fn pinned_widths() {
        assert_eq!(codec(64, 256, 9).width(), 235);
        assert_eq!(codec(64, 1024, 9).width(), 918);
        assert_eq!(codec(32, 256, 9).width(), 232);
        assert_eq!(codec(64, 256, 9).padding_bits(), 235 * 9 - (64 + 2048));
        assert!(PayloadCodec::new(0, 1, PlainSpace::pow2(9).unwrap()).is_err());
        assert!(PayloadCodec::new(65, 1, PlainSpace::pow2(9).unwrap()).is_err());
    }

    #[test]
    fn roundtrip_and_bit_layout() {
        for &(f, vb, k) in &[
            (64u32, 7u32, 9u32),
            (10, 5, 16),
            (1, 1, 1),
            (33, 100, 12),
            (64, 0, 8),
        ] {
            let c = codec(f, vb, k);
            let fp = 0xDEAD_BEEF_CAFE_F00Du64;
            let value: Vec<u8> = (0..vb).map(|i| (i * 37 + 11) as u8).collect();
            let mut cells = vec![0u16; c.width() as usize];
            c.encode(fp, &value, &mut cells).unwrap();
            assert!(cells.iter().all(|&x| u32::from(x) < c.space().modulus()));
            let want_fp = if f == 64 { fp } else { fp & ((1u64 << f) - 1) };
            assert_eq!(c.fingerprint(&cells), want_fp, "f={f} vb={vb} k={k}");
            let mut back = vec![0u8; vb as usize];
            c.value_into(&cells, &mut back);
            assert_eq!(back, value);
        }
        // cell 0 holds the lowest fingerprint bits, LSB first
        let c = codec(16, 0, 4);
        let mut cells = vec![0u16; 4];
        c.encode(0xABCD, &[], &mut cells).unwrap();
        assert_eq!(cells, [0xD, 0xC, 0xB, 0xA]);
    }

    #[test]
    fn padding_is_zero_and_short_slices_do_not_panic() {
        let c = codec(3, 1, 9); // 11 bits in 2 cells, 7 padding bits
        let mut cells = vec![0u16; 2];
        c.encode(u64::MAX, &[0xFF], &mut cells).unwrap();
        assert_eq!(cells, [0b1_1111_1111, 0b11]);
        let mut v = [0u8; 1];
        c.value_into(&[], &mut v);
        c.value_into(&cells[..1], &mut v);
        assert_eq!(c.fingerprint(&[]), 0);
        assert!(c.encode(0, &[0, 0], &mut cells).is_err());
        assert!(c.encode(0, &[0], &mut cells[..1]).is_err());
    }

    #[test]
    fn wire_is_sixteen_bytes_and_revalidated() {
        let c = codec(64, 256, 9);
        let b = c.to_bytes();
        assert_eq!((b.len(), c.payload_len(), c.encoded_len()), (16, 16, 16));
        assert_eq!(PayloadCodec::from_bytes(&b).unwrap(), c);
        let mut bad = b.clone();
        bad[12] ^= 1;
        assert!(PayloadCodec::from_bytes(&bad).is_err());
        assert!(PayloadCodec::from_bytes(&b[..15]).is_err());
    }
}
