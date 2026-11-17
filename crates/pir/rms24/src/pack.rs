//! Bit packing of cells: `w` elements of `Z_{2^kappa}` become `ceil(w * kappa / 8)` bytes.
//!
//! RMS24 XORs entries (the paper's parities are bitwise), so a cell is the bit string of its elements, element 0 in
//! the least significant bits, `kappa` bits each, and the last byte is padded with zero bits.

/// Bytes of a cell of `width` elements of `kappa` bits: `ceil(width * kappa / 8)`.
pub(crate) fn entry_bytes(width: u32, kappa: u32) -> u64 {
    (u64::from(width) * u64::from(kappa)).div_ceil(8)
}

/// Pack `cell` (elements below `2^kappa`, `kappa <= 16`) into `out`, which holds exactly
/// `entry_bytes(cell.len(), kappa)` bytes and is overwritten.
pub(crate) fn pack_cell(cell: &[u16], kappa: u32, out: &mut [u8]) {
    let mask = (1u32 << kappa) - 1;
    out.fill(0);
    let (mut acc, mut nbits, mut pos) = (0u32, 0u32, 0usize);
    for &v in cell {
        acc |= (u32::from(v) & mask) << nbits;
        nbits += kappa;
        while nbits >= 8 {
            out[pos] = (acc & 0xFF) as u8;
            pos += 1;
            acc >>= 8;
            nbits -= 8;
        }
    }
    if nbits > 0 {
        out[pos] = (acc & 0xFF) as u8;
    }
}

/// Unpack `width` elements of `kappa` bits from `bytes` (zero bits where `bytes` is short). Bits beyond the
/// `width * kappa` payload bits are ignored.
pub(crate) fn unpack_cell(bytes: &[u8], width: usize, kappa: u32) -> Vec<u16> {
    let mask = (1u32 << kappa) - 1;
    let mut out = Vec::with_capacity(width);
    let mut it = bytes.iter();
    let (mut acc, mut nbits) = (0u32, 0u32);
    for _ in 0..width {
        while nbits < kappa {
            acc |= u32::from(it.next().copied().unwrap_or(0)) << nbits;
            nbits += 8;
        }
        out.push((acc & mask) as u16);
        acc >>= kappa;
        nbits -= kappa;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        assert_eq!(entry_bytes(3, 8), 3);
        assert_eq!(entry_bytes(3, 9), 4); // 27 bits
        assert_eq!(entry_bytes(1, 1), 1);
        assert_eq!(entry_bytes(256, 8), 256);
        assert_eq!(entry_bytes(u32::MAX, 16), 2 * u64::from(u32::MAX));
    }

    #[test]
    fn round_trip_every_kappa() {
        for kappa in 1..=16u32 {
            let mask = (1u32 << kappa) - 1;
            for width in [1usize, 2, 3, 7, 8, 9, 33] {
                let cell: Vec<u16> = (0..width)
                    .map(|j| {
                        let v = (j as u32).wrapping_mul(0x9E37).wrapping_add(kappa) & mask;
                        u16::try_from(v).unwrap()
                    })
                    .collect();
                let n = usize::try_from(entry_bytes(u32::try_from(width).unwrap(), kappa)).unwrap();
                let mut buf = vec![0xAAu8; n];
                pack_cell(&cell, kappa, &mut buf);
                assert_eq!(
                    unpack_cell(&buf, width, kappa),
                    cell,
                    "kappa {kappa} w {width}"
                );
            }
        }
    }

    /// XOR of packed cells is the packed XOR of the cells: the property RMS24 parities need.
    #[test]
    fn packing_is_xor_linear() {
        let (a, b) = ([5u16, 300, 17], [9u16, 211, 400]);
        let x: Vec<u16> = a.iter().zip(&b).map(|(p, q)| p ^ q).collect();
        let (mut pa, mut pb, mut px) = ([0u8; 4], [0u8; 4], [0u8; 4]);
        pack_cell(&a, 9, &mut pa);
        pack_cell(&b, 9, &mut pb);
        pack_cell(&x, 9, &mut px);
        let xored: Vec<u8> = pa.iter().zip(&pb).map(|(p, q)| p ^ q).collect();
        assert_eq!(xored, px);
    }
}
