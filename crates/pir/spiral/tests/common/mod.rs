//! Test support: the client and server steps of one Spiral round, written against the ported
//! modules only. `SpiralPir` runs the same sequence behind `IndexPir`; these tests drive the steps by hand, because
//! they also sum partial answers before the one modulus switch (`AdditivePir` is not implemented, D144):
//! keygen, query, `answer_partial`, add, `pack_and_encode`, decode.
#![allow(dead_code)] // each test file uses a part of it

use keyword_pir_core::rand_core::CryptoRng;
use keyword_pir_core::{CellMatrix, Error, PlainSpace, Result};
use keyword_pir_spiral::db::SpiralDb;
use keyword_pir_spiral::params::SpiralParams;
use keyword_pir_spiral::spiral::client::{Client, PublicParameters, Query};
use keyword_pir_spiral::spiral::server::{
    PartialAnswer, add_partial_into, answer_partial, pack_and_encode,
};

/// A record matrix: `rows` records of `width` cells over `Z_{2^kappa}`, one lane.
pub fn records(kappa: u32, rows: u32, width: u32, cells: Vec<u16>) -> Result<CellMatrix> {
    CellMatrix::new(PlainSpace::pow2(kappa)?, rows, 1, width, cells)
}

/// Client key and public parameters.
pub fn keygen<R: CryptoRng + ?Sized>(
    params: &SpiralParams,
    rng: &mut R,
) -> (Client, PublicParameters) {
    let mut client = Client::init(params.vendored());
    let pp = client.generate_keys(rng);
    (client, pp)
}

/// The query for item `row`.
pub fn query<R: CryptoRng + ?Sized>(
    params: &SpiralParams,
    key: &Client,
    row: u32,
    rng: &mut R,
) -> Result<Query> {
    if key.params() != params.vendored() {
        return Err(Error::Mismatch {
            what: "key was built under different parameters",
        });
    }
    key.generate_query(row as usize, rng)
}

/// The server's first stage on one database.
pub fn partial(
    params: &SpiralParams,
    pp: &PublicParameters,
    db: &SpiralDb,
    q: &Query,
) -> Result<PartialAnswer> {
    if db.vendored_params() != params.vendored() {
        return Err(Error::Mismatch {
            what: "database was set up under different parameters",
        });
    }
    answer_partial(params.vendored(), pp, q, db.words())
}

/// Sum the partial answers modulo `q` and switch once.
pub fn aggregate(
    params: &SpiralParams,
    pp: &PublicParameters,
    partials: &[PartialAnswer],
) -> Result<Vec<u8>> {
    let (first, rest) = partials
        .split_first()
        .ok_or(Error::invalid("no partials"))?;
    let mut sum = first.clone();
    for p in rest {
        add_partial_into(&mut sum, p)?;
    }
    pack_and_encode(params.vendored(), pp, &sum)
}

/// One answer: a single partial answer, switched.
pub fn finalize(
    params: &SpiralParams,
    pp: &PublicParameters,
    partial: &PartialAnswer,
) -> Result<Vec<u8>> {
    pack_and_encode(params.vendored(), pp, partial)
}

/// Decode `answer` and return the first `width` coefficients.
pub fn decode(params: &SpiralParams, key: &Client, width: u32, answer: &[u8]) -> Result<Vec<u32>> {
    let result = key.decode_response_raw(answer)?;
    if *params.vendored() != result.params {
        return Err(Error::Mismatch {
            what: "key was built under different parameters",
        });
    }
    let coeffs = result
        .data
        .get(..width as usize)
        .ok_or(Error::ShapeMismatch {
            what: "decoded item",
            expected: u64::from(width),
            got: result.data.len() as u64,
        })?;
    Ok(coeffs.iter().map(|&c| c as u32).collect())
}
