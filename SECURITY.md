# Security Policy

## Scope and status

This repository is the research artifact for the CSF 2027 paper "Aligning Probes
with Answers: Keyword PIR at the Cost of Index PIR". It has **not** been
independently audited and is not intended for production deployments handling real
user data.

## Threat model

- **In scope: an honest-but-curious server.** It runs every routine as specified
  but tries to learn the queried keyword from what it sees (the paper's game
  `QIND`). The schemes protect the **query**, not the database: like FrodoPIR and
  SimplePIR, a client may learn more than the value it asked for (in a LanePIR lane
  that does not hold its key, the band sum depends on the other keys of that lane).
  The public parameters reveal the shape (`rho`, `L`), as any index PIR reveals it.
- **Out of scope: a malicious server.** A server that deviates from the protocol can
  tamper with answers, and whether a recovery then fails can depend on the queried
  keyword (a selective-failure channel). The client checks a received `Public`
  against the PIR's own `Public` once, so a malformed `pp` cannot make query failures
  keyword-dependent (this hardens the `pp` channel only); the tampering of answers is
  not defended. A further check inside the LWE crate, that the `lanes` of a received `pp` agree with the shape policy,
  was tried and reverted: `setup_matrix` legitimately builds a `pp` whose arrangement ignores the policy (the linear
  reductions, for example LanePIR-F on a one-per-row FrodoPIR with `lanes = 4`), and `pp` does not record which path
  built it. The check of the compose layer (adapter geometry against the PIR `Public`, once, key-independent) stays
  the resolution of the `pp` channel (issue #113).
- **Out of scope: a malicious client, local observers, transport.** There is no
  transport layer (query, answer and hint objects are in-process Rust values or
  simple byte payloads), so authentication and transport security are out of scope.
- **The client's randomness must be fresh and secret.** A query is private only if
  its secret and error come from a fresh, unpredictable `rng`. The CLI and the bench
  derive client rngs from fixed seeds so that runs are reproducible; they are
  measurement tools, not clients. A generator that the server can recompute (a constant seed, the recipe's
  seed) lets it read the queried index off the query; a `Seed` is for the reproducible public setup only, and the
  routines that take an `rng` (`IndexPir::query`, `LinearAnswerPir::query_vector`, `KeywordPir::query`) document the
  same requirement.
- **Client-keyed PIRs (D144).** A PIR that declares `Caps::CLIENT_KEYS` (the RLWE PIRs of the papers) draws the client's
  secret key in `setup` from the `rng` argument and uploads its evaluation keys once, so they sit in `DB~`, never in
  `Public`. The rule above applies to that `rng` as well: a key the server can recompute (from the seed, say) breaks
  privacy for every query of the client. `Public` stays a function of `(config, db, seed)`; the keyed variants of the
  laws S1 and S2 check both. The upload is in `Sizes::upload`, and a keyed `ClientPriv` is not rebuilt from `pp`
  (`client_init` is `Unsupported`).
- **The master seed.** Every public and server-side value (the matrix `A`, the lane
  free rows, the solver seed) derives from the recipe's master seed, and every paper
  recipe uses a public label (`label:keyword-pir/<id>`). The paper assumes the seed
  of `A` is uniform and public, which this satisfies for an honest-but-curious
  server and for reproducibility; the "server-private" values (free rows, solver
  seed) are private only if a deployment uses a uniformly random, secret master
  seed. A deployment must not reuse a recipe's label seed.

## Lattice security estimates

The lattice PIRs claim 128 bits of security only for the parameters recorded in `docs/security/`: the minimum over all
attacks of the lattice estimator (malb/lattice-estimator at commit 7d59f86, default cost model) is at least 128, and the
shipped parameters give at least 128.5 (D145). The record covers the LWE problem only; it does not model circular or
key-dependent-message assumptions (the Respire and Spiral key-switching keys), noise, or side channels, and the estimator
itself is a model of the best known attacks, not a proof.

## Known limitations

- Setup is a trusted, offline, server-side computation; side channels in Setup
  (placement, solvers, hint computation) are out of scope.
- The reference profile is single-threaded and not constant-time hardened beyond
  what is stated in the crate documentation. The LWE ternary sampler (the FrodoPIR
  secret and error) is branch-free on the drawn value. **The discrete Gaussian
  sampler (the SimplePIR error) is not constant time**: it indexes a weight table
  by the candidate and branches on acceptance, so a co-located observer of caches
  or branch prediction could learn error coefficients; a constant-time sampler would
  change the RNG stream and every pinned known answer, so it is not done (D127). The
  keyword-to-lane selection and the pick decoders have not been audited for timing
  leaks.
- The LWE client wipes its secret, the negated secret, `s^T H`, the pre-rounding
  vector and the decoded vector on drop and prints none of them or the queried
  lane. The four reductions' client states hold the keyword copy and the key-derived
  position of Sigma_hom in `Zeroizing` and wipe them on drop, and every `Debug` of a
  state prints neither (`crates/compose/compose/tests/debug_redacted.rs` pins the types
  and the output). What the caller owns is not wiped: the keyword it passes in, the
  cells `recover` returns and a `Seed`. The testkit's `MockPir` is insecure by design
  (`INSECURE`) and the template PIR's state is a plain cell index: neither wipes anything.
- The MPHF adapter evaluates server-supplied bytes with `ph`, whose evaluators use
  `unsafe` unchecked reads that are sound only for a self-consistent stream. The
  adapter validates the bytes first and evaluates inside `catch_unwind`, which
  needs `panic = "unwind"`: with `panic = "abort"` the guard is lost. The message
  of a caught panic reaches stderr (`docs/adapters/mphf.md`, D92).
- A party that holds the array finds an absent key that decodes after about
  `2^f / L` evaluations of the fingerprint function; the failure bounds hold for a
  key chosen independently of the fingerprint.
- Statistical test seeds are fixed; passing tests are evidence of correctness at
  the tested sizes, not a proof. The security smoke tests are sanity checks, not
  proofs (`docs/testing.md`).

## Reporting a vulnerability

Please **do not open a public issue with details** of a security-relevant finding.
Use GitHub's private vulnerability reporting on this repository ("Security" ->
"Report a vulnerability") when it is offered. GitHub offers it for public
repositories; a private repository, or a copy of the artifact made for review, may
not have it. In that case open an issue that says only that you have a security
report and asks for a private channel, and give no details there. This file lists
no personal contact address on purpose.

## Supported versions

Pre-1.0: only the `main` branch receives fixes. Response and remediation are
best-effort; there is no SLA while the project is a paper artifact.
