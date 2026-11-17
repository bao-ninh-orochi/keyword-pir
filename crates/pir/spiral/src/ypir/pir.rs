//! `YpirSp`: YPIR with a SimplePIR first pass (Menon and Wu, USENIX Security 2024, Sec. 4.3) as a stateless, hintless
//! [`IndexPir`].
//!
//! # Key model (P9)
//!
//! YPIR's query `a`-polynomials are the fixed public matrix `A` (the server precomputes `A^T DB`, the "silent
//! preprocessing"), so a client that kept one secret would give the server fresh samples of one RLWE instance with a
//! fixed `A` and the same `s` on every query. `YpirSp` is therefore **stateless**: every query draws a fresh secret
//! and fresh packing keys from the query `rng`, and the keys travel inside the query (their bytes are in
//! `Sizes.query`, as the paper's upload counts them). `ClientPriv` is `()`, the secret lives in the [`YpirSpState`]
//! until `recover`, there is no upload (`Sizes.upload = 0`), no `CLIENT_KEYS`; capability `HINTLESS` only.
//!
//! `Public` and `DB~` are pure functions of `(config, db, ctx.seed())`: `DB~` is the digit matrix and the offline
//! tables (the hint, the CDKS precomputation), `Public` holds the shape and the two public seeds, derived from the build
//! seed with [`SEED_A_LABEL`] and [`SEED_K_LABEL`].
//!
//! # Parameters
//!
//! The lattice is `ypir::params::YPIR_LATTICE` (one constant): the reference's constants (`d = 2048`,
//! `q = 268369921 * 249561089`, error width `6.4 sqrt(2 pi)`, `p = 2^14`) with **the paper's discrete Gaussian secret**
//! of the error's width instead of the reference code's sparse ternary one (P16): 131.50 bits by the full lattice
//! estimator (`docs/security/`), so `PirInfo.security` claims the 128-bit yardstick at this ring degree and `None` on the
//! tiny ring.
//! [`YpirSp::tiny`] is a ring of degree 128 for the conformance suites: **not a deployment set**.

use keyword_pir_core::rand_core::CryptoRng;
use keyword_pir_core::{
    BoundForm, BuildCtx, Caps, CellArray, DbShape, Error, IndexPir, Limits, Log2Prob, PirBounds,
    PirInfo, PirSetup, PlainSpace, Plan, Profile, Result, SecurityClaim, Sizes, Work,
};
use zeroize::Zeroize;

use crate::spiral::params::Params;
use crate::ypir::client::{YpirClient, pack_query};
use crate::ypir::layout::{
    PUBLIC_BYTES, YpirLayout, cell_of_row, choose_layout, key_words, row_digits,
};
use crate::ypir::modswitch::switched_len_for;
use crate::ypir::noise::YpirSpSchemeParams;
use crate::ypir::packing::Condensed;
use crate::ypir::params::{
    PT_MODULUS, T_EXP_LEFT, TINY_RING_DEGREE, YPIR_LATTICE, YpirSeeds, build_params, q_prime_1,
    q_prime_2_const,
};
use crate::ypir::server::{OfflinePrecomputedValues, YpirServer};
use crate::ypir::wire::{YpirSpAnswer, YpirSpPublic, YpirSpQuery};

/// Label of the seed of the query `a`-polynomials (`ctx.seed().derive(SEED_A_LABEL)`).
pub const SEED_A_LABEL: &str = "spiral/ypir-query-a";

/// Label of the seed of the `a`-parts of the packing keys (`ctx.seed().derive(SEED_K_LABEL)`).
pub const SEED_K_LABEL: &str = "spiral/ypir-key-a";

/// Label of the bound `Plan.bounds.paper`: Theorem 3.3 of the paper as the reference writes it, with the gadget digit
/// of the code (`2^19`) and `sigma^2` doubled (`noise::NOISE_MARGIN`, the measured spread), union-bounded over the digits one
/// cell reads.
pub const BOUND_LABEL: &str = "ypir-sp";

/// YPIR+SP over `Z_{2^kappa}`. A cell of `w` elements is `w kappa` bits packed tightly into a row of `c` instances
/// of `d` 14-bit digits (see [`layout`](crate::ypir::layout)).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YpirSp {
    degree: usize,
    limits: Limits,
    space: PlainSpace,
}

impl YpirSp {
    /// YPIR+SP at the lattice of `ypir::params::YPIR_LATTICE`, with the default allocation limit (`Limits::DEFAULT`,
    /// 8 GiB of server memory).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidParams`] when `kappa` is not in `1..=16`.
    pub fn new(kappa: u32) -> Result<Self> {
        Self::with_ring_degree(kappa, YPIR_LATTICE.ring_degree)
    }

    /// YPIR+SP on a ring of another degree (a power of two in `64..=4096`; the moduli are `1 mod 8192`). For the
    /// conformance and the layout tests: **no hardness is claimed** for any degree but the lattice's own.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidParams`] when `kappa` is not in `1..=16` or the degree is out of range.
    pub fn with_ring_degree(kappa: u32, degree: usize) -> Result<Self> {
        if !degree.is_power_of_two() || !(64..=4096).contains(&degree) {
            return Err(Error::invalid(
                "ypir: the ring degree must be a power of two in 64..=4096",
            ));
        }
        Ok(YpirSp {
            degree,
            limits: Limits::DEFAULT,
            space: PlainSpace::pow2(kappa)?,
        })
    }

    /// The conformance ring for any `kappa`: degree [`TINY_RING_DEGREE`] (128), so that a setup costs milliseconds.
    /// **Not a deployment set**: no hardness is claimed for the ring.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidParams`] when `kappa` is not in `1..=16`.
    pub fn tiny_ring(kappa: u32) -> Result<Self> {
        Self::with_ring_degree(kappa, TINY_RING_DEGREE)
    }

    /// The conformance set: `kappa = 9` on the ring of degree 128 ([`YpirSp::tiny_ring`]). **Not a deployment set.**
    #[must_use]
    pub fn tiny() -> Self {
        YpirSp {
            degree: TINY_RING_DEGREE,
            limits: Limits::DEFAULT,
            space: PlainSpace::pow2(9).unwrap_or_else(|_| unreachable!("kappa 9 is valid")),
        }
    }

    /// The same PIR with another allocation limit for the server (in `u32` words).
    #[must_use]
    pub fn with_limits(mut self, limits: Limits) -> Self {
        self.limits = limits;
        self
    }

    /// `kappa`.
    #[must_use]
    pub fn kappa(&self) -> u32 {
        self.space.kappa()
    }

    /// The ring degree `d`.
    #[must_use]
    pub fn ring_degree(&self) -> usize {
        self.degree
    }

    fn log2_d(&self) -> u32 {
        self.degree.trailing_zeros()
    }

    fn resolve(&self, space: PlainSpace, cells: u64, width: u32) -> Result<YpirLayout> {
        choose_layout(self.degree, self.kappa(), &self.limits, space, cells, width)
    }

    /// The layout a `Public` describes, after checking that it was made for this PIR.
    fn layout_of(&self, pp: &YpirSpPublic) -> Result<YpirLayout> {
        if pp.kappa != self.kappa() || pp.log2_d != self.log2_d() {
            return Err(Error::Mismatch {
                what: "ypir parameters of the public parameters",
            });
        }
        self.resolve(self.space, pp.cells, pp.width)
    }

    fn params_of(&self, l: &YpirLayout) -> Result<Params> {
        build_params(&l.shape(&self.limits)?, PT_MODULUS, T_EXP_LEFT)
    }

    fn plan_of(l: &YpirLayout) -> Result<Plan> {
        let a =
            YpirSpSchemeParams::from_ring(l.degree, T_EXP_LEFT, PT_MODULUS, l.rows_padded as usize);
        // one coefficient fails with `delta`; a cell reads `digits_touched` of them
        let delta = Log2Prob::new(a.log2_delta_margin())?.times(l.digits_touched());
        Ok(Plan {
            sizes: Sizes {
                query: l.query_bytes(),
                answer: l.answer_bytes(),
                partial: 0,
                hint: 0,
                public: PUBLIC_BYTES,
                // `ClientPriv` is `()`: the per-query secret is query state (as FrodoPIR's)
                client_resident: 0,
                server_resident: l.server_resident_bytes(),
                upload: 0,
            },
            work: Work {
                // the first pass: one multiply-add per digit of the padded matrix (two CRT limbs of one word)
                macs: l.rows_padded.saturating_mul(l.digits_per_row()),
                cells_processed: l.rows_padded.saturating_mul(u64::from(l.lanes)),
            },
            bounds: PirBounds {
                paper: BoundForm {
                    label: BOUND_LABEL,
                    delta,
                    delta_lin: delta,
                },
                alt: None,
            },
            arrangement: l.arrangement(),
        })
    }
}

/// `DB~`: the digit matrix and the silent preprocessing (the CDKS tables of every instance). Client independent.
pub struct YpirSpServerDb {
    server: YpirServer,
    offline: OfflinePrecomputedValues,
}

impl std::fmt::Debug for YpirSpServerDb {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("YpirSpServerDb")
            .field("rows", &self.server.shape().rows())
            .field("instances", &self.server.shape().instances())
            .finish_non_exhaustive()
    }
}

impl YpirSpServerDb {
    /// Bytes stored (`Sizes::server_resident`): the digit matrix and the offline tables.
    #[must_use]
    pub fn resident_bytes(&self) -> u64 {
        self.server.db_bytes() + self.offline.resident_bytes()
    }
}

/// `st`: the slot to read back and the secret of this query (wiped on drop). Single use; `Debug` hides everything.
pub struct YpirSpState {
    index: u64,
    slot: u32,
    secret: Vec<u64>,
}

impl Drop for YpirSpState {
    fn drop(&mut self) {
        self.secret.zeroize();
    }
}

impl std::fmt::Debug for YpirSpState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("YpirSpState(..)")
    }
}

impl IndexPir for YpirSp {
    type Public = YpirSpPublic;
    type ClientPriv = ();
    type ServerDb = YpirSpServerDb;
    type Query = YpirSpQuery;
    type QueryState = YpirSpState;
    type Answer = YpirSpAnswer;

    fn info(&self) -> PirInfo {
        PirInfo {
            id: "ypir",
            citation: "menon2024ypir",
            caps: Caps::HINTLESS,
            servers: 1,
            profile: Profile::Reference,
            // P16: the reference constants with the paper's Gaussian secret, 131.50 bits by the full estimator
            // (`docs/security/`, set `ypir_sp`). The tiny ring is a test instance: no claim.
            security: (self.degree == YPIR_LATTICE.ring_degree).then_some(SecurityClaim {
                bits: 128.0,
                assumption: "RLWE d=2048 Gaussian secret, lattice-estimator 7d59f86 full (MATZOV) 131.5 bits (D145)",
            }),
        }
    }

    fn plain_space(&self) -> PlainSpace {
        self.space
    }

    fn plan(&self, shape: &DbShape) -> Result<Plan> {
        Self::plan_of(&self.resolve(shape.space, shape.cells, shape.width)?)
    }

    fn plan_for(&self, pp: &YpirSpPublic) -> Result<Plan> {
        Self::plan_of(&self.layout_of(pp)?)
    }

    fn setup<R: CryptoRng + ?Sized>(
        &self,
        db: CellArray,
        ctx: &mut BuildCtx,
        _rng: &mut R,
    ) -> Result<PirSetup<Self>> {
        let l = self.resolve(db.space(), db.len(), db.width())?;
        // The caller's ceiling for this build, next to the one of the PIR (`with_limits`).
        ctx.limits()
            .check("ypir server", l.server_resident_bytes().div_ceil(4))?;
        let shape = l.shape(&self.limits)?;
        let params = build_params(&shape, PT_MODULUS, T_EXP_LEFT)?;

        // The digit matrix, column-major: digit `k` of row `r` at `k * rows_padded + r`.
        let rows_padded = shape.rows();
        let cols = shape.cols();
        let mut digits = vec![0u16; rows_padded * cols];
        for row in 0..u64::from(l.rows) {
            let d = row_digits(&l, db.as_slice(), row);
            for (k, v) in d.iter().enumerate() {
                digits[k * rows_padded + row as usize] = *v;
            }
        }
        let server = YpirServer::new(&params, &shape, digits)?;
        let seeds = YpirSeeds {
            a: *ctx.seed().derive(SEED_A_LABEL).as_bytes(),
            k: *ctx.seed().derive(SEED_K_LABEL).as_bytes(),
        };
        let offline = server.perform_offline_precomputation_with(&seeds)?;
        Ok(PirSetup {
            public: YpirSpPublic {
                kappa: self.kappa(),
                log2_d: self.log2_d(),
                cells: l.cells,
                width: l.width,
                seed_a: seeds.a,
                seed_k: seeds.k,
            },
            client: (),
            server: YpirSpServerDb { server, offline },
        })
    }

    fn client_init(&self, _pp: &YpirSpPublic) -> Result<()> {
        // nothing persists: every query draws its own secret and keys
        Ok(())
    }

    fn query<R: CryptoRng + ?Sized>(
        &self,
        pp: &YpirSpPublic,
        _cpriv: &mut (),
        index: u64,
        rng: &mut R,
    ) -> Result<(YpirSpQuery, YpirSpState)> {
        let l = self.layout_of(pp)?;
        let (row, slot) = l.arrangement().locate(index)?;
        let params = self.params_of(&l)?;
        // P9: a fresh secret and fresh keys per query, all from `rng`
        let client = YpirClient::new(&params, rng);
        let seeds = YpirSeeds {
            a: pp.seed_a,
            k: pp.seed_k,
        };
        let q = client.query_with(&seeds, row as usize, rng)?;
        let keys: Vec<u64> = q
            .pack_pub_params_row_1s
            .iter()
            .flat_map(|c| c.data.iter().copied())
            .collect();
        Ok((
            YpirSpQuery { b: q.b, keys },
            YpirSpState {
                index,
                slot,
                secret: client.secret_coefficients().to_vec(),
            },
        ))
    }

    fn answer(
        &self,
        pp: &YpirSpPublic,
        db: &YpirSpServerDb,
        query: &YpirSpQuery,
    ) -> Result<YpirSpAnswer> {
        let l = self.layout_of(pp)?;
        let shape = db.server.shape();
        if shape.degree() != l.degree
            || shape.rows() as u64 != l.rows_padded
            || shape.instances() as u64 != l.instances
        {
            return Err(Error::Mismatch {
                what: "database of another ypir shape",
            });
        }
        let params = db.server.params();
        // `YpirSpQuery` is only built by `query` or by its checked `Wire::decode` (values below their moduli); the
        // counts are the instance's, checked here
        if query.b.len() as u64 != l.rows_padded {
            return Err(Error::ShapeMismatch {
                what: "ypir query rows",
                expected: l.rows_padded,
                got: query.b.len() as u64,
            });
        }
        if query.keys.len() as u64 != key_words(l.degree) {
            return Err(Error::ShapeMismatch {
                what: "ypir query key words",
                expected: key_words(l.degree),
                got: query.keys.len() as u64,
            });
        }
        let per_key = T_EXP_LEFT * l.degree;
        let keys: Vec<Condensed> = query
            .keys
            .chunks_exact(per_key)
            .map(|c| Condensed {
                rows: 1,
                cols: T_EXP_LEFT,
                poly_len: l.degree,
                data: c.to_vec(),
            })
            .collect();
        let packed = pack_query(params, &query.b);
        let cts = db
            .server
            .perform_online_computation_simplepir(&packed, &db.offline, &keys)?;
        Ok(YpirSpAnswer {
            bytes: cts.concat(),
        })
    }

    fn recover(
        &self,
        pp: &YpirSpPublic,
        _cpriv: &mut (),
        state: YpirSpState,
        answer: &YpirSpAnswer,
    ) -> Result<Vec<u16>> {
        let l = self.layout_of(pp)?;
        if state.index >= l.cells {
            return Err(Error::IndexOutOfRange {
                what: "ypir query state cell",
                index: state.index,
                bound: l.cells,
            });
        }
        if state.slot >= l.lanes {
            return Err(Error::IndexOutOfRange {
                what: "ypir query state slot",
                index: u64::from(state.slot),
                bound: u64::from(l.lanes),
            });
        }
        if answer.bytes.len() as u64 != l.answer_bytes() {
            return Err(Error::ShapeMismatch {
                what: "ypir answer",
                expected: l.answer_bytes(),
                got: answer.bytes.len() as u64,
            });
        }
        let params = self.params_of(&l)?;
        let client = YpirClient::from_secret_coefficients(&params, &state.secret)?;
        let ct_len = switched_len_for(l.degree, q_prime_1(), q_prime_2_const());
        let cts: Vec<Vec<u8>> = answer
            .bytes
            .chunks_exact(ct_len)
            .map(<[u8]>::to_vec)
            .collect();
        let digits = client.decode_response(&cts)?;
        Ok(cell_of_row(&l, &digits, state.slot))
    }
}
