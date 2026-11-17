// PORTED-FROM: keewoolee/rms24-plinko-spec pir/rms24/utils.py @ 864051e4ffa53b41d2988714829f703370722f92 (Apache-2.0)
// Changed: the key of `PRF` is a parameter drawn from the caller's `rng` (the spec calls `secrets.token_bytes(32)`),
// never from a seed; `PRF` is `Prf`, redacts its key in `Debug`, and returns `u64`/`u32` values. `select` and
// `offset` hash the same bytes as the spec (`shake_256(key + label + pack("<II", hint_id, block))`, little-endian
// integer of the output masked to `output_bits`); `offset` does not re-check the power-of-two block size per call
// (`Params::new` guarantees it). `select_vector` fills a caller buffer. `find_cutoff` takes a slice and sorts a copy.
// `xor_bytes` XORs in place (the spec returns a new `bytes`) and the caller guarantees equal lengths. `zero_entry`
// is `vec![0; n]` at the call sites. `entries_to_blocks` yields vectors of entry slices. Unit tests are new (known
// answers computed with Python's `hashlib.shake_256`).

//! Utility functions for the RMS24 PIR scheme.
//!
//! Includes:
//! - PRF for block selection and offset computation
//! - `find_cutoff` for hint generation
//! - `xor_bytes`
//! - `entries_to_blocks` for streaming
use keyword_pir_core::rand_core::CryptoRng;
use shake::{ExtendableOutput, Shake256, Update, XofReader};

/// SHAKE-256 based PRF for RMS24.
///
/// Used for block selection (determining which blocks are in a hint's subset) and offset computation within
/// blocks.
///
/// SEC: The PRF key is client-secret and must never be shared with the server. The server learns nothing about
/// which entries the client accesses as long as the key remains secret.
#[derive(Clone)]
pub struct Prf {
    key: [u8; 32],
}

/// Prints nothing but the type name: the key is the client's secret.
impl std::fmt::Debug for Prf {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Prf(..)")
    }
}

impl Prf {
    /// Initialize the PRF with a secret key drawn from `rng`.
    pub fn new<R: CryptoRng + ?Sized>(rng: &mut R) -> Prf {
        let mut key = [0u8; 32];
        rng.fill_bytes(&mut key);
        Prf { key }
    }

    /// A PRF with a given key (known-answer tests).
    #[cfg(test)]
    pub(crate) fn from_key(key: [u8; 32]) -> Prf {
        Prf { key }
    }

    /// The key bytes (tests that look for the key in a message).
    #[cfg(test)]
    pub(crate) fn key(&self) -> &[u8; 32] {
        &self.key
    }

    /// `shake_256(key + label + hint_id (u32 LE) + block (u32 LE))` read as `output_bytes` bytes, as a
    /// little-endian integer.
    fn digest(&self, label: &[u8], hint_id: u32, block: u32, output_bytes: usize) -> u64 {
        let mut hasher = Shake256::default();
        hasher.update(&self.key);
        hasher.update(label);
        hasher.update(&hint_id.to_le_bytes());
        hasher.update(&block.to_le_bytes());
        let mut out = [0u8; 8];
        let n = output_bytes.min(8);
        hasher.finalize_xof().read(&mut out[..n]);
        u64::from_le_bytes(out)
    }

    /// Return pseudorandom value for block selection, in `[0, 2^output_bits)`.
    ///
    /// `output_bits` is in `1..=64` (the spec allows up to 256; `Params::select_output_bits` is at most 40 here).
    pub fn select(&self, hint_id: u32, block: u32, output_bits: u32) -> u64 {
        let output_bits = output_bits.clamp(1, 64);
        let output_bytes = output_bits.div_ceil(8) as usize;
        // SEC: Domain separation between select and offset
        let value = self.digest(b"select", hint_id, block, output_bytes);
        if output_bits == 64 {
            value
        } else {
            value & ((1u64 << output_bits) - 1)
        }
    }

    /// Return pseudorandom offset within a block, in `[0, block_size)`; `block_size` is a power of 2 (`Params`).
    pub fn offset(&self, hint_id: u32, block: u32, block_size: u32) -> u32 {
        debug_assert!(block_size.is_power_of_two());
        let output_bits = block_size.trailing_zeros();
        let output_bytes = output_bits.div_ceil(8) as usize;
        let value = self.digest(b"offset", hint_id, block, output_bytes);
        u32::try_from(value & u64::from(block_size.wrapping_sub(1))).unwrap_or(0)
    }

    /// Compute select values for all blocks.
    pub fn select_vector(
        &self,
        hint_id: u32,
        num_blocks: u32,
        output_bits: u32,
        out: &mut Vec<u64>,
    ) {
        out.clear();
        out.extend((0..num_blocks).map(|k| self.select(hint_id, k, output_bits)));
    }
}

/// Find the cutoff that selects exactly `select_count` values.
///
/// Values with `PRF < cutoff` are selected. Returns a cutoff such that exactly `select_count` elements are smaller.
///
/// Returns 0 if there is a collision at the selection boundary, meaning the values at positions
/// `select_count - 1` and `select_count` of the sorted values are equal. This makes it impossible to select exactly
/// `select_count` values. Collision probability is approximately `len(values) / 2^output_bits`. Callers handle the
/// 0 return value (`Client::generate_hints` discards that hint and takes the next hint id).
pub fn find_cutoff(values: &[u64], select_count: usize) -> u64 {
    if select_count == 0 {
        return 0;
    }

    // OPT: Full sort is O(n log n). A selection algorithm like quickselect would be O(n) average.
    let mut sorted_values = values.to_vec();
    sorted_values.sort_unstable();

    // Edge case: select all values
    if select_count >= sorted_values.len() {
        return sorted_values.last().map_or(0, |v| v.saturating_add(1));
    }

    // Check for collision at the boundary
    if sorted_values[select_count - 1] == sorted_values[select_count] {
        return 0;
    }

    sorted_values[select_count]
}

/// XOR `b` into `a` (equal length; the caller guarantees it).
pub fn xor_bytes(a: &mut [u8], b: &[u8]) {
    debug_assert_eq!(a.len(), b.len());
    for (x, y) in a.iter_mut().zip(b) {
        *x ^= *y;
    }
}

/// Convert an entry stream to a block stream: lists of `block_size` entries, one block at a time (the last block
/// may be shorter).
pub fn entries_to_blocks<'a, I>(
    entry_stream: I,
    block_size: usize,
) -> impl Iterator<Item = Vec<&'a [u8]>>
where
    I: Iterator<Item = &'a [u8]>,
{
    let mut entry_stream = entry_stream;
    std::iter::from_fn(move || {
        let mut block = Vec::with_capacity(block_size);
        for entry in entry_stream.by_ref() {
            block.push(entry);
            if block.len() == block_size {
                break;
            }
        }
        if block.is_empty() { None } else { Some(block) }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Known answers computed with Python's `hashlib.shake_256` on `bytes(range(32)) + label + struct.pack("<II",
    /// hint_id, block)`, read as the spec's `PRF.select` / `PRF.offset` do (the formulas of `utils.py`).
    #[test]
    fn prf_matches_the_spec_formulas() {
        let key: [u8; 32] = std::array::from_fn(|i| u8::try_from(i).unwrap());
        let prf = Prf::from_key(key);
        for (h, b, bits, want) in [
            (0u32, 0u32, 9u32, 335u64),
            (1, 2, 11, 1460),
            (4095, 17, 16, 9961),
            (123_456, 1023, 18, 218_814),
            (7, 5, 40, 293_659_306_897),
        ] {
            assert_eq!(prf.select(h, b, bits), want, "select({h}, {b}, {bits})");
        }
        for (h, b, bs, want) in [
            (0u32, 0u32, 8u32, 4u32),
            (1, 2, 32, 4),
            (4095, 17, 1024, 16),
            (123_456, 1023, 65_536, 51_707),
            (7, 5, 1, 0),
        ] {
            assert_eq!(prf.offset(h, b, bs), want, "offset({h}, {b}, {bs})");
        }
    }

    #[test]
    fn select_and_offset_are_domain_separated() {
        let prf = Prf::from_key([7; 32]);
        // Same inputs, different labels: the 16-bit outputs differ for these inputs.
        assert_ne!(prf.select(3, 4, 16), u64::from(prf.offset(3, 4, 1 << 16)));
        // A different key gives a different PRF.
        let other = Prf::from_key([8; 32]);
        assert_ne!(prf.select(3, 4, 40), other.select(3, 4, 40));
    }

    #[test]
    fn find_cutoff_selects_exactly_half() {
        let v = [5u64, 1, 9, 3, 7, 2];
        // sorted 1 2 3 5 7 9; select 3 -> cutoff 5: exactly three values (1, 2, 3) are below it
        let c = find_cutoff(&v, 3);
        assert_eq!(c, 5);
        assert_eq!(v.iter().filter(|&&x| x < c).count(), 3);
        // a collision at the boundary gives 0
        assert_eq!(find_cutoff(&[1, 2, 2, 3], 2), 0);
        // select all, select none
        assert_eq!(find_cutoff(&v, 6), 10);
        assert_eq!(find_cutoff(&v, 0), 0);
    }

    #[test]
    fn xor_and_blocks() {
        let mut a = [0b1010u8, 0xFF];
        xor_bytes(&mut a, &[0b0110, 0x0F]);
        assert_eq!(a, [0b1100, 0xF0]);
        let entries: Vec<[u8; 1]> = (0..5).map(|i| [i]).collect();
        let blocks: Vec<Vec<&[u8]>> =
            entries_to_blocks(entries.iter().map(|e| &e[..]), 2).collect();
        assert_eq!(
            blocks.iter().map(Vec::len).collect::<Vec<_>>(),
            vec![2, 2, 1]
        );
    }
}
