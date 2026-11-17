//! Sizes, plans, capability flags, catalogue metadata and the plain data shared by adapters and constructions
//! (D52, D57, D59, D73). Plain data structs are exhaustive (D73); enums are `non_exhaustive`.
use crate::adapter::Window;
use crate::cells::MatrixShape;
use crate::prob::Log2Prob;
use std::iter::Sum;
use std::ops::{Add, BitOr, BitOrAssign};

/// Analytic PAYLOAD bytes (D51). Every field is asserted against real wire payloads and buffer sizes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sizes {
    /// `|qu|`.
    pub query: u64,
    /// `|ans|` after finalize.
    pub answer: u64,
    /// Server-internal size before finalize (`AdditivePir`).
    pub partial: u64,
    /// The paper's hint `H` (client download); part of `public`.
    pub hint: u64,
    /// `Public::payload_len()` = hint + seed + header.
    pub public: u64,
    /// Bytes held by `ClientPriv`, including the expanded `A` when resident.
    pub client_resident: u64,
    /// Bytes held by `DB~`.
    pub server_resident: u64,
    /// One-time client upload at setup (evaluation keys), bytes; 0 for PIRs without [`Caps::CLIENT_KEYS`] (D144).
    pub upload: u64,
}

impl Add for Sizes {
    type Output = Sizes;

    /// Field-wise saturating sum: totals over `d` instances.
    fn add(self, o: Sizes) -> Sizes {
        Sizes {
            query: self.query.saturating_add(o.query),
            answer: self.answer.saturating_add(o.answer),
            partial: self.partial.saturating_add(o.partial),
            hint: self.hint.saturating_add(o.hint),
            public: self.public.saturating_add(o.public),
            client_resident: self.client_resident.saturating_add(o.client_resident),
            server_resident: self.server_resident.saturating_add(o.server_resident),
            upload: self.upload.saturating_add(o.upload),
        }
    }
}

impl Sum for Sizes {
    fn sum<I: Iterator<Item = Sizes>>(iter: I) -> Sizes {
        iter.fold(Sizes::default(), Add::add)
    }
}

/// Server work of one run of `Answer`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Work {
    /// Multiply-adds (`rho * omega` for LWE).
    pub macs: u64,
    /// Cells one run of `Answer` touches, padding included.
    pub cells_processed: u64,
}

/// `delta_Pi` over the `w` columns of one record (Def. 1) and `delta_lin` over all `omega` columns (Def. 7); equal
/// for non-linear PIRs. `label` names the form (`bernstein`, `gaussian`, `subgaussian`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoundForm {
    /// Which closed form this is.
    pub label: &'static str,
    /// `delta_Pi`.
    pub delta: Log2Prob,
    /// `delta_lin`.
    pub delta_lin: Log2Prob,
}

/// The bounds of one PIR: `paper` is the paper's form (Bernstein for the ternary error, D117; Gaussian tail for SimplePIR); `alt` is the labelled sub-Gaussian form
/// reported next to it (D21).
#[derive(Clone, Debug, PartialEq)]
pub struct PirBounds {
    /// The proven form.
    pub paper: BoundForm,
    /// A second, unproven form, if the PIR has one.
    pub alt: Option<BoundForm>,
}

/// Analytic plan of one PIR instance: sizes, work, bounds and the arrangement it will use.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    /// Payload sizes.
    pub sizes: Sizes,
    /// Server work.
    pub work: Work,
    /// Correctness bounds.
    pub bounds: PirBounds,
    /// The `rho x L x w` arrangement; `arrangement.cells() >= N` (law I9).
    pub arrangement: MatrixShape,
}

/// Capability flags (`|`, `contains`). `SHARED_SECRET` is deferred (D17).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct Caps(u32);

impl Caps {
    /// No capability.
    pub const NONE: Caps = Caps(0);
    /// Implements `AdditivePir`.
    pub const ADDITIVE: Caps = Caps(1);
    /// Implements `LinearAnswerPir`.
    pub const LINEAR_ANSWER: Caps = Caps(2);
    /// Sums of answers merge when all probes share a slot.
    pub const SAME_SLOT_MERGE: Caps = Caps(4);
    /// No client hint download.
    pub const HINTLESS: Caps = Caps(8);
    /// The client keeps mutable state between queries.
    pub const STATEFUL_CLIENT: Caps = Caps(16);
    /// Several non-colluding servers (simulated).
    pub const MULTI_SERVER: Caps = Caps(32);
    /// The client uploads client-specific evaluation keys once at setup; they live in `DB~`, never in `Public`
    /// (D144).
    pub const CLIENT_KEYS: Caps = Caps(64);

    /// True if every flag of `o` is set.
    #[must_use]
    pub const fn contains(self, o: Caps) -> bool {
        self.0 & o.0 == o.0
    }

    /// Flag union, usable in `const` context.
    #[must_use]
    pub const fn union(self, o: Caps) -> Caps {
        Caps(self.0 | o.0)
    }

    /// The flags of `self` that are not in `o`, usable in `const` context. A wrapper that overrides some flags
    /// keeps every other flag of the wrapped value, including ones added later:
    /// `inner.difference(mine).union(declared)`.
    #[must_use]
    pub const fn difference(self, o: Caps) -> Caps {
        Caps(self.0 & !o.0)
    }

    /// True if no flag is set.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }
}

impl BitOr for Caps {
    type Output = Caps;

    fn bitor(self, o: Caps) -> Caps {
        self.union(o)
    }
}

impl BitOrAssign for Caps {
    fn bitor_assign(&mut self, o: Caps) {
        *self = self.union(o);
    }
}

/// The CSV `profile` column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Profile {
    /// The verbatim reference kernel.
    Reference,
    /// The faster, separately reported kernel.
    Fast,
}

/// A security claim reported next to a PIR (`bits` of `assumption`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SecurityClaim {
    /// Claimed bits.
    pub bits: f64,
    /// The assumption, e.g. `"LWE"`.
    pub assumption: &'static str,
}

/// Catalogue metadata. `caps` is cross-checked by typed instantiation, so a flag cannot lie (D33).
#[derive(Clone, Debug)]
pub struct PirInfo {
    /// Catalogue id, e.g. `frodo`.
    pub id: &'static str,
    /// Citation key.
    pub citation: &'static str,
    /// Capability flags.
    pub caps: Caps,
    /// Number of servers.
    pub servers: u8,
    /// Kernel profile.
    pub profile: Profile,
    /// Security claim, if any.
    pub security: Option<SecurityClaim>,
}

/// The key-value store a construction is planned for: `m` pairs of `value_bytes`-byte values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StoreShape {
    /// Number of pairs `m`.
    pub m: u64,
    /// Bytes per value.
    pub value_bytes: u32,
}

/// The four reductions. Catalogue ids: `generic | partite | homomorphic | linear` (never `gen`, reserved in 2024).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ConstructionKind {
    /// Sigma_gen (Thm 1).
    Generic,
    /// Sigma_part (Thm 2).
    Partite,
    /// Sigma_hom (Thm 3).
    Homomorphic,
    /// Sigma_lane (Thm 4).
    Linear,
}

/// Whether one PIR answer can hold several records; pp-free, so `HomomorphicReduction::new` can use it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum AlignmentHint {
    /// Each answer holds exactly one record.
    OneRecordPerAnswer,
    /// An answer may pack several records (conservative default).
    MayPack,
}

/// Provenance of a bound. `Proven` carries the paper label of the claim.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Basis {
    /// Proven; the paper label.
    Proven(&'static str),
    /// Derived from a proven bound.
    Derived,
    /// Measured.
    Empirical,
}

/// Where a plan's numbers come from (distinct from [`Basis`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum PlanBasis {
    /// Closed-form or modelled numbers.
    Model,
    /// Numbers from a placement fit.
    Fitted,
}

/// `delta_R` and `xi_R` of Eq. (rdb-correct): the adapter's present-key and absent-key error terms.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AdapterBounds {
    /// `delta_R`.
    pub log2_delta: Log2Prob,
    /// `xi_R`.
    pub log2_xi: Log2Prob,
    /// Provenance.
    pub basis: Basis,
}

/// Analytic adapter plan (no `Encode`). Pre-setup bounds and costs are composed from plans alone (D30).
///
/// `pp_R` payload bytes = `seed_bytes + map_bytes` (`map_bytes` is the client map that only KPIR-index keeps, quoted in the caption of the final paper's Table III); `aux_bytes` is
/// server-only.
#[derive(Clone, Debug, PartialEq)]
pub struct AdapterPlan {
    /// Probes per key.
    pub d: u32,
    /// Cells of each part.
    pub parts: Vec<u64>,
    /// Elements per cell.
    pub cell_width: u32,
    /// `N / m`.
    pub expansion: f64,
    /// `delta_R`, `xi_R`.
    pub bounds: AdapterBounds,
    /// Hash seeds and integers in `pp_R`.
    pub seed_bytes: u64,
    /// The part of `pp_R` that grows with the store (PLA segments, MPHF).
    pub map_bytes: u64,
    /// Server-only auxiliary bytes.
    pub aux_bytes: u64,
    /// Model or fitted.
    pub basis: PlanBasis,
    /// The window `(S, tau, d)` for windowed adapters, so `Interleave::plan` can size the parts before setup;
    /// `None` means an equal split.
    pub window: Option<Window>,
}

/// Analytic plan of a linear adapter.
#[derive(Clone, Debug, PartialEq)]
pub struct LinearPlan {
    /// Rows `rho`.
    pub rows: u32,
    /// Lanes `L`.
    pub lanes: u32,
    /// Elements per cell.
    pub cell_width: u32,
    /// `rho * L / m`.
    pub expansion: f64,
    /// `delta_R`, `xi_R`.
    pub bounds: AdapterBounds,
    /// Hash seeds and integers in `pp_R`.
    pub seed_bytes: u64,
    /// The part of `pp_R` that grows with the store.
    pub map_bytes: u64,
    /// Server-only auxiliary bytes.
    pub aux_bytes: u64,
    /// Model or fitted.
    pub basis: PlanBasis,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caps_and_sizes() {
        let c = Caps::ADDITIVE | Caps::LINEAR_ANSWER;
        assert!(c.contains(Caps::ADDITIVE) && !c.contains(Caps::HINTLESS) && Caps::NONE.is_empty());
        let mut d = Caps::NONE;
        d |= Caps::HINTLESS;
        assert!(d.contains(Caps::HINTLESS));
        // `difference` drops exactly the named flags and keeps the rest, and ignores flags that are not set
        let e = (Caps::ADDITIVE | Caps::HINTLESS | Caps::MULTI_SERVER)
            .difference(Caps::ADDITIVE | Caps::LINEAR_ANSWER);
        assert_eq!(e, Caps::HINTLESS | Caps::MULTI_SERVER);
        assert_eq!(c.difference(c), Caps::NONE);
        assert_eq!(c.difference(Caps::NONE), c);
        let s = Sizes {
            query: 1,
            answer: 2,
            ..Default::default()
        };
        let t: Sizes = [s, s, s].into_iter().sum();
        assert_eq!((t.query, t.answer, t.hint), (3, 6, 0));
        // D144: `upload` adds like the other fields and `CLIENT_KEYS` is a flag of its own.
        let u = Sizes {
            upload: 8,
            ..Default::default()
        };
        let t: Sizes = [u, u, s].into_iter().sum();
        assert_eq!((t.upload, t.query), (16, 1));
        assert_eq!(Sizes::default().upload, 0);
        let k = Caps::CLIENT_KEYS | Caps::HINTLESS;
        assert!(k.contains(Caps::CLIENT_KEYS) && !Caps::ADDITIVE.contains(Caps::CLIENT_KEYS));
        assert_eq!(k.difference(Caps::HINTLESS), Caps::CLIENT_KEYS);
    }

    #[test]
    fn plain_structs_build_with_literals() {
        // D73: no #[non_exhaustive] on plain data, so plugin crates can use literals and `..Default::default()`.
        let _ = Work {
            macs: 1,
            ..Default::default()
        };
        let _ = SecurityClaim {
            bits: 128.0,
            assumption: "LWE",
        };
    }
}
