// PORTED-FROM: keewoolee/rms24-plinko-spec pir/rms24/params.py @ 864051e4ffa53b41d2988714829f703370722f92 (Apache-2.0)
// Changed: the Python `Params` dataclass becomes an immutable Rust struct built only by `Params::new`, which returns
// typed `Error`s instead of raising `ValueError`; fields are read through accessors. Sizes are `u64`/`u32`/`usize`
// and every product is checked. `block_size` is capped at 2^16 because the query carries its offsets as `u16`; the
// total number of hints (regular plus backup) is capped at 2^31 so that a hint id fits a `u32` with room for the
// ids `Client::generate_hints` discards; the database padded to whole blocks stays below `u32::MAX` entries
// (`u32::MAX` marks "no extra index"). `entry_size` is the packed byte length of one cell. `math.ceil(math.sqrt(n))`
// is integer arithmetic (`ceil_sqrt`). `__repr__` is a derived `Debug`. `padded_entries` is new (the spec computes
// `num_blocks * block_size` in `Server.__init__`). DEVIATION FROM THE SPEC: the default number of backup hints is
// the paper's `0.5 * num_reg_hints` (Algorithm 4 "M main hints and 0.5M pairs of backup hints", Sec. 3.4:
// `lambda sqrt(N) / 2` pairs, `lambda sqrt(N) / 2` queries per offline phase), rounded up, not the spec's
// `num_reg_hints` (twice the paper's). Unit tests are new.

//! Parameters of the RMS24 single-server scheme.
//!
//! Based on "Simple and Practical Amortized Sublinear Private Information Retrieval"
//! (<https://eprint.iacr.org/2023/1072>).
//!
//! - `num_entries`: total number of database entries.
//! - `block_size`: entries per block, by default `ceil(sqrt(num_entries))` rounded up to a power of two.
//! - `num_blocks`: number of blocks, always even.
//! - `security_param`: the statistical parameter `lambda`, which sets the number of regular hints.
//! - `entry_size`: bytes per entry.
//! - `num_reg_hints`: the regular hints, `security_param * block_size`.
//! - `num_backup_hints`: the backup hints; it is the number of queries per offline phase. The default is the paper's
//!   `num_reg_hints / 2` rounded up (RMS24 Algorithm 4 and Sec. 3.4: `0.5 lambda sqrt(N)` pairs of backup hints); the
//!   spec's default is `num_reg_hints`.
use keyword_pir_core::{Error, Result};

/// Largest `block_size`: the offsets of a query are `u16`, so a block has at most `2^16` entries.
pub const MAX_BLOCK_SIZE: u32 = 1 << 16;

/// Largest total number of hints: ids are `u32` and a few ids are discarded (`Client::generate_hints`).
const MAX_TOTAL_HINTS: u64 = 1 << 31;

/// Parameters for the RMS24 PIR scheme.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Params {
    num_entries: u64,
    entry_size: usize,
    security_param: u32,
    block_size: u32,
    num_blocks: u32,
    num_backup_hints: u32,
}

impl Params {
    /// Validate and derive the parameters.
    ///
    /// `block_size` defaults to `ceil(sqrt(num_entries))` rounded up to a power of 2 (SEC: a power of 2 avoids
    /// modular bias in `offset_in_block`); a given `block_size` must be a power of 2 in `1..=2^16`. `num_backup_hints`
    /// defaults to half the number of regular hints, `ceil(security_param * block_size / 2)` (the paper's
    /// `0.5 lambda sqrt(N)`, RMS24 Sec. 3.4; the spec uses all of them).
    pub fn new(
        num_entries: u64,
        entry_size: usize,
        security_param: u32,
        block_size: Option<u32>,
        num_backup_hints: Option<u32>,
    ) -> Result<Params> {
        if num_entries < 1 {
            return Err(Error::invalid("num_entries must be at least 1"));
        }
        if entry_size < 1 {
            return Err(Error::invalid("entry_size must be at least 1"));
        }
        if security_param < 1 {
            return Err(Error::invalid("security_param must be at least 1"));
        }

        // SEC: block_size must be a power of 2 to avoid modular bias in offset_in_block.
        // Default: ceil(sqrt(num_entries)), rounded up to power of 2.
        let block_size = match block_size {
            None => ceil_sqrt(num_entries).next_power_of_two(),
            Some(b) => {
                if b < 1 {
                    return Err(Error::invalid("block_size must be at least 1"));
                }
                if !b.is_power_of_two() {
                    return Err(Error::invalid("block_size must be a power of 2"));
                }
                u64::from(b)
            }
        };
        if block_size > u64::from(MAX_BLOCK_SIZE) {
            return Err(Error::TooLarge {
                what: "rms24 block size",
                words: block_size,
                max: u64::from(MAX_BLOCK_SIZE),
            });
        }
        let block_size = u32::try_from(block_size).map_err(|_| Error::TooLarge {
            what: "rms24 block size",
            words: block_size,
            max: u64::from(MAX_BLOCK_SIZE),
        })?;

        // Number of blocks = ceil(num_entries / block_size)
        let mut num_blocks = num_entries.div_ceil(u64::from(block_size));
        // SEC: num_blocks must be even: each hint splits blocks into two equal halves.
        // Query sends offsets that could belong to either half, hiding the real query.
        if num_blocks % 2 == 1 {
            num_blocks += 1;
        }
        let num_blocks = u32::try_from(num_blocks).map_err(|_| Error::TooLarge {
            what: "rms24 block count",
            words: num_blocks,
            max: u64::from(u32::MAX),
        })?;
        // `u32::MAX` marks an unset extra index, so every database index must stay below it.
        if u64::from(num_blocks) * u64::from(block_size) >= u64::from(u32::MAX) {
            return Err(Error::TooLarge {
                what: "rms24 padded entries",
                words: u64::from(num_blocks) * u64::from(block_size),
                max: u64::from(u32::MAX) - 1,
            });
        }

        // Number of regular hints: this ensures high probability of finding a hint for any target.
        let num_reg_hints = u64::from(security_param) * u64::from(block_size);
        // Default num_backup_hints: the paper's 0.5 * num_reg_hints (RMS24 Algorithm 4, Sec. 3.4). The spec's
        // default is num_reg_hints: a deliberate deviation.
        let num_backup_hints = match num_backup_hints {
            Some(q) => u64::from(q),
            None => num_reg_hints.div_ceil(2),
        };
        let total = num_reg_hints + num_backup_hints;
        if num_reg_hints > MAX_TOTAL_HINTS || total > MAX_TOTAL_HINTS {
            return Err(Error::TooLarge {
                what: "rms24 hint count",
                words: total,
                max: MAX_TOTAL_HINTS,
            });
        }
        let num_backup_hints = u32::try_from(num_backup_hints).map_err(|_| Error::TooLarge {
            what: "rms24 backup hint count",
            words: num_backup_hints,
            max: u64::from(u32::MAX),
        })?;

        Ok(Params {
            num_entries,
            entry_size,
            security_param,
            block_size,
            num_blocks,
            num_backup_hints,
        })
    }

    /// Number of database entries `N`.
    #[must_use]
    pub fn num_entries(&self) -> u64 {
        self.num_entries
    }

    /// Bytes per entry (the packed cell).
    #[must_use]
    pub fn entry_size(&self) -> usize {
        self.entry_size
    }

    /// The statistical parameter `lambda`.
    #[must_use]
    pub fn security_param(&self) -> u32 {
        self.security_param
    }

    /// Entries per block (a power of 2).
    #[must_use]
    pub fn block_size(&self) -> u32 {
        self.block_size
    }

    /// Number of blocks. Always even.
    #[must_use]
    pub fn num_blocks(&self) -> u32 {
        self.num_blocks
    }

    /// Number of regular hints, `security_param * block_size`.
    #[must_use]
    pub fn num_reg_hints(&self) -> u32 {
        // Bounded by `MAX_TOTAL_HINTS` in `new`.
        self.security_param * self.block_size
    }

    /// Number of backup hints: the queries one offline phase supports.
    #[must_use]
    pub fn num_backup_hints(&self) -> u32 {
        self.num_backup_hints
    }

    /// Total number of hints (regular + backup).
    #[must_use]
    pub fn num_total_hints(&self) -> u32 {
        self.num_reg_hints() + self.num_backup_hints
    }

    /// Entries of the database padded to whole blocks, `num_blocks * block_size`.
    #[must_use]
    pub fn padded_entries(&self) -> u64 {
        u64::from(self.num_blocks) * u64::from(self.block_size)
    }

    /// Return the block index for a given database index.
    #[must_use]
    pub fn block_of(&self, index: u64) -> u32 {
        // `index < padded_entries() < u32::MAX` for every index a caller can hand in (checked by the callers).
        u32::try_from(index / u64::from(self.block_size)).unwrap_or(u32::MAX)
    }

    /// Return the offset within the block for a given index.
    #[must_use]
    pub fn offset_in_block(&self, index: u64) -> u32 {
        u32::try_from(index % u64::from(self.block_size)).unwrap_or(0)
    }

    /// Compute database index from block and offset.
    #[must_use]
    pub fn index_from_block_offset(&self, block: u32, offset: u32) -> u64 {
        u64::from(block) * u64::from(self.block_size) + u64::from(offset)
    }

    /// Number of bits for PRF select output.
    ///
    /// Computed as `ceil(log2(num_blocks)) + 8` (here `bit_length(num_blocks) + 8`, as the spec does). Collision
    /// probability at the cutoff boundary is about `num_blocks / 2^output_bits`, below `2^-8` per hint.
    #[must_use]
    pub fn select_output_bits(&self) -> u32 {
        (u32::BITS - self.num_blocks.leading_zeros()) + 8
    }
}

/// `ceil(sqrt(n))` by integer arithmetic (the spec uses `math.ceil(math.sqrt(n))`).
fn ceil_sqrt(n: u64) -> u64 {
    // Start from the float estimate and correct it; `u128` keeps `r * r` from overflowing near `2^64`.
    let mut r = (n as f64).sqrt() as u64;
    while u128::from(r) * u128::from(r) < u128::from(n) {
        r += 1;
    }
    while r > 0 && u128::from(r - 1) * u128::from(r - 1) >= u128::from(n) {
        r -= 1;
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_follow_the_spec_readme() {
        // The spec's README example: 1000 entries -> block_size 32, num_blocks 32, num_reg_hints 4096 (lambda 128).
        let p = Params::new(1000, 32, 128, None, None).unwrap();
        assert_eq!(
            (p.block_size(), p.num_blocks(), p.num_reg_hints()),
            (32, 32, 4096)
        );
        // Backup hints: the paper's half (the spec would give 4096).
        assert_eq!(p.num_backup_hints(), 2048);
        assert_eq!(p.num_total_hints(), 6144);
        assert_eq!(
            Params::new(1, 1, 1, None, None).unwrap().num_backup_hints(),
            1
        );
        assert_eq!(p.select_output_bits(), 6 + 8);
    }

    #[test]
    fn block_count_is_even_and_covers_n() {
        for n in [1u64, 2, 3, 7, 8, 9, 63, 64, 65, 1000, 4097, 65_536] {
            let p = Params::new(n, 1, 4, None, None).unwrap();
            assert_eq!(p.num_blocks() % 2, 0, "N = {n}");
            assert!(p.padded_entries() >= n, "N = {n}");
            assert!(p.block_size().is_power_of_two(), "N = {n}");
        }
        // N = 1 pads to two blocks of one entry.
        let p = Params::new(1, 1, 1, None, None).unwrap();
        assert_eq!((p.block_size(), p.num_blocks()), (1, 2));
    }

    #[test]
    fn rejects_bad_parameters() {
        assert!(Params::new(0, 1, 1, None, None).is_err());
        assert!(Params::new(1, 0, 1, None, None).is_err());
        assert!(Params::new(1, 1, 0, None, None).is_err());
        assert!(Params::new(10, 1, 1, Some(0), None).is_err());
        assert!(Params::new(10, 1, 1, Some(3), None).is_err());
        // Offsets are `u16`: a block of 2^17 entries is refused, not truncated.
        assert!(Params::new(1 << 40, 1, 1, None, None).is_err());
        assert!(Params::new(10, 1, 1, Some(1 << 17), None).is_err());
        // hint ids are `u32`
        assert!(Params::new(1 << 20, 1, u32::MAX, None, None).is_err());
        assert!(Params::new(1 << 20, 1, 1, None, Some(u32::MAX)).is_err());
    }

    #[test]
    fn ceil_sqrt_is_exact() {
        for n in [
            1u64,
            2,
            3,
            4,
            5,
            15,
            16,
            17,
            1 << 20,
            (1 << 20) + 1,
            u64::MAX,
        ] {
            let r = u128::from(ceil_sqrt(n));
            assert!(r * r >= u128::from(n), "N = {n}");
            assert!(r == 0 || (r - 1) * (r - 1) < u128::from(n), "N = {n}");
        }
    }

    #[test]
    fn block_arithmetic_round_trips() {
        let p = Params::new(1000, 4, 2, None, None).unwrap();
        for i in [0u64, 1, 31, 32, 999] {
            let (b, o) = (p.block_of(i), p.offset_in_block(i));
            assert_eq!(p.index_from_block_offset(b, o), i);
        }
    }
}
