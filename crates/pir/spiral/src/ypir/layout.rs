//! The cell layout of `YpirSp` (design 4.3, "tight") and the closed forms of its sizes.
//!
//! # Layout
//!
//! A row of the database is `c` instances of `d` columns of `14`-bit digits (`p = 2^14`): `14 c d` bits. A cell of
//! `w` elements is the bit string of its elements, element `j` at bits `[j kappa, (j + 1) kappa)` (little-endian bit
//! order), `W = w kappa` bits. A row holds `b = floor(14 c d / W)` cells back to back as one bit stream, `b W` bits,
//! padded with zeros up to `14 c d` bits and cut into digits (digit `k` carries stream bits `[14 k, 14 k + 14)`), so
//! a cell may straddle digits. Cell `i` is row `i / b`, slot `i % b` (the framework's convention with lanes
//! `L = b`); rows are padded with zero rows up to a multiple of `d`. The client downloads the whole row and reads
//! the bits `[slot W, (slot + 1) W)`.
//!
//! `c` is chosen by [`choose_layout`]: the number of instances that minimises `query + keys + response` bytes
//! subject to the allocation ceiling on the server's resident bytes (the design's `choose_layout`).
//!
//! # Sizes
//!
//! Every size is a closed form that allocates nothing (`IndexPir::plan` is analytic) and each has a test that compares
//! it with the real buffer. With `rho` padded rows, `c` instances, ring degree `d`, `t` key digits:
//!
//! - query: `7 (rho + log2(d) t d)` bytes: `rho` words below `q` and the keys' `log2(d) t d` NTT words, `7` bytes each
//!   (two 28-bit limbs for the keys, a 56-bit residue for the `b` words); the Wire framing adds 8 bytes;
//! - answer: `c d (28 + 20) / 8 = 6 c d` bytes (the modulus switch of the reference);
//! - public: [`PUBLIC_BYTES`] (the shape, `kappa`, the ring degree and the two public seeds).

use keyword_pir_core::{Error, Limits, MatrixShape, PlainSpace, Result};

use crate::ypir::modswitch;
use crate::ypir::params::{
    PT_BITS, PT_MODULUS, T_EXP_LEFT, YPIR_LATTICE, YpirShape, q_prime_1, q_prime_2_const,
};

// A key word is two 28-bit limbs in 7 bytes and a query word a residue below `q < 2^56` in 7 bytes.
const _: () = assert!(YPIR_LATTICE.moduli[0] < 1 << 28 && YPIR_LATTICE.moduli[1] < 1 << 28);

/// Bytes of one query or key word on the wire.
pub const WORD_BYTES: u64 = 7;

/// Payload bytes of a `YpirPublic`: `kappa` 4, `log2 d` 4, cells 8, width 4, two seeds of 32.
pub const PUBLIC_BYTES: u64 = 4 + 4 + 8 + 4 + 32 + 32;

/// The most instances `choose_layout` considers (each costs `c d` columns).
pub const MAX_INSTANCES: u64 = 4096;

/// Bits of a digit.
pub const DIGIT_BITS: u64 = PT_BITS as u64;

/// `log2 d` for a ring degree `d` (a power of two).
fn log2(d: usize) -> usize {
    d.trailing_zeros() as usize
}

/// Number of NTT words of the packing keys: `log2(d) * t * d`.
pub fn key_words(degree: usize) -> u64 {
    (log2(degree) * T_EXP_LEFT * degree) as u64
}

/// Payload bytes of a query over `rows` padded rows.
pub fn query_bytes(degree: usize, rows: u64) -> u64 {
    WORD_BYTES * (rows + key_words(degree))
}

/// Bytes of the response of `c` instances: one switched ciphertext of `6 d` bytes each.
pub fn answer_bytes(degree: usize, instances: u64) -> u64 {
    instances * (6 * degree as u64)
}

/// Bytes the client holds between a query and its recovery: the secret polynomial (`d` words).
pub fn client_resident_bytes(degree: usize) -> u64 {
    8 * degree as u64
}

/// Bytes the server holds: the digit matrix (`u16`), and per instance the gadget digits of the `2d - 1` tree nodes
/// (`t` polynomials of `d` condensed words each), the public part of the packed ciphertext (`2 * 2d` words) and the
/// `log2 d` automorphism tables (`d` `usize` each); and once the `2 log2 d` constants `Y`, `-Y` (`2d` words each) and
/// the `log2 d` fake keys (`2 t` polynomials of `2d` words). Equals `YpirServerDb::resident_bytes` (tested).
pub fn server_resident_bytes(degree: usize, rows: u64, instances: u64) -> u64 {
    let d = degree as u64;
    let lg = log2(degree) as u64;
    let t = T_EXP_LEFT as u64;
    let db = 2 * rows * instances * d;
    let per_instance = (2 * d - 1) * t * d * 8 + 4 * d * 8 + lg * d * size_of::<usize>() as u64;
    let once = 2 * lg * 2 * d * 8 + lg * 2 * t * 2 * d * 8;
    db + instances * per_instance + once
}

/// A database shape resolved against a ring degree and `kappa`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct YpirLayout {
    /// Ring degree `d`.
    pub degree: usize,
    /// `kappa`.
    pub kappa: u32,
    /// The cells of the database.
    pub cells: u64,
    /// Elements per cell.
    pub width: u32,
    /// `c`: the `d`-column instances of a row.
    pub instances: u64,
    /// `b`: cells per row (the arrangement's lanes).
    pub lanes: u32,
    /// Rows that hold cells: `ceil(cells / b)` (the arrangement's rows).
    pub rows: u32,
    /// Rows as built: `rows` rounded up to a multiple of `d`.
    pub rows_padded: u64,
    /// The plaintext space.
    pub space: PlainSpace,
}

impl YpirLayout {
    /// Bits of one cell.
    pub fn cell_bits(&self) -> u64 {
        u64::from(self.width) * u64::from(self.kappa)
    }

    /// Digits per row: `c d`.
    pub fn digits_per_row(&self) -> u64 {
        self.instances * self.degree as u64
    }

    /// The arrangement `rows x b x w`.
    pub fn arrangement(&self) -> MatrixShape {
        MatrixShape {
            rows: self.rows,
            lanes: self.lanes,
            width: self.width,
            space: self.space,
        }
    }

    /// The database shape for the server.
    pub fn shape(&self, limits: &Limits) -> Result<YpirShape> {
        YpirShape::with_degree(
            self.degree,
            usize::try_from(self.rows_padded).map_err(|_| Error::TooLarge {
                what: "ypir rows",
                words: self.rows_padded,
                max: u64::from(u32::MAX),
            })?,
            usize::try_from(self.instances).map_err(|_| Error::invariant("instances"))?,
            limits,
        )
    }

    /// Digits a cell touches: `ceil(W / 14) + 1` at most, capped at the row.
    pub fn digits_touched(&self) -> u64 {
        (self.cell_bits().div_ceil(DIGIT_BITS) + 1).min(self.digits_per_row())
    }

    /// `query` payload bytes.
    pub fn query_bytes(&self) -> u64 {
        query_bytes(self.degree, self.rows_padded)
    }

    /// `answer` payload bytes.
    pub fn answer_bytes(&self) -> u64 {
        answer_bytes(self.degree, self.instances)
    }

    /// `server_resident` bytes.
    pub fn server_resident_bytes(&self) -> u64 {
        server_resident_bytes(self.degree, self.rows_padded, self.instances)
    }
}

/// The layout with `instances` instances, or an error: no allocation, the sizes are checked against `limits`.
fn with_instances(
    degree: usize,
    kappa: u32,
    limits: &Limits,
    space: PlainSpace,
    cells: u64,
    width: u32,
    instances: u64,
) -> Result<YpirLayout> {
    let row_bits = DIGIT_BITS * degree as u64 * instances;
    let w_bits = u64::from(width) * u64::from(kappa);
    let lanes = row_bits / w_bits;
    if lanes == 0 {
        return Err(Error::ShapeMismatch {
            what: "cell bits (a cell wider than a row)",
            expected: row_bits,
            got: w_bits,
        });
    }
    let lanes = u32::try_from(lanes).map_err(|_| Error::TooLarge {
        what: "ypir cells per row",
        words: lanes,
        max: u64::from(u32::MAX),
    })?;
    let rows = cells.div_ceil(u64::from(lanes));
    let rows_u32 = u32::try_from(rows).map_err(|_| Error::TooLarge {
        what: "ypir rows",
        words: rows,
        max: u64::from(u32::MAX),
    })?;
    let rows_padded = rows.div_ceil(degree as u64) * degree as u64;
    let layout = YpirLayout {
        degree,
        kappa,
        cells,
        width,
        instances,
        lanes,
        rows: rows_u32,
        rows_padded,
        space,
    };
    // the allocation ceiling on the digit matrix, the tables and the query (YpirShape), then on the whole server
    layout.shape(limits)?;
    limits.check("ypir server", layout.server_resident_bytes().div_ceil(4))?;
    Ok(layout)
}

/// `choose_layout`: the number of instances `c` that minimises `query + keys + response` bytes for `cells` cells of
/// `width` elements, among the `c` whose server fits `limits`; ties to the smaller `c`.
///
/// # Errors
///
/// [`Error::Mismatch`] for another plaintext space, [`Error::InvalidParams`] for an empty shape, [`Error::ShapeMismatch`]
/// for a cell wider than the widest row considered, [`Error::TooLarge`] when no `c` fits `limits`. Allocates nothing.
pub fn choose_layout(
    degree: usize,
    kappa: u32,
    limits: &Limits,
    space: PlainSpace,
    cells: u64,
    width: u32,
) -> Result<YpirLayout> {
    if space.kappa() != kappa {
        return Err(Error::Mismatch {
            what: "plaintext space",
        });
    }
    if cells == 0 || width == 0 {
        return Err(Error::invalid("empty database shape"));
    }
    let w_bits = u64::from(width) * u64::from(kappa);
    let c_min = w_bits.div_ceil(DIGIT_BITS * degree as u64).max(1);
    if c_min > MAX_INSTANCES {
        return Err(Error::ShapeMismatch {
            what: "cell bits (a cell wider than the widest row)",
            expected: DIGIT_BITS * degree as u64 * MAX_INSTANCES,
            got: w_bits,
        });
    }
    let mut best: Option<(u64, YpirLayout)> = None;
    let mut last_err: Option<Error> = None;
    for c in c_min..=MAX_INSTANCES {
        match with_instances(degree, kappa, limits, space, cells, width, c) {
            Ok(l) => {
                let cost = l.query_bytes() + l.answer_bytes();
                if best.as_ref().is_none_or(|(b, _)| cost < *b) {
                    best = Some((cost, l));
                }
            }
            Err(e) => {
                last_err.get_or_insert(e);
            }
        }
    }
    match best {
        Some((_, l)) => Ok(l),
        None => Err(last_err.unwrap_or_else(|| Error::invariant("no ypir layout"))),
    }
}

/// `value` (`nbits <= 16` bits) into the digit string `digits` at bit offset `bit_off` (little-endian bit order).
/// The target bits must be zero.
pub fn set_bits(digits: &mut [u16], bit_off: u64, nbits: u32, value: u16) {
    let mut off = bit_off;
    let mut left = nbits;
    let mut v = u32::from(value);
    while left > 0 {
        let idx = (off / DIGIT_BITS) as usize;
        let within = (off % DIGIT_BITS) as u32;
        let take = left.min(PT_BITS - within);
        let chunk = v & ((1u32 << take) - 1);
        digits[idx] |= (chunk << within) as u16;
        v >>= take;
        off += u64::from(take);
        left -= take;
    }
}

/// The `nbits <= 16` bits at bit offset `bit_off` of the digit string `digits` (digits below `2^14`).
pub fn get_bits(digits: &[u64], bit_off: u64, nbits: u32) -> u16 {
    let mut off = bit_off;
    let mut left = nbits;
    let mut out = 0u32;
    let mut shift = 0u32;
    while left > 0 {
        let idx = (off / DIGIT_BITS) as usize;
        let within = (off % DIGIT_BITS) as u32;
        let take = left.min(PT_BITS - within);
        let chunk = ((digits[idx] >> within) as u32) & ((1u32 << take) - 1);
        out |= chunk << shift;
        shift += take;
        off += u64::from(take);
        left -= take;
    }
    out as u16
}

/// The digits of row `row` of the layout: cells `row b .. min((row + 1) b, N)` of `cells` (flat, `w` elements each),
/// `c d` digits below `2^14`, tail bits zero.
pub fn row_digits(layout: &YpirLayout, cells: &[u16], row: u64) -> Vec<u16> {
    let w = layout.width as usize;
    let b = u64::from(layout.lanes);
    let mut digits = vec![0u16; layout.digits_per_row() as usize];
    let first = row * b;
    let last = ((row + 1) * b).min(layout.cells);
    for cell in first..last {
        let slot = cell - first;
        let base = slot * layout.cell_bits();
        let src = &cells[cell as usize * w..(cell as usize + 1) * w];
        for (j, v) in src.iter().enumerate() {
            set_bits(
                &mut digits,
                base + j as u64 * u64::from(layout.kappa),
                layout.kappa,
                *v,
            );
        }
    }
    digits
}

/// The `w` elements of slot `slot` out of the `c d` digits of a row.
pub fn cell_of_row(layout: &YpirLayout, digits: &[u64], slot: u32) -> Vec<u16> {
    let base = u64::from(slot) * layout.cell_bits();
    (0..u64::from(layout.width))
        .map(|j| get_bits(digits, base + j * u64::from(layout.kappa), layout.kappa))
        .collect()
}

/// The reduced moduli and the switched length, for the tests and the wrapper: `(q'_1, q'_2, bytes per ciphertext)`.
pub fn switch_params(degree: usize) -> (u64, u64, usize) {
    let (q1, q2) = (q_prime_1(), q_prime_2_const());
    (q1, q2, modswitch::switched_len_for(degree, q1, q2))
}

/// The plaintext modulus of the digits (`p = 2^14`).
pub const fn digit_modulus() -> u64 {
    PT_MODULUS
}

#[cfg(test)]
mod tests {
    use super::*;

    fn space(kappa: u32) -> PlainSpace {
        PlainSpace::pow2(kappa).unwrap()
    }

    #[test]
    fn bits_round_trip_across_digit_boundaries() {
        let mut digits = vec![0u16; 8];
        // 16-bit values at every offset 0..14, one at a time
        for off in 0..14u64 {
            for v in [0u16, 1, 0x8000, 0xffff, 0x5a5a, 0x2aaa] {
                let mut d = vec![0u16; 8];
                set_bits(&mut d, off, 16, v);
                assert!(d.iter().all(|x| *x < (1 << 14)));
                let wide: Vec<u64> = d.iter().map(|x| u64::from(*x)).collect();
                assert_eq!(get_bits(&wide, off, 16), v, "off {off} v {v:#x}");
            }
        }
        // adjacent fields do not disturb each other
        let mut at = 0u64;
        for (n, v) in [(3u32, 5u16), (16, 0xbeef), (1, 1), (14, 0x3fff), (7, 99)] {
            set_bits(&mut digits, at, n, v & ((1u32 << n) - 1) as u16);
            at += u64::from(n);
        }
        let wide: Vec<u64> = digits.iter().map(|x| u64::from(*x)).collect();
        let mut at = 0u64;
        for (n, v) in [(3u32, 5u16), (16, 0xbeef), (1, 1), (14, 0x3fff), (7, 99)] {
            assert_eq!(get_bits(&wide, at, n), v & ((1u32 << n) - 1) as u16);
            at += u64::from(n);
        }
    }

    #[test]
    fn rows_pack_and_unpack_for_every_kappa() {
        let limits = Limits::DEFAULT;
        for kappa in 1..=16u32 {
            for width in [1u32, 3, 7, 50] {
                let sp = space(kappa);
                let n = 23u64;
                let l = choose_layout(128, kappa, &limits, sp, n, width).unwrap();
                let mask = sp.mask();
                let cells: Vec<u16> = (0..n as usize * width as usize)
                    .map(|i| ((i as u32).wrapping_mul(2_654_435_761) >> 7) as u16 & mask)
                    .collect();
                for row in 0..u64::from(l.rows) {
                    let digits = row_digits(&l, &cells, row);
                    assert_eq!(digits.len() as u64, l.digits_per_row());
                    assert!(digits.iter().all(|x| u64::from(*x) < PT_MODULUS));
                    let wide: Vec<u64> = digits.iter().map(|x| u64::from(*x)).collect();
                    for slot in 0..l.lanes {
                        let cell = row * u64::from(l.lanes) + u64::from(slot);
                        let got = cell_of_row(&l, &wide, slot);
                        if cell < n {
                            let w = width as usize;
                            assert_eq!(
                                got,
                                cells[cell as usize * w..(cell as usize + 1) * w],
                                "kappa {kappa} w {width} cell {cell}"
                            );
                        } else {
                            assert!(got.iter().all(|x| *x == 0), "padding slot reads zero");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn design_examples_at_the_reference_ring() {
        // T2 4.3: 256-byte cells (W = 2048 bits) at c = 4 hold b = 56 cells per row; 1024 B at c = 2 hold 7
        let l = with_instances(2048, 8, &Limits::DEFAULT, space(8), 1_000_000, 256, 4).unwrap();
        assert_eq!((l.lanes, l.rows, l.rows_padded), (56, 17_858, 18_432));
        let l = with_instances(2048, 8, &Limits::DEFAULT, space(8), 1_000_000, 1024, 2).unwrap();
        assert_eq!(l.lanes, 7);
        // 1100 B (W = 8800): c = 4 gives 13 cells per row
        let l = with_instances(2048, 8, &Limits::DEFAULT, space(8), 1_000_000, 1100, 4).unwrap();
        assert_eq!(l.lanes, 13);
        // the sizes at c = 4, rho 18432: query 7 (18432 + 67584) = 602,112 bytes (129,024 of b words + 473,088 keys)
        let l = with_instances(2048, 8, &Limits::DEFAULT, space(8), 1_000_000, 256, 4).unwrap();
        assert_eq!(l.query_bytes(), 129_024 + 473_088);
        assert_eq!(l.answer_bytes(), 49_152);
    }

    #[test]
    fn choose_layout_minimises_communication() {
        let sp = space(8);
        let limits = Limits::DEFAULT;
        for (n, w) in [
            (1_000_000u64, 256u32),
            (1_000_000, 1024),
            (100_000, 64),
            (7, 3),
        ] {
            let best = choose_layout(2048, 8, &limits, sp, n, w).unwrap();
            let cost = |l: &YpirLayout| l.query_bytes() + l.answer_bytes();
            let c_min = (u64::from(w) * 8).div_ceil(14 * 2048).max(1);
            for c in c_min..c_min + 64 {
                if let Ok(l) = with_instances(2048, 8, &limits, sp, n, w, c) {
                    assert!(
                        cost(&best) <= cost(&l),
                        "N {n} w {w}: c {c} beats {}",
                        best.instances
                    );
                }
            }
        }
        // T2: for 256 B cells at N = 10^6 the best c is about 4 to 8
        let l = choose_layout(2048, 8, &limits, sp, 1_000_000, 256).unwrap();
        assert!((4..=8).contains(&l.instances), "{}", l.instances);
    }

    #[test]
    fn layout_errors_are_typed_and_allocate_nothing() {
        let sp = space(8);
        let l = Limits::DEFAULT;
        assert!(matches!(
            choose_layout(128, 9, &l, sp, 4, 3),
            Err(Error::Mismatch { .. })
        ));
        for (cells, width) in [(0u64, 3u32), (4, 0)] {
            assert!(matches!(
                choose_layout(128, 8, &l, sp, cells, width),
                Err(Error::InvalidParams { .. })
            ));
        }
        // a cell wider than the widest row
        assert!(matches!(
            choose_layout(128, 8, &l, sp, 1, u32::MAX),
            Err(Error::ShapeMismatch { .. })
        ));
        // too many cells for the ceiling or for u32 rows
        for (cells, width) in [(u64::MAX, 3u32), (1 << 50, 1)] {
            assert!(choose_layout(128, 8, &l, sp, cells, width).is_err());
        }
        let tiny_limit = Limits {
            max_buffer_words: 100,
        };
        assert!(matches!(
            choose_layout(128, 8, &tiny_limit, sp, 4, 3),
            Err(Error::TooLarge { .. })
        ));
    }

    #[test]
    fn the_reference_switched_length() {
        assert_eq!(switch_params(2048).2, 12_288);
        assert_eq!(answer_bytes(2048, 1), 12_288);
        assert_eq!(key_words(2048) * WORD_BYTES, 473_088);
        assert_eq!(digit_modulus(), 1 << 14);
    }
}
