use crate::cells::{PlainSpace, QueryVector};
use crate::error::Result;
use crate::seed::Seed;
use crate::wire::Wire;

/// Outcome of inserting one item into a lane; `steps` is the elimination work (a statistic).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Insertion {
    /// The item is linearly independent of the lane; the lane now contains it.
    Accepted {
        /// Elimination steps spent.
        steps: u64,
    },
    /// The item is dependent; the lane is unchanged.
    Rejected {
        /// Elimination steps spent.
        steps: u64,
    },
}

/// Read access to the records placed in a lane, in acceptance order.
pub trait LaneRecords {
    /// Number of records.
    fn len(&self) -> usize;
    /// True if there are no records.
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// Elements per record (`w`).
    fn record_cells(&self) -> u32;
    /// The element space of the records (the solver needs `kappa`).
    fn space(&self) -> PlainSpace;
    /// Write record `pos` (acceptance order) into `out` (`record_cells()` elements).
    fn write_record(&self, pos: usize, out: &mut [u16]);
}

/// A lane structure under an any-lane placement (D25, D61; the paper defines none, Fig. 6 shows the placement): what one lane holds and how an item is
/// accepted, solved and queried. Laws T1-T4 are enforced by `lane_structure_conformance!`.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a lane structure",
    note = "implement `LaneStructure` (item, new_lane, try_insert, is_full, solve, query_of); the Ribbon is `RibbonLanes<W>`"
)]
pub trait LaneStructure: Send + Sync + 'static {
    /// Seeds and `beta`, shared by every lane.
    type Public: Wire + Clone + Send + Sync + 'static;
    /// What placement may see: a band. Never a payload or fingerprint.
    type Item: Clone + Send + Sync + 'static;
    /// Incremental state of one lane (pivot table).
    type Lane: Send + 'static;

    /// Name for expression spelling.
    fn name(&self) -> String;
    /// Derive the shared public parameters from a seed.
    fn derive_public(&self, seed: &Seed) -> Self::Public;
    /// `beta`: the minimum number of rows.
    fn min_rows(&self) -> u32;
    /// The item of a key at `rho` rows; hash only.
    fn item(&self, pp: &Self::Public, rho: u32, key: &[u8]) -> Self::Item;
    /// `x` = the band vector of an item.
    fn query_of(&self, item: &Self::Item) -> QueryVector;
    /// The public lane of a key; used by `HashLane` only.
    fn lane_hash(&self, pp: &Self::Public, key: &[u8], lanes: u32) -> u32;
    /// An empty lane of `rho` rows.
    fn new_lane(&self, rho: u32) -> Result<Self::Lane>;
    /// Memory one lane of `rho` rows holds, in `u32` words (the unit of [`crate::Limits`]); the placer checks the
    /// lanes it opens against its limit before calling [`LaneStructure::new_lane`]. The default is one word per
    /// row; a structure whose rows are wider overrides it (the Ribbon: `beta / 32` words).
    fn lane_words(&self, rho: u32) -> u64 {
        u64::from(rho)
    }
    /// True if the structure's public parameters `pp` are the ones this structure produces (for the Ribbon: its
    /// band width). A client calls it before it uses `pp`, so a `Public` of another structure gives a
    /// deterministic `None` instead of a wrong band (rule R1, pitfall P8). The default accepts every `pp`.
    fn check_public(&self, _pp: &Self::Public) -> bool {
        true
    }
    /// Try to add `item` (identified by `id`); [`Insertion::Rejected`] leaves `lane` unchanged.
    fn try_insert(&self, lane: &mut Self::Lane, item: &Self::Item, id: u32) -> Insertion;
    /// True if no further item can be accepted.
    fn is_full(&self, lane: &Self::Lane) -> bool;
    /// The `rho x w` solution for the accepted items (acceptance order). Derives its own free-row stream from `seed`
    /// (D60): there is no RNG argument.
    fn solve(
        &self,
        pp: &Self::Public,
        rho: u32,
        items: &[Self::Item],
        recs: &dyn LaneRecords,
        seed: &Seed,
    ) -> Result<Vec<u16>>;
}
