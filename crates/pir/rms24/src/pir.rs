//! `Rms24Pir`: the `IndexPir` wrapper around the ported RMS24 client and server.
use crate::client::{Client, QueryState, resident_bytes_of};
use crate::messages::{Query, Response};
use crate::pack::{entry_bytes, pack_cell, unpack_cell};
use crate::params::Params;
use crate::server::Server;
use keyword_pir_core::num::usize_of;
use keyword_pir_core::rand_core::CryptoRng;
use keyword_pir_core::{
    BoundForm, BuildCtx, Caps, CellArray, DbShape, Error, IndexPir, Limits, Log2Prob, MatrixShape,
    PirBounds, PirInfo, PirSetup, PlainSpace, Plan, Profile, Result, SecurityClaim, Sizes, Work,
    wire_struct,
};

/// Label of the public instance salt (`ctx.seed().derive(SALT_LABEL)`).
pub const SALT_LABEL: &str = "rms24/salt";

/// Payload bytes of [`Rms24Public`]: cells 8, width 4, kappa 4, security_param 4, block_size 4,
/// num_backup_hints 4, salt 8.
const PUBLIC_BYTES: u64 = 36;

/// `pp`: the shape of the database, the scheme parameters, and a seed-dependent salt. Self-describing.
///
/// The salt is a public instance tag derived from the build seed. It is not used by the protocol: it exists so that
/// the public parameters depend on the seed, as law I3 of the conformance suite requires. Nothing secret is
/// here: the PRF key and the hints live in the client only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rms24Public {
    cells: u64,
    width: u32,
    kappa: u32,
    security_param: u32,
    block_size: u32,
    num_backup_hints: u32,
    salt: u64,
}
wire_struct!(Rms24Public {
    cells,
    width,
    kappa,
    security_param,
    block_size,
    num_backup_hints,
    salt
});

/// The RMS24 single-server index PIR over `Z_{2^kappa}`.
///
/// Parameters: the statistical parameter `lambda` (default [`Rms24Pir::DEFAULT_LAMBDA`], 178), and optionally the
/// block size and the number of backup hints (the query budget). Defaults: `block_size = ceil(sqrt(N))` rounded up
/// to a power of 2 (the spec), `num_backup_hints = ceil(lambda * block_size / 2)` (the paper, Sec. 3.4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rms24Pir {
    space: PlainSpace,
    security_param: u32,
    block_size: Option<u32>,
    num_backup_hints: Option<u32>,
}

impl Rms24Pir {
    /// The default statistical parameter: the smallest `lambda` whose per-query failure probability is at most
    /// `2^-TARGET_FAILURE_BITS` (ruling P8 as amended). The paper bounds the failure by `e^(-lambda / 2)` (Sec. 3.5,
    /// Lemma 1) and the exact `(1 - q)^(lambda B)` that `plan` reports is below it for every `N`, so
    /// `lambda >= 2 * 128 * ln 2 = 177.45`: 178. `2 * 128 * ln 2` is not an integer, so truncating and adding one is
    /// the ceiling (a test pins the derivation and that 177 does not reach the target).
    pub const DEFAULT_LAMBDA: u32 =
        (2.0 * TARGET_FAILURE_BITS as f64 * std::f64::consts::LN_2) as u32 + 1;

    /// The `lambda` of the paper's implementation (Sec. 4.1), runnable with [`Rms24Pir::with_lambda`]; its
    /// per-query failure is only about `2^-58`.
    pub const PAPER_IMPLEMENTATION_LAMBDA: u32 = 80;

    /// An RMS24 PIR over `Z_{2^kappa}` with the default `lambda`; `kappa` must be in `1..=16`, otherwise
    /// [`Error::InvalidParams`].
    pub fn new(kappa: u32) -> Result<Self> {
        if !(1..=16).contains(&kappa) {
            return Err(Error::invalid("rms24 kappa must be in 1..=16"));
        }
        Ok(Rms24Pir {
            space: PlainSpace::pow2(kappa)?,
            security_param: Self::DEFAULT_LAMBDA,
            block_size: None,
            num_backup_hints: None,
        })
    }

    /// The conformance configuration: `kappa = 8`, the default `lambda`, and a budget of 16 queries per offline phase
    /// (`with_backup_hints(16)`), so that the suites exercise the exhaustion path in a few queries.
    #[must_use]
    pub fn tiny() -> Self {
        Rms24Pir {
            space: PlainSpace::pow2(8).expect("kappa 8 is valid"),
            security_param: Self::DEFAULT_LAMBDA,
            block_size: None,
            num_backup_hints: Some(TINY_BUDGET),
        }
    }

    /// Use `lambda` (validated when a plan or a setup needs it): 80 is the paper's implementation, 128 the spec's
    /// default.
    #[must_use]
    pub fn with_lambda(mut self, lambda: u32) -> Self {
        self.security_param = lambda;
        self
    }

    /// Use a block size that is a power of two in `1..=2^16` (validated when a plan or a setup needs it).
    #[must_use]
    pub fn with_block_size(mut self, block_size: u32) -> Self {
        self.block_size = Some(block_size);
        self
    }

    /// Use `num_backup_hints` backup hints: the queries one offline phase supports.
    #[must_use]
    pub fn with_backup_hints(mut self, num_backup_hints: u32) -> Self {
        self.num_backup_hints = Some(num_backup_hints);
        self
    }

    /// The parameters for a database of `cells` cells of `width` elements, bounded by `limits`.
    fn params_for(
        &self,
        space: PlainSpace,
        cells: u64,
        width: u32,
        limits: &Limits,
    ) -> Result<Params> {
        if space != self.space {
            return Err(Error::Mismatch {
                what: "plaintext space",
            });
        }
        let entry = entry_size_of(width, space.kappa())?;
        let params = Params::new(
            cells,
            entry,
            self.security_param,
            self.block_size,
            self.num_backup_hints,
        )?;
        check_limits(&params, limits)?;
        Ok(params)
    }

    /// The parameters a `Public` describes (self-describing: nothing is read from `self` but `kappa`).
    fn params_of(&self, pp: &Rms24Public) -> Result<Params> {
        if pp.kappa != self.space.kappa() {
            return Err(Error::Mismatch {
                what: "plaintext space of the rms24 pp",
            });
        }
        let entry = entry_size_of(pp.width, pp.kappa)?;
        let params = Params::new(
            pp.cells,
            entry,
            pp.security_param,
            Some(pp.block_size),
            Some(pp.num_backup_hints),
        )?;
        check_limits(&params, &Limits::DEFAULT)?;
        Ok(params)
    }

    fn plan_of(&self, params: &Params, width: u32) -> Result<Plan> {
        let rows = u32::try_from(params.num_entries()).map_err(|_| Error::TooLarge {
            what: "rms24 rows",
            words: params.num_entries(),
            max: u64::from(u32::MAX),
        })?;
        let entry = params.entry_size() as u64;
        let nb = u64::from(params.num_blocks());
        let failure = log2_failure(params)?;
        Ok(Plan {
            sizes: Sizes {
                // mask: one bit per block; offsets: `u16` for the `num_blocks / 2` real-subset blocks.
                query: nb.div_ceil(8) + 2 * (nb / 2),
                // two parities of one entry each.
                answer: 2 * entry,
                partial: 0,
                // The offline download is the database itself, once: it is not part of `Public` (README).
                hint: 0,
                public: PUBLIC_BYTES,
                client_resident: resident_bytes_of(params),
                server_resident: params.padded_entries().saturating_mul(entry),
                // Nothing is uploaded: the key and the hints stay with the client (no `CLIENT_KEYS`).
                upload: 0,
            },
            work: Work {
                macs: 0,
                // One run of Answer XORs one entry per block.
                cells_processed: nb,
            },
            bounds: PirBounds {
                paper: BoundForm {
                    label: "statistical",
                    delta: failure,
                    delta_lin: failure,
                },
                alt: None,
            },
            arrangement: MatrixShape {
                rows,
                lanes: 1,
                width,
                space: self.space,
            },
        })
    }
}

/// The failure probability target of the default `lambda`, in bits.
const TARGET_FAILURE_BITS: u32 = 128;

/// Queries per offline phase of [`Rms24Pir::tiny`].
const TINY_BUDGET: u32 = 16;

/// Bytes of one packed cell as a `usize`.
fn entry_size_of(width: u32, kappa: u32) -> Result<usize> {
    let bytes = entry_bytes(width, kappa);
    usize_of(bytes, "rms24 entry bytes")
}

/// The padded database and the client's hint table are live together during setup: bound their sum (in `u32`
/// words) before anything allocates (ONR-005).
fn check_limits(params: &Params, limits: &Limits) -> Result<()> {
    let db = params
        .padded_entries()
        .saturating_mul(params.entry_size() as u64);
    let words = db
        .div_ceil(4)
        .saturating_add(resident_bytes_of(params).div_ceil(4));
    limits.check("rms24 database and hint table", words)
}

/// Per-query failure probability: no regular hint contains the queried index.
///
/// A regular hint contains a given index with probability `q = (nb + 2) / (2 nb B)` (`nb` blocks, block size `B`:
/// the block is selected with probability 1/2 and the offset matches with probability 1/B, or the extra index is
/// that very entry, which adds `1 / (nb B)`). The `lambda * B` regular hints are independent, so the client finds
/// none with probability `(1 - q)^(lambda B) <= e^(-lambda / 2)`, the bound of RMS24 Sec. 3.5 (Lemma 1). The exact
/// expression is reported. It is a union bound over queries from there on, and a failure can leak the index (the
/// paper's remark), so it is a privacy parameter too.
fn log2_failure(params: &Params) -> Result<Log2Prob> {
    let nb = f64::from(params.num_blocks());
    let b = f64::from(params.block_size());
    let q = (nb + 2.0) / (2.0 * nb * b);
    let ln_miss = (-q).ln_1p();
    Log2Prob::new(f64::from(params.num_reg_hints()) * ln_miss / std::f64::consts::LN_2)
}

impl IndexPir for Rms24Pir {
    type Public = Rms24Public;
    type ClientPriv = Client;
    type ServerDb = Server;
    type Query = Query;
    type QueryState = QueryState;
    type Answer = Response;

    fn info(&self) -> PirInfo {
        PirInfo {
            id: "rms24",
            citation: "RMS24: Ren, Mughees, Sun (CCS 2024)",
            caps: Caps::STATEFUL_CLIENT,
            servers: 1,
            profile: Profile::Reference,
            // Two parts: the PRF (SHAKE-256, 256-bit key) and the statistical per-query failure, a privacy
            // parameter, which is at most e^(-lambda/2) <= 2^-128 from `DEFAULT_LAMBDA` on, for every N (the exact
            // value of `plan` is below the paper's bound). Below that lambda there is no 128-bit claim.
            security: (self.security_param >= Self::DEFAULT_LAMBDA).then_some(SecurityClaim {
                bits: 128.0,
                assumption: "SHAKE-256 as a PRF (256-bit key) and per-query statistical failure <= 2^-128 (lambda >= 178, RMS24 Sec. 3.5)",
            }),
        }
    }

    fn plain_space(&self) -> PlainSpace {
        self.space
    }

    fn plan(&self, shape: &DbShape) -> Result<Plan> {
        let params = self.params_for(shape.space, shape.cells, shape.width, &Limits::DEFAULT)?;
        self.plan_of(&params, shape.width)
    }

    fn plan_for(&self, pp: &Rms24Public) -> Result<Plan> {
        let params = self.params_of(pp)?;
        self.plan_of(&params, pp.width)
    }

    fn setup<R: CryptoRng + ?Sized>(
        &self,
        db: CellArray,
        ctx: &mut BuildCtx,
        rng: &mut R,
    ) -> Result<PirSetup<Self>> {
        let params = self.params_for(db.space(), db.len(), db.width(), ctx.limits())?;
        let entry = params.entry_size();
        let kappa = self.space.kappa();
        let width = db.width() as usize;

        // Pack the cells (padding is added by `Server::new`).
        let padded = usize_of(
            params.padded_entries().saturating_mul(entry as u64),
            "rms24 padded database bytes",
        )?;
        let mut packed = Vec::with_capacity(padded);
        for cell in db.as_slice().chunks_exact(width) {
            let start = packed.len();
            packed.resize(start + entry, 0);
            pack_cell(cell, kappa, &mut packed[start..]);
        }
        let server = Server::new(packed, params.clone())?;

        // The offline phase of the single-server scheme: the client streams the database and keeps the hints.
        // The key and the extra indices come from `rng` only (S2); the seed never reaches the PRF.
        let mut client = Client::new(params.clone(), rng);
        client.generate_hints(server.stream_database(), rng, ctx.limits())?;

        let salt_seed = ctx.seed().derive(SALT_LABEL);
        let salt = u64::from_le_bytes(salt_seed.as_bytes()[..8].try_into().unwrap_or([0; 8]));
        let public = Rms24Public {
            cells: params.num_entries(),
            width: db.width(),
            kappa,
            security_param: params.security_param(),
            block_size: params.block_size(),
            num_backup_hints: params.num_backup_hints(),
            salt,
        };
        Ok(PirSetup {
            public,
            client,
            server,
        })
    }

    fn query<R: CryptoRng + ?Sized>(
        &self,
        pp: &Rms24Public,
        cpriv: &mut Client,
        index: u64,
        rng: &mut R,
    ) -> Result<(Query, QueryState)> {
        let params = self.params_of(pp)?;
        if cpriv.params() != &params {
            return Err(Error::Mismatch {
                what: "rms24 client of another instance",
            });
        }
        cpriv.query(index, rng)
    }

    fn answer(&self, pp: &Rms24Public, db: &Server, query: &Query) -> Result<Response> {
        let params = self.params_of(pp)?;
        if db.params() != &params {
            return Err(Error::Mismatch {
                what: "rms24 database of another instance",
            });
        }
        db.answer(query)
    }

    fn recover(
        &self,
        pp: &Rms24Public,
        cpriv: &mut Client,
        state: QueryState,
        answer: &Response,
    ) -> Result<Vec<u16>> {
        let params = self.params_of(pp)?;
        if cpriv.params() != &params {
            return Err(Error::Mismatch {
                what: "rms24 client of another instance",
            });
        }
        let entry = cpriv.recover(state, answer)?;
        Ok(unpack_cell(&entry, pp.width as usize, pp.kappa))
    }
}
