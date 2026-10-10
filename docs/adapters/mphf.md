# Adapter `mphf` (crate `keyword-pir-mphf`)

A minimal perfect hash function over 64-bit key digests places the `m` stored keys in `[m]` with no slack; the cell
is the payload `fp(k) || v`. `d = 1`, expansion exactly 1 (Liang et al.'s layout). The function ships in `Public`.

## Expression and parameters

```
mphf{algo=phast|fmph,f=<bits>}
```

| Parameter | Meaning |
|---|---|
| `algo` | `phast`: `ph::phast::Function` (PHast, 8-bit seeds), the default. `fmph`: `ph::fmph::GOFunction` (FMPHGO, 16-bit groups, 4-bit seeds) |
| `f` | fingerprint bits, `1..=64` |

`ph` 0.11.0 is used with default features off and a fixed seeded hasher (a splitmix64-style mixer over the 64-bit
digest), so the serialized function does not depend on the compiler, the platform or `DefaultHasher`.

## Layout and hashing

- Digest `D(k) = hash_u64("mphf/digest", seed, 0, k)` with the attempt seed
  `ctx.seed().derive_indexed("mphf/attempt", a)`. A duplicate digest (probability about `m^2 / 2^65`) moves to the
  next attempt (at most 16, then `Error::Build`). Exact duplicate keys are rejected first with `InvalidParams`.
- Position = `MPHF(D(k))`; the build checks that it is a bijection onto `[m]`. The cell at the position holds
  `fp(k) || v` with `fp` from the seed `seed.derive("mphf/fingerprint")`.
- A key outside the stored set maps to some cell (reduced modulo `m`) and passes the fingerprint check with
  probability `2^-f`.
- `m = 0` is `InvalidParams`: there is nothing to build a function over.
- `Public` wire form: algorithm (u8), `m` (u64), seed (32), codec (16), byte count (u64), the serialized function.
  `payload_len = 57 + map_bytes`; `encoded_len` adds the 8-byte count.
- The build is single-threaded in every profile and ignores `ctx.threads()`: output bytes are identical at
  `threads = 1` and `threads = 4` (law A5, tested). `ph`'s multi-threaded builders are not used.

## Capabilities

`Adapter`, `Partite` (d = 1), `Windowed` and `UnitWindowed` (`S = m`, `tau = 1`, `d = 1`), `PickDecode`
(`candidate_slots = 1`), `SumDecode` (coefficient `[1]`; `check` compares the fingerprint in constant time) and
`Mergeable` (vacuous at d = 1).

## Bounds

`delta_R = 0` (exact on the stored keys), `xi_R = 2^-f`, both `Derived`.

## Plan and measured size

`parts = [m]`, `cell_width = w`, `expansion = 1.0`, `seed_bytes = 57`, `map_bytes = ceil(bits_per_key * m / 8)` with
2.12 bits per key (PHast) or 2.16 (FMPHGO), `aux_bytes = 0`, `PlanBasis::Model`. After a build,
`MphfPublic::map_bytes()` is the measured size and the `bits_per_key` metric of `EncodeReport` reports it.

| `m` | PHast bits/key | FMPHGO bits/key |
|---|---|---|
| 2 000 | 2.76 | 2.25 |
| 20 000 | 2.36 | 2.18 |
| 50 000 | 2.24 | 2.16 |
| 10^6 (design 05 section 6, measured there with `ph`'s default hasher; not re-measured here) | 2.117 | 2.160 |

Small `m` pays a fixed header and the small last levels, so the plan under-states the size below roughly 10^5 keys
(up to 30 % at `m = 2000`); the built value is exact.

## RecSplit gap (paper note N5)

Liang et al. report 1.56 to 1.8 bits per key (195 to 225 kB at `m = 10^6`) with RecSplit. No RecSplit
implementation exists on crates.io and a port (about 500 lines) is not planned. With PHast the `Public` of the
framework's `liang-mphf` rows is about 265 kB at `m = 10^6`, 0.4 to 0.5 bits per key above RecSplit; the paper
must state this gap and keep citing RecSplit's figures as literature, not as framework output. FMPHGO is smaller
to build but larger (2.16 bits per key).

## Corrupt `Public`

`ph` reads untrusted bytes without validation: a lying length allocates without bound or panics, and its
evaluators use `unsafe` unchecked reads that are sound only for a self-consistent stream. `MphfPublic::decode`
therefore:

1. checks the claimed function length against the bytes that remain and against `2 m + 1024` bytes (honest
   functions take about `0.3 m`);
2. parses the exact byte layout `ph` writes for the configurations in use (`validate.rs`): every count must fit the
   remaining bytes, the PHast seed size must be 8, the FMPHGO group and seed sizes must be 16 and 4, no FMPHGO level
   may be empty, and every index a PHast level can form into the unassigned array must lie inside it;
3. only then hands the bytes to `ph::read`, inside `catch_unwind`, and rejects the whole `Public` on any error.

`Mphf::encode` runs the same check on what it built (a degenerate tiny function that a client would reject makes
the attempt fail and reseeds).

Evaluation is also guarded. `ph::phast::Function::get` ends in `unreachable!()` for a key whose bucket has seed 0 on
every level, which an honest function can do for an *absent* key (rare: no case in the tests up to 150 000 absent
keys on functions of 5, 40 and 400 keys). `Eval::position` catches that panic (and any other panic inside `ph`) and
maps the key to cell 0.

What remains, by design:

- A stream that passes validation but is not the honest function evaluates to a position in range. The PIR then
  returns another cell and the fingerprint check rejects it (probability `2^-f` of a false accept): wrong answers,
  not memory errors. The test `corrupt_memory_safety` flips every bit of the serialized function with
  `debug_assertions` on (which turn `ph`'s and `bitm`'s unchecked reads into assertions) and requires no panic other
  than the known `unreachable!`.
- `catch_unwind` prints the panic message through the process panic hook and does not catch an abort, so a build
  with `panic = "abort"` loses the guard. The allocations `ph` makes are bounded by the validated length.
- The panic message of a caught `unreachable!` reaches stderr.
