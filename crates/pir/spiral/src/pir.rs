//! `SpiralPir`: Spiral (SpiralPack, Menon and Wu, S&P 2022) as a client-keyed [`IndexPir`] (D144).
//!
//! Ported from `ibff-spiral`'s `backend.rs`, which implements the additive trait of the ibff repository; this
//! one implements `IndexPir` only, with the key model of D144: `setup` draws the client's secret key from `rng`
//! into `ClientPriv`, generates the evaluation keys (`PublicParameters`) and stores them in `DB~` next to the
//! preprocessed database. `Public` holds the configuration, the shape and a seed-derived salt, and nothing that
//! depends on the client's key.

use keyword_pir_core::rand_core::CryptoRng;
use keyword_pir_core::{
    BoundForm, BuildCtx, Caps, CellArray, DbShape, Error, IndexPir, Limits, Log2Prob, PirBounds,
    PirInfo, PirSetup, PlainSpace, Plan, Profile, Result, SecurityClaim, Sizes, Work,
};

use crate::db::SpiralDb;
use crate::layout::{self, Layout};
use crate::noise::{self, Model};
use crate::params::{SpiralConfig, SpiralParams};
use crate::spiral::client::{Client, PublicParameters, Query};
use crate::spiral::params::Params;
use crate::spiral::server::{answer_partial, pack_and_encode};
use crate::wire::{PUBLIC_BYTES, SpiralAnswer, SpiralPublic, SpiralQuery, check_answer};

/// Label of the public salt seed (`ctx.seed().derive(SALT_LABEL)`): the one seed-derived value of `Public`.
pub const SALT_LABEL: &str = "spiral/salt";

/// Label of the bound `Plan.bounds.paper`: the paper-conservative estimator of `noise.rs` (`Model::Paper`: the
/// factor `d = 4096` restored in the key-switching terms, the GSW term scaled by `d * (5 sigma)^2`).
pub const PAPER_BOUND_LABEL: &str = "spiral-paper";

/// Label of the bound `Plan.bounds.alt`: the vendored Rust estimator with the `x32` allowance on the pre-switch
/// variance (`Model::Rust5b`). The plain Rust estimator omits the factor `d` the paper has and is not reported.
pub const RUST_BOUND_LABEL: &str = "spiral-rust-x32";

/// Spiral over `Z_{2^kappa}` for a template configuration. A cell of `w` elements is one of the
/// `Lambda = floor(n^2 * 4096 / w)` slots of a Spiral item; see [`layout`](crate::layout).
///
/// The template's `dim0` is the largest first dimension and its `nu2` the fold dimension of a large database;
/// a database of `N` cells gets `items = ceil(N / Lambda)` items, `nu2 = min(nu2, ceil(log2 items))` and
/// `dim0 = ceil(items / 2^nu2)` real first-dimension rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpiralPir {
    config: SpiralConfig,
    limits: Limits,
    space: PlainSpace,
}

impl SpiralPir {
    /// A Spiral PIR for the template `config` (see the type docs), with the default allocation limit
    /// (`Limits::DEFAULT`, 8 GiB of preprocessed database).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidParams`] when `config` is out of range ([`SpiralConfig::validate`]).
    pub fn new(config: SpiralConfig) -> Result<Self> {
        config.validate()?;
        Ok(SpiralPir {
            config,
            limits: Limits::DEFAULT,
            space: PlainSpace::pow2(config.kappa)?,
        })
    }

    /// The smallest set the conformance suites use: `n = 1`, `kappa = 8`, gadgets 15/3/7/15, `q2` of 22 bits,
    /// databases of up to `128 * 4` items. Both failure bounds are below `2^-60` at every
    /// shape it serves (`tests/bounds.rs` pins the values). **Not a deployment set.**
    #[must_use]
    pub fn tiny() -> Self {
        crate::presets::tiny()
    }

    /// The same PIR with another allocation limit for the preprocessed database (in `u32` words).
    #[must_use]
    pub fn with_limits(mut self, limits: Limits) -> Self {
        self.limits = limits;
        self
    }

    /// The template configuration.
    #[must_use]
    pub fn config(&self) -> &SpiralConfig {
        &self.config
    }

    fn resolve(&self, space: PlainSpace, cells: u64, width: u32) -> Result<Layout> {
        Layout::resolve(&self.config, &self.limits, space, cells, width)
    }

    /// The layout a `Public` describes, after checking that it was made for this PIR.
    fn layout_of(&self, pp: &SpiralPublic) -> Result<Layout> {
        if pp.config != self.config {
            return Err(Error::Mismatch {
                what: "spiral configuration of the public parameters",
            });
        }
        self.resolve(self.space, pp.cells, pp.width)
    }

    fn plan_of(l: &Layout) -> Result<Plan> {
        let cfg = &l.cfg;
        let delta = |m: Model| Log2Prob::new(noise::log2_failure(cfg, 1, m));
        let form = |label: &'static str, m: Model| {
            let d = delta(m)?;
            Ok::<_, Error>(BoundForm {
                label,
                delta: d,
                delta_lin: d,
            })
        };
        let db_words = layout::db_words(cfg);
        Ok(Plan {
            sizes: Sizes {
                query: layout::query_bytes(),
                answer: layout::response_bytes(cfg),
                partial: 0,
                hint: 0,
                public: PUBLIC_BYTES,
                client_resident: layout::client_secret_bytes(cfg),
                server_resident: db_words
                    .saturating_mul(8)
                    .saturating_add(layout::stored_key_bytes(cfg)),
                upload: layout::setup_bytes(cfg),
            },
            work: Work {
                // One multiply-add per `u64` word of the preprocessed database (the two CRT residues of a
                // coefficient share a word); `cells_processed` counts the padding of the shape.
                macs: db_words,
                cells_processed: layout::built_items(cfg).saturating_mul(u64::from(l.lambda)),
            },
            bounds: PirBounds {
                paper: form(PAPER_BOUND_LABEL, Model::Paper)?,
                alt: Some(form(RUST_BOUND_LABEL, Model::Rust5b)?),
            },
            arrangement: l.arrangement(),
        })
    }
}

/// Does a vendored parameter object describe the configuration `cfg` (as built)?
fn params_match(p: &Params, cfg: &SpiralConfig) -> bool {
    p.n == cfg.n as usize
        && p.pt_modulus == 1u64 << cfg.kappa
        && p.dim0 == cfg.dim0 as usize
        && p.db_dim_2 == cfg.nu2 as usize
        && p.t_gsw == cfg.t_gsw as usize
        && p.t_conv == cfg.t_conv as usize
        && p.t_exp_left == cfg.t_exp_left as usize
        && p.t_exp_right == cfg.t_exp_right as usize
        && p.q2_bits == u64::from(cfg.q2_bits)
        && p.instances == 1
}

/// `cpriv`: the client's secret keys (a vendored `Client`). Its matrices are wiped on drop and `Debug` prints
/// no key material.
pub struct SpiralClient {
    inner: Client,
}

impl std::fmt::Debug for SpiralClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SpiralClient(..)")
    }
}

impl SpiralClient {
    /// Bytes of secret-key matrices held (`Sizes::client_resident`).
    #[must_use]
    pub fn resident_bytes(&self) -> u64 {
        self.inner.resident_bytes()
    }
}

/// `DB~`: the preprocessed database and the client's evaluation keys, uploaded once at setup.
pub struct SpiralServerDb {
    db: SpiralDb,
    keys: PublicParameters,
}

impl std::fmt::Debug for SpiralServerDb {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SpiralServerDb")
            .field("rows", &self.db.rows())
            .field("width", &self.db.width())
            .finish_non_exhaustive()
    }
}

impl SpiralServerDb {
    /// Bytes stored: the preprocessed database and the evaluation keys (`Sizes::server_resident`).
    #[must_use]
    pub fn resident_bytes(&self) -> u64 {
        let k = &self.keys;
        let words: usize = [
            &k.v_packing,
            &k.v_expansion_left,
            &k.v_expansion_right,
            &k.v_conversion,
        ]
        .iter()
        .flat_map(|v| v.iter())
        .map(|m| m.data.len())
        .sum();
        self.db.bytes() + layout::SEED_BYTES + words as u64 * 8
    }

    /// The evaluation keys in their seed-compressed form: the bytes the client uploaded.
    #[must_use]
    pub fn upload_bytes(&self) -> Vec<u8> {
        self.keys.serialize()
    }
}

/// `st`: the slot to read back. Single use; `Debug` hides the queried cell.
pub struct SpiralState {
    index: u64,
    slot: u32,
}

impl std::fmt::Debug for SpiralState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SpiralState(..)")
    }
}

impl IndexPir for SpiralPir {
    type Public = SpiralPublic;
    type ClientPriv = SpiralClient;
    type ServerDb = SpiralServerDb;
    type Query = SpiralQuery;
    type QueryState = SpiralState;
    type Answer = SpiralAnswer;

    fn info(&self) -> PirInfo {
        PirInfo {
            id: "spiral",
            citation: "menon2022spiral",
            caps: Caps::HINTLESS.union(Caps::CLIENT_KEYS),
            servers: 1,
            profile: Profile::Reference,
            // P10 and P14: the lattice of every configuration is `params::LATTICE` (d = 4096), 244.8 bits by the full
            // lattice estimator, above the 128 of the yardstick (`reports/S0-security.md` 5.1, row
            // `v_sp_ii_d4096_sp256`). The claim is the yardstick, not the estimate.
            security: Some(SecurityClaim {
                bits: 128.0,
                assumption: "RLWE d=4096, lattice-estimator 7d59f86 full (MATZOV) 244.8 bits (P10)",
            }),
        }
    }

    fn plain_space(&self) -> PlainSpace {
        self.space
    }

    fn plan(&self, shape: &DbShape) -> Result<Plan> {
        Self::plan_of(&self.resolve(shape.space, shape.cells, shape.width)?)
    }

    fn plan_for(&self, pp: &SpiralPublic) -> Result<Plan> {
        Self::plan_of(&self.layout_of(pp)?)
    }

    fn setup<R: CryptoRng + ?Sized>(
        &self,
        db: CellArray,
        ctx: &mut BuildCtx,
        rng: &mut R,
    ) -> Result<PirSetup<Self>> {
        let l = self.resolve(db.space(), db.len(), db.width())?;
        // The caller's ceiling for this build, next to the one of the PIR (`with_limits`).
        ctx.limits().check(
            "spiral database",
            layout::db_words(&l.cfg).saturating_mul(2),
        )?;
        let params = SpiralParams::with_limits(l.cfg, self.limits)?;
        let matrix = db.into_matrix(l.lambda)?;
        let sdb = SpiralDb::from_records(&params, &matrix)?;
        // D144: the secret key comes from `rng` alone (S2); the evaluation keys derive from it and are
        // stored in `DB~`, never in `Public`.
        let mut client = Client::init(params.vendored());
        let keys = client.generate_keys(rng);
        let salt_seed = ctx.seed().derive(SALT_LABEL);
        let salt = u64::from_le_bytes(salt_seed.as_bytes()[..8].try_into().unwrap_or([0; 8]));
        Ok(PirSetup {
            public: SpiralPublic {
                config: self.config,
                cells: l.cells,
                width: l.width,
                salt,
            },
            client: SpiralClient { inner: client },
            server: SpiralServerDb { db: sdb, keys },
        })
    }

    fn query<R: CryptoRng + ?Sized>(
        &self,
        pp: &SpiralPublic,
        cpriv: &mut SpiralClient,
        index: u64,
        rng: &mut R,
    ) -> Result<(SpiralQuery, SpiralState)> {
        let l = self.layout_of(pp)?;
        let arrangement = l.arrangement();
        let (item, slot) = arrangement.locate(index)?;
        if !params_match(cpriv.inner.params(), &l.cfg) {
            return Err(Error::Mismatch {
                what: "client key of another parameter set",
            });
        }
        let q: Query = cpriv.inner.generate_query(item as usize, rng)?;
        Ok((
            SpiralQuery {
                bytes: q.serialize(),
            },
            SpiralState { index, slot },
        ))
    }

    fn answer(
        &self,
        pp: &SpiralPublic,
        db: &SpiralServerDb,
        query: &SpiralQuery,
    ) -> Result<SpiralAnswer> {
        let l = self.layout_of(pp)?;
        let params = db.db.vendored_params();
        if !params_match(params, &l.cfg) {
            return Err(Error::Mismatch {
                what: "database of another parameter set",
            });
        }
        // `SpiralQuery` is only built by `query` or by its checked `Wire::decode`: right length, every
        // coefficient below q.
        let q = Query::deserialize(params, &query.bytes)?;
        let partial = answer_partial(params, &db.keys, &q, db.db.words())?;
        let bytes = pack_and_encode(params, &db.keys, &partial)?;
        Ok(SpiralAnswer { bytes })
    }

    fn recover(
        &self,
        pp: &SpiralPublic,
        cpriv: &mut SpiralClient,
        state: SpiralState,
        answer: &SpiralAnswer,
    ) -> Result<Vec<u16>> {
        let l = self.layout_of(pp)?;
        let arrangement = l.arrangement();
        if state.index >= arrangement.cells() || state.slot >= l.lambda {
            return Err(Error::IndexOutOfRange {
                what: "spiral query state cell",
                index: state.index,
                bound: arrangement.cells(),
            });
        }
        if !params_match(cpriv.inner.params(), &l.cfg) {
            return Err(Error::Mismatch {
                what: "client key of another parameter set",
            });
        }
        check_answer(&l.cfg, &answer.bytes)?;
        let item = cpriv.inner.decode_response_raw(&answer.bytes)?;
        let w = l.width as usize;
        let lo = state.slot as usize * w;
        let coeffs = item.data.get(lo..lo + w).ok_or(Error::ShapeMismatch {
            what: "decoded item",
            expected: (lo + w) as u64,
            got: item.data.len() as u64,
        })?;
        coeffs
            .iter()
            .map(|&c| {
                u16::try_from(c).map_err(|_| Error::ValueOutOfRange {
                    what: "decoded coefficient",
                    value: c,
                    modulus: 1 << 16,
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The five secret matrices are zero after `wipe`, which `Drop` calls.
    #[test]
    fn wipe_zeroizes_the_secret_matrices() {
        use keyword_pir_core::rand_core::SeedableRng;
        let pir = SpiralPir::tiny();
        let l = Layout::resolve(pir.config(), &pir.limits, pir.space, 1, 3).unwrap();
        let params = SpiralParams::new(l.cfg).unwrap();
        let mut client = Client::init(params.vendored());
        let _ = client.generate_keys(&mut rand_chacha::ChaCha20Rng::seed_from_u64(5));
        assert!(client.get_sk_gsw().data.iter().any(|&c| c != 0));
        assert!(client.get_sk_reg().data.iter().any(|&c| c != 0));
        assert_eq!(client.resident_bytes(), layout::client_secret_bytes(&l.cfg));
        client.wipe();
        assert!(client.get_sk_gsw().data.iter().all(|&c| c == 0));
        assert!(client.get_sk_reg().data.iter().all(|&c| c == 0));
        assert_eq!(client.resident_bytes(), 0);
    }

    #[test]
    fn debug_prints_no_key_material() {
        use keyword_pir_core::rand_core::SeedableRng;
        let pir = SpiralPir::tiny();
        let mut rng = rand_chacha::ChaCha20Rng::seed_from_u64(1);
        let db = CellArray::zeros(pir.plain_space(), 3, 4).unwrap();
        let s = pir
            .setup(
                db,
                &mut BuildCtx::new(keyword_pir_core::Seed::from_u64(1)),
                &mut rng,
            )
            .unwrap();
        assert_eq!(format!("{:?}", s.client), "SpiralClient(..)");
        assert!(!format!("{:?}", s.server).contains("keys"));
        assert_eq!(format!("{s:?}"), "PirSetup { .. }");
    }
}
