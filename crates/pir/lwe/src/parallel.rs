// PORTED-FROM: LanePIR crates/lanepir-lwe/src/parallel.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: the environment variable machinery is deleted (`SETUP_THREADS_ENV`, `setup_threads()`
// and its test, and every doc mention): the library reads no environment variable, threads come
// from `BuildCtx::threads()` and the caller applies `MAX_SETUP_THREADS`. The threshold-pin test
// is renamed and its comment updated (the parallel-equivalence tests now live in this crate).
// `balanced_chunk_len` and the three constants are unchanged. `par_chunks_mut` spawns through the new
// `spawn_or_run` (`Builder::spawn_scoped`) and runs a chunk inline on the calling thread when the OS
// refuses a thread, instead of panicking in `Scope::spawn` (the same chunks, so bit-identical output).

// PORTED-FROM: IKPIR crates/ikpir-common/src/backend/parallel.rs @ fcfb2b5 (Apache-2.0)
// Changed: the environment variable is renamed `IKPIR_SETUP_THREADS` -> `LANEPIR_SETUP_THREADS`
// (`SETUP_THREADS_ENV`). `balanced_chunk_len`, `par_chunks_mut`, `setup_threads`,
// `MAX_SETUP_THREADS`, `PAR_MIN_HINT_MACS`, `PAR_MIN_WORDS`, and `CHACHA_BUFFER_WORDS` are
// otherwise verbatim. The explicit-thread-count testability this crate relies on
// (`*_with_threads` in `matrix.rs`/`sampler.rs`) is achieved entirely at those call sites, by
// passing `threads` as an ordinary argument to `par_chunks_mut` instead of letting it call
// `setup_threads()` itself — no change to this file's own functions was needed for that.

//! Scoped-thread fan-out behind every `*_parallel` entry point, used only
//! in untimed setup preambles (`CLAUDE.md` "Timed paths are
//! single-threaded, with no explicit SIMD").
//!
//! # Purpose
//!
//! Two setup-time kernels are embarrassingly parallel and split across
//! disjoint output regions with no reduction: expanding the public matrix
//! `A` (partitioned by runs of ChaCha20 output words, `sampler.rs`) and
//! computing the hint `H = A·D` (partitioned by bands of `H` rows,
//! `matrix.rs`). This module provides exactly the fixed-partition,
//! `std::thread::scope` fan-out both need — not a work-stealing pool,
//! since every task does the same amount of work.
//!
//! # Design / architecture
//!
//! - **`std::thread::scope`, no dependency.** Tasks borrow disjoint
//!   sub-slices of the output; scoped threads express that directly, at
//!   the cost of zero dependencies and no `Arc`/`Mutex`.
//! - **Bit-exactness by construction.** A task owns a contiguous slice of
//!   the *output* and no two tasks touch the same cell, so every output
//!   cell accumulates the same terms in the same order as the
//!   single-threaded reference — nothing order-sensitive, no floating
//!   point, no reduction tree. This is what lets `*_parallel` promise
//!   bit-identical results (tested in `engine_tests/parallel_equivalence.rs`).
//! - **Public shapes only.** Thread count and chunk length derive from
//!   `(rows, width, lwe_dim)` and the requested worker count — never from
//!   database contents or any secret.
//! - **Explicit thread counts for tests.** Every `*_parallel` caller in
//!   this crate threads an explicit `threads: usize` through to
//!   [`par_chunks_mut`] rather than reading the environment, so a test
//!   can force the fan-out to run (`*_with_threads(4)`) regardless of the
//!   machine's core count. The library reads no environment variable: the
//!   count comes from `BuildCtx::threads()` (capped at
//!   [`MAX_SETUP_THREADS`] by the caller).
//!
//! Ported from IKPIR's `backend/parallel.rs` through LanePIR.
//!
//! # Related files
//!
//! `sampler.rs` (`sample_public_matrix_parallel*`), `matrix.rs`
//! (`compute_hint_parallel_with_threads`), `engine.rs` (`setup_parallel_with_threads`).

use std::sync::{Mutex, PoisonError};
use std::thread::Scope;

/// Upper bound on the optimized path's worker count.
///
/// # Rationale
///
/// The fan-out spawns one thread per chunk, and chunk count follows the
/// requested worker count, not the machine. Without a ceiling, a
/// mistyped `BuildCtx::with_threads(1_000_000)` would ask for a million
/// chunks of, e.g., a 64-word ChaCha20 buffer partition and issue
/// ~10⁵ `spawn` calls before the first join, failing on thread
/// exhaustion rather than on anything the caller could diagnose. The
/// value is far above any real core count, so it constrains typos and
/// nothing else.
pub const MAX_SETUP_THREADS: usize = 1024;

/// Minimum multiply-accumulate count worth fanning the hint precompute
/// out over. Below it, the reference schedule runs instead — thread
/// spawn would dominate the arithmetic at unit-test shapes.
///
/// `#[doc(hidden)]` (not `pub(crate)`) so integration tests outside this
/// crate can assert their fixture is large enough to actually exercise
/// the parallel path — a test that quietly falls back to the reference
/// schedule pins nothing (IKPIR PR #23).
#[doc(hidden)]
pub const PAR_MIN_HINT_MACS: u64 = 1 << 20;

/// Minimum keystream length, in `u32` words, worth fanning the public
/// matrix expansion out over. Below it, the reference schedule runs
/// instead. See [`PAR_MIN_HINT_MACS`] for why it is `#[doc(hidden)] pub`.
#[doc(hidden)]
pub const PAR_MIN_WORDS: usize = 1 << 18;

/// ChaCha20's refill-buffer size in `u32` words — the indivisible unit of
/// the keystream partition, so every worker's `set_word_pos` seek lands
/// on a buffer boundary.
pub(crate) const CHACHA_BUFFER_WORDS: usize = 64;

/// Chunk length that splits `total` elements into **at most** `parts`
/// contiguous chunks, each a whole multiple of `unit` elements.
///
/// # Arguments
///
/// - `total` — number of elements to partition.
/// - `unit`  — indivisible group size (a hint row, a ChaCha buffer); the
///   returned length is always a multiple of it. Treated as `1` if zero.
/// - `parts` — desired chunk count (the worker count). Treated as `1` if
///   zero.
///
/// # Returns
///
/// The chunk length in elements, at least `unit` (`0` for `total = 0`). The actual chunk count
/// is `total.div_ceil(len) ≤ parts`.
pub(crate) const fn balanced_chunk_len(total: usize, unit: usize, parts: usize) -> usize {
    let unit = if unit == 0 { 1 } else { unit };
    let parts = if parts == 0 { 1 } else { parts };
    total.div_ceil(parts).div_ceil(unit) * unit
}

/// Take the work out of a slot (tolerating a poisoned lock: the slot holds plain borrowed data).
fn take_work<W>(slot: &Mutex<Option<W>>) -> Option<W> {
    slot.lock().unwrap_or_else(PoisonError::into_inner).take()
}

#[cfg(test)]
thread_local! {
    /// Test hook: make every `spawn_or_run` on this thread behave as if the OS refused the thread.
    pub(crate) static SPAWN_FAILS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
fn spawn_fails() -> bool {
    SPAWN_FAILS.with(std::cell::Cell::get)
}

#[cfg(not(test))]
const fn spawn_fails() -> bool {
    false
}

/// Run `job` on the work in `slot` on a new scoped thread, or, when the OS refuses the thread
/// (`pids.max`, `ulimit -u`), inline on the calling thread. `std::thread::Scope::spawn` would
/// panic instead. The work is claimed through the slot, so it runs exactly once either way and the
/// result is identical (chunks are disjoint).
pub(crate) fn spawn_or_run<'scope, 'env, W, F>(
    scope: &'scope Scope<'scope, 'env>,
    slot: &'scope Mutex<Option<W>>,
    job: &'scope F,
) where
    W: Send + 'scope,
    F: Fn(W) + Sync + 'scope,
{
    let spawned = !spawn_fails()
        && std::thread::Builder::new()
            .spawn_scoped(scope, move || {
                if let Some(w) = take_work(slot) {
                    job(w);
                }
            })
            .is_ok();
    if !spawned {
        if let Some(w) = take_work(slot) {
            job(w);
        }
    }
}

/// Apply `f` to each `chunk_len`-sized contiguous chunk of `data`, one
/// scoped thread per chunk (inline on the calling thread when a thread
/// cannot be spawned).
///
/// `f(offset, chunk)` receives the index of the chunk's first element
/// within `data`, so a task can recover its absolute position.
///
/// # Constraints
///
/// - Chunks are disjoint, so `f` must not need to observe another
///   chunk's writes.
/// - A single chunk (or `chunk_len == 0`) runs inline on the calling
///   thread — no thread is spawned for work that cannot be split.
///
/// # Panics
///
/// Propagates a panic from any task after all tasks have been joined
/// (`std::thread::scope` semantics).
pub(crate) fn par_chunks_mut<T, F>(data: &mut [T], chunk_len: usize, f: F)
where
    T: Send,
    F: Fn(usize, &mut [T]) + Sync,
{
    if chunk_len == 0 || data.len() <= chunk_len {
        f(0, data);
        return;
    }
    let slots: Vec<_> = data
        .chunks_mut(chunk_len)
        .enumerate()
        .map(|(i, chunk)| Mutex::new(Some((i * chunk_len, chunk))))
        .collect();
    let job = |(offset, chunk): (usize, &mut [T])| f(offset, chunk);
    std::thread::scope(|scope| {
        for slot in &slots {
            spawn_or_run(scope, slot, &job);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn balanced_chunk_len_respects_unit_and_parts() {
        assert_eq!(balanced_chunk_len(1000, 7, 4), 252);
        assert_eq!(1000usize.div_ceil(252), 4);
        assert_eq!(balanced_chunk_len(10, 7, 64), 7);
        assert_eq!(balanced_chunk_len(10, 0, 0), 10);
        assert_eq!(balanced_chunk_len(0, 4, 8), 0);
    }

    #[test]
    fn par_chunks_mut_visits_every_element_with_absolute_offsets() {
        for chunk_len in [0usize, 1, 3, 7, 64, 1000] {
            let mut data = vec![0usize; 100];
            par_chunks_mut(&mut data, chunk_len, |offset, chunk| {
                for (i, cell) in chunk.iter_mut().enumerate() {
                    *cell = offset + i;
                }
            });
            assert_eq!(data, (0..100).collect::<Vec<_>>(), "chunk_len={chunk_len}");
        }
    }

    /// F-LWEB-02: with every spawn refused, the work still runs (inline) and is identical.
    #[test]
    fn par_chunks_mut_survives_refused_spawns() {
        SPAWN_FAILS.with(|f| f.set(true));
        let mut data = vec![0usize; 100];
        par_chunks_mut(&mut data, 7, |offset, chunk| {
            for (i, cell) in chunk.iter_mut().enumerate() {
                *cell = offset + i;
            }
        });
        SPAWN_FAILS.with(|f| f.set(false));
        assert_eq!(data, (0..100).collect::<Vec<_>>());
    }

    /// Pins the two threshold constants' values (the in-crate parallel-equivalence tests assert
    /// that their fixtures exceed them).
    #[test]
    fn threshold_constants_are_pinned() {
        assert_eq!(PAR_MIN_WORDS, 1 << 18);
        assert_eq!(PAR_MIN_HINT_MACS, 1 << 20);
    }
}
