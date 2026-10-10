//! Structural validation of serialized `ph` functions.
//!
//! `ph` 0.11 reads untrusted bytes without checking them: a corrupt length can make it allocate without bound or
//! panic, and its evaluators index with `unsafe` unchecked reads that are only sound when the stream is
//! self-consistent. These validators parse the exact byte layout `ph::phast::Function` and `ph::fmph::GOFunction`
//! write for the configurations this crate uses, check every count against the bytes that remain *before* `ph`
//! allocates, and check that every index an evaluator can form stays inside the arrays it reads. A stream that
//! passes is read by `ph` without a large allocation and evaluated without an out-of-bounds read.
//!
//! What remains is documented in `docs/adapters/mphf.md`: a validated but wrong stream evaluates to some
//! position in range (the PIR then returns a wrong cell or the fingerprint check fails), and an absent key may
//! reach a `ph` `unreachable!`, which `Mphf` catches (see `lib.rs`).

/// A cursor over the stream.
struct Cur<'a>(&'a [u8]);

impl<'a> Cur<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        if self.0.len() < n {
            return None;
        }
        let (head, tail) = self.0.split_at(n);
        self.0 = tail;
        Some(head)
    }

    fn u8(&mut self) -> Option<u8> {
        self.take(1)?.first().copied()
    }

    /// `binout::VByte` for `u64`/`usize` (`max_shift = 56`) and `u16` (`max_shift = 14`).
    fn vbyte(&mut self, max_shift: u32) -> Option<u64> {
        let (mut result, mut shift) = (0u64, 0u32);
        while shift < max_shift {
            let b = self.u8()?;
            result |= u64::from(b & 0x7f) << shift;
            if b < 128 {
                return Some(result);
            }
            shift += 7;
        }
        let b = self.u8()?;
        Some(result | (u64::from(b) << shift))
    }

    fn usize(&mut self) -> Option<usize> {
        usize::try_from(self.vbyte(56)?).ok()
    }

    fn done(&self) -> bool {
        self.0.is_empty()
    }
}

/// `phast::conf::Conf`: buckets, slice length minus one (a `u16`), number of slices.
struct Conf {
    buckets: usize,
    slice_len_minus_one: usize,
    num_of_slices: usize,
}

fn conf(c: &mut Cur) -> Option<Conf> {
    let buckets = c.usize()?;
    let slm = c.vbyte(14)?;
    let slm = usize::from(u16::try_from(slm).ok()?);
    let num_of_slices = c.usize()?;
    if buckets == 0 {
        return None;
    }
    Some(Conf {
        buckets,
        slice_len_minus_one: slm,
        num_of_slices,
    })
}

/// `SeedEx` seeds for `Bits8`: the seed-size byte (8) then one byte per bucket.
fn seeds8(c: &mut Cur, buckets: usize) -> Option<()> {
    if c.u8()? != 8 {
        return None;
    }
    c.take(buckets)?;
    Some(())
}

/// Validate a `phast::Function<Bits8, SeedOnly, Compact, _>` stream.
///
/// Honest streams of tiny functions can fail this check (a degenerate `Compact` of zero words), which
/// `Mphf::encode` treats as a failed attempt.
pub(crate) fn phast(bytes: &[u8]) -> Result<(), &'static str> {
    phast_inner(bytes).ok_or("malformed phast function")
}

fn phast_inner(bytes: &[u8]) -> Option<()> {
    let mut c = Cur(bytes);
    // Level 0: configuration and seeds. Its evaluation returns `Conf::f` directly, an arithmetic value.
    let l0 = conf(&mut c)?;
    seeds8(&mut c, l0.buckets)?;
    l0.num_of_slices
        .checked_add(l0.slice_len_minus_one)?
        .checked_add(1)?;
    // The array of unassigned positions, `Compact`: item size, word count, words.
    let item_size = usize::from(c.u8()?);
    if item_size > 64 {
        return None;
    }
    let words = c.usize()?;
    c.take(words.checked_mul(8)?)?;
    let available_bits = u128::try_from(words).ok()?.checked_mul(64)?;
    // The deeper levels index that array at `shift + Conf::f`, and `Conf::f < num_of_slices + slice_len`.
    let levels = c.usize()?;
    // `Compact::get` reads word `index * item_size / 64` even when `item_size` is 0, so an empty word array
    // cannot serve any level.
    if levels > 0 && words == 0 {
        return None;
    }
    for _ in 0..levels {
        let shift = c.usize()?;
        let lv = conf(&mut c)?;
        seeds8(&mut c, lv.buckets)?;
        let last_index = shift
            .checked_add(lv.num_of_slices.max(1))?
            .checked_add(lv.slice_len_minus_one)?;
        // Items `0..last_index` must lie inside the words: `last_index * item_size <= 64 * words`.
        let need = u128::try_from(last_index)
            .ok()?
            .checked_mul(u128::try_from(item_size).ok()?)?;
        if need > available_bits {
            return None;
        }
    }
    c.done().then_some(())
}

/// Validate a `fmph::GOFunction<TwoToPowerBitsStatic<4>, TwoToPowerBitsStatic<2>, _>` stream.
pub(crate) fn fmph(bytes: &[u8]) -> Result<(), &'static str> {
    fmph_inner(bytes).ok_or("malformed fmph function")
}

fn fmph_inner(bytes: &[u8]) -> Option<()> {
    let mut c = Cur(bytes);
    // Group size in bits.
    if c.u8()? != 16 {
        return None;
    }
    let levels = c.usize()?;
    let mut groups = 0usize;
    for _ in 0..levels {
        let size = c.usize()?;
        // An empty level would make `group_nr` return 0 at `groups_before == groups`, one past the seeds.
        if size == 0 {
            return None;
        }
        groups = groups.checked_add(size)?;
    }
    // Groups are 16 bits: `groups * 16 / 64` words, rounded up (honest streams have `groups % 4 == 0`).
    let array_words = groups.checked_mul(16)?.div_ceil(64);
    c.take(array_words.checked_mul(8)?)?;
    // Seeds: size byte (4), then `groups * 4` bits.
    if c.u8()? != 4 {
        return None;
    }
    let seed_words = groups.checked_mul(4)?.div_ceil(64);
    c.take(seed_words.checked_mul(8)?)?;
    c.done().then_some(())
}
