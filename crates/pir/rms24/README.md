# keyword-pir-rms24

`Rms24Pir`: the single-server variant of RMS24, a client-preprocessing index PIR. It implements `IndexPir` and nothing
else (no `AdditivePir`, no `LinearAnswerPir`), with `Caps::STATEFUL_CLIENT`. It is ported from the Apache-2.0 Python
spec `keewoolee/rms24-plinko-spec` (`pir/rms24/` @ 864051e, see `NOTICE.md`); the scheme is Ren, Mughees, Sun, "Simple
and Practical Amortized Sublinear Private Information Retrieval using Dummy Subsets", ACM CCS 2024 (ePrint 2023/1072).
Its assumption is a PRF (SHAKE-256 here), so it is post-quantum in the sense of the paper's symmetric-only argument.

## The scheme in the framework

The database is cut into `nb` blocks of `B` cells (the last block is padded with zero cells). A hint is a pseudorandom
subset of `nb / 2` blocks (one cell per block, at a PRF offset) plus one extra cell from an unselected block, with the
XOR of its cells. `setup` simulates the interactive offline phase: the client streams the database block by block and
keeps `lambda * B` regular hints and as many backup hints. A query for cell `i` picks a hint containing `i`, hides
`i` among a dummy subset of the same size, and sends a mask (which blocks are in subset 0) and `nb / 2` offsets shared
by both subsets. The server returns the XOR of the cells of each subset; the client XORs the real subset's parity with
its hint's parity and gets the cell. `recover` then refreshes the consumed hint from a backup hint (the cell just
recovered becomes its extra index), so the hint table keeps its distribution.

| Framework type | Content |
|---|---|
| `Public` (`Rms24Public`) | shape (`N`, `w`, `kappa`), `lambda`, `B`, number of backup hints, a seed-derived salt; 36 bytes, nothing secret |
| `ClientPriv` (`Rms24Client`) | the PRF key (32 bytes, from the setup `rng`) and the hint table |
| `ServerDb` (`Rms24Db`) | the packed, padded database (`DB~ = DB` plus padding); no client state |
| `Query` / `Answer` | mask and `u16` offsets / two parities of one packed cell each |

The salt in `Public` is not used by the protocol; it exists so that `Public` depends on the build seed (conformance
law I3). The PRF key and the extra indices come from the `rng` argument of `setup` only, never from `ctx.seed()`.

Cells are bit strings: a cell of `w` elements of `Z_{2^kappa}` is packed into `ceil(w * kappa / 8)` bytes (element 0
in the low bits) and parities are XOR, as the paper proves; `recover` unpacks to `w` elements. The packing is
XOR-linear (tested).

## Parameters and their sources

| Parameter | Value | Source |
|---|---|---|
| `lambda` (`security_param`) | 128 | the spec's default `params.py`; ruling P8 (the author asked for 128 bits; the paper says a failure can leak) |
| PRF | SHAKE-256 of `key ‖ label ‖ hint_id ‖ block` (`u32` little endian), 32-byte key | spec `utils.py` (`PRF`); the `shake` crate, `Shake256` |
| `B` (`block_size`) | `ceil(sqrt(N))` rounded up to a power of 2, at most `2^16` | spec `params.py`; the cap is ours (offsets are `u16`) |
| `nb` (`num_blocks`) | `ceil(N / B)`, made even | spec `params.py` |
| regular hints `M` | `lambda * B` | spec `params.py`; paper Sec. 3.4 (`lambda * sqrt(N)`) |
| backup hints `Q` | `M` by default (settable) | spec `params.py` (`num_backup_hints`) |
| select width | `bit_length(nb) + 8` bits | spec `params.py` (`select_output_bits`) |

The budget `Q` is exactly the number of queries one offline phase serves. The spec's default is `Q = lambda * B`, which
is twice the paper's `0.5 * lambda * sqrt(N)` at `B = sqrt(N)` (the spec stores a pair of parities per backup hint and
`lambda * B` of them; the paper stores `lambda * sqrt(N) / 2` pairs). We follow the spec; `with_backup_hints` sets another
budget.

**Hint ids.** The spec marks a hint whose cutoff collides at the median (probability below `2^-8`) as invalid and keeps
the dead slot; the paper (Sec. 4.1) says to discard it. Here the offline phase discards it and takes the next hint id,
so the table holds exactly `M` regular and `Q` backup hints and the budget is exactly `Q`, which the framework's
`stateful_budget` law needs.

## Sizes (bytes, asserted against the wire and the buffers)

With `e = ceil(w * kappa / 8)` the packed cell size and `M`, `Q`, `B`, `nb` as above:

| quantity | size |
|---|---|
| query | `ceil(nb / 8) + 2 * (nb / 2)` (mask + `u16` offsets; `encoded_len` adds two 8-byte counts) |
| answer | `2 e` (`encoded_len` adds two 8-byte counts) |
| public | 36 |
| hint | 0: the offline download is the database itself, once, and is not part of `Public` (below) |
| client resident | `32 + (M + Q) (e + 17) + Q e` (key; per hint: parity `e`, id 4, cutoff 8, extra index 4, flip 1; backup high parities) |
| server resident | `nb B e` (the padded database, `DB~`) |

**Offline phase.** `setup` makes the client stream the whole padded database once: `nb B e` bytes of download (the
`server_resident` figure, about `N e` bytes) and `3 (M + Q) nb` calls of SHAKE-256 (select values for the cutoffs, then
a select and an offset per hint and block), plus the discarded hints. The sizes above leave it out of `hint` and
`public` on purpose: it is a per-offline-phase cost, repeated every `Q` queries, that a reader of `Sizes` must add
by hand: amortized over the budget it is `nb B e / Q` bytes per query.

Server work: one run of `Answer` XORs one cell of each of `nb` blocks, `Work.cells_processed = nb`, no multiply-adds.

At `N = 10^6` cells, `kappa = 8`, `lambda = 128` (`B = 1024`, `nb = 978`, `M = Q = 131072`), from `plan`:

| cell | query | answer | client storage | server (padded DB) | queries per offline phase | per-query failure (log2) |
|---|---|---|---|---|---|---|
| 256 B (`w = 256`) | 1101 | 512 | 105 119 776 (105.1 MB) | 256 376 832 | 131 072 | -92.54 |
| 1024 B (`w = 1024`) | 1101 | 2048 | 407 109 664 (407.1 MB) | 1 025 507 328 | 131 072 | -92.54 |

## Correctness, privacy and the failure probability

`bounds.paper` is labelled `statistical` and is the per-query probability that no regular hint contains the queried
index. A hint contains a given index with probability `q = (nb + 2) / (2 nb B)` (the block is selected with
probability 1/2 and the offset matches with probability `1/B`, or the extra index is that cell), the `M = lambda B`
regular hints are independent, so the failure probability is `(1 - q)^(lambda B)`, which is below the paper's
`e^(-lambda / 2)` (Sec. 3.5, Lemma 1): `2^-92.54` at `lambda = 128`, `N = 10^6`. `delta_lin` is the same value.

The spec's docstring says "query failure probability about `2^-security_param`"; that is not what the paper proves, and
`lambda = 128` gives about `2^-92.5`, not `2^-128`. RMS24 notes that a correctness failure can leak the index, so the
failure probability is a privacy parameter too, and it is a union bound over the `Q` queries of an offline phase.
That is why `PirInfo.security` is `None`: `SecurityClaim` holds one number and one assumption, and a claim of 128
bits would overstate the statistical half. When no hint contains the index the query returns `Error::Exhausted`,
as for a used-up budget, and nothing is consumed.

## Budget and exhaustion

Each `query` counts against `Q` at the moment it is issued (a query that is never recovered still spent its hint),
so any number of outstanding queries can be recovered in any order. After `Q` queries, `query` returns
`Error::Exhausted` and no automatic re-run happens: the caller sets the PIR up again (a new offline phase, a new key).
`recover` refreshes the consumed hint from the next backup hint exactly as the spec's `replenish_hints`. A wrong
cell is never returned on exhaustion (the `stateful_budget` law, with `stateful = Q`, checks it).

## Tests

- `tests/conformance.rs`: `index_pir_conformance!` for `Rms24Pir::tiny()` (`kappa = 8`, `lambda = 128`, a budget of 16)
  with `stateful = 16`, and for the default budget with `stateful = 512` (the 7-cell database of the budget law has
  `B = 4`). The tier is capped at Small. One law is skipped, with its reason printed: `client_secrets_from_rng_only`
  requires the first queries of two clients set up from one advancing rng to be identical, which cannot hold for a
  client whose PRF key comes from the setup rng (ruling P8). `keyed_secrets_come_from_the_setup_rng` checks the
  keyed form instead (the same setup rng gives the same query, another setup rng another query, the build seed
  never decides it). It needs a lead decision: a keyed variant of that law for stateful PIRs.
- `src/protocol_tests.rs` (in the crate): known-answer PRF values from Python's `hashlib`, the stored parity of every
  regular and backup hint against a recomputation from the PRF, the refresh path (after each query every live hint
  still stores its subset's parity, both flip directions occur), repeated queries of one index served by promoted
  hints, hint replacement after boundary collisions, the budget and outstanding queries, malformed queries and
  responses, odd `kappa` and `w`, the plan against the real buffers.
- `tests/security_smoke.rs`: sanity checks, not proofs: the mask is uniform over the masks of weight `nb / 2` and the
  offsets are uniform for every index (Lemma 2 of the paper, chi-square), the distinguisher of the other crates
  with two negative controls that must be flagged, shape independence, and wire hardening.

## Not ported

The two-server variant; database updates (`update_entries`, `update_hints`, `EntryUpdate`); the keyword PIR layer and
the Plinko scheme of the spec; batched queries (`query([...])`: the framework queries one index at a time); the
automatic re-run of the offline phase; the authors' C++ code (no licence). `client_init` is `Unsupported`: the hints
cannot be rebuilt from `Public`. Secrets are not zeroized on drop.
