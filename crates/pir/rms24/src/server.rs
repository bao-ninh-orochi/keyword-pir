// PORTED-FROM: keewoolee/rms24-plinko-spec pir/rms24/server.py @ 864051e4ffa53b41d2988714829f703370722f92 (Apache-2.0)
// Changed: the database is one flat byte buffer of packed entries (`entry_size` bytes each), padded with zero entries
// to `num_blocks * block_size`; `Server::new` returns a typed error on a size mismatch instead of padding a list.
// `answer` answers one query (the spec answers a list) and validates the untrusted query first: mask length, zero
// padding bits, exactly `num_blocks / 2` bits set, `num_blocks / 2` offsets, every offset below `block_size`; the
// spec indexes the database with unchecked values. `update_entries` is not ported (no update call in the framework).

//! Server implementation for RMS24 single-server PIR.
//!
//! The server's role is simple:
//! 1. Store the database
//! 2. Stream the database to clients during the offline phase
//! 3. Answer online queries by computing XOR parities of requested subsets
use crate::messages::{Query, Response};
use crate::params::Params;
use crate::utils::xor_bytes;
use keyword_pir_core::{Error, Result};

/// PIR server for the single-server RMS24 scheme.
///
/// The server holds the database and answers queries without learning which entry the client is interested in.
#[derive(Clone, Debug)]
pub struct Server {
    params: Params,
    database: Vec<u8>,
}

impl Server {
    /// Initialize the server with the database: `num_entries` packed entries of `entry_size` bytes, in order.
    /// The database is padded to its full size (`num_blocks * block_size` entries) with zero entries.
    pub fn new(mut database: Vec<u8>, params: Params) -> Result<Server> {
        let entry_size = params.entry_size();
        let expected = u64_len(params.num_entries(), entry_size)?;
        if database.len() != expected {
            return Err(Error::ShapeMismatch {
                what: "rms24 database bytes",
                expected: expected as u64,
                got: database.len() as u64,
            });
        }
        let full_size = u64_len(params.padded_entries(), entry_size)?;
        database.resize(full_size, 0);
        Ok(Server { params, database })
    }

    /// The parameters the server was built with.
    #[must_use]
    pub fn params(&self) -> &Params {
        &self.params
    }

    /// Bytes held (the padded database).
    #[must_use]
    pub fn resident_bytes(&self) -> u64 {
        self.database.len() as u64
    }

    /// Stream the database entry by entry (index 0, 1, 2, ...), padding included.
    ///
    /// Used during the client's offline phase for hint generation.
    pub fn stream_database(&self) -> impl Iterator<Item = &[u8]> {
        self.database.chunks_exact(self.params.entry_size())
    }

    /// Answer a query by computing the XOR parities of its two subsets.
    pub fn answer(&self, query: &Query) -> Result<Response> {
        let num_blocks = self.params.num_blocks() as usize;
        let block_size = self.params.block_size();
        let entry_size = self.params.entry_size();
        let half = num_blocks / 2;

        // The query is untrusted: check it before it indexes anything.
        if query.mask.len() != num_blocks.div_ceil(8) {
            return Err(Error::ShapeMismatch {
                what: "rms24 query mask bytes",
                expected: num_blocks.div_ceil(8) as u64,
                got: query.mask.len() as u64,
            });
        }
        let mut ones = 0usize;
        for block in 0..num_blocks {
            ones += usize::from(bit(&query.mask, block));
        }
        let stray_bits = query
            .mask
            .iter()
            .map(|b| b.count_ones() as usize)
            .sum::<usize>()
            - ones;
        if stray_bits != 0 {
            return Err(Error::Wire {
                what: "rms24 query mask has bits beyond num_blocks",
            });
        }
        if ones != half {
            return Err(Error::ShapeMismatch {
                what: "rms24 query subset size",
                expected: half as u64,
                got: ones as u64,
            });
        }
        if query.offsets.len() != half {
            return Err(Error::ShapeMismatch {
                what: "rms24 query offsets",
                expected: half as u64,
                got: query.offsets.len() as u64,
            });
        }
        if let Some(&bad) = query.offsets.iter().find(|&&o| u32::from(o) >= block_size) {
            return Err(Error::ValueOutOfRange {
                what: "rms24 query offset",
                value: u64::from(bad),
                modulus: u64::from(block_size),
            });
        }
        let full_size = u64_len(self.params.padded_entries(), entry_size)?;
        if self.database.len() != full_size {
            return Err(Error::Invariant {
                what: "rms24 database length differs from its parameters",
            });
        }

        // OPT: Each query iterates over all blocks independently. Could batch across queries.
        let mut parity_0 = vec![0u8; entry_size];
        let mut parity_1 = vec![0u8; entry_size];
        let (mut idx_0, mut idx_1) = (0usize, 0usize);
        for block in 0..num_blocks {
            if bit(&query.mask, block) {
                // Block is in subset_0
                xor_bytes(
                    &mut parity_0,
                    self.entry(block, usize::from(query.offsets[idx_0])),
                );
                idx_0 += 1;
            } else {
                // Block is in subset_1
                xor_bytes(
                    &mut parity_1,
                    self.entry(block, usize::from(query.offsets[idx_1])),
                );
                idx_1 += 1;
            }
        }
        Ok(Response { parity_0, parity_1 })
    }

    /// The entry at `block * block_size + offset` (both validated by `answer`).
    fn entry(&self, block: usize, offset: usize) -> &[u8] {
        let entry_size = self.params.entry_size();
        let at = (block * self.params.block_size() as usize + offset) * entry_size;
        &self.database[at..at + entry_size]
    }
}

/// Bit `k` of a little-endian bit mask.
fn bit(mask: &[u8], k: usize) -> bool {
    (mask[k / 8] >> (k % 8)) & 1 == 1
}

/// `entries * entry_size` as a `usize`, or `TooLarge`.
fn u64_len(entries: u64, entry_size: usize) -> Result<usize> {
    entries
        .checked_mul(entry_size as u64)
        .and_then(|b| usize::try_from(b).ok())
        .ok_or(Error::TooLarge {
            what: "rms24 database bytes",
            words: entries.saturating_mul(entry_size as u64),
            max: u64::MAX,
        })
}
