// PORTED-FROM: keewoolee/rms24-plinko-spec pir/rms24/client.py @ 864051e4ffa53b41d2988714829f703370722f92 (Apache-2.0)
// Changed: (1) randomness comes from the caller's `rng` (`Prf::new` draws the 32-byte key; the extra indices and the
// real-subset coin use it) instead of `secrets`; the key is drawn once in `Client::new` (the spec redraws it on every
// `generate_hints` call, which the framework runs once). (2) Hint storage keeps the spec's parallel arrays, with
// parities and backup high parities as flat byte buffers, and adds `ids`: the PRF hint id of each slot. The spec
// treats a hint whose cutoff collides at the boundary (`find_cutoff` returns 0) as an invalid slot and leaves it
// in the table; here `generate_hints` discards it and draws the next hint id, so the table always holds exactly
// `num_reg_hints` regular and `num_backup_hints` backup hints, and the query budget is exactly `num_backup_hints`.
// (3) The batch calls `query(indices)`, `extract`, `replenish_hints` become one `query(index)` and one
// `recover(state, response)` (extract and replenish for that query): the framework's `QueryState` is owned by the
// caller and may be recovered in any order, so the spec's `_query_states` list and its "previous batch not yet
// completed" check are gone. `recover` refreshes the consumed hint from a backup hint exactly as the spec's
// `replenish_hints`. (4) `RuntimeError`s become typed errors: no hint contains the index and the backup hints being
// used up are both `Error::Exhausted`; a query is refused up front once `num_backup_hints` queries are issued, so a
// recover never runs out of backups. (5) The query and answer validate their inputs (index range, response lengths).
// (6) `update_hints` and `remaining_queries` are not ported (no updates in the framework; the budget is
// `Client::remaining_queries` over `issued`). The offline phase checks the size of the hint table against `Limits`
// before allocating and that the stream holds exactly `num_blocks` blocks of `block_size` entries of `entry_size`
// bytes.

//! Client implementation for RMS24 single-server PIR.
//!
//! The client's role:
//! 1. Generate hints during the offline phase (streaming the database)
//! 2. Prepare queries that hide which entry is being accessed
//! 3. Extract results from server responses
//! 4. Replenish consumed hints using backup hints
use crate::messages::{Query, Response};
use crate::params::Params;
use crate::utils::{Prf, entries_to_blocks, find_cutoff, xor_bytes};
use keyword_pir_core::rand_core::CryptoRng;
use keyword_pir_core::{Error, Limits, Result};

/// Marks a hint without an extra index (`-1` in the spec). Every database index is below `u32::MAX` (`Params`).
pub(crate) const NO_EXTRA: u32 = u32::MAX;

/// Bytes of the PRF key.
pub(crate) const KEY_BYTES: u64 = 32;
/// Bytes of a hint besides its parity: id (`u32`), cutoff (`u64`), extra index (`u32`), flip flag (one byte).
pub(crate) const HINT_META_BYTES: u64 = 4 + 8 + 4 + 1;

/// Bytes the client keeps for `params` (the PRF key and the hint table), as `Client::resident_bytes` counts them.
pub(crate) fn resident_bytes_of(params: &Params) -> u64 {
    let entry = params.entry_size() as u64;
    let total = u64::from(params.num_total_hints());
    let backups = u64::from(params.num_backup_hints());
    KEY_BYTES
        .saturating_add(total.saturating_mul(entry.saturating_add(HINT_META_BYTES)))
        .saturating_add(backups.saturating_mul(entry))
}

/// Internal state from `query()` needed for `recover()`. Single use: `recover` consumes it.
#[derive(Debug)]
pub struct QueryState {
    queried_index: u64,
    hint_idx: usize,
    real_is_first: bool,
}

impl QueryState {
    /// The slot of the consumed hint (tests).
    #[cfg(test)]
    pub(crate) fn slot(&self) -> usize {
        self.hint_idx
    }
}

/// Hint storage using parallel arrays.
///
/// Slots `0..num_reg_hints` are regular hints; slots `num_reg_hints..num_total_hints` are backup hints. A slot is
/// the spec's `hint_idx`; `ids[slot]` is the hint id the PRF is called with (they differ only after a discarded
/// hint, see the header of this file).
#[derive(Default)]
pub(crate) struct HintState {
    pub(crate) ids: Vec<u32>,
    /// 0 = invalid/consumed.
    pub(crate) cutoffs: Vec<u64>,
    /// Extra entry index for each hint ([`NO_EXTRA`] = unset).
    pub(crate) extras: Vec<u32>,
    /// `entry_size` bytes per slot.
    pub(crate) parities: Vec<u8>,
    pub(crate) flips: Vec<bool>,
    /// `entry_size` bytes per backup hint.
    pub(crate) backup_parities_high: Vec<u8>,
    pub(crate) next_backup_idx: usize,
}

/// Redacted: the hints are the client's secret state.
impl std::fmt::Debug for HintState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HintState")
            .field("hints", &self.ids.len())
            .field("next_backup_idx", &self.next_backup_idx)
            .finish_non_exhaustive()
    }
}

/// PIR client for the single-server RMS24 scheme.
///
/// The client maintains hints that allow sublinear online queries. After `num_backup_hints` queries the offline
/// phase must be re-run: [`Error::Exhausted`].
#[derive(Debug)]
pub struct Client {
    params: Params,
    prf: Prf,
    pub(crate) hints: HintState,
    /// Queries issued so far (each consumes one backup hint when recovered).
    issued: u64,
}

impl Client {
    // -----------------------------------------------------------------------------------------------------
    // Initialization
    // -----------------------------------------------------------------------------------------------------

    /// A client with a fresh PRF key drawn from `rng`, before the offline phase.
    pub fn new<R: CryptoRng + ?Sized>(params: Params, rng: &mut R) -> Client {
        Client {
            params,
            prf: Prf::new(rng),
            hints: HintState::default(),
            issued: 0,
        }
    }

    /// The parameters of this client.
    #[must_use]
    pub fn params(&self) -> &Params {
        &self.params
    }

    /// Bytes held: the PRF key and the hint table (the quantity `Sizes::client_resident` plans).
    #[must_use]
    pub fn resident_bytes(&self) -> u64 {
        let h = &self.hints;
        KEY_BYTES
            + (h.ids.len() * 4
                + h.cutoffs.len() * 8
                + h.extras.len() * 4
                + h.flips.len()
                + h.parities.len()
                + h.backup_parities_high.len()) as u64
    }

    /// Queries still available before the offline phase must be re-run.
    #[must_use]
    pub fn remaining_queries(&self) -> u64 {
        u64::from(self.params.num_backup_hints()).saturating_sub(self.issued)
    }

    /// The PRF key (tests that look for it in a message).
    #[cfg(test)]
    pub(crate) fn prf(&self) -> &Prf {
        &self.prf
    }

    fn parity(&self, slot: usize) -> &[u8] {
        let e = self.params.entry_size();
        &self.hints.parities[slot * e..(slot + 1) * e]
    }

    // -----------------------------------------------------------------------------------------------------
    // Online phase
    // -----------------------------------------------------------------------------------------------------

    /// Check if the hint's subset contains `index`.
    fn hint_contains(&self, slot: usize, index: u64) -> bool {
        let h = &self.hints;
        let p = &self.params;
        let block = p.block_of(index);
        let offset = p.offset_in_block(index);

        // Check extra first (O(1))
        if u64::from(h.extras[slot]) == index {
            return true;
        }

        if self.prf.offset(h.ids[slot], block, p.block_size()) != offset {
            return false;
        }

        // Check if block is selected
        self.block_selected(slot, block)
    }

    /// Check if the block is selected by the hint (PRF < cutoff, or PRF >= cutoff if flipped).
    pub(crate) fn block_selected(&self, slot: usize, block: u32) -> bool {
        let h = &self.hints;
        let select_value = self
            .prf
            .select(h.ids[slot], block, self.params.select_output_bits());
        let cutoff = h.cutoffs[slot];
        if h.flips[slot] {
            select_value >= cutoff
        } else {
            select_value < cutoff
        }
    }

    // -----------------------------------------------------------------------------------------------------
    // Offline phase
    // -----------------------------------------------------------------------------------------------------

    /// Generate hints by streaming the database.
    ///
    /// `db_stream` yields each entry in order, padding included: exactly `num_blocks * block_size` entries of
    /// `entry_size` bytes. `rng` samples the extra indices of the regular hints.
    pub fn generate_hints<'a, R, I>(
        &mut self,
        db_stream: I,
        rng: &mut R,
        limits: &Limits,
    ) -> Result<()>
    where
        R: CryptoRng + ?Sized,
        I: Iterator<Item = &'a [u8]>,
    {
        let p = self.params.clone();
        let entry = p.entry_size();
        let num_blocks = p.num_blocks();
        let block_size = p.block_size();
        let bits = p.select_output_bits();
        let reg = p.num_reg_hints() as usize;
        let total = p.num_total_hints() as usize;
        let backups = p.num_backup_hints() as usize;

        // The whole table is allocated here, so it is bounded first (`Limits` counts `u32` words).
        limits.check("rms24 hint table", resident_bytes_of(&p).div_ceil(4))?;
        self.issued = 0;
        let h = &mut self.hints;
        *h = HintState {
            ids: vec![0; total],
            cutoffs: vec![0; total],
            extras: vec![NO_EXTRA; total], // NO_EXTRA = unset (0 is a valid index)
            parities: vec![0; total * entry],
            flips: vec![false; total],
            backup_parities_high: vec![0; backups * entry],
            next_backup_idx: reg,
        };

        // Phase 1: Build skeleton (cutoffs and extras)
        let half = (num_blocks / 2) as usize;
        let mut select_values = Vec::with_capacity(num_blocks as usize);
        let mut next_id: u32 = 0;
        let mut slot = 0usize;
        while slot < total {
            let hint_id = next_id;
            next_id = next_id.checked_add(1).ok_or(Error::Build {
                what: "rms24 hint ids",
                attempts: u32::MAX,
            })?;
            self.prf
                .select_vector(hint_id, num_blocks, bits, &mut select_values);
            let cutoff = find_cutoff(&select_values, half);
            if cutoff == 0 {
                // A collision at the boundary: the hint cannot split the blocks in halves (paper Sec. 4.1:
                // consider such a hint invalid and discard it). Take the next hint id.
                continue;
            }
            h.ids[slot] = hint_id;
            h.cutoffs[slot] = cutoff;

            if slot < reg {
                let block = loop {
                    let block = u32::try_from(below(rng, u64::from(num_blocks))).unwrap_or(0);
                    if self.prf.select(hint_id, block, bits) >= cutoff {
                        break block;
                    }
                };
                let offset = u32::try_from(below(rng, u64::from(block_size))).unwrap_or(0);
                h.extras[slot] =
                    u32::try_from(p.index_from_block_offset(block, offset)).map_err(|_| {
                        Error::Invariant {
                            what: "rms24 extra index beyond u32",
                        }
                    })?;
            }
            slot += 1;
        }

        // Phase 2: Stream database and accumulate parities
        // OPT: Hints are independent; could process concurrently.
        let mut blocks_seen = 0u32;
        for (block, block_entries) in entries_to_blocks(db_stream, block_size as usize).enumerate()
        {
            let block = u32::try_from(block).map_err(|_| Error::Invariant {
                what: "rms24 database stream has too many blocks",
            })?;
            if block >= num_blocks
                || block_entries.len() != block_size as usize
                || block_entries.iter().any(|e| e.len() != entry)
            {
                return Err(Error::ShapeMismatch {
                    what: "rms24 database stream",
                    expected: p.padded_entries(),
                    got: u64::from(block) * u64::from(block_size) + block_entries.len() as u64,
                });
            }
            blocks_seen += 1;
            for slot in 0..total {
                let hint_id = h.ids[slot];
                let cutoff = h.cutoffs[slot];

                let select_value = self.prf.select(hint_id, block, bits);
                let picked_offset = self.prf.offset(hint_id, block, block_size);
                let value = block_entries[picked_offset as usize];
                let is_selected = select_value < cutoff;

                if slot < reg {
                    if is_selected {
                        xor_bytes(&mut h.parities[slot * entry..(slot + 1) * entry], value);
                    } else if block == p.block_of(u64::from(h.extras[slot])) {
                        let extra_offset = p.offset_in_block(u64::from(h.extras[slot]));
                        xor_bytes(
                            &mut h.parities[slot * entry..(slot + 1) * entry],
                            block_entries[extra_offset as usize],
                        );
                    }
                } else if is_selected {
                    xor_bytes(&mut h.parities[slot * entry..(slot + 1) * entry], value);
                } else {
                    let backup_idx = slot - reg;
                    xor_bytes(
                        &mut h.backup_parities_high[backup_idx * entry..(backup_idx + 1) * entry],
                        value,
                    );
                }
            }
        }
        if blocks_seen != num_blocks {
            return Err(Error::ShapeMismatch {
                what: "rms24 database stream blocks",
                expected: u64::from(num_blocks),
                got: u64::from(blocks_seen),
            });
        }
        Ok(())
    }

    /// Build a query for the given hint and queried index; `real_is_first` says which subset is the real one.
    fn build_query(&self, slot: usize, queried_index: u64, real_is_first: bool) -> Result<Query> {
        let h = &self.hints;
        let p = &self.params;
        let num_blocks = p.num_blocks();
        let extra = h.extras[slot];
        if extra == NO_EXTRA {
            return Err(Error::Invariant {
                what: "rms24 hint without an extra index",
            });
        }
        let queried_block = p.block_of(queried_index);
        let extra_block = p.block_of(u64::from(extra));
        let extra_offset = p.offset_in_block(u64::from(extra));

        let mut mask = vec![0u8; (num_blocks as usize).div_ceil(8)];
        let mut offsets = Vec::with_capacity((num_blocks / 2) as usize);

        for block in 0..num_blocks {
            let is_real = if block == queried_block {
                false
            } else {
                self.block_selected(slot, block) || block == extra_block
            };

            if is_real {
                let offset = if block == extra_block {
                    extra_offset
                } else {
                    self.prf.offset(h.ids[slot], block, p.block_size())
                };
                // `offset < block_size <= 2^16` (`Params`).
                offsets.push(u16::try_from(offset).map_err(|_| Error::Invariant {
                    what: "rms24 offset beyond u16",
                })?);
            }

            if is_real == real_is_first {
                mask[(block / 8) as usize] |= 1 << (block % 8);
            }
        }
        Ok(Query { mask, offsets })
    }

    /// Prepare the query for `index`: find a hint containing it, build the query that hides it among a dummy
    /// subset, and consume the hint.
    pub fn query<R: CryptoRng + ?Sized>(
        &mut self,
        index: u64,
        rng: &mut R,
    ) -> Result<(Query, QueryState)> {
        if self.hints.cutoffs.is_empty() {
            return Err(Error::Invariant {
                what: "rms24 query before the offline phase",
            });
        }
        if index >= self.params.num_entries() {
            return Err(Error::IndexOutOfRange {
                what: "cell",
                index,
                bound: self.params.num_entries(),
            });
        }
        if self.issued >= u64::from(self.params.num_backup_hints()) {
            return Err(Error::Exhausted {
                what: "rms24 backup hints: re-run the offline phase",
            });
        }

        let found = (0..self.hints.next_backup_idx)
            .find(|&slot| self.hints.cutoffs[slot] != 0 && self.hint_contains(slot, index));
        let Some(slot) = found else {
            return Err(Error::Exhausted {
                what: "rms24 hints: no unconsumed hint contains the index",
            });
        };

        let real_is_first = below(rng, 2) == 0; // SEC: random subset assignment
        let query = self.build_query(slot, index, real_is_first)?;
        self.hints.cutoffs[slot] = 0; // Mark consumed after building the query
        self.issued += 1;
        Ok((
            query,
            QueryState {
                queried_index: index,
                hint_idx: slot,
                real_is_first,
            },
        ))
    }

    /// Extract the queried entry from the server's response and replenish the consumed hint from a backup hint.
    #[allow(clippy::needless_pass_by_value)] // single use: the state moves in, so it cannot be recovered twice
    pub fn recover(&mut self, state: QueryState, response: &Response) -> Result<Vec<u8>> {
        let QueryState {
            queried_index,
            hint_idx,
            real_is_first,
        } = state;
        let entry_size = self.params.entry_size();
        for (what, parity) in [
            ("rms24 response parity 0", &response.parity_0),
            ("rms24 response parity 1", &response.parity_1),
        ] {
            if parity.len() != entry_size {
                return Err(Error::ShapeMismatch {
                    what,
                    expected: entry_size as u64,
                    got: parity.len() as u64,
                });
            }
        }
        let total = self.params.num_total_hints() as usize;
        let reg = self.params.num_reg_hints() as usize;
        if hint_idx >= total || self.hints.cutoffs.len() != total {
            return Err(Error::Mismatch {
                what: "rms24 query state of another client",
            });
        }

        // Extract
        let real_parity = if real_is_first {
            &response.parity_0
        } else {
            &response.parity_1
        };
        let mut queried_entry = real_parity.clone();
        xor_bytes(&mut queried_entry, self.parity(hint_idx));

        // Replenish. Find next valid backup (used hint already marked consumed in query())
        let mut backup_slot = self.hints.next_backup_idx;
        while backup_slot < total && self.hints.cutoffs[backup_slot] == 0 {
            backup_slot += 1;
        }
        if backup_slot >= total {
            return Err(Error::Exhausted {
                what: "rms24 backup hints: re-run the offline phase",
            });
        }

        // Check which half of the backup contains the queried entry
        let queried_block = self.params.block_of(queried_index);
        let select_value = self.prf.select(
            self.hints.ids[backup_slot],
            queried_block,
            self.params.select_output_bits(),
        );
        let cutoff = self.hints.cutoffs[backup_slot];
        let backup_idx = backup_slot - reg;
        let (mut parity, flip) = if select_value >= cutoff {
            (self.parity(backup_slot).to_vec(), false)
        } else {
            let high = &self.hints.backup_parities_high
                [backup_idx * entry_size..(backup_idx + 1) * entry_size];
            (high.to_vec(), true)
        };
        xor_bytes(&mut parity, &queried_entry);

        let extra = u32::try_from(queried_index).map_err(|_| Error::Invariant {
            what: "rms24 queried index beyond u32",
        })?;
        let h = &mut self.hints;
        h.next_backup_idx = backup_slot + 1;
        h.extras[backup_slot] = extra;
        h.parities[backup_slot * entry_size..(backup_slot + 1) * entry_size]
            .copy_from_slice(&parity);
        h.flips[backup_slot] = flip;
        Ok(queried_entry)
    }
}

/// A uniform value in `[0, n)` by rejection (the spec's `secrets.randbelow`); `n >= 1`.
fn below<R: CryptoRng + ?Sized>(rng: &mut R, n: u64) -> u64 {
    let n = n.max(1);
    let zone = u64::MAX - u64::MAX % n;
    loop {
        let x = rng.next_u64();
        if x < zone {
            return x % n;
        }
    }
}
