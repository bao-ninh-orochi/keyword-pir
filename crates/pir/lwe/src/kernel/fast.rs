//! `KernelProfile::Fast` (feature `fast-kernel`): threaded row blocks over the same kernel.
//!
//! The rows of `D` and the entries of `q` are split into contiguous blocks; the calling thread and
//! each scoped thread run the verbatim [`matvec_accumulate`] on a block into a private accumulator,
//! and the partial accumulators are summed with wrapping adds. Small products (under one block of
//! `MIN_BLOCK_WORDS` per thread) are one call on the calling thread. `u32` wrapping addition is associative and
//! commutative, so the result is bit-equal to the single call. Unsafe-free; results are reported
//! under the `fast` profile, never mixed with the reference numbers.

use std::sync::{Mutex, OnceLock};

use super::matvec::matvec_accumulate;
use crate::parallel::spawn_or_run;

/// Upper bound on the worker count of the fast profile.
const MAX_FAST_THREADS: usize = 64;

/// Fewest words of `D` a block must read to be worth a thread: a spawn costs about 100 µs, a block
/// of this size about as much at memory bandwidth. Smaller products run as one call on the calling
/// thread (F-LWEB-09); the result is bit-equal either way.
const MIN_BLOCK_WORDS: usize = 1 << 20;

/// `acc += qᵀ·D` over row blocks (bit-equal to [`matvec_accumulate`]).
///
/// At most `threads` blocks, each of at least [`MIN_BLOCK_WORDS`] words of `D`; the first block runs
/// on the calling thread, the others on scoped threads (inline if the OS refuses one), into one
/// shared buffer of partial accumulators.
pub(crate) fn matvec_accumulate_threaded(acc: &mut [u32], d: &[u32], q: &[u32], threads: usize) {
    matvec_accumulate_blocks(acc, d, q, threads, MIN_BLOCK_WORDS);
}

fn matvec_accumulate_blocks(
    acc: &mut [u32],
    d: &[u32],
    q: &[u32],
    threads: usize,
    min_block_words: usize,
) {
    let width = acc.len();
    let by_size = (q.len().saturating_mul(width) / min_block_words.max(1)).max(1);
    let threads = threads.clamp(1, MAX_FAST_THREADS).min(by_size);
    if width == 0 || q.is_empty() || threads == 1 || q.len() < 2 * threads {
        matvec_accumulate(acc, d, q);
        return;
    }
    let block_rows = q.len().div_ceil(threads);
    let mut blocks = d.chunks(block_rows * width).zip(q.chunks(block_rows));
    let Some((d0, q0)) = blocks.next() else {
        return;
    };
    // One allocation for every other block's partial accumulator.
    let mut partials = vec![0u32; (q.len().div_ceil(block_rows) - 1) * width];
    let slots: Vec<_> = blocks
        .zip(partials.chunks_mut(width))
        .map(|((db, qb), part)| Mutex::new(Some((db, qb, part))))
        .collect();
    let job = |(db, qb, part): (&[u32], &[u32], &mut [u32])| matvec_accumulate(part, db, qb);
    std::thread::scope(|scope| {
        for slot in &slots {
            spawn_or_run(scope, slot, &job);
        }
        matvec_accumulate(acc, d0, q0);
    });
    for part in partials.chunks(width) {
        for (a, &p) in acc.iter_mut().zip(part) {
            *a = a.wrapping_add(p);
        }
    }
}

/// The worker count of the fast profile: the machine's parallelism, capped. Resolved once per
/// process (on Linux `available_parallelism` reads cgroup files on every call).
pub(crate) fn default_threads() -> usize {
    static THREADS: OnceLock<usize> = OnceLock::new();
    *THREADS.get_or_init(|| {
        std::thread::available_parallelism()
            .map_or(1, std::num::NonZeroUsize::get)
            .min(MAX_FAST_THREADS)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn threaded_equals_single_call() {
        for &(rows, width) in &[(1usize, 3usize), (7, 5), (64, 130), (301, 17), (1000, 1)] {
            let d: Vec<u32> = (0..rows * width)
                .map(|i| (i as u32).wrapping_mul(2_654_435_761) ^ 0x9E37)
                .collect();
            let q: Vec<u32> = (0..rows).map(|i| (i as u32).wrapping_mul(40_503)).collect();
            let mut want = vec![7u32; width];
            matvec_accumulate(&mut want, &d, &q);
            for threads in [1usize, 2, 3, 8] {
                // `min_block_words = 1` forces the fan-out at these small shapes.
                let mut got = vec![7u32; width];
                matvec_accumulate_blocks(&mut got, &d, &q, threads, 1);
                assert_eq!(got, want, "rows={rows} width={width} threads={threads}");
                // The public entry point (small shapes: one call) agrees too.
                let mut got = vec![7u32; width];
                matvec_accumulate_threaded(&mut got, &d, &q, threads);
                assert_eq!(got, want, "rows={rows} width={width} threads={threads}");
                // With every spawn refused the blocks run inline, same bits (F-LWEB-02).
                crate::parallel::SPAWN_FAILS.with(|f| f.set(true));
                let mut got = vec![7u32; width];
                matvec_accumulate_blocks(&mut got, &d, &q, threads, 1);
                crate::parallel::SPAWN_FAILS.with(|f| f.set(false));
                assert_eq!(got, want, "rows={rows} width={width} threads={threads}");
            }
        }
    }
}
