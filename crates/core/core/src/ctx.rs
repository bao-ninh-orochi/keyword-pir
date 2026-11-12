//! The build context: seed, limits, threads and the phase log (D10, D13, D55). Cold setup only; the library never
//! times `answer`.
use crate::cells::Limits;
use crate::seed::Seed;
use std::time::Instant;

/// Monotonic wall-clock helper for cold paths and the bench crate.
#[derive(Clone, Copy, Debug)]
pub struct Stopwatch(Instant);

impl Stopwatch {
    /// Start timing now.
    #[must_use]
    pub fn start() -> Self {
        Stopwatch(Instant::now())
    }

    /// Nanoseconds since [`Stopwatch::start`], saturating at `u64::MAX`.
    #[must_use]
    pub fn elapsed_ns(&self) -> u64 {
        u64::try_from(self.0.elapsed().as_nanos()).unwrap_or(u64::MAX)
    }
}

/// One timed phase of a build. `index` is the instance (`part` j, `lane` mu) when the phase ran in a child.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PhaseRecord {
    /// Phase name: `fit`, `place`, `solve`, `peel`, `interleave`, `lift`, `expand`, `hint`, ...
    pub name: &'static str,
    /// Instance index, if any.
    pub index: Option<u32>,
    /// Wall-clock nanoseconds.
    pub nanos: u64,
}

/// Passed as `&mut` to `Adapter::encode`, `LinearAdapter::encode`, `IndexPir::setup`, `LinearAnswerPir::setup_matrix`
/// and `KeywordPir::setup`.
///
/// Rules (the testkit enforces S1, S2, S4): setup is a pure function of (configuration, database, `seed()`) for
/// everything public and server-side, bit-identical for every `threads()`; client secrets come only from the `rng`
/// argument; a construction gives instance j the context `child_indexed("part", j)`.
#[derive(Debug)]
pub struct BuildCtx {
    seed: Seed,
    limits: Limits,
    threads: usize,
    phases: Vec<PhaseRecord>,
}

impl BuildCtx {
    /// `Limits::DEFAULT`, one thread, empty log.
    #[must_use]
    pub fn new(seed: Seed) -> Self {
        BuildCtx {
            seed,
            limits: Limits::DEFAULT,
            threads: 1,
            phases: Vec::new(),
        }
    }

    /// Replace the allocation ceiling.
    #[must_use]
    pub fn with_limits(mut self, l: Limits) -> Self {
        self.limits = l;
        self
    }

    /// Set the thread count for untimed preambles; values below 1 are raised to 1.
    #[must_use]
    pub fn with_threads(mut self, t: usize) -> Self {
        self.threads = t.max(1);
        self
    }

    /// The build seed.
    #[must_use]
    pub fn seed(&self) -> &Seed {
        &self.seed
    }

    /// The allocation ceiling.
    #[must_use]
    pub fn limits(&self) -> &Limits {
        &self.limits
    }

    /// Threads for untimed preambles (output must not depend on it).
    #[must_use]
    pub fn threads(&self) -> usize {
        self.threads
    }

    /// Times `f`, which does not need the context, and logs it under `name`.
    ///
    /// Derive seeds **before** the closure: a closure capturing the context fails with E0502.
    pub fn phase<T>(&mut self, name: &'static str, f: impl FnOnce() -> T) -> T {
        let sw = Stopwatch::start();
        let out = f();
        self.phases.push(PhaseRecord {
            name,
            index: None,
            nanos: sw.elapsed_ns(),
        });
        out
    }

    /// Like [`BuildCtx::phase`], for a closure that opens nested phases through the same context. The outer record
    /// precedes the nested ones in the log (its slot is reserved before `f` runs).
    pub fn phase_with<T>(&mut self, name: &'static str, f: impl FnOnce(&mut BuildCtx) -> T) -> T {
        let slot = self.phases.len();
        self.phases.push(PhaseRecord {
            name,
            index: None,
            nanos: 0,
        });
        let sw = Stopwatch::start();
        let out = f(self);
        let nanos = sw.elapsed_ns();
        if let Some(r) = self.phases.get_mut(slot) {
            r.nanos = nanos;
        }
        out
    }

    /// Child with seed `seed.derive(label)`, same limits and threads, empty log.
    #[must_use]
    pub fn child(&self, label: &str) -> BuildCtx {
        BuildCtx {
            seed: self.seed.derive(label),
            limits: self.limits,
            threads: self.threads,
            phases: Vec::new(),
        }
    }

    /// Child with seed `seed.derive_indexed(label, index)`, same limits and threads, empty log.
    #[must_use]
    pub fn child_indexed(&self, label: &str, index: u32) -> BuildCtx {
        BuildCtx {
            seed: self.seed.derive_indexed(label, u64::from(index)),
            limits: self.limits,
            threads: self.threads,
            phases: Vec::new(),
        }
    }

    /// Append the child's records; records with no index get `index`. A construction calls this after each instance.
    pub fn absorb(&mut self, child: BuildCtx, index: Option<u32>) {
        for mut r in child.phases {
            if r.index.is_none() {
                r.index = index;
            }
            self.phases.push(r);
        }
    }

    /// The phase log.
    #[must_use]
    pub fn phases(&self) -> &[PhaseRecord] {
        &self.phases
    }

    /// Take the phase log, leaving it empty.
    pub fn take_phases(&mut self) -> Vec<PhaseRecord> {
        std::mem::take(&mut self.phases)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phases_children_and_absorb() {
        let mut ctx = BuildCtx::new(Seed::from_u64(1)).with_threads(0);
        assert_eq!(ctx.threads(), 1);
        assert_eq!(ctx.phase("fit", || 41 + 1), 42);
        ctx.phase_with("solve", |c| {
            c.phase("peel", || ());
        });
        let names: Vec<_> = ctx.phases().iter().map(|r| r.name).collect();
        assert_eq!(names, ["fit", "solve", "peel"]);

        let seed = ctx.seed().clone();
        let mut child = ctx.child_indexed("part", 2);
        assert_eq!(child.seed(), &seed.derive_indexed("part", 2));
        assert_ne!(ctx.child("a").seed(), ctx.child("b").seed());
        child.phase("hint", || ());
        ctx.absorb(child, Some(2));
        let last = ctx.phases().last().unwrap();
        assert_eq!((last.name, last.index), ("hint", Some(2)));
        assert_eq!(ctx.take_phases().len(), 4);
        assert!(ctx.phases().is_empty());
    }
}
