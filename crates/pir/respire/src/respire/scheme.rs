// PORTED-FROM: interleaved-bff-pir crates/ibff-respire/src/respire/scheme.rs @ 7e440a716e416635608548d506045081bfbf953b (MIT, Copyright 2024 Alexander Burton and others)
// Changed: Errors are `keyword_pir_core::Error` (the ibff `RespireError` and `ibff_pir::PirError` are dropped):
//   `IndexOutOfRange` for a record index; `ShapeMismatch` (lengths as `u64`) for a database, query vector or
//   response of the wrong length and for an empty batch of answers (`expected: 1`, `got: 0`).
//   rand 0.9 becomes rand_core 0.10: `use keyword_pir_core::rand_core::{CryptoRng, Rng, SeedableRng}`; the
//   32-byte seed of `encode_rlwe_seeded` is drawn with `fill_bytes` (rand's `random()` is an extension trait).
//   P7 (lead ruling): `encode_setup` samples the RLWE/GSW secret uniformly from `[-B, B]` (15 values for
//   `B = 7`, the paper's U[-7, 7], Sec. 4.1) with `uniform_below(rng, 2B + 1) - B`; the source sampled
//   `[-B, B)` = `[-7, 6]` (an upstream off-by-one that interleaved-bff-pir kept, see the notes below).
//   The private `respire_impl!` macro is re-exported with `pub(crate) use respire_impl;` so that the wire codec of
//   the `IndexPir` wrapper (`shape.rs`) can implement its trait for `RespireImpl` without repeating the 33 const
//   parameters. Nothing else changed.
// PORTED-FROM: AMACB/respire src/pir/respire.rs @ fd20d38 (MIT, Copyright 2024 Alexander Burton and others)
// Changed:
//  - Module paths: `crate::math::` becomes `crate::respire::math::`; the `respire!` macro names
//    `$crate::respire::scheme::RespireImpl`. No `pir::pir` (the byte-level `PIR` trait, `Stats`
//    timing, `PIRRecordBytes`) and no `RecordBytesImpl`: the associated types, constants and the
//    `setup`/`encode_db` the `PIR` impl provided moved into the `Respire` trait and its impl; the
//    batch entry points `query`/`answer`/`extract`, `print_summary` and the logging are dropped.
//  - Scalar and safe: every AVX2 branch and `unsafe` block (`encode_db`, `answer_first_dim`)
//    is removed; the former non-AVX2 branches stay, `SimdVec`/`SIMD_LANES` become `u64`/1, the
//    database is a `Vec<u64>`. `encode_db` no longer goes through the "quick and dirty"
//    buffered-iterator adapter (it only re-chunked calls to the generator, in order).
//  - Free first dimension: the const parameter `NU1` (first dimension `2^NU1`, zero-padded;
//    and the `NU1` field of `RespireParams`) is replaced by `DIM1`, the number of real
//    first-dimension rows (any value `<= D1`); the query packs and expands `DIM1` first-dimension
//    slots (`RLWE_COUNT = DIM1`), the database holds `DIM1 * 2^NU2` ring elements, the noise
//    estimate uses `DIM1` in its first-dimension term. `NU1` stays as the derived
//    `ceil(log2 DIM1)`. For `DIM1 = 2^NU1` this is upstream.
//  - Coefficient-level records: `Record = IntModCyclo<D3, P>` goes in and out
//    (`encode_db` takes a generator of records, `extract_one` returns records, `extract_records_one`
//    replaces `extract_bytes_one`); `encode_record`/`decode_record`, the `BYTES_PER_RECORD`
//    constant and the `bitvec`/`itertools` uses are removed.
//  - rand 0.9 and caller-supplied randomness: every `ChaCha20Rng::from_entropy()` (key setup,
//    query encryption, public parameters) becomes a `ChaCha20` stream seeded with 32 bytes of the
//    caller's `CryptoRng` (`derive_rng`); `gen`/`gen_range` become `random`/`random_range`.
//    `encode_setup` still samples the secret with `random_range(-B..B)`, i.e. `[-7, 6]` for
//    `B = 7` (upstream behaviour kept: the estimator uses the bound `B`, so it is conservative; it
//    is noted in the crate's CLAUDE.md for the security argument).
//  - Errors instead of panics on caller input: `query_one` rejects an out-of-range record index,
//    `answer_one`/`answer_query_unpack` reject a database or query of the wrong length (the two
//    vectors of a query index tables of `D1` slots). Internal invariants stay `assert!`s.
//  - `params_error_rate_estimate`/`params_public_param_size` keep their numbers; the `info!` calls
//    are removed and `num_traits::clamp` becomes `f64::clamp`.
//  - Added trait methods for the backend: `record_from_coeffs`/`record_to_coeffs` (coefficient
//    records, see above); `extract_one` returns `Result` and rejects a response whose ring-element
//    count is zero or above `N_VEC`.
//  - Sum point: the new `answer_sum_compress` adds the pre-Compress `AnswerOne`s of the `d`
//    partitions coefficientwise and compresses the sum once (`answer_compress_chunk` of a chunk of
//    one, shift 0): the Remark 3.4 flow with the answers added instead of packed side by side.
//  - Noise probe for the benchmarks: `noise_stats` (mean square and maximum of the noise
//    coefficients of an RLWE encoding, as `noise_variance` computes it) and the trait method
//    `noise_stats_of` that exposes it to generic callers (the inherent `noise_*` methods are not
//    reachable through `S: Respire`), and `answer_sum` (the sum half of `answer_sum_compress`, so a
//    noise probe can measure the summed answer before Compress).
//  - rustfmt (the workspace configuration, edition 2024 style): layout and import order only.

use std::cmp::{max, min};
use std::f64::consts::PI;

use keyword_pir_core::Error;
use keyword_pir_core::rand_core::{CryptoRng, Rng, SeedableRng};
use rand_chacha::ChaCha20Rng;

use crate::respire::math::gadget::{
    RingElementDecomposable, base_from_len, build_gadget, gadget_inverse, gadget_inverse_scalar,
};
use crate::respire::math::int_mod::IntMod;
use crate::respire::math::int_mod_cyclo::IntModCyclo;
use crate::respire::math::int_mod_cyclo_crt_eval::IntModCycloCRTEval;
use crate::respire::math::int_mod_cyclo_eval::IntModCycloEval;
use crate::respire::math::matrix::Matrix;

use crate::respire::math::rand_sampled::{RandDiscreteGaussianSampled, RandUniformSampled};
use crate::respire::math::ring_elem::{NormedRingElement, RingElement};
use crate::respire::math::uniform::uniform_below;
use crate::respire::math::utils::{ceil_log, floor_log, mod_inverse, reverse_bits_fast};

/// A `ChaCha20` stream seeded with 32 bytes of the caller's rng. Replaces upstream's
/// `ChaCha20Rng::from_entropy()` at every site that draws key or query randomness, so the caller's
/// (cryptographic) rng decides, and a seeded caller rng makes setup reproducible in tests.
fn derive_rng<R: CryptoRng + ?Sized>(rng: &mut R) -> ChaCha20Rng {
    let mut seed = [0u8; 32];
    rng.fill_bytes(&mut seed);
    ChaCha20Rng::from_seed(seed)
}

pub struct RespireImpl<
    const Q1: u64,
    const Q1A: u64,
    const Q1B: u64,
    const D1: usize,
    const Z_GSW: u64,
    const T_GSW: usize,
    const M_GSW: usize,
    const Z_PROJ_SHORT: u64,
    const T_PROJ_SHORT: usize,
    const Z_PROJ_LONG: u64,
    const T_PROJ_LONG: usize,
    const Z_RLWE_TO_GSW: u64,
    const T_RLWE_TO_GSW: usize,
    const M_RLWE_TO_GSW: usize,
    const Z_VECTORIZE: u64,
    const T_VECTORIZE: usize,
    const BATCH_SIZE: usize,
    const N_VEC: usize,
    const ERROR_WIDTH_MILLIONTHS: u64,
    const ERROR_WIDTH_VEC_MILLIONTHS: u64,
    const ERROR_WIDTH_COMPRESS_MILLIONTHS: u64,
    const SECRET_BOUND: u64,
    const SECRET_WIDTH_VEC_MILLIONTHS: u64,
    const SECRET_WIDTH_COMPRESS_MILLIONTHS: u64,
    const P: u64,
    const D3: usize,
    const DIM1: usize,
    const NU2: usize,
    const Q3: u64,
    const Q2: u64,
    const D2: usize,
    const T_COMPRESS: usize,
    const Z_COMPRESS: u64,
> {}

#[allow(non_snake_case)]
pub struct RespireParams {
    pub Q1A: u64,
    pub Q1B: u64,
    pub D1: usize,
    pub T_GSW: usize,
    pub T_PROJ_SHORT: usize,
    pub T_PROJ_LONG: usize,
    pub T_RLWE_TO_GSW: usize,
    pub T_VECTORIZE: usize,
    pub BATCH_SIZE: usize,
    pub N_VEC: usize,
    pub ERROR_WIDTH_MILLIONTHS: u64,
    pub ERROR_WIDTH_VEC_MILLIONTHS: u64,
    pub ERROR_WIDTH_COMPRESS_MILLIONTHS: u64,
    pub SECRET_BOUND: u64,
    pub SECRET_WIDTH_VEC_MILLIONTHS: u64,
    pub SECRET_WIDTH_COMPRESS_MILLIONTHS: u64,
    pub P: u64,
    pub D3: usize,
    pub DIM1: usize,
    pub NU2: usize,
    pub Q3: u64,
    pub Q2: u64,
    pub D2: usize,
}

impl RespireParams {
    pub const fn expand(&self) -> RespireParamsExpanded {
        let q1 = self.Q1A * self.Q1B;
        let z_gsw = base_from_len(self.T_GSW, q1);
        let z_proj_short = base_from_len(self.T_PROJ_SHORT, q1);
        let z_proj_long = base_from_len(self.T_PROJ_LONG, q1);
        let z_rlwe_to_gsw = base_from_len(self.T_RLWE_TO_GSW, q1);
        let z_vectorize = base_from_len(self.T_VECTORIZE, q1);
        let z_compress = 2;
        let t_compress = floor_log(z_compress, self.Q2) + 1;
        RespireParamsExpanded {
            Q1: q1,
            Q1A: self.Q1A,
            Q1B: self.Q1B,
            D1: self.D1,
            Z_GSW: z_gsw,
            T_GSW: self.T_GSW,
            M_GSW: 2 * self.T_GSW,
            Z_PROJ_SHORT: z_proj_short,
            T_PROJ_SHORT: self.T_PROJ_SHORT,
            Z_PROJ_LONG: z_proj_long,
            T_PROJ_LONG: self.T_PROJ_LONG,
            Z_RLWE_TO_GSW: z_rlwe_to_gsw,
            T_RLWE_TO_GSW: self.T_RLWE_TO_GSW,
            T_VECTORIZE: self.T_VECTORIZE,
            Z_VECTORIZE: z_vectorize,
            BATCH_SIZE: self.BATCH_SIZE,
            N_VEC: self.N_VEC,
            M_RLWE_TO_GSW: 2 * self.T_RLWE_TO_GSW,
            ERROR_WIDTH_MILLIONTHS: self.ERROR_WIDTH_MILLIONTHS,
            ERROR_WIDTH_VEC_MILLIONTHS: self.ERROR_WIDTH_VEC_MILLIONTHS,
            ERROR_WIDTH_COMPRESS_MILLIONTHS: self.ERROR_WIDTH_COMPRESS_MILLIONTHS,
            SECRET_BOUND: self.SECRET_BOUND,
            SECRET_WIDTH_VEC_MILLIONTHS: self.SECRET_WIDTH_VEC_MILLIONTHS,
            SECRET_WIDTH_COMPRESS_MILLIONTHS: self.SECRET_WIDTH_COMPRESS_MILLIONTHS,
            P: self.P,
            D3: self.D3,
            DIM1: self.DIM1,
            NU1: ceil_log(2, self.DIM1 as u64),
            NU2: self.NU2,
            Q3: self.Q3,
            Q2: self.Q2,
            D2: self.D2,
            T_COMPRESS: t_compress,
            Z_COMPRESS: z_compress,
        }
    }
}

#[allow(non_snake_case)]
#[derive(Debug)]
pub struct RespireParamsExpanded {
    pub Q1: u64,
    pub Q1A: u64,
    pub Q1B: u64,
    pub D1: usize,
    pub Z_GSW: u64,
    pub T_GSW: usize,
    pub M_GSW: usize,
    pub Z_PROJ_SHORT: u64,
    pub T_PROJ_SHORT: usize,
    pub Z_PROJ_LONG: u64,
    pub T_PROJ_LONG: usize,
    pub Z_RLWE_TO_GSW: u64,
    pub T_RLWE_TO_GSW: usize,
    pub M_RLWE_TO_GSW: usize,
    pub Z_VECTORIZE: u64,
    pub T_VECTORIZE: usize,
    pub BATCH_SIZE: usize,
    pub N_VEC: usize,
    pub ERROR_WIDTH_MILLIONTHS: u64,
    pub ERROR_WIDTH_VEC_MILLIONTHS: u64,
    pub ERROR_WIDTH_COMPRESS_MILLIONTHS: u64,
    pub SECRET_BOUND: u64,
    pub SECRET_WIDTH_VEC_MILLIONTHS: u64,
    pub SECRET_WIDTH_COMPRESS_MILLIONTHS: u64,
    pub P: u64,
    pub D3: usize,
    pub DIM1: usize,
    pub NU1: usize,
    pub NU2: usize,
    pub Q3: u64,
    pub Q2: u64,
    pub D2: usize,
    pub T_COMPRESS: usize,
    pub Z_COMPRESS: u64,
}

#[macro_export]
macro_rules! respire {
    ($params: expr) => {
        $crate::respire::scheme::RespireImpl<
            {$params.Q1},
            {$params.Q1A},
            {$params.Q1B},
            {$params.D1},
            {$params.Z_GSW},
            {$params.T_GSW},
            {$params.M_GSW},
            {$params.Z_PROJ_SHORT},
            {$params.T_PROJ_SHORT},
            {$params.Z_PROJ_LONG},
            {$params.T_PROJ_LONG},
            {$params.Z_RLWE_TO_GSW},
            {$params.T_RLWE_TO_GSW},
            {$params.M_RLWE_TO_GSW},
            {$params.Z_VECTORIZE},
            {$params.T_VECTORIZE},
            {$params.BATCH_SIZE},
            {$params.N_VEC},
            {$params.ERROR_WIDTH_MILLIONTHS},
            {$params.ERROR_WIDTH_VEC_MILLIONTHS},
            {$params.ERROR_WIDTH_COMPRESS_MILLIONTHS},
            {$params.SECRET_BOUND},
            {$params.SECRET_WIDTH_VEC_MILLIONTHS},
            {$params.SECRET_WIDTH_COMPRESS_MILLIONTHS},
            {$params.P},
            {$params.D3},
            {$params.DIM1},
            {$params.NU2},
            {$params.Q3},
            {$params.Q2},
            {$params.D2},
            {$params.T_COMPRESS},
            {$params.Z_COMPRESS},
        >
    }
}

macro_rules! respire_impl {
    ($impl_for: ident, $body: tt) => {
        impl<
                const Q1: u64,
                const Q1A: u64,
                const Q1B: u64,
                const D1: usize,
                const Z_GSW: u64,
                const T_GSW: usize,
                const M_GSW: usize,
                const Z_PROJ_SHORT: u64,
                const T_PROJ_SHORT: usize,
                const Z_PROJ_LONG: u64,
                const T_PROJ_LONG: usize,
                const Z_RLWE_TO_GSW: u64,
                const T_RLWE_TO_GSW: usize,
                const M_RLWE_TO_GSW: usize,
                const Z_VECTORIZE: u64,
                const T_VECTORIZE: usize,
                const BATCH_SIZE: usize,
                const N_VEC: usize,
                const ERROR_WIDTH_MILLIONTHS: u64,
                const ERROR_WIDTH_VEC_MILLIONTHS: u64,
                const ERROR_WIDTH_COMPRESS_MILLIONTHS: u64,
                const SECRET_BOUND: u64,
                const SECRET_WIDTH_VEC_MILLIONTHS: u64,
                const SECRET_WIDTH_COMPRESS_MILLIONTHS: u64,
                const P: u64,
                const D3: usize,
                const DIM1: usize,
                const NU2: usize,
                const Q3: u64,
                const Q2: u64,
                const D2: usize,
                const T_COMPRESS: usize,
                const Z_COMPRESS: u64,
            > $impl_for
            for RespireImpl<
                Q1,
                Q1A,
                Q1B,
                D1,
                Z_GSW,
                T_GSW,
                M_GSW,
                Z_PROJ_SHORT,
                T_PROJ_SHORT,
                Z_PROJ_LONG,
                T_PROJ_LONG,
                Z_RLWE_TO_GSW,
                T_RLWE_TO_GSW,
                M_RLWE_TO_GSW,
                Z_VECTORIZE,
                T_VECTORIZE,
                BATCH_SIZE,
                N_VEC,
                ERROR_WIDTH_MILLIONTHS,
                ERROR_WIDTH_VEC_MILLIONTHS,
                ERROR_WIDTH_COMPRESS_MILLIONTHS,
                SECRET_BOUND,
                SECRET_WIDTH_VEC_MILLIONTHS,
                SECRET_WIDTH_COMPRESS_MILLIONTHS,
                P,
                D3,
                DIM1,
                NU2,
                Q3,
                Q2,
                D2,
                T_COMPRESS,
                Z_COMPRESS,
            >
        $body
    };
    ($body: tt) => {
        impl<
                const Q1: u64,
                const Q1A: u64,
                const Q1B: u64,
                const D1: usize,
                const Z_GSW: u64,
                const T_GSW: usize,
                const M_GSW: usize,
                const Z_PROJ_SHORT: u64,
                const T_PROJ_SHORT: usize,
                const Z_PROJ_LONG: u64,
                const T_PROJ_LONG: usize,
                const Z_RLWE_TO_GSW: u64,
                const T_RLWE_TO_GSW: usize,
                const M_RLWE_TO_GSW: usize,
                const Z_VECTORIZE: u64,
                const T_VECTORIZE: usize,
                const BATCH_SIZE: usize,
                const N_VEC: usize,
                const ERROR_WIDTH_MILLIONTHS: u64,
                const ERROR_WIDTH_VEC_MILLIONTHS: u64,
                const ERROR_WIDTH_COMPRESS_MILLIONTHS: u64,
                const SECRET_BOUND: u64,
                const SECRET_WIDTH_VEC_MILLIONTHS: u64,
                const SECRET_WIDTH_COMPRESS_MILLIONTHS: u64,
                const P: u64,
                const D3: usize,
                const DIM1: usize,
                const NU2: usize,
                const Q3: u64,
                const Q2: u64,
                const D2: usize,
                const T_COMPRESS: usize,
                const Z_COMPRESS: u64,
            > RespireImpl<
                Q1,
                Q1A,
                Q1B,
                D1,
                Z_GSW,
                T_GSW,
                M_GSW,
                Z_PROJ_SHORT,
                T_PROJ_SHORT,
                Z_PROJ_LONG,
                T_PROJ_LONG,
                Z_RLWE_TO_GSW,
                T_RLWE_TO_GSW,
                M_RLWE_TO_GSW,
                Z_VECTORIZE,
                T_VECTORIZE,
                BATCH_SIZE,
                N_VEC,
                ERROR_WIDTH_MILLIONTHS,
                ERROR_WIDTH_VEC_MILLIONTHS,
                ERROR_WIDTH_COMPRESS_MILLIONTHS,
                SECRET_BOUND,
                SECRET_WIDTH_VEC_MILLIONTHS,
                SECRET_WIDTH_COMPRESS_MILLIONTHS,
                P,
                D3,
                DIM1,
                NU2,
                Q3,
                Q2,
                D2,
                T_COMPRESS,
                Z_COMPRESS,
            >
        $body
    };
}

pub(crate) use respire_impl;

pub trait Respire {
    // Type aliases
    type RingP;
    type RingQ1;
    type RingQ1Fast;
    type RLWEEncoding;
    type RLWEEncodingSeeded;
    type RLWEEncodingCompressed;
    type GSWEncoding;
    type EncodingSecret;
    type VecEncodingSecret;
    type VecEncodingSecretQ2;
    type VecEncodingSecretQ2Small;
    type AutoParams<const T: usize>;
    type AutoParamsShort;
    type AutoParamsLong;
    type RLWEToGSWParams;
    type CompressParams;
    type VectorizeParams;
    type VecRLWEEncoding;
    type VecRLWEEncodingSmallTruncated;

    /// The client's secrets `(s_encode, s_vec, s_small)`.
    type QueryKey;
    /// The query-independent public parameters: the automorphism keys (short, long), the
    /// RLWE-to-GSW key, the compression key and the vectorisation key.
    type PublicParams;
    /// The preprocessed database: `[2] x [D1] x [DIM2_SIZE] x [DIM1_SIZE]` words, each the first
    /// resp. second CRT projection of one evaluation point packed as two `u32` into one `u64`.
    type Database;

    // A single record
    type Record;
    // Packed records from a single response, after compression
    type RecordPackedSmall;
    // Packed records from a single response, before compression
    type RecordPacked;
    type QueryOne;
    type QueryOneExpanded;
    type AnswerOne;
    type AnswerOneCompressed;

    // Constants
    const PACKED_DIM1_SIZE: usize;
    const PACKED_DIM2_SIZE: usize;
    const PACKED_DB_SIZE: usize;
    const DB_SIZE: usize;
    const BATCH_SIZE: usize;
    const N_VEC: usize;
    const PACK_RATIO_DB: usize;
    const PACK_RATIO_RESPONSE: usize;
    const RESPONSE_CHUNK_SIZE: usize;
    const NU1: usize;
    const NU3: usize;
    const NU2: usize;
    const RLWE_COUNT: usize;
    const RLWE_EXPAND_ITERS: usize;
    const GSW_FOLD_COUNT: usize;
    const GSW_ROT_COUNT: usize;
    const GSW_COUNT: usize;
    const GSW_EXPAND_ITERS: usize;

    fn setup<R: CryptoRng + ?Sized>(
        rng: &mut R,
    ) -> (<Self as Respire>::QueryKey, <Self as Respire>::PublicParams);
    fn encode_db<F: Fn(usize) -> <Self as Respire>::Record>(
        records_generator: F,
    ) -> <Self as Respire>::Database;
    fn query_one<R: CryptoRng + ?Sized>(
        qk: &<Self as Respire>::QueryKey,
        idx: usize,
        rng: &mut R,
    ) -> Result<<Self as Respire>::QueryOne, Error>;
    fn answer_one(
        pp: &<Self as Respire>::PublicParams,
        db: &<Self as Respire>::Database,
        q: &<Self as Respire>::QueryOne,
    ) -> Result<<Self as Respire>::AnswerOne, Error>;
    fn answer_compress_chunk(
        pp: &<Self as Respire>::PublicParams,
        chunk: &[<Self as Respire>::AnswerOne],
    ) -> <Self as Respire>::AnswerOneCompressed;
    /// The sum point of the merge: add the `AnswerOne`s of the `d` partitions
    /// (RLWE encodings modulo `Q1`, *before* Compress) coefficientwise, then vectorise and
    /// compress the single sum once. Remark 3.4 of the Respire paper applies the queries to
    /// different databases of one shape and packs the answers at shifted positions; here the
    /// shift is `0`, so the answers add instead of being placed side by side.
    fn answer_sum_compress(
        pp: &<Self as Respire>::PublicParams,
        answers: &[<Self as Respire>::AnswerOne],
    ) -> Result<<Self as Respire>::AnswerOneCompressed, Error>;
    /// The sum half of [`Respire::answer_sum_compress`] (over references): the pre-Compress `AnswerOne`s added
    /// coefficientwise modulo `Q1`, not yet compressed.
    ///
    /// # Errors
    ///
    /// [`Error::ShapeMismatch`] on an empty slice (`expected: 1`, `got: 0`).
    fn answer_sum(
        answers: &[&<Self as Respire>::AnswerOne],
    ) -> Result<<Self as Respire>::AnswerOne, Error>;
    fn answer_compress_vec(
        pp: &<Self as Respire>::PublicParams,
        vec: &<Self as Respire>::VecRLWEEncoding,
        truncate_len: usize,
    ) -> <Self as Respire>::AnswerOneCompressed;
    fn extract_one(
        qk: &<Self as Respire>::QueryKey,
        r: &<Self as Respire>::AnswerOneCompressed,
    ) -> Result<Vec<<Self as Respire>::Record>, Error>;

    /// A record from `coeffs` (at most `D3` coefficients, each below `P`), padded with zeros.
    /// Coefficient `c` of the slice is coefficient `c` of the record (and, in the database,
    /// coefficient `PACK_RATIO_DB * c + (record index mod PACK_RATIO_DB)` of its ring element).
    fn record_from_coeffs(coeffs: &[u32]) -> <Self as Respire>::Record;
    /// The first `width` coefficients of a record, in the order `record_from_coeffs` took them.
    fn record_to_coeffs(record: &<Self as Respire>::Record, width: usize) -> Vec<u32>;

    /// Mean square and maximum absolute value, in units of the modulus `Q1`, of the noise
    /// coefficients of the (pre-Compress) answer `c` under the key `qk`: what `noise_variance`
    /// computes, plus the maximum. For the benchmarks' noise study.
    fn noise_stats_of(
        qk: &<Self as Respire>::QueryKey,
        c: &<Self as Respire>::AnswerOne,
    ) -> (f64, f64);

    fn params() -> RespireParamsExpanded;
    fn params_error_rate_estimate() -> f64;
    fn params_public_param_size() -> usize;
    fn params_query_one_size() -> usize;
    fn params_record_one_size() -> usize;
    fn params_response_one_size(trunc_len: usize) -> usize;
}

respire_impl!(Respire, {
    type QueryKey = (
        <Self as Respire>::EncodingSecret,
        <Self as Respire>::VecEncodingSecret,
        <Self as Respire>::VecEncodingSecretQ2Small,
    );
    type PublicParams = (
        (
            Vec<<Self as Respire>::AutoParamsShort>,
            Vec<<Self as Respire>::AutoParamsLong>,
        ),
        <Self as Respire>::RLWEToGSWParams,
        <Self as Respire>::CompressParams,
        <Self as Respire>::VectorizeParams,
    );
    type Database = Vec<u64>;

    type RingP = IntModCyclo<D1, P>;
    type RingQ1 = IntModCyclo<D1, Q1>;
    type RingQ1Fast = IntModCycloCRTEval<D1, Q1A, Q1B>;
    type RLWEEncoding = Matrix<2, 1, Self::RingQ1Fast>;
    type RLWEEncodingSeeded = ([u8; 32], Self::RingQ1Fast);
    type RLWEEncodingCompressed = ([u8; 32], Vec<IntMod<Q1>>);
    type GSWEncoding = Matrix<2, M_GSW, Self::RingQ1Fast>;

    type EncodingSecret = Self::RingQ1Fast;
    type VecEncodingSecret = Matrix<N_VEC, 1, Self::RingQ1Fast>;
    type VecEncodingSecretQ2 = Matrix<N_VEC, 1, IntModCycloEval<D1, Q2>>;
    type VecEncodingSecretQ2Small = Matrix<N_VEC, 1, IntModCycloEval<D2, Q2>>;
    type AutoParams<const T: usize> = (Matrix<2, T, Self::RingQ1Fast>, usize);
    type AutoParamsShort = Self::AutoParams<T_PROJ_SHORT>;
    type AutoParamsLong = Self::AutoParams<T_PROJ_LONG>;
    type RLWEToGSWParams = Matrix<2, M_RLWE_TO_GSW, Self::RingQ1Fast>;
    type CompressParams = (
        Matrix<1, T_COMPRESS, IntModCycloEval<D1, Q2>>,
        Matrix<N_VEC, T_COMPRESS, IntModCycloEval<D1, Q2>>,
    );
    type VectorizeParams = Vec<(
        Matrix<1, T_VECTORIZE, Self::RingQ1Fast>,
        Matrix<N_VEC, T_VECTORIZE, Self::RingQ1Fast>,
    )>;
    type VecRLWEEncoding = (Self::RingQ1Fast, Matrix<N_VEC, 1, Self::RingQ1Fast>);
    type VecRLWEEncodingSmallTruncated = (
        IntModCyclo<D2, Q2>,
        // Length may be truncated to less than N_VEC
        Vec<IntModCyclo<D2, Q3>>,
    );

    type Record = IntModCyclo<D3, P>;
    type RecordPackedSmall = Matrix<N_VEC, 1, IntModCyclo<D2, P>>;
    type RecordPacked = IntModCyclo<D1, P>;
    type QueryOne = (
        <Self as Respire>::RLWEEncodingCompressed,
        <Self as Respire>::RLWEEncodingCompressed,
    );
    type QueryOneExpanded = (
        Vec<<Self as Respire>::RLWEEncoding>, // first dim
        Vec<<Self as Respire>::GSWEncoding>,  // fold
        Vec<<Self as Respire>::GSWEncoding>,  // rotate
    );
    type AnswerOne = <Self as Respire>::RLWEEncoding;
    type AnswerOneCompressed = <Self as Respire>::VecRLWEEncodingSmallTruncated;

    const PACKED_DIM1_SIZE: usize = DIM1;
    const PACKED_DIM2_SIZE: usize = 2_usize.pow(NU2 as u32);
    const PACKED_DB_SIZE: usize = Self::PACKED_DIM1_SIZE * Self::PACKED_DIM2_SIZE;
    const DB_SIZE: usize = Self::PACKED_DB_SIZE * Self::PACK_RATIO_DB;
    const BATCH_SIZE: usize = BATCH_SIZE;
    const N_VEC: usize = N_VEC;
    const PACK_RATIO_DB: usize = D1 / D3;
    const PACK_RATIO_RESPONSE: usize = D2 / D3;
    const RESPONSE_CHUNK_SIZE: usize = N_VEC * Self::PACK_RATIO_RESPONSE;
    const NU1: usize = ceil_log(2, DIM1 as u64);
    const NU2: usize = NU2;
    const NU3: usize = ceil_log(2, (D1 / D3) as u64);

    const RLWE_COUNT: usize = DIM1;
    const RLWE_EXPAND_ITERS: usize = ceil_log(2, DIM1 as u64);
    const GSW_FOLD_COUNT: usize = NU2;
    const GSW_ROT_COUNT: usize = Self::NU3;

    const GSW_COUNT: usize = (Self::GSW_FOLD_COUNT + Self::GSW_ROT_COUNT) * T_GSW;
    const GSW_EXPAND_ITERS: usize = ceil_log(2, Self::GSW_COUNT as u64);

    fn setup<R: CryptoRng + ?Sized>(
        rng: &mut R,
    ) -> (<Self as Respire>::QueryKey, <Self as Respire>::PublicParams) {
        // RLWE/GSW secret
        let s_encode = Self::encode_setup(rng);

        // Vector RLWE secret
        let s_vec: <Self as Respire>::VecEncodingSecret = Self::encode_vec_setup(rng);

        // Compression target
        let s_small: <Self as Respire>::VecEncodingSecretQ2Small = {
            let mut rng = derive_rng(rng);
            let mut result = Matrix::zero();
            for i in 0..N_VEC {
                result[(i, 0)] = IntModCycloEval::rand_discrete_gaussian::<
                    _,
                    SECRET_WIDTH_COMPRESS_MILLIONTHS,
                >(&mut rng);
            }
            result
        };

        // Vector secret mod Q2 (compression source secret)
        let s_vec_q2 = s_vec.map_ring(|r| {
            IntModCycloEval::from(IntModCyclo::from(
                IntModCyclo::<D1, Q1>::from(r)
                    .coeff
                    .map(|x| IntMod::from(i64::from(x))),
            ))
        });
        let s_small_q2 =
            s_small.map_ring(|r| IntModCycloEval::from(IntModCyclo::from(r).include_dim()));
        let compress_params = Self::compress_setup(&s_vec_q2, &s_small_q2, rng);

        let mut auto_params_short: Vec<<Self as Respire>::AutoParamsShort> =
            Vec::with_capacity(Self::RLWE_EXPAND_ITERS);
        for i in 0..floor_log(2, D1 as u64) {
            let tau_power = (D1 >> i) + 1;
            auto_params_short.push(Self::auto_setup::<T_PROJ_SHORT, Z_PROJ_SHORT, R>(
                tau_power, &s_encode, rng,
            ));
        }
        let mut auto_params_long: Vec<<Self as Respire>::AutoParamsLong> =
            Vec::with_capacity(Self::GSW_EXPAND_ITERS);
        for i in 0..floor_log(2, D1 as u64) {
            let tau_power = (D1 >> i) + 1;
            auto_params_long.push(Self::auto_setup::<T_PROJ_LONG, Z_PROJ_LONG, R>(
                tau_power, &s_encode, rng,
            ));
        }

        let rlwe_to_gsw_params = Self::rlwe_to_gsw_setup(&s_encode, rng);
        let vectorize_params = Self::vectorize_setup(&s_encode, &s_vec, rng);

        (
            (s_encode, s_vec, s_small),
            (
                (auto_params_short, auto_params_long),
                rlwe_to_gsw_params,
                compress_params,
                vectorize_params,
            ),
        )
    }

    /// Encodes the database. `records_generator(i)` is record `i`, for `i < DB_SIZE`, as `D3`
    /// coefficients of `Z_P`; records are packed `PACK_RATIO_DB` to a ring element, record `r`
    /// of a group at the coefficients `PACK_RATIO_DB * j + r`. Upstream took byte records; this
    /// takes coefficient-level records (the bit packing of `encode_record` is gone).
    fn encode_db<F: Fn(usize) -> <Self as Respire>::Record>(
        records_generator: F,
    ) -> <Self as Respire>::Database {
        assert!(Q1A <= u32::MAX as u64);
        assert!(Q1B <= u32::MAX as u64);
        assert_eq!(Self::DB_SIZE % Self::PACK_RATIO_DB, 0);

        let mut db: Vec<u64> = vec![0_u64; D1 * Self::PACKED_DB_SIZE];
        for db_idx in 0..Self::PACKED_DB_SIZE {
            let mut record_packed = IntModCyclo::<D1, P>::zero();
            for record_in_chunk in 0..Self::PACK_RATIO_DB {
                let record = records_generator(Self::PACK_RATIO_DB * db_idx + record_in_chunk);
                for (coeff_idx, coeff) in record.coeff.iter().enumerate() {
                    record_packed.coeff[Self::PACK_RATIO_DB * coeff_idx + record_in_chunk] = *coeff;
                }
            }
            let value = <Self as Respire>::RingQ1Fast::from(&record_packed.include_into::<Q1>());

            // Transpose the index
            let (db_i, db_j) = (
                db_idx / Self::PACKED_DIM2_SIZE,
                db_idx % Self::PACKED_DIM2_SIZE,
            );
            let db_idx_t = db_j * Self::PACKED_DIM1_SIZE + db_i;
            for eval_vec_idx in 0..D1 {
                let lo = u64::from(value.proj1.evals[eval_vec_idx]);
                let hi = u64::from(value.proj2.evals[eval_vec_idx]);
                db[eval_vec_idx * Self::PACKED_DB_SIZE + db_idx_t] = (hi << 32) | lo;
            }
        }
        db
    }

    fn query_one<R: CryptoRng + ?Sized>(
        (s_encode, _, _): &<Self as Respire>::QueryKey,
        idx: usize,
        rng: &mut R,
    ) -> Result<<Self as Respire>::QueryOne, Error> {
        if idx >= Self::DB_SIZE {
            return Err(Error::IndexOutOfRange {
                what: "record",
                index: idx as u64,
                bound: Self::DB_SIZE as u64,
            });
        }
        let last_dims_size = 2usize.pow((Self::NU2 + Self::NU3) as u32);
        let (idx_i, idx_j) = (idx / last_dims_size, idx % last_dims_size);

        let mut mu_rlwe = <Self as Respire>::RingQ1::zero();
        for i in 0..Self::RLWE_COUNT {
            mu_rlwe.coeff[reverse_bits_fast::<D1>(i)] =
                IntMod::<P>::from((i == idx_i) as u64).scale_up_into();
        }

        // [NU2 + NU3] x [T_GSW]
        let mut mu_gsw = <Self as Respire>::RingQ1::zero();

        let mut bits = Vec::with_capacity(NU2);
        let mut idx_j_curr = idx_j;
        for _ in 0..(Self::NU2 + Self::NU3) {
            bits.push(idx_j_curr % 2);
            idx_j_curr /= 2;
        }

        for (bit_idx, bit) in bits.into_iter().rev().enumerate() {
            let mut msg = IntMod::from(bit as u64);
            for gsw_pow in 0..T_GSW {
                let pack_idx = T_GSW * bit_idx + gsw_pow;
                mu_gsw.coeff[reverse_bits_fast::<D1>(pack_idx)] = msg;
                msg *= IntMod::from(Z_GSW);
            }
        }

        let (seed_rlwe, ct1_rlwe) = Self::encode_rlwe_seeded(s_encode, &mu_rlwe, rng);
        let ct1_rlwe_coeff = <Self as Respire>::RingQ1::from(&ct1_rlwe).coeff;
        let (seed_gsw, ct1_gsw) = Self::encode_rlwe_seeded(s_encode, &mu_gsw, rng);
        let ct1_gsw_coeff = <Self as Respire>::RingQ1::from(&ct1_gsw).coeff;
        let compressed_rlwe = (
            seed_rlwe,
            (0..Self::RLWE_COUNT)
                .map(|i| ct1_rlwe_coeff[reverse_bits_fast::<D1>(i)])
                .collect::<Vec<_>>(),
        );
        let compressed_gsw = (
            seed_gsw,
            (0..Self::GSW_COUNT)
                .map(|i| ct1_gsw_coeff[reverse_bits_fast::<D1>(i)])
                .collect::<Vec<_>>(),
        );

        Ok((compressed_rlwe, compressed_gsw))
    }

    fn answer_one(
        pp: &<Self as Respire>::PublicParams,
        db: &<Self as Respire>::Database,
        q: &<Self as Respire>::QueryOne,
    ) -> Result<<Self as Respire>::AnswerOne, Error> {
        if db.len() != D1 * Self::PACKED_DB_SIZE {
            return Err(Error::ShapeMismatch {
                what: "database",
                expected: (D1 * Self::PACKED_DB_SIZE) as u64,
                got: db.len() as u64,
            });
        }

        // Query expansion
        let (rlwes, gsws_fold, gsws_rot) = Self::answer_query_unpack(pp, q)?;

        // First dimension
        let c_firstdim = Self::answer_first_dim(db, &rlwes);

        // Folding
        let c_fold = Self::answer_fold(c_firstdim, gsws_fold.as_slice());

        // Rotate select
        let c_rot = Self::answer_rotate(&c_fold, gsws_rot.as_slice());

        // Project
        Ok(Self::answer_project(pp, &c_rot))
    }

    fn answer_compress_chunk(
        pp: &<Self as Respire>::PublicParams,
        chunk: &[<Self as Respire>::AnswerOne],
    ) -> <Self as Respire>::AnswerOneCompressed {
        let mut scalar_cts = Vec::with_capacity(Self::RESPONSE_CHUNK_SIZE);
        let (_, _, _, vectorize_params) = pp;
        for vec_idx in 0..N_VEC {
            let mut scalar_ct = Matrix::zero();
            for pack_idx in 0..Self::PACK_RATIO_RESPONSE {
                let idx = vec_idx * Self::PACK_RATIO_RESPONSE + pack_idx;
                if idx < chunk.len() {
                    scalar_ct += &Self::rlwe_mul_x_pow(&chunk[idx], pack_idx * (D1 / D2));
                }
            }
            scalar_cts.push(scalar_ct)
        }
        let vec = Self::scal_to_vec(vectorize_params, scalar_cts.as_slice().try_into().unwrap());
        Self::answer_compress_vec(pp, &vec, chunk.len().div_ceil(Self::PACK_RATIO_RESPONSE))
    }

    fn answer_sum(
        answers: &[&<Self as Respire>::AnswerOne],
    ) -> Result<<Self as Respire>::AnswerOne, Error> {
        let (first, rest) = answers.split_first().ok_or(Error::ShapeMismatch {
            what: "answers",
            expected: 1,
            got: 0,
        })?;
        let mut sum = (*first).clone();
        for answer in rest {
            sum += answer;
        }
        Ok(sum)
    }

    fn answer_sum_compress(
        pp: &<Self as Respire>::PublicParams,
        answers: &[<Self as Respire>::AnswerOne],
    ) -> Result<<Self as Respire>::AnswerOneCompressed, Error> {
        let refs: Vec<&<Self as Respire>::AnswerOne> = answers.iter().collect();
        let sum = Self::answer_sum(&refs)?;
        Ok(Self::answer_compress_chunk(pp, std::slice::from_ref(&sum)))
    }

    fn answer_compress_vec(
        (_, _, (a_t, b_mat), _): &<Self as Respire>::PublicParams,
        (c_r, c_m): &<Self as Respire>::VecRLWEEncoding,
        truncate_len: usize,
    ) -> <Self as Respire>::AnswerOneCompressed {
        let c_r = IntModCyclo::<D1, Q1>::from(c_r);
        let c_m = c_m.map_ring(|r| IntModCyclo::<D1, Q1>::from(r));
        let mut cr_scaled = IntModCyclo::zero();
        for (cr_scaled_coeff, c0_coeff) in cr_scaled.coeff.iter_mut().zip(c_r.coeff) {
            let numer = Q2 as u128 * u64::from(c0_coeff) as u128;
            let denom = Q1 as u128;
            let div = (numer + denom / 2) / denom;
            *cr_scaled_coeff = IntMod::from(div as u64);
        }
        let g_inv_cr_scaled = gadget_inverse_scalar::<_, Z_COMPRESS, T_COMPRESS>(&cr_scaled)
            .map_ring(|x| IntModCycloEval::from(x));
        let c_r_hat: IntModCyclo<D2, Q2> =
            IntModCyclo::from(&(a_t * &g_inv_cr_scaled)[(0, 0)]).project_dim();
        let c_m_hat_trunc = {
            let b_g_inv = (b_mat * &g_inv_cr_scaled).map_ring(|r| IntModCyclo::from(r));
            let mut result = vec![IntModCyclo::<D1, Q3>::zero(); truncate_len];
            for i in 0..truncate_len {
                for (result_coeff, (c1_coeff, b_t_g_inv_coeff)) in result[i]
                    .coeff
                    .iter_mut()
                    .zip(c_m[(i, 0)].coeff.iter().copied().zip(b_g_inv[(i, 0)].coeff))
                {
                    let numer = Q3 as u128 * Q2 as u128 * u64::from(c1_coeff) as u128
                        + Q1 as u128 * Q3 as u128 * u64::from(b_t_g_inv_coeff) as u128;
                    let denom = Q1 as u128 * Q2 as u128;
                    let div = (numer + denom / 2) / denom;
                    *result_coeff = IntMod::from(div as u64);
                }
            }
            result
                .into_iter()
                .map(|x| x.project_dim())
                .collect::<Vec<_>>()
        };
        (c_r_hat, c_m_hat_trunc)
    }

    fn extract_one(
        qk: &<Self as Respire>::QueryKey,
        r: &<Self as Respire>::AnswerOneCompressed,
    ) -> Result<Vec<<Self as Respire>::Record>, Error> {
        // The response comes from the other party: it carries one ring element per packed
        // vector slot; more than `N_VEC` would index past the decoded vector.
        if r.1.is_empty() || r.1.len() > N_VEC {
            return Err(Error::ShapeMismatch {
                what: "answer ring elements",
                expected: N_VEC as u64,
                got: r.1.len() as u64,
            });
        }
        Ok(Self::extract_records_one(&Self::extract_ring_one(qk, r)))
    }

    fn record_from_coeffs(coeffs: &[u32]) -> <Self as Respire>::Record {
        let mut record = IntModCyclo::<D3, P>::zero();
        for (dst, &c) in record.coeff.iter_mut().zip(coeffs) {
            *dst = IntMod::from(u64::from(c));
        }
        record
    }

    fn record_to_coeffs(record: &<Self as Respire>::Record, width: usize) -> Vec<u32> {
        record
            .coeff
            .iter()
            .take(width)
            .map(|&c| u64::from(c) as u32)
            .collect()
    }

    fn noise_stats_of(
        qk: &<Self as Respire>::QueryKey,
        c: &<Self as Respire>::AnswerOne,
    ) -> (f64, f64) {
        Self::noise_stats(&qk.0, c)
    }

    fn params() -> RespireParamsExpanded {
        RespireParamsExpanded {
            Q1,
            Q1A,
            Q1B,
            D1,
            Z_GSW,
            T_GSW,
            M_GSW,
            Z_PROJ_SHORT,
            T_PROJ_SHORT,
            Z_PROJ_LONG,
            T_PROJ_LONG,
            Z_RLWE_TO_GSW,
            T_RLWE_TO_GSW,
            Z_VECTORIZE,
            T_VECTORIZE,
            BATCH_SIZE,
            N_VEC,
            M_RLWE_TO_GSW,
            ERROR_WIDTH_MILLIONTHS,
            ERROR_WIDTH_VEC_MILLIONTHS,
            ERROR_WIDTH_COMPRESS_MILLIONTHS,
            SECRET_BOUND,
            SECRET_WIDTH_VEC_MILLIONTHS,
            SECRET_WIDTH_COMPRESS_MILLIONTHS,
            P,
            D3,
            DIM1,
            NU1: Self::NU1,
            NU2,
            Q3,
            Q2,
            D2,
            T_COMPRESS,
            Z_COMPRESS,
        }
    }

    fn params_error_rate_estimate() -> f64 {
        // We use square subgaussian widths as units
        let error_width_sq: f64 = ((ERROR_WIDTH_MILLIONTHS as f64) / 1_000_000_f64).powi(2);
        let error_width_vec_sq: f64 = ((ERROR_WIDTH_VEC_MILLIONTHS as f64) / 1_000_000_f64).powi(2);
        let error_width_switch_sq: f64 =
            ((ERROR_WIDTH_COMPRESS_MILLIONTHS as f64) / 1_000_000_f64).powi(2);
        let secret_bound_sq: f64 = (SECRET_BOUND as f64).powi(2);
        let secret_width_vec_sq: f64 =
            ((SECRET_WIDTH_VEC_MILLIONTHS as f64) / 1_000_000_f64).powi(2);
        // let secret_width_switch_sq: f64 =
        //     ((SECRET_WIDTH_COMPRESS_MILLIONTHS as f64) / 1_000_000_f64).powi(2);

        let log_d: usize = ceil_log(2, D1 as u64);

        let gadget_factor = |t: usize, z: u64| -> f64 {
            assert!(z >= 2);

            let z_factor = match z {
                2 => {
                    // With probability <= 2^(-48.421), a random binary gadget will have <= 1200 equal 1
                    // N(log(1 - sum(binomial(2048, x) * (1/2)^2048, x, 0, 1200), 2)) = -48.4216972197488
                    const BINARY_FACTOR: f64 = 1200_f64 / 2048_f64;
                    BINARY_FACTOR
                }
                // 3 => {
                //     // With probability <= 2^(-48.506), a random ternary gadget will have <= 1528 coefficients equal +- 1
                //     // N(log(1 - sum(binomial(2048, x) * (2/3)^x * (1/3)^(2048-x), x, 0, 1528), 2)) = -48.5067228501629
                //     const TERNARY_FACTOR: f64 = 1528_f64 / 2048_f64;
                //     TERNARY_FACTOR
                // }
                _ => {
                    // TODO noise: verify this factor is right
                    // const CHERNOFF_FACTOR: f64 = 0.6_f64;
                    const CHERNOFF_FACTOR: f64 = 1.0_f64;
                    ((z / 2) as f64).powi(2) * CHERNOFF_FACTOR
                }
            };

            (t as f64) * z_factor
        };

        let select_noise = |e_gsw_sq: f64, e_reg_sq: f64, depth: usize| -> f64 {
            // m = 2t; t is absorbed into gadget_factor()
            e_reg_sq + (depth as f64) * 2_f64 * (D1 as f64) * gadget_factor(T_GSW, Z_GSW) * e_gsw_sq
        };

        let proj_noise = |e_sq: f64, t_auto: usize, z_auto: u64, depth: usize| -> f64 {
            let ct = (4usize.pow(depth as u32) - 1) / 3;
            e_sq + ct as f64 * (D1 as f64) * gadget_factor(t_auto, z_auto) * error_width_sq
        };

        // Query expansion
        let e_reg = proj_noise(error_width_sq, T_PROJ_SHORT, Z_PROJ_SHORT, log_d);
        let e_gsw_raw = proj_noise(error_width_sq, T_PROJ_LONG, Z_PROJ_LONG, log_d);
        let e_gsw = {
            // RLWE to GSW
            let initial_component = (D1 as f64) * e_gsw_raw * secret_bound_sq;
            let gadget_component =
                // m = 2t; t is absorbed into gadget_factor()
                2_f64 * (D1 as f64) * gadget_factor(T_RLWE_TO_GSW, Z_RLWE_TO_GSW) * error_width_sq;
            initial_component + gadget_component
        };

        // First dimension (DIM1 real rows; upstream: 2^NU1, zero-padded)
        let e_firstdim =
            (Self::PACKED_DIM1_SIZE as f64) * (D1 as f64) * ((P / 2) as f64).powi(2) * e_reg;

        // Folding (NU2)
        let e_fold = select_noise(e_gsw, e_firstdim, Self::NU2);

        // Rotating (NU3)
        let e_rot = select_noise(e_gsw, e_fold, Self::NU3);

        // Proj/select (NU3) + ring packing
        let e_proj_component = proj_noise(0_f64, T_PROJ_LONG, Z_PROJ_LONG, Self::NU3);
        let ring_num_records = min(Self::BATCH_SIZE, Self::PACK_RATIO_RESPONSE);
        let e_pack_ring = e_rot + e_proj_component * ring_num_records as f64;

        // Vector packing
        let e_pack_vec = {
            // Scalar to vector conversion
            let e_init = e_pack_ring;
            let vec_num_elems = min(
                Self::BATCH_SIZE.div_ceil(Self::PACK_RATIO_RESPONSE),
                Self::N_VEC,
            );
            let e_extra = vec_num_elems as f64
                * (D1 as f64)
                * gadget_factor(T_VECTORIZE, Z_VECTORIZE)
                * error_width_vec_sq;
            e_init + e_extra
        };

        let e_preswitch = e_pack_vec;
        assert_eq!(Z_COMPRESS, 2);
        let e_preswitch = 8_f64 * e_preswitch;

        let e_subg_preswitch = e_preswitch * (Q3 as f64).powi(2) / (Q1 as f64).powi(2);
        let e_subg_gadget = (Q3 as f64).powi(2) / (4_f64 * (Q2 as f64).powi(2))
            * ((D1 as f64) * secret_width_vec_sq
                + 4_f64
                    * (D1 as f64)
                    * gadget_factor(T_COMPRESS, Z_COMPRESS)
                    * error_width_switch_sq);
        let e_subg = e_subg_preswitch + e_subg_gadget;
        let e_round = (2f64 + Q3 as f64 / Q1 as f64 * (Q1 % P) as f64) / 2f64;

        let error_rate = 2_f64
            * (D3 as f64)
            * f64::exp(-PI * (0.5_f64 * (Q3 / P) as f64 - e_round).powi(2) / e_subg);

        error_rate.clamp(0_f64, 1_f64)
    }

    fn params_public_param_size() -> usize {
        let automorph_elems = floor_log(2, D1 as u64) * (T_PROJ_SHORT + T_PROJ_LONG);
        let reg_to_gsw_elems = 2 * T_RLWE_TO_GSW;
        let scal_to_vec_elems = N_VEC * T_VECTORIZE;
        let q_elem_size = D1 * ceil_log(2, Q1) / 8;

        let compress_elems = N_VEC * T_COMPRESS;
        let q2_elem_size = D1 * ceil_log(2, Q2) / 8;

        // This code assumes we implement use PRG trick to compress the randomness components of the
        // public params. Technically though, this hasn't been implemented.

        (automorph_elems + reg_to_gsw_elems + scal_to_vec_elems) * q_elem_size
            + compress_elems * q2_elem_size
    }

    fn params_query_one_size() -> usize {
        (Self::RLWE_COUNT + Self::GSW_COUNT) * ceil_log(2, Q1) / 8
    }

    fn params_record_one_size() -> usize {
        let log_p = floor_log(2, P);
        D3 * log_p / 8
    }

    fn params_response_one_size(trunc_len: usize) -> usize {
        // Technically we can do ceil(d * (log(q2) + len * log(q1)) by packing into a single large integer.
        // But for simplicity assume each IntMod<Q1> / IntMod<Q2> is serialized individually.
        let log_q1 = ceil_log(2, Q3);
        let log_q2 = ceil_log(2, Q2);
        ((D2 as f64) * (log_q2 as f64 + (trunc_len as f64) * log_q1 as f64) / 8_f64).ceil() as usize
    }
});

respire_impl!({
    pub fn extract_ring_one(
        (_, _, s_small): &<Self as Respire>::QueryKey,
        (c_r_hat, c_m_hat_trunc): &<Self as Respire>::AnswerOneCompressed,
    ) -> <Self as Respire>::RecordPackedSmall {
        let neg_s_small_cr =
            (-&(s_small * &IntModCycloEval::from(c_r_hat))).map_ring(|r| IntModCyclo::from(r));
        let mut result = Matrix::<N_VEC, 1, IntModCyclo<D2, Q3>>::zero();
        for i in 0..c_m_hat_trunc.len() {
            for (result_coeff, neg_s_small_c0_coeff) in result[(i, 0)]
                .coeff
                .iter_mut()
                .zip(neg_s_small_cr[(i, 0)].coeff)
            {
                let numer = Q3 as u128 * u64::from(neg_s_small_c0_coeff) as u128;
                let denom = Q2 as u128;
                let div = (numer + denom / 2) / denom;
                *result_coeff = IntMod::from(div as u64);
            }
            result[(i, 0)] += &c_m_hat_trunc[i];
        }
        result.map_ring(|r| r.round_down_into())
    }

    /// The `D3` coefficients of every record packed in the decoded response: coefficient `c` of
    /// record `j` of vector element `i` sits at `j + c * (D2 / D3)` of element `i`. (Upstream
    /// `extract_bytes_one` then bit-unpacked them into bytes; here they stay coefficients.)
    pub fn extract_records_one(
        r: &<Self as Respire>::RecordPackedSmall,
    ) -> Vec<<Self as Respire>::Record> {
        let mut result = Vec::with_capacity(Self::RESPONSE_CHUNK_SIZE);
        for i in 0..N_VEC {
            for j in 0..Self::PACK_RATIO_RESPONSE {
                let record_coeffs: [IntMod<P>; D3] = r[(i, 0)]
                    .coeff
                    .iter()
                    .copied()
                    .skip(j)
                    .step_by(D2 / D3)
                    .collect::<Vec<_>>()
                    .try_into()
                    .unwrap();
                result.push(IntModCyclo::from(record_coeffs));
            }
        }
        result
    }

    pub fn answer_query_unpack(
        ((auto_params_short, auto_params_long), rlwe_to_gsw_params, _, _): &<Self as Respire>::PublicParams,
        ((seed_reg, vec_reg), (seed_gsw, vec_gsw)): &<Self as Respire>::QueryOne,
    ) -> Result<<Self as Respire>::QueryOneExpanded, Error> {
        // A query comes from the other party: its two coefficient vectors must have exactly the
        // lengths the shape fixes (they index a table of `D1` slots).
        if vec_reg.len() != Self::RLWE_COUNT {
            return Err(Error::ShapeMismatch {
                what: "query first-dimension vector",
                expected: Self::RLWE_COUNT as u64,
                got: vec_reg.len() as u64,
            });
        }
        if vec_gsw.len() != Self::GSW_COUNT {
            return Err(Error::ShapeMismatch {
                what: "query fold/rotate vector",
                expected: Self::GSW_COUNT as u64,
                got: vec_gsw.len() as u64,
            });
        }

        let inv = <Self as Respire>::RingQ1Fast::from(mod_inverse(D1 as u64, Q1));
        let mut c_rlwes = {
            let mut c1_reg = IntModCyclo::zero();
            for (i, coeff) in vec_reg.iter().copied().enumerate() {
                c1_reg.coeff[reverse_bits_fast::<D1>(i)] = coeff;
            }
            let mut c_reg = Self::rlwe_recover_from_seeded((
                *seed_reg,
                <Self as Respire>::RingQ1Fast::from(&c1_reg),
            ));
            c_reg[(0, 0)] *= &inv;
            c_reg[(1, 0)] *= &inv;
            vec![c_reg]
        };

        let mut c_gsws = {
            let mut c1_gsw = IntModCyclo::zero();
            for (i, coeff) in vec_gsw.iter().copied().enumerate() {
                c1_gsw.coeff[reverse_bits_fast::<D1>(i)] = coeff;
            }
            let mut c_gsw = Self::rlwe_recover_from_seeded((
                *seed_gsw,
                <Self as Respire>::RingQ1Fast::from(&c1_gsw),
            ));
            c_gsw[(0, 0)] *= &inv;
            c_gsw[(1, 0)] *= &inv;
            vec![c_gsw]
        };

        assert_eq!(1 << auto_params_short.len(), D1);
        assert_eq!(1 << auto_params_long.len(), D1);

        for (i, auto_params_short) in auto_params_short.iter().enumerate() {
            c_rlwes = Self::do_proj_iter::<T_PROJ_SHORT, Z_PROJ_SHORT>(
                i,
                c_rlwes.as_slice(),
                auto_params_short,
            );
            let denom = D1 >> (i + 1);
            c_rlwes.truncate((Self::RLWE_COUNT + denom - 1) / denom);
        }
        assert_eq!(c_rlwes.len(), Self::RLWE_COUNT);

        for (i, auto_params_long) in auto_params_long.iter().enumerate() {
            c_gsws = Self::do_proj_iter::<T_PROJ_LONG, Z_PROJ_LONG>(
                i,
                c_gsws.as_slice(),
                auto_params_long,
            );
            let denom = D1 >> (i + 1);
            c_gsws.truncate((Self::GSW_COUNT + denom - 1) / denom);
        }
        assert_eq!(c_gsws.len(), Self::GSW_COUNT);

        let mut c_gsws_iter = c_gsws
            .chunks_exact(T_GSW)
            .map(|cs| Self::rlwe_to_gsw(rlwe_to_gsw_params, cs));

        let c_gsws_fold = (0..Self::GSW_FOLD_COUNT)
            .map(|_| c_gsws_iter.next().unwrap())
            .collect();
        let c_gsws_rot = (0..Self::GSW_ROT_COUNT)
            .map(|_| c_gsws_iter.next().unwrap())
            .collect();
        assert_eq!(c_gsws_iter.next(), None);

        // TODO measure and report noise through this phase? Difficult because need to know the exact encoding (since they are not rounded to q/p)
        Ok((c_rlwes, c_gsws_fold, c_gsws_rot))
    }

    pub fn answer_first_dim(
        db: &<Self as Respire>::Database,
        rlwes: &[<Self as Respire>::RLWEEncoding],
    ) -> Vec<<Self as Respire>::RLWEEncoding> {
        assert_eq!(rlwes.len(), Self::PACKED_DIM1_SIZE);

        // Flatten + transpose the ciphertexts
        let mut c0s: Vec<u64> = Vec::with_capacity(D1 * Self::PACKED_DIM1_SIZE);
        let mut c1s: Vec<u64> = Vec::with_capacity(D1 * Self::PACKED_DIM1_SIZE);

        for eval_idx in 0..D1 {
            for c in rlwes.iter() {
                let c0_lo = u64::from(c[(0, 0)].proj1.evals[eval_idx]);
                let c0_hi = u64::from(c[(0, 0)].proj2.evals[eval_idx]);
                c0s.push((c0_hi << 32) | c0_lo);

                let c1_lo = u64::from(c[(1, 0)].proj1.evals[eval_idx]);
                let c1_hi = u64::from(c[(1, 0)].proj2.evals[eval_idx]);
                c1s.push((c1_hi << 32) | c1_lo);
            }
        }

        // First dimension processing
        let mut result: Vec<<Self as Respire>::RLWEEncoding> = (0..Self::PACKED_DIM2_SIZE)
            .map(|_| <Self as Respire>::RLWEEncoding::zero())
            .collect();

        // Norm is at most max(Q1A, Q1B)^2 for each term
        // Add one for margin
        let reduce_every = 1 << (64 - 2 * ceil_log(2, max(Q1A, Q1B)) - 1);

        // We want to compute the sum over i of ct_i * db_(i, j).
        // Here db_(i, j) are scalars; ct_i are 2 x 1 matrices.

        for eval_idx in 0..D1 {
            for j in 0..Self::PACKED_DIM2_SIZE {
                let mut sum0_proj1 = 0_u64;
                let mut sum0_proj2 = 0_u64;
                let mut sum1_proj1 = 0_u64;
                let mut sum1_proj2 = 0_u64;

                for i in 0..Self::PACKED_DIM1_SIZE {
                    let lhs0 = c0s[eval_idx * Self::PACKED_DIM1_SIZE + i];
                    let lhs0_proj1 = lhs0 as u32 as u64;
                    let lhs0_proj2 = lhs0 >> 32;

                    let lhs1 = c1s[eval_idx * Self::PACKED_DIM1_SIZE + i];
                    let lhs1_proj1 = lhs1 as u32 as u64;
                    let lhs1_proj2 = lhs1 >> 32;

                    let rhs = db[eval_idx * Self::PACKED_DB_SIZE + j * Self::PACKED_DIM1_SIZE + i];
                    let rhs_proj1 = rhs as u32 as u64;
                    let rhs_proj2 = rhs >> 32;

                    sum0_proj1 += lhs0_proj1 * rhs_proj1;
                    sum0_proj2 += lhs0_proj2 * rhs_proj2;
                    sum1_proj1 += lhs1_proj1 * rhs_proj1;
                    sum1_proj2 += lhs1_proj2 * rhs_proj2;

                    if i % reduce_every == 0 || i == Self::PACKED_DIM1_SIZE - 1 {
                        sum0_proj1 %= Q1A;
                        sum0_proj2 %= Q1B;
                        sum1_proj1 %= Q1A;
                        sum1_proj2 %= Q1B;
                    }
                }

                result[j][(0, 0)].proj1.evals[eval_idx] = IntMod::from(sum0_proj1);
                result[j][(0, 0)].proj2.evals[eval_idx] = IntMod::from(sum0_proj2);
                result[j][(1, 0)].proj1.evals[eval_idx] = IntMod::from(sum1_proj1);
                result[j][(1, 0)].proj2.evals[eval_idx] = IntMod::from(sum1_proj2);
            }
        }

        result
    }

    pub fn answer_fold(
        first_dim_folded: Vec<<Self as Respire>::RLWEEncoding>,
        gsws: &[<Self as Respire>::GSWEncoding],
    ) -> <Self as Respire>::RLWEEncoding {
        assert_eq!(gsws.len(), Self::NU2);
        let fold_size: usize = 2usize.pow(Self::NU2 as u32);

        let mut curr = first_dim_folded;
        let mut curr_size = fold_size;
        for gsw_idx in 0..NU2 {
            curr.truncate(curr_size);
            for fold_idx in 0..curr_size / 2 {
                curr[fold_idx] = Self::select_hom(
                    &curr[fold_idx],
                    &curr[curr_size / 2 + fold_idx],
                    &gsws[gsw_idx],
                );
            }
            curr_size /= 2;
        }
        curr.remove(0)
    }

    pub fn answer_rotate(
        ct: &<Self as Respire>::RLWEEncoding,
        gsws_rot: &[<Self as Respire>::GSWEncoding],
    ) -> <Self as Respire>::RLWEEncoding {
        assert_eq!(gsws_rot.len(), Self::NU3);
        let mut ct_curr = ct.clone();
        for (iter_num, gsw) in gsws_rot.iter().enumerate() {
            let rot = 1 << (Self::NU3 - 1 - iter_num);
            ct_curr =
                Self::select_hom(&ct_curr, &Self::rlwe_mul_x_pow(&ct_curr, 2 * D1 - rot), gsw);
        }
        ct_curr
    }

    pub fn answer_project(
        ((_, auto_params_long), _, _, _): &<Self as Respire>::PublicParams,
        ct: &<Self as Respire>::RLWEEncoding,
    ) -> <Self as Respire>::RLWEEncoding {
        let mut ct_curr = ct.clone();
        let num_proj = Self::NU3;
        let inv = <Self as Respire>::RingQ1Fast::from(mod_inverse(
            2_usize.pow(num_proj as u32) as u64,
            Q1,
        ));
        ct_curr[(0, 0)] *= &inv;
        ct_curr[(1, 0)] *= &inv;

        for (iter_num, auto_params_long) in auto_params_long.iter().enumerate().take(num_proj) {
            ct_curr = Self::do_proj_iter_one::<T_PROJ_LONG, Z_PROJ_LONG>(
                iter_num,
                &ct_curr,
                auto_params_long,
            );
        }
        ct_curr
    }

    pub fn encode_setup<R: CryptoRng + ?Sized>(rng: &mut R) -> <Self as Respire>::RingQ1Fast {
        let mut rng = derive_rng(rng);
        let mut result = <Self as Respire>::RingQ1::zero();
        for coeff in result.coeff.iter_mut() {
            // Uniform over the 2B + 1 integers of [-B, B] (the paper's U[-7, 7], Sec. 4.1).
            *coeff = IntMod::from(
                uniform_below(&mut rng, 2 * SECRET_BOUND + 1) as i64 - SECRET_BOUND as i64,
            );
        }
        <Self as Respire>::RingQ1Fast::from(&result)
    }

    pub fn encode_vec_setup<R: CryptoRng + ?Sized>(
        rng: &mut R,
    ) -> <Self as Respire>::VecEncodingSecret {
        let mut rng = derive_rng(rng);
        let mut result = Matrix::zero();
        for i in 0..N_VEC {
            result[(i, 0)] = <Self as Respire>::RingQ1Fast::from(
                &<Self as Respire>::RingQ1::rand_discrete_gaussian::<_, SECRET_WIDTH_VEC_MILLIONTHS>(
                    &mut rng,
                ),
            );
        }
        result
    }

    pub fn encode_rlwe<R: CryptoRng + ?Sized>(
        s_encode: &<Self as Respire>::EncodingSecret,
        mu: &<Self as Respire>::RingQ1,
        rng: &mut R,
    ) -> <Self as Respire>::RLWEEncoding {
        let mut rng = derive_rng(rng);
        let mut c = Matrix::zero();
        c[(0, 0)] = <Self as Respire>::RingQ1Fast::rand_uniform(&mut rng);
        let e = <Self as Respire>::RingQ1Fast::from(
            &<Self as Respire>::RingQ1::rand_discrete_gaussian::<_, ERROR_WIDTH_MILLIONTHS>(
                &mut rng,
            ),
        );
        let mut c1 = &c[(0, 0)] * s_encode;
        c1 += &e;
        c1 += &<Self as Respire>::RingQ1Fast::from(mu);
        c[(1, 0)] = c1;
        c
    }

    pub fn encode_rlwe_seeded<R: CryptoRng + ?Sized>(
        s_encode: &<Self as Respire>::EncodingSecret,
        mu: &<Self as Respire>::RingQ1,
        rng: &mut R,
    ) -> <Self as Respire>::RLWEEncodingSeeded {
        let mut rng = derive_rng(rng);
        let mut seed = [0u8; 32];
        rng.fill_bytes(&mut seed);
        let c0 = {
            let mut seeded_rng = ChaCha20Rng::from_seed(seed);
            <Self as Respire>::RingQ1Fast::rand_uniform(&mut seeded_rng)
        };
        let e = <Self as Respire>::RingQ1Fast::from(
            &<Self as Respire>::RingQ1::rand_discrete_gaussian::<_, ERROR_WIDTH_MILLIONTHS>(
                &mut rng,
            ),
        );
        let mut c1 = &c0 * s_encode;
        c1 += &e;
        c1 += &<Self as Respire>::RingQ1Fast::from(mu);
        (seed, c1)
    }

    pub fn rlwe_recover_from_seeded(
        (seed, c1): <Self as Respire>::RLWEEncodingSeeded,
    ) -> <Self as Respire>::RLWEEncoding {
        let c0 = {
            let mut seeded_rng = ChaCha20Rng::from_seed(seed);
            <Self as Respire>::RingQ1Fast::rand_uniform(&mut seeded_rng)
        };
        let mut result = Matrix::zero();
        result[(0, 0)] = c0;
        result[(1, 0)] = c1;
        result
    }

    pub fn rand_discrete_gaussian_matrix<
        const WIDTH_MILLIONTHS: u64,
        const N: usize,
        const M: usize,
        T: Rng,
    >(
        rng: &mut T,
    ) -> Matrix<N, M, <Self as Respire>::RingQ1Fast> {
        let mut result = Matrix::zero();
        for r in 0..N {
            for c in 0..M {
                result[(r, c)] = <Self as Respire>::RingQ1Fast::from(
                    &<Self as Respire>::RingQ1::rand_discrete_gaussian::<_, WIDTH_MILLIONTHS>(rng),
                );
            }
        }
        result
    }

    pub fn encode_vec_rlwe<R: CryptoRng + ?Sized>(
        s_vec: &<Self as Respire>::VecEncodingSecret,
        mu: &Matrix<N_VEC, 1, <Self as Respire>::RingQ1>,
        rng: &mut R,
    ) -> <Self as Respire>::VecRLWEEncoding {
        let mut rng = derive_rng(rng);
        let c_r = <Self as Respire>::RingQ1Fast::rand_uniform(&mut rng);
        let e = Self::rand_discrete_gaussian_matrix::<ERROR_WIDTH_VEC_MILLIONTHS, N_VEC, 1, _>(
            &mut rng,
        );
        let mut c_m = s_vec * &c_r;
        c_m += &e;
        c_m += &mu.map_ring(|r| <Self as Respire>::RingQ1Fast::from(r));
        (c_r, c_m)
    }

    pub fn decode_rlwe(
        s_encode: &<Self as Respire>::EncodingSecret,
        c: &<Self as Respire>::RLWEEncoding,
    ) -> <Self as Respire>::RingQ1 {
        <Self as Respire>::RingQ1::from(&(&c[(1, 0)] - &(&c[(0, 0)] * s_encode)))
    }

    pub fn decode_vec_rlwe(
        s_vec: &<Self as Respire>::VecEncodingSecret,
        (c_r, c_m): &<Self as Respire>::VecRLWEEncoding,
    ) -> Matrix<N_VEC, 1, <Self as Respire>::RingQ1> {
        (c_m - &(s_vec * c_r)).map_ring(|r| <Self as Respire>::RingQ1::from(r))
    }

    pub fn encode_gsw<R: CryptoRng + ?Sized>(
        s_encode: &<Self as Respire>::EncodingSecret,
        mu: &<Self as Respire>::RingQ1,
        rng: &mut R,
    ) -> <Self as Respire>::GSWEncoding {
        let mut rng = derive_rng(rng);
        let a_t: Matrix<1, M_GSW, <Self as Respire>::RingQ1Fast> = Matrix::rand_uniform(&mut rng);
        let e_mat =
            Self::rand_discrete_gaussian_matrix::<ERROR_WIDTH_MILLIONTHS, 1, M_GSW, _>(&mut rng);
        let c_mat: Matrix<2, M_GSW, <Self as Respire>::RingQ1Fast> =
            &Matrix::stack(&a_t, &(&(&a_t * s_encode) + &e_mat))
                + &(&build_gadget::<<Self as Respire>::RingQ1Fast, 2, M_GSW, Z_GSW, T_GSW>()
                    * &<Self as Respire>::RingQ1Fast::from(mu));
        c_mat
    }

    pub fn decode_gsw_scaled(
        s_encode: &<Self as Respire>::EncodingSecret,
        c: &<Self as Respire>::GSWEncoding,
        scale: &<Self as Respire>::RingQ1Fast,
    ) -> <Self as Respire>::RingQ1 {
        let scaled_ident = &Matrix::<2, 2, <Self as Respire>::RingQ1Fast>::identity() * scale;
        let mut s_t = Matrix::<1, 2, <Self as Respire>::RingQ1Fast>::zero();
        s_t[(0, 0)] = (-s_encode).clone();
        s_t[(0, 1)] = <Self as Respire>::RingQ1Fast::one();
        let result_q_fast_mat = &(&s_t * c)
            * &gadget_inverse::<<Self as Respire>::RingQ1Fast, 2, M_GSW, 2, Z_GSW, T_GSW>(
                &scaled_ident,
            );
        let result_q = <Self as Respire>::RingQ1::from(&result_q_fast_mat[(0, 1)]);
        <Self as Respire>::RingQ1::from(result_q)
    }

    pub fn rlwe_sub_hom(
        lhs: &<Self as Respire>::RLWEEncoding,
        rhs: &<Self as Respire>::RLWEEncoding,
    ) -> <Self as Respire>::RLWEEncoding {
        lhs - rhs
    }

    pub fn hybrid_mul_hom(
        rlwe: &<Self as Respire>::RLWEEncoding,
        gsw: &<Self as Respire>::GSWEncoding,
    ) -> <Self as Respire>::RLWEEncoding {
        gsw * &gadget_inverse::<<Self as Respire>::RingQ1Fast, 2, M_GSW, 1, Z_GSW, T_GSW>(rlwe)
    }

    pub fn select_hom(
        c0: &<Self as Respire>::RLWEEncoding,
        c1: &<Self as Respire>::RLWEEncoding,
        b: &<Self as Respire>::GSWEncoding,
    ) -> <Self as Respire>::RLWEEncoding {
        let c1_sub_c0 = Self::rlwe_sub_hom(c1, c0);
        let c1_sub_c0_mul_b = Self::hybrid_mul_hom(&c1_sub_c0, b);
        c0 + &c1_sub_c0_mul_b
    }

    pub fn rlwe_mul_x_pow(
        c: &<Self as Respire>::RLWEEncoding,
        k: usize,
    ) -> <Self as Respire>::RLWEEncoding {
        c.map_ring(|x| x.mul_x_pow(k))
    }

    pub fn gsw_mul_x_pow(
        c: &<Self as Respire>::GSWEncoding,
        k: usize,
    ) -> <Self as Respire>::GSWEncoding {
        c.map_ring(|x| x.mul_x_pow(k))
    }

    pub fn auto_setup<const LEN: usize, const BASE: u64, R: CryptoRng + ?Sized>(
        tau_power: usize,
        s_encode: &<Self as Respire>::RingQ1Fast,
        rng: &mut R,
    ) -> <Self as Respire>::AutoParams<LEN> {
        let mut rng = derive_rng(rng);
        let a_t: Matrix<1, LEN, <Self as Respire>::RingQ1Fast> = Matrix::rand_uniform(&mut rng);
        let e_t =
            Self::rand_discrete_gaussian_matrix::<ERROR_WIDTH_MILLIONTHS, 1, LEN, _>(&mut rng);
        let mut bottom = &a_t * s_encode;
        bottom += &e_t;
        bottom -= &(&build_gadget::<<Self as Respire>::RingQ1Fast, 1, LEN, BASE, LEN>()
            * &s_encode.auto(tau_power));
        (Matrix::stack(&a_t, &bottom), tau_power)
    }

    pub fn auto_hom<const LEN: usize, const BASE: u64>(
        (w_mat, tau_power): &<Self as Respire>::AutoParams<LEN>,
        c: &<Self as Respire>::RLWEEncoding,
    ) -> <Self as Respire>::RLWEEncoding {
        let c0 = &c[(0, 0)];
        let c1 = &c[(1, 0)];
        let mut g_inv_tau_c0 = Matrix::<LEN, 1, <Self as Respire>::RingQ1Fast>::zero();

        <<Self as Respire>::RingQ1Fast as RingElementDecomposable<BASE, LEN>>::decompose_into_mat(
            &c0.auto(*tau_power),
            &mut g_inv_tau_c0,
            0,
            0,
        );
        let mut result = w_mat * &g_inv_tau_c0;

        result[(1, 0)] += &c1.auto(*tau_power);
        result
    }

    ///
    /// Perform a single iteration of the coefficient expansion algorithm, doubling the length of the
    /// input ciphertexts.
    ///
    /// # Parameters
    /// * `which_iter`: the zero-indexed iteration number; the ciphertexts are assumed to be
    ///   encryptions of plaintexts that only have coefficients of degree divisible `2^which_iter`.
    /// * `cts`: the input ciphertexts
    /// * `auto_params`: the automorphism public params, which should have power equal to `D1 / 2^which_iter + 1`
    ///
    pub fn do_proj_iter<const LEN: usize, const BASE: u64>(
        which_iter: usize,
        cts: &[<Self as Respire>::RLWEEncoding],
        auto_params: &<Self as Respire>::AutoParams<LEN>,
    ) -> Vec<<Self as Respire>::RLWEEncoding> {
        assert_eq!(auto_params.1, (D1 >> which_iter) + 1);
        let len = cts.len();
        let mut cts_new = Vec::with_capacity(2 * len);
        cts_new.resize(2 * len, Matrix::zero());
        for (j, ct) in cts.iter().enumerate() {
            let shift_exp = 1 << which_iter;
            let shift_auto_exp = (shift_exp * auto_params.1) % (2 * D1);

            let ct_shifted = Self::rlwe_mul_x_pow(ct, 2 * D1 - shift_exp);
            let ct_auto = Self::auto_hom::<LEN, BASE>(auto_params, ct);
            let ct_auto_shifted = Self::rlwe_mul_x_pow(&ct_auto, 2 * D1 - shift_auto_exp);

            cts_new[2 * j] = ct + &ct_auto;
            cts_new[2 * j + 1] = &ct_shifted + &ct_auto_shifted;
        }
        cts_new
    }

    ///
    /// Same as do_proj_iter, but only does one side of the projection
    ///
    pub fn do_proj_iter_one<const LEN: usize, const BASE: u64>(
        which_iter: usize,
        ct: &<Self as Respire>::RLWEEncoding,
        auto_params: &<Self as Respire>::AutoParams<LEN>,
    ) -> <Self as Respire>::RLWEEncoding {
        assert_eq!(auto_params.1, (D1 >> which_iter) + 1);
        let ct_auto = Self::auto_hom::<LEN, BASE>(auto_params, ct);
        ct + &ct_auto
    }

    pub fn rlwe_to_gsw_setup<R: CryptoRng + ?Sized>(
        s_encode: &<Self as Respire>::EncodingSecret,
        rng: &mut R,
    ) -> <Self as Respire>::RLWEToGSWParams {
        let mut rng = derive_rng(rng);
        let a_t = Matrix::<1, M_RLWE_TO_GSW, <Self as Respire>::RingQ1Fast>::rand_uniform(&mut rng);
        let e_mat =
            Self::rand_discrete_gaussian_matrix::<ERROR_WIDTH_MILLIONTHS, 1, M_RLWE_TO_GSW, _>(
                &mut rng,
            );
        let mut bottom = &a_t * s_encode;
        bottom += &e_mat;
        let g_vec = build_gadget::<
            <Self as Respire>::RingQ1Fast,
            1,
            T_RLWE_TO_GSW,
            Z_RLWE_TO_GSW,
            T_RLWE_TO_GSW,
        >();
        let mut s_encode_tensor_g =
            Matrix::<1, M_RLWE_TO_GSW, <Self as Respire>::RingQ1Fast>::zero();
        s_encode_tensor_g.copy_into(&g_vec, 0, T_RLWE_TO_GSW);
        s_encode_tensor_g.copy_into(&(&g_vec * &(-s_encode)), 0, 0);
        bottom -= &(&s_encode_tensor_g * s_encode);

        Matrix::stack(&a_t, &bottom)
    }

    pub fn rlwe_to_gsw(
        v_mat: &<Self as Respire>::RLWEToGSWParams,
        cs: &[<Self as Respire>::RLWEEncoding],
    ) -> <Self as Respire>::GSWEncoding {
        let mut result = Matrix::<2, M_GSW, <Self as Respire>::RingQ1Fast>::zero();
        let mut c_hat = Matrix::<2, T_GSW, <Self as Respire>::RingQ1Fast>::zero();
        for (i, ci) in cs.iter().enumerate() {
            c_hat.copy_into(ci, 0, i);
        }
        let g_inv_c_hat = gadget_inverse::<
            <Self as Respire>::RingQ1Fast,
            2,
            M_RLWE_TO_GSW,
            T_GSW,
            Z_RLWE_TO_GSW,
            T_RLWE_TO_GSW,
        >(&c_hat);
        let v_g_inv_c_hat = v_mat * &g_inv_c_hat;
        result.copy_into(&v_g_inv_c_hat, 0, 0);
        for (i, ci) in cs.iter().enumerate() {
            result.copy_into(ci, 0, T_GSW + i);
        }

        // No permutation needed for scalar RLWE encoding
        result
    }

    pub fn compress_setup<R: CryptoRng + ?Sized>(
        s_from: &<Self as Respire>::VecEncodingSecretQ2,
        s_to: &<Self as Respire>::VecEncodingSecretQ2,
        rng: &mut R,
    ) -> <Self as Respire>::CompressParams {
        let mut rng = derive_rng(rng);
        let a_t = Matrix::<1, T_COMPRESS, IntModCycloEval<D1, Q2>>::rand_uniform(&mut rng);
        let e_mat = Matrix::<N_VEC, T_COMPRESS, IntModCycloEval<D1, Q2>>::rand_discrete_gaussian::<
            _,
            ERROR_WIDTH_COMPRESS_MILLIONTHS,
        >(&mut rng);
        let mut b_mat = &(-s_from)
            * &build_gadget::<IntModCycloEval<D1, Q2>, 1, T_COMPRESS, Z_COMPRESS, T_COMPRESS>();
        b_mat += &(s_to * &a_t);
        b_mat += &e_mat;
        (a_t, b_mat)
    }

    pub fn vectorize_setup<R: CryptoRng + ?Sized>(
        s_scal: &<Self as Respire>::EncodingSecret,
        s_vec: &<Self as Respire>::VecEncodingSecret,
        rng: &mut R,
    ) -> <Self as Respire>::VectorizeParams {
        let mut rng = derive_rng(rng);
        let mut result = Vec::with_capacity(N_VEC);
        for i in 0..N_VEC {
            let mut unit = Matrix::<N_VEC, 1, <Self as Respire>::RingQ1Fast>::zero();
            unit[(i, 0)] = <Self as Respire>::RingQ1Fast::one();
            let unit = unit;

            let a_t =
                Matrix::<1, T_VECTORIZE, <Self as Respire>::RingQ1Fast>::rand_uniform(&mut rng);
            let e_mat = Self::rand_discrete_gaussian_matrix::<
                ERROR_WIDTH_VEC_MILLIONTHS,
                N_VEC,
                T_VECTORIZE,
                _,
            >(&mut rng);
            let mut bottom = s_vec * &a_t;
            bottom += &e_mat;
            let embedding =
                &(&unit * s_scal) * &build_gadget::<_, 1, T_VECTORIZE, Z_VECTORIZE, T_VECTORIZE>();
            bottom -= &embedding;
            result.push((a_t, bottom));
        }
        result
    }

    pub fn scal_to_vec(
        s_scal_to_vec: &<Self as Respire>::VectorizeParams,
        cs: &[<Self as Respire>::RLWEEncoding; N_VEC],
    ) -> <Self as Respire>::VecRLWEEncoding {
        let mut result_rand = <Self as Respire>::RingQ1Fast::zero();
        let mut result_embed = Matrix::<N_VEC, 1, <Self as Respire>::RingQ1Fast>::zero();
        for (i, c) in cs.iter().enumerate() {
            let c0 = &c[(0, 0)];
            let c1 = &c[(1, 0)];
            let g_inv = gadget_inverse_scalar::<_, Z_VECTORIZE, T_VECTORIZE>(c0);
            result_rand += &(&s_scal_to_vec[i].0 * &g_inv)[(0, 0)];
            result_embed += &(&s_scal_to_vec[i].1 * &g_inv);
            result_embed[(i, 0)] += c1;
        }
        (result_rand, result_embed)
    }

    pub fn noise_variance(
        s_scal: &<Self as Respire>::EncodingSecret,
        c: &<Self as Respire>::RLWEEncoding,
    ) -> f64 {
        let decoded: <Self as Respire>::RingQ1 = Self::decode_rlwe(&s_scal, c);
        let message: <Self as Respire>::RingP = decoded.round_down_into();
        let noise: <Self as Respire>::RingQ1 = &decoded - &message.scale_up_into();

        let mut sum = 0_f64;
        let mut samples = 0_usize;

        for e in noise.coeff.iter() {
            let e_sq = (e.norm() as f64) * (e.norm() as f64);
            sum += e_sq;
            samples += 1;
        }

        sum / samples as f64
    }

    /// Mean square and maximum absolute value of the noise coefficients of `c` (see
    /// `noise_variance`).
    pub fn noise_stats(
        s_scal: &<Self as Respire>::EncodingSecret,
        c: &<Self as Respire>::RLWEEncoding,
    ) -> (f64, f64) {
        let decoded: <Self as Respire>::RingQ1 = Self::decode_rlwe(&s_scal, c);
        let message: <Self as Respire>::RingP = decoded.round_down_into();
        let noise: <Self as Respire>::RingQ1 = &decoded - &message.scale_up_into();
        let mut sum = 0_f64;
        let mut max_abs = 0_f64;
        let mut samples = 0_usize;
        for e in noise.coeff.iter() {
            let a = e.norm() as f64;
            sum += a * a;
            max_abs = max_abs.max(a);
            samples += 1;
        }
        (sum / samples as f64, max_abs)
    }

    fn variance_to_subgaussian_bits(x: f64) -> f64 {
        // Subgaussian widths = sqrt(2*pi) * (standard deviation)
        (x * (2f64 * PI)).log2() / 2f64
    }

    pub fn noise_subgaussian_bits(
        s_scal: &<Self as Respire>::EncodingSecret,
        c: &<Self as Respire>::RLWEEncoding,
    ) -> f64 {
        Self::variance_to_subgaussian_bits(Self::noise_variance(s_scal, c))
    }

    pub fn noise_subgaussian_bits_vec(
        s_vec: &<Self as Respire>::VecEncodingSecret,
        (cr, cm): &<Self as Respire>::VecRLWEEncoding,
    ) -> f64 {
        let mut total = 0_f64;
        for i in 0..N_VEC {
            let mut fake_ct = Matrix::zero();
            fake_ct[(0, 0)] = cr.clone();
            fake_ct[(1, 0)] = cm[(i, 0)].clone();
            let fake_s = s_vec[(i, 0)].clone();
            total += Self::noise_variance(&fake_s, &fake_ct);
        }
        Self::variance_to_subgaussian_bits(total / N_VEC as f64)
    }

    pub fn params_query_size() -> usize {
        Self::BATCH_SIZE * Self::params_query_one_size()
    }

    pub fn params_record_size() -> usize {
        Self::BATCH_SIZE * Self::params_record_one_size()
    }

    ///
    /// size, number of full vectors, remainder size
    ///
    pub fn params_response_info() -> (usize, usize, usize) {
        let num_ring_elem = Self::BATCH_SIZE.div_ceil(Self::PACK_RATIO_RESPONSE);
        let num_full_vecs = num_ring_elem / Self::N_VEC;
        let num_rem = num_ring_elem % Self::N_VEC;

        let full_vec_size = Self::params_response_one_size(Self::N_VEC);
        let rem_vec_size = if num_rem > 0 {
            Self::params_response_one_size(num_rem)
        } else {
            0
        };
        (
            num_full_vecs * full_vec_size + rem_vec_size,
            num_full_vecs,
            num_rem,
        )
    }

    pub fn params_rate() -> f64 {
        (Self::params_record_size() as f64) / (Self::params_response_info().0 as f64)
    }
});
