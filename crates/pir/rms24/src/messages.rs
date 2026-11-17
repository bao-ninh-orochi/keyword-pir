// PORTED-FROM: keewoolee/rms24-plinko-spec pir/rms24/messages.py @ 864051e4ffa53b41d2988714829f703370722f92 (Apache-2.0)
// Changed: the dataclasses `Query` and `Response` are Rust structs that implement `Wire` (`wire_struct!`); `offsets`
// are `u16` (the block size is at most 2^16) and the entries are byte vectors. Read access goes through accessors.
// `EntryUpdate` is not ported (database updates are not part of the framework: `IndexPir` has no update call).

//! Message types for the RMS24 PIR scheme.
use keyword_pir_core::wire_struct;

/// Query from client to server.
///
/// The query specifies two subsets of blocks via a bitmask. Each subset contains exactly `num_blocks / 2` blocks.
/// The server computes XOR parities for both subsets without knowing which contains the real query.
///
/// - `mask`: bitmask where bit `k` (bit `k % 8` of byte `k / 8`) indicates block `k`'s subset assignment. Bit
///   `k = 1` means block `k` is in subset 0.
/// - `offsets`: shared offset array of length `num_blocks / 2`. The `i`-th block in each subset uses `offsets[i]`
///   to select an entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Query {
    pub(crate) mask: Vec<u8>,
    pub(crate) offsets: Vec<u16>,
}
wire_struct!(Query { mask, offsets });

impl Query {
    /// `num_blocks` bits packed into bytes, little-endian bit order.
    #[must_use]
    pub fn mask(&self) -> &[u8] {
        &self.mask
    }

    /// `num_blocks / 2` offsets shared by both subsets.
    #[must_use]
    pub fn offsets(&self) -> &[u16] {
        &self.offsets
    }
}

/// Response from server to client: the XOR parities of the entries in each subset.
///
/// - `parity_0`: XOR of the entries in subset 0.
/// - `parity_1`: XOR of the entries in subset 1.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Response {
    pub(crate) parity_0: Vec<u8>,
    pub(crate) parity_1: Vec<u8>,
}
wire_struct!(Response { parity_0, parity_1 });

impl Response {
    /// XOR of the entries in subset 0.
    #[must_use]
    pub fn parity_0(&self) -> &[u8] {
        &self.parity_0
    }

    /// XOR of the entries in subset 1.
    #[must_use]
    pub fn parity_1(&self) -> &[u8] {
        &self.parity_1
    }
}
