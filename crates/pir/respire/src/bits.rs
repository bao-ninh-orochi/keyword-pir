//! Bit packing for the wire format: `n` values of `b` bits each, least significant bit first, in
//! `ceil(n * b / 8)` bytes.
//!
//! The wire sizes of Respire (the paper, and the size functions of the vendored scheme) count `ceil(log2 q)` bits
//! per coefficient modulo `q`; this is the code that produces exactly that many bytes. The encoding is canonical:
//! the unused high bits of the last byte are zero, and a decoder rejects anything else, so two different byte
//! strings never decode to one value.
use keyword_pir_core::wire::take;
use keyword_pir_core::{Error, Result};

/// Bytes of `bits` bits.
pub(crate) fn bytes_of_bits(bits: u64) -> u64 {
    bits.div_ceil(8)
}

/// Bytes of `count` values of `bits` bits each.
pub(crate) fn packed_len(count: u64, bits: u32) -> u64 {
    bytes_of_bits(count.saturating_mul(u64::from(bits)))
}

/// Appends values of at most 64 bits each to a byte vector.
#[derive(Debug)]
pub(crate) struct BitWriter<'a> {
    out: &'a mut Vec<u8>,
    acc: u128,
    held: u32,
}

impl<'a> BitWriter<'a> {
    pub(crate) fn new(out: &'a mut Vec<u8>) -> Self {
        BitWriter {
            out,
            acc: 0,
            held: 0,
        }
    }

    /// Append the low `bits` bits of `value` (`value < 2^bits`, `bits <= 64`; the caller reduces the value first).
    pub(crate) fn push(&mut self, value: u64, bits: u32) {
        debug_assert!(bits <= 64 && (bits == 64 || value >> bits == 0));
        self.acc |= u128::from(value) << self.held;
        self.held += bits;
        while self.held >= 8 {
            self.out.push((self.acc & 0xFF) as u8);
            self.acc >>= 8;
            self.held -= 8;
        }
    }

    /// Flush the last partial byte (its high bits are zero).
    pub(crate) fn finish(self) {
        if self.held > 0 {
            self.out.push((self.acc & 0xFF) as u8);
        }
    }
}

/// Reads values written by [`BitWriter`] from a slice that was already length-checked.
#[derive(Debug)]
pub(crate) struct BitReader<'a> {
    bytes: std::slice::Iter<'a, u8>,
    acc: u128,
    held: u32,
}

impl<'a> BitReader<'a> {
    /// A reader over exactly the `raw` bytes of one stream.
    pub(crate) fn new(raw: &'a [u8]) -> Self {
        BitReader {
            bytes: raw.iter(),
            acc: 0,
            held: 0,
        }
    }

    /// The next `bits`-bit value, below `modulus`; [`Error::Wire`] if the bytes ran out or the value is not
    /// reduced.
    pub(crate) fn pull(&mut self, bits: u32, modulus: u64) -> Result<u64> {
        while self.held < bits {
            let b = self.bytes.next().ok_or(Error::Wire {
                what: "truncated bit stream",
            })?;
            self.acc |= u128::from(*b) << self.held;
            self.held += 8;
        }
        let mask = (1u128 << bits) - 1;
        let v = u64::try_from(self.acc & mask).map_err(|_| Error::Wire {
            what: "coefficient wider than 64 bits",
        })?;
        self.acc >>= bits;
        self.held -= bits;
        if v >= modulus {
            return Err(Error::Wire {
                what: "coefficient not reduced modulo its modulus",
            });
        }
        Ok(v)
    }

    /// `Ok` if the stream is used up and the padding bits are zero.
    pub(crate) fn finish(self) -> Result<()> {
        let mut rest = self.bytes;
        if self.acc != 0 || rest.next().is_some() {
            return Err(Error::Wire {
                what: "non-zero padding in a bit stream",
            });
        }
        Ok(())
    }
}

/// Split the `bytes` of one stream off the front of `input`, checking the length before anything is allocated.
pub(crate) fn take_stream<'a>(input: &mut &'a [u8], bytes: u64) -> Result<&'a [u8]> {
    let n = usize::try_from(bytes).map_err(|_| Error::Wire {
        what: "stream length",
    })?;
    take(input, n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_lengths() {
        for bits in [1u32, 5, 9, 18, 24, 56, 64] {
            let modulus = if bits == 64 { u64::MAX } else { 1u64 << bits };
            let values: Vec<u64> = (0..37u64)
                .map(|i| i.wrapping_mul(0x9E37_79B9_7F4A_7C15) % modulus)
                .collect();
            let mut out = Vec::new();
            let mut w = BitWriter::new(&mut out);
            for &v in &values {
                w.push(v, bits);
            }
            w.finish();
            assert_eq!(out.len() as u64, packed_len(values.len() as u64, bits));
            let mut r = BitReader::new(&out);
            for &v in &values {
                assert_eq!(r.pull(bits, modulus).unwrap(), v);
            }
            r.finish().unwrap();
        }
    }

    #[test]
    fn rejects_unreduced_values_and_dirty_padding() {
        // 3 values of 5 bits = 15 bits = 2 bytes with one padding bit.
        let mut out = Vec::new();
        let mut w = BitWriter::new(&mut out);
        for v in [1u64, 2, 3] {
            w.push(v, 5);
        }
        w.finish();
        let mut dirty = out.clone();
        dirty[1] |= 0x80;
        let read = |raw: &[u8], modulus: u64| {
            let mut r = BitReader::new(raw);
            for _ in 0..3 {
                r.pull(5, modulus)?;
            }
            r.finish()
        };
        assert!(read(&out, 32).is_ok());
        assert!(read(&dirty, 32).is_err(), "padding bit set");
        assert!(read(&out, 3).is_err(), "value 3 is not below 3");
        assert!(read(&out[..1], 32).is_err(), "truncated");
    }
}
