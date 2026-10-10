//! `KernelProfile::Fast` (feature `fast-kernel`): threaded row blocks over the same kernel.
//!
//! The rows of `D` and the entries of `q` are split into contiguous blocks; each scoped thread runs
//! the verbatim [`matvec_accumulate`] on its block into a private accumulator, and the partial
//! accumulators are summed with wrapping adds. `u32` wrapping addition is associative and
//! commutative, so the result is bit-equal to the single call. Unsafe-free; results are reported
//! under the `fast` profile, never mixed with the reference numbers.

use super::matvec::matvec_accumulate;

/// Upper bound on the worker count of the fast profile.
const MAX_FAST_THREADS: usize = 64;

/// `acc += qᵀ·D` over `threads` row blocks (bit-equal to [`matvec_accumulate`]).
pub(crate) fn matvec_accumulate_threaded(acc: &mut [u32], d: &[u32], q: &[u32], threads: usize) {
    let width = acc.len();
    let threads = threads.clamp(1, MAX_FAST_THREADS);
    if width == 0 || q.is_empty() || threads == 1 || q.len() < 2 * threads {
        matvec_accumulate(acc, d, q);
        return;
    }
    let block_rows = q.len().div_ceil(threads);
    let partials: Vec<Vec<u32>> = std::thread::scope(|scope| {
        let handles: Vec<_> = d
            .chunks(block_rows * width)
            .zip(q.chunks(block_rows))
            .map(|(db, qb)| {
                scope.spawn(move || {
                    let mut part = vec![0u32; width];
                    matvec_accumulate(&mut part, db, qb);
                    part
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
            .collect()
    });
    for part in &partials {
        for (a, &p) in acc.iter_mut().zip(part) {
            *a = a.wrapping_add(p);
        }
    }
}

/// The worker count of the fast profile: the machine's parallelism, capped.
pub(crate) fn default_threads() -> usize {
    std::thread::available_parallelism()
        .map_or(1, std::num::NonZeroUsize::get)
        .min(MAX_FAST_THREADS)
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
                let mut got = vec![7u32; width];
                matvec_accumulate_threaded(&mut got, &d, &q, threads);
                assert_eq!(got, want, "rows={rows} width={width} threads={threads}");
            }
        }
    }
}
