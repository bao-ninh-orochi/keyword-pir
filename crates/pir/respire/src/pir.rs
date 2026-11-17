//! [`RespirePir`]: Respire as a client-keyed [`IndexPir`] (D144).
//!
//! # Protocol as the trait sees it
//!
//! - `setup` draws the client key (`s_encode`, `s_vec`, `s_small`) from the caller's `rng`, builds the evaluation
//!   keys with it (the vendored `Respire::setup`), preprocesses the database, and returns the key in [`RespireClient`]
//!   (`cpriv`), the evaluation keys and the processed database in [`RespireServer`] (`DB~`), and a small
//!   [`RespirePublic`] (`pp`). The evaluation keys are what the client uploads once; setup simulates that protocol
//!   (D144), so they are in `DB~` and never in `pp`, which is a function of the shape, the cell count and width, and
//!   the build seed only.
//! - `query` is the vendored `query_one`: two seeded RLWE encodings (the first-dimension one-hot, the fold and
//!   rotation bits). `answer` is `answer_one` (expansion, first dimension, fold, rotate, project) followed by
//!   `answer_compress_chunk` (vectorise, Compress). `recover` decrypts the compressed answer and reads the first `w`
//!   coefficients of the record.
//! - One record is one cell: a cell of `w <= D3` elements of `Z_p` sits in the first `w` coefficients of record
//!   `i`, the rest of the `D3` coefficients are zero. The processed database always holds `DIM1 * 2^nu2 * D1/D3`
//!   records (the shape's capacity); the cells beyond the array are zero records the server still processes, so
//!   `arrangement.rows` is the capacity and `Work::cells_processed` counts them. Only the first `N` records can be
//!   queried.
//!
//! # Sizes
//!
//! `Sizes::upload` is the length of [`RespireShape::encode_eval_keys`]: the evaluation keys as built, every matrix in
//! full, each coefficient at `ceil(log2 q)` bits. Respire's paper reports these keys with their uniform parts replaced
//! by PRG seeds (about half the size); neither the reference code nor the vendored scheme implements that, so this
//! PIR does not claim it. The query and the answer are the vendored size functions, with the two 32-byte seeds of the
//! query counted.
//!
//! # Not provided
//!
//! No `AdditivePir`: summing answers needs one key shared by the `d` partitions (`setup_group`, deferred, D144).
//! `client_init` is `Unsupported`: the key is not in `pp`.
use crate::db::RespireDb;
use crate::noise::{self, SumPoint};
use crate::params::{RespireConfig, ShapeInfo, check_shape};
use crate::presets::ToyShape;
use crate::shape::{
    RespireShape, answer_bytes, eval_key_bytes, eval_key_elems, query_bytes, shape_id,
};
use keyword_pir_core::num::u64_of;
use keyword_pir_core::rand_core::CryptoRng;
use keyword_pir_core::{
    BoundForm, BuildCtx, Caps, CellArray, DbShape, Error, IndexPir, Limits, Log2Prob, MatrixShape,
    PirBounds, PirInfo, PirSetup, PlainSpace, Plan, Profile, Result, SecurityClaim, Sizes, Wire,
    Work, wire_struct,
};
use std::marker::PhantomData;

/// Label of the public salt seed (`ctx.seed().derive(SALT)`).
const SALT: &str = "respire/salt";

/// Payload bytes of [`RespirePublic`]: shape id 8, cells 8, width 4, salt 8.
const PUBLIC_BYTES: u64 = 28;

/// The security claim of a shape type (P10): present exactly when its lattice parameters are the ones the full
/// lattice estimator (commit 7d59f86, `RC.MATZOV`) put at 128.77 bits (ring 1: `D1 = 2048`, `Q1`, secret uniform over
/// `[-7, 7]`, error and vectorisation key of width 11.279828 = std 4.5) and 129.65 bits (ring 2 at `D2 = 512`: secret
/// and error width 275.73 = std 110) or 355 bits (`D2 = 2048`, `Q2 = 249857`, width 2.001); see
/// `reports/S0-security.md` sections 3.2 and 5.2. The widths are written out here on purpose, so that changing a
/// preset cannot keep the claim by itself. The claim is the lattice assumption only: the key-dependent (circular)
/// part of the paper's assumption is not modelled by any estimator, and the gadget lengths do not enter. The
/// development and toy shapes use the `D2 = 512` ring parameters, hence carry the claim too.
fn security_claim<S: RespireShape>() -> Option<SecurityClaim> {
    const RING1_WIDTH: u64 = 11_279_828;
    let p = S::params();
    let ring1 = p.D1 == 2048
        && p.Q1A == 268_369_921
        && p.Q1B == 249_561_089
        && p.SECRET_BOUND == 7
        && p.ERROR_WIDTH_MILLIONTHS == RING1_WIDTH
        && p.ERROR_WIDTH_VEC_MILLIONTHS == RING1_WIDTH
        && p.SECRET_WIDTH_VEC_MILLIONTHS == RING1_WIDTH;
    let ring2 = |d2: usize, q2: u64, width: u64| {
        p.D2 == d2
            && p.Q2 == q2
            && p.ERROR_WIDTH_COMPRESS_MILLIONTHS == width
            && p.SECRET_WIDTH_COMPRESS_MILLIONTHS == width
    };
    (ring1 && (ring2(512, 16_760_833, 275_730_000) || ring2(2048, 249_857, 2_001_000))).then_some(
        SecurityClaim {
            bits: 128.0,
            assumption: "RLWE, lattice-estimator 7d59f86 full (MATZOV) >= 128.5 (P10)",
        },
    )
}

/// The Respire `IndexPir` for the shape type `S` (see [`crate::presets`]).
pub struct RespirePir<S: RespireShape> {
    config: RespireConfig,
    space: PlainSpace,
    shape: PhantomData<fn() -> S>,
}

impl<S: RespireShape> Clone for RespirePir<S> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<S: RespireShape> Copy for RespirePir<S> {}

impl<S: RespireShape> std::fmt::Debug for RespirePir<S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RespirePir")
            .field("shape", &format_args!("{:016x}", shape_id::<S>()))
            .field("config", &self.config)
            .finish()
    }
}

impl<S: RespireShape> RespirePir<S> {
    /// The PIR for the shape `S` with the default allocation ceiling (`Limits::DEFAULT`, 8 GiB of `u32` words: the
    /// paper-scale shapes need [`crate::presets::PRESET_LIMITS`], see [`RespirePir::with_limits`]).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidParams`] when the shape is one the wrapper cannot drive (`check_shape`) or `p` is not
    /// `2^kappa` with `kappa` in `1..=16`.
    pub fn new() -> Result<Self> {
        check_shape::<S>()?;
        let p = S::params().P;
        let kappa = p.trailing_zeros();
        if p != 1u64 << kappa {
            return Err(Error::invalid("respire p must be a power of two"));
        }
        Ok(RespirePir {
            config: RespireConfig::default(),
            space: PlainSpace::pow2(kappa)?,
            shape: PhantomData,
        })
    }

    /// The same PIR with another allocation ceiling for the processed database.
    #[must_use]
    pub fn with_limits(mut self, limits: Limits) -> Self {
        self.config = RespireConfig::new(limits);
        self
    }

    /// The numbers of the shape `S`.
    pub fn shape_info() -> ShapeInfo {
        ShapeInfo::of::<S>()
    }

    /// Validate a database shape against `S` and the ceiling; return the shape numbers.
    fn check_db(&self, cells: u64, width: u32) -> Result<ShapeInfo> {
        check_shape::<S>()?;
        let info = ShapeInfo::of::<S>();
        if cells == 0 || width == 0 {
            return Err(Error::invalid("empty database shape"));
        }
        if cells > info.db_records {
            return Err(Error::ShapeMismatch {
                what: "cells above the capacity of the shape (DIM1 * 2^nu2 * D1/D3)",
                expected: info.db_records,
                got: cells,
            });
        }
        if u64::from(width) > info.d3 as u64 {
            return Err(Error::ShapeMismatch {
                what: "cell width above D3",
                expected: info.d3 as u64,
                got: u64::from(width),
            });
        }
        self.config
            .limits
            .check("respire database", info.db_words.saturating_mul(2))?;
        Ok(info)
    }

    /// Validate a `Public` (server supplied) against `S`.
    fn check_public(&self, pp: &RespirePublic) -> Result<ShapeInfo> {
        if pp.shape != shape_id::<S>() {
            return Err(Error::Mismatch {
                what: "public parameters of another Respire shape",
            });
        }
        self.check_db(pp.cells, pp.width)
    }

    fn plan_of(&self, info: &ShapeInfo) -> Result<Plan> {
        let p = S::params();
        let d1 = info.d1 as u64;
        // `Sizes` in bytes held in memory: a CRT-evaluation ring element is `2 D1` words, a `Z_{Q2}` one `D1`,
        // the compression secret `D2` words.
        let client_resident = (2 * d1 + 2 * d1 * p.N_VEC as u64 + (info.d2 * p.N_VEC) as u64) * 8;
        let (q1_elems, q2_elems) = eval_key_elems(&p);
        let keys_resident = (q1_elems * 2 + q2_elems) * d1 * 8;
        let delta = Log2Prob::new(noise::log2_failure(&p, 1, SumPoint::PreCompress))?;
        let rows = u32::try_from(info.db_records).map_err(|_| Error::TooLarge {
            what: "respire records",
            words: info.db_records,
            max: u64::from(u32::MAX),
        })?;
        Ok(Plan {
            sizes: Sizes {
                query: query_bytes::<S>(),
                answer: answer_bytes::<S>(),
                partial: 0,
                hint: 0,
                public: PUBLIC_BYTES,
                client_resident,
                server_resident: info.db_words * 8 + keys_resident,
                upload: eval_key_bytes(&p),
            },
            work: Work {
                // The first-dimension product: one multiply-add per word of the processed database
                // (`D1 * DIM1 * 2^nu2`, two CRT residues in each). The other steps of one run (query
                // expansion, fold, rotate, project, Compress) are not counted.
                macs: info.db_words,
                cells_processed: info.db_records,
            },
            bounds: PirBounds {
                // The estimator of `noise.rs` (Respire's `params_error_rate_estimate`) for one answer; it is a
                // union bound over the `D3` coefficients of a record, so it also covers the `w <= D3` read back.
                paper: BoundForm {
                    label: "respire-estimator",
                    delta,
                    delta_lin: delta,
                },
                alt: None,
            },
            arrangement: MatrixShape {
                rows,
                lanes: 1,
                width: u32::try_from(info.d3).map_err(|_| Error::invariant("D3 fits u32"))?,
                space: self.space,
            },
        })
    }
}

impl RespirePir<ToyShape> {
    /// The toy shape (64 records, not paper parameters): the instance of the conformance suites.
    #[doc(hidden)]
    pub fn tiny() -> Self {
        Self::new().expect("the toy shape is valid")
    }
}

/// `pp`: the shape, the number and width of the cells, and a seed-dependent salt. Self-describing.
///
/// Respire has no public randomness of its own (the database encoding is deterministic and the keys are the
/// client's), so `salt` is only a tag derived from the build seed: it makes `Public` a function of the seed as the
/// law of the framework requires (S1, I3), and carries nothing else.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RespirePublic {
    shape: u64,
    cells: u64,
    width: u32,
    salt: u64,
}
wire_struct!(RespirePublic {
    shape,
    cells,
    width,
    salt
});

impl RespirePublic {
    /// Cells of the database.
    #[must_use]
    pub fn cells(&self) -> u64 {
        self.cells
    }

    /// Elements per cell.
    #[must_use]
    pub fn width(&self) -> u32 {
        self.width
    }
}

/// `cpriv`: the client key. Overwritten with zeros when dropped; `Debug` prints no key material.
pub struct RespireClient<S: RespireShape> {
    key: S::QueryKey,
}

impl<S: RespireShape> RespireClient<S> {
    /// Overwrite the key with zeros now. The client can no longer decode answers.
    pub fn wipe(&mut self) {
        S::wipe_key(&mut self.key);
    }
}

impl<S: RespireShape> Drop for RespireClient<S> {
    fn drop(&mut self) {
        self.wipe();
    }
}

impl<S: RespireShape> std::fmt::Debug for RespireClient<S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RespireClient").finish_non_exhaustive()
    }
}

/// `DB~`: the processed database and the client's evaluation keys.
pub struct RespireServer<S: RespireShape> {
    db: RespireDb<S>,
    keys: S::PublicParams,
}

impl<S: RespireShape> RespireServer<S> {
    /// The serialization of the evaluation keys (the one-time upload); its length is `Sizes::upload`.
    #[must_use]
    pub fn upload_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        S::encode_eval_keys(&self.keys, &mut out);
        out
    }
}

impl<S: RespireShape> std::fmt::Debug for RespireServer<S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RespireServer")
            .field("db", &self.db)
            .finish_non_exhaustive()
    }
}

/// `qu`: two seeded RLWE encodings (the first-dimension selector, the fold and rotation bits).
pub struct RespireQuery<S: RespireShape>(S::QueryOne);

impl<S: RespireShape> std::fmt::Debug for RespireQuery<S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "RespireQuery({} bytes)", query_bytes::<S>())
    }
}

impl<S: RespireShape> Wire for RespireQuery<S> {
    fn payload_len(&self) -> usize {
        usize::try_from(query_bytes::<S>()).unwrap_or(usize::MAX)
    }
    fn encoded_len(&self) -> usize {
        self.payload_len()
    }
    fn encode_into(&self, out: &mut Vec<u8>) {
        S::encode_query(&self.0, out);
    }
    fn decode(input: &mut &[u8]) -> Result<Self> {
        Ok(RespireQuery(S::decode_query(input)?))
    }
}

/// `st`: what the client keeps between `query` and `recover`. Single use.
#[derive(Debug)]
pub struct RespireState {
    index: u64,
}

/// `ans`: the compressed answer, one ring element modulo `Q2` and one modulo `Q3`.
pub struct RespireAnswer<S: RespireShape>(S::AnswerOneCompressed);

impl<S: RespireShape> std::fmt::Debug for RespireAnswer<S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "RespireAnswer({} bytes)", answer_bytes::<S>())
    }
}

impl<S: RespireShape> Wire for RespireAnswer<S> {
    fn payload_len(&self) -> usize {
        usize::try_from(answer_bytes::<S>()).unwrap_or(usize::MAX)
    }
    fn encoded_len(&self) -> usize {
        self.payload_len()
    }
    fn encode_into(&self, out: &mut Vec<u8>) {
        S::encode_answer(&self.0, out);
    }
    fn decode(input: &mut &[u8]) -> Result<Self> {
        Ok(RespireAnswer(S::decode_answer(input)?))
    }
}

impl<S: RespireShape> IndexPir for RespirePir<S> {
    type Public = RespirePublic;
    type ClientPriv = RespireClient<S>;
    type ServerDb = RespireServer<S>;
    type Query = RespireQuery<S>;
    type QueryState = RespireState;
    type Answer = RespireAnswer<S>;

    fn info(&self) -> PirInfo {
        PirInfo {
            id: "respire",
            citation: "burton2024respire",
            caps: Caps::HINTLESS.union(Caps::CLIENT_KEYS),
            servers: 1,
            profile: Profile::Reference,
            security: security_claim::<S>(),
        }
    }

    fn plain_space(&self) -> PlainSpace {
        self.space
    }

    fn plan(&self, shape: &DbShape) -> Result<Plan> {
        if shape.space != self.space {
            return Err(Error::Mismatch {
                what: "plaintext space",
            });
        }
        let info = self.check_db(shape.cells, shape.width)?;
        self.plan_of(&info)
    }

    fn plan_for(&self, pp: &RespirePublic) -> Result<Plan> {
        let info = self.check_public(pp)?;
        self.plan_of(&info)
    }

    /// The `d` partitions of a Sigma_part / Sigma_hom must have the shape's capacity: one shape type fixes the
    /// number of processed records, padding included.
    fn requires_equal_parts(&self) -> bool {
        true
    }

    fn setup<R: CryptoRng + ?Sized>(
        &self,
        db: CellArray,
        ctx: &mut BuildCtx,
        rng: &mut R,
    ) -> Result<PirSetup<Self>> {
        if db.space() != self.space {
            return Err(Error::Mismatch {
                what: "plaintext space",
            });
        }
        // Everything that can fail on the caller's data fails before the key is drawn.
        self.check_db(db.len(), db.width())?;
        let limits = Limits {
            max_buffer_words: self
                .config
                .limits
                .max_buffer_words
                .min(ctx.limits().max_buffer_words),
        };
        let processed = RespireDb::<S>::from_cells(&RespireConfig::new(limits), &db)?;
        let salt_seed = ctx.seed().derive(SALT);
        let salt = u64::from_le_bytes(salt_seed.as_bytes()[..8].try_into().unwrap_or([0; 8]));
        let public = RespirePublic {
            shape: shape_id::<S>(),
            cells: db.len(),
            width: db.width(),
            salt,
        };
        // The client key and the evaluation keys come from `rng` alone (S2 keyed variant).
        let (key, keys) = S::setup(rng);
        Ok(PirSetup {
            public,
            client: RespireClient { key },
            server: RespireServer {
                db: processed,
                keys,
            },
        })
    }

    fn query<R: CryptoRng + ?Sized>(
        &self,
        pp: &RespirePublic,
        cpriv: &mut RespireClient<S>,
        index: u64,
        rng: &mut R,
    ) -> Result<(RespireQuery<S>, RespireState)> {
        self.check_public(pp)?;
        if index >= pp.cells {
            return Err(Error::IndexOutOfRange {
                what: "cell",
                index,
                bound: pp.cells,
            });
        }
        let record = usize::try_from(index).map_err(|_| Error::IndexOutOfRange {
            what: "cell",
            index,
            bound: pp.cells,
        })?;
        let q = S::query_one(&cpriv.key, record, rng)?;
        Ok((RespireQuery(q), RespireState { index }))
    }

    fn answer(
        &self,
        pp: &RespirePublic,
        db: &RespireServer<S>,
        query: &RespireQuery<S>,
    ) -> Result<RespireAnswer<S>> {
        self.check_public(pp)?;
        if u64::from(db.db.rows()) != pp.cells || db.db.width() != pp.width {
            return Err(Error::Mismatch {
                what: "public parameters do not describe this server database",
            });
        }
        let one = S::answer_one(&db.keys, db.db.data(), &query.0)?;
        Ok(RespireAnswer(S::answer_compress_chunk(
            &db.keys,
            std::slice::from_ref(&one),
        )))
    }

    fn recover(
        &self,
        pp: &RespirePublic,
        cpriv: &mut RespireClient<S>,
        state: RespireState,
        answer: &RespireAnswer<S>,
    ) -> Result<Vec<u16>> {
        self.check_public(pp)?;
        if state.index >= pp.cells {
            return Err(Error::IndexOutOfRange {
                what: "query state cell",
                index: state.index,
                bound: pp.cells,
            });
        }
        let records = S::extract_one(&cpriv.key, &answer.0)?;
        let record = records.first().ok_or(Error::ShapeMismatch {
            what: "decoded records",
            expected: 1,
            got: u64_of(records.len()),
        })?;
        S::record_to_coeffs(record, pp.width as usize)
            .into_iter()
            .map(|c| {
                u16::try_from(c).map_err(|_| Error::invariant("a coefficient below p fits a u16"))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::respire::math::ring_elem::RingElement;
    use crate::respire::scheme::Respire;
    use keyword_pir_core::Seed;
    use keyword_pir_core::rand_core::SeedableRng;
    use rand_chacha::ChaCha20Rng;

    type K = <ToyShape as Respire>::QueryKey;

    fn is_zero(k: &K) -> bool {
        k.0 == <ToyShape as Respire>::EncodingSecret::zero()
            && k.1 == <ToyShape as Respire>::VecEncodingSecret::zero()
            && k.2 == <ToyShape as Respire>::VecEncodingSecretQ2Small::zero()
    }

    /// `wipe` (the body of `Drop`) overwrites all three secrets with zeros, and the client then cannot decode.
    #[test]
    fn wipe_zeroizes_the_key() {
        let pir = RespirePir::<ToyShape>::tiny();
        let mut rng = ChaCha20Rng::seed_from_u64(7);
        let db = CellArray::new(pir.plain_space(), 4, vec![3u16; 4 * 6]).unwrap();
        let mut s = pir
            .setup(db.clone(), &mut BuildCtx::new(Seed::from_u64(1)), &mut rng)
            .unwrap();
        assert!(!is_zero(&s.client.key), "the key is non-zero after setup");
        let (q, st) = pir.query(&s.public, &mut s.client, 2, &mut rng).unwrap();
        let a = pir.answer(&s.public, &s.server, &q).unwrap();
        assert_eq!(
            pir.recover(&s.public, &mut s.client, st, &a).unwrap(),
            vec![3u16; 4]
        );
        s.client.wipe();
        assert!(is_zero(&s.client.key), "wipe left key material behind");
        let (q, st) = pir.query(&s.public, &mut s.client, 2, &mut rng).unwrap();
        let a = pir.answer(&s.public, &s.server, &q).unwrap();
        // Cells of 4 elements: a decode with the zero key matches only by chance (2^-20).
        let got = pir.recover(&s.public, &mut s.client, st, &a).unwrap();
        assert_ne!(got, vec![3u16; 4]);
    }
}
