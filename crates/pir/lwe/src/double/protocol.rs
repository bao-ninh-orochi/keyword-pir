// PORTED-FROM: simplepir pir/double_pir.go @ e9020b03bf2872c75b8954e749e32408b5db87ed (MIT)
// PORTED-FROM: simplepir pir/database.go @ e9020b03bf2872c75b8954e749e32408b5db87ed (MIT)
// Changed: the four algorithms `Setup`, `Query`, `Answer` and `Recover` of `DoublePIR`, on the
// `Matrix` type of `kernel.rs`. Single query only: the batch loop of `Answer` and `batch_index` of
// `Recover` are dropped (`num_queries = 1`, `batch_sz = DB.Data.Rows`), and with it the list of
// per-batch second-level queries: `X = Ne = w` always, so `Ne / X = 1` and a query holds one
// `query2`. The shared state is the two matrices `A1` and `A2` passed in (expanded from seeds by
// `mod.rs`, replacing `MatrixRand` and the global PRG); `Init*`, `DecompressState`, `FakeSetup`,
// `GetBW`, `PickParams*` and `Reset` are not ported. `Query` draws its secret and error from the
// caller's `rng` (`Simple::sample_secret` and `Simple::sample_error`, uniform over `Z_q` and the
// discrete Gaussian of sigma = 6.4 as `MatrixRand` and `MatrixGaussian`), in the reference's order
// (`secret1`, `err1`, `secret2`, `err2`); the query vectors are not zero padded to a multiple of 3
// (`AppendZeros`): `Answer` pads them. The three offset corrections of `Recover` (`val1`, `val2`,
// `val3`, which undo the `+ p/2` the server adds before packing) are computed by `Query` and kept in
// the client state, because `Recover` of the framework sees neither the query nor `A2`. `Recover`
// reads the rows of `H2` and `h1` in place instead of copying and concatenating them into one
// `hint` matrix per element, and returns the `w` elements instead of `ReconstructElem` combining
// them into one integer. `ReconstructElem`'s step `(v + p/2) mod q mod p` is `element_of`.

//! Setup, Query, Answer and Recover of DoublePIR (Henzinger et al., USENIX Security 2023, Figure
//! 14 and `double_pir.go`).
//!
//! Notation of the reference: the database `D` is `l x m` over `Z_p` (one record is `X = w`
//! consecutive rows of one column), `A1` is `m x n`, `A2` is `(l/X) x n`, `delta` is the number of
//! base-`p` digits of an element of `Z_q`.
//!
//! - Setup: `H1 = D A1` (`l x n`), decomposed into digits and reshaped to `H1'` (`X n delta x l/X`),
//!   `H2 = H1' A2`; the server keeps `D`, `H1'` (both packed) and `A2` transposed, the client
//!   downloads `H2`.
//! - Query: `q1 = A1 s1 + e1 + Delta u_col` (`m`), `q2 = A2 s2 + e2 + Delta u_rb` (`l/X`).
//! - Answer: `a1 = D q1` (`l`); the digits of `a1` form the second-level database `a1'`
//!   (`delta X x l/X`); the server returns `h1 = a1' A2`, `a2 = H1' q2` and `h2 = a1' q2`.
//! - Recover: from `a2 - H2 s2` the client reads the `n` entries of `H1` of the record's rows,
//!   from `h2 - h1 s2` the entries of `a1`, and `a1 - s1 H1` rounds to the record.

use keyword_pir_core::{Error, Result};
use zeroize::Zeroizing;

use super::kernel::{
    BASIS, COMPRESSION, Matrix, mat_mul, mat_mul_transposed_packed, mat_mul_vec_packed,
};
use super::params::Params;
use crate::scheme::{LweScheme, Simple};

/// What the server keeps next to the packed database (`server` state of `Setup`).
pub(crate) struct ServerState {
    /// `H1'` packed: `X n delta` rows, `ceil((l/X) / 3)` columns.
    pub(crate) h1: Matrix,
    /// `A2` zero padded to a multiple of 3 rows, transposed: `n x 3 ceil((l/X) / 3)`.
    pub(crate) a2_transpose: Matrix,
}

/// `Setup`. `db` is the `l x m` database with entries in `[-p/2, p/2)` (as `u32`); on return it is
/// the packed database (`l x ceil(m/3)`, entries in `[0, p)`). Returns the server state and the
/// hint `H2` (`X n delta x n`) the client downloads.
pub(crate) fn setup(
    db: &mut Matrix,
    a1: &Matrix,
    a2: &Matrix,
    p: &Params,
    x: usize,
) -> Result<(ServerState, Matrix)> {
    let modulus = u32::try_from(p.p).map_err(|_| Error::invariant("p exceeds u32"))?;
    let delta = to_usize(p.delta())?;
    let half = modulus / 2;

    let mut h1 = mat_mul(db, a1)?;
    h1.transpose();
    h1.expand(modulus, delta)?;
    h1.concat_cols(x)?;

    let h2 = mat_mul(&h1, a2)?;

    // pack the database more tightly, because the online computation is memory-bound
    db.add(half);
    db.squish(BASIS, COMPRESSION)?;

    h1.add(half);
    h1.squish(BASIS, COMPRESSION)?;

    let mut a2_copy = a2.clone();
    if a2_copy.rows % COMPRESSION != 0 {
        let extra = COMPRESSION - a2_copy.rows % COMPRESSION;
        a2_copy.rows += extra;
        a2_copy.data.resize(a2_copy.rows * a2_copy.cols, 0);
    }
    a2_copy.transpose();

    Ok((
        ServerState {
            h1,
            a2_transpose: a2_copy,
        },
        h2,
    ))
}

fn to_usize(v: u64) -> Result<usize> {
    usize::try_from(v).map_err(|_| Error::invariant("value exceeds usize"))
}

/// The client's per-query secrets and offset corrections (`client` state of `Query`, plus the
/// `val1`, `val2`, `val3` of `Recover`).
pub(crate) struct ClientState {
    pub(crate) secret1: Zeroizing<Vec<u32>>,
    pub(crate) secret2: Zeroizing<Vec<u32>>,
    /// `-(p/2) * sum(q1)`.
    pub(crate) val1: u32,
    /// `-(p/2) * sum(q2)`.
    pub(crate) val2: u32,
    /// `-(p/2) * sum_r A2[r][j]` for `j < n`.
    pub(crate) val3: Vec<u32>,
}

/// `A * s` for a row-major `rows x n` matrix and a length-`n` vector, wrapping in `Z_{2^32}`.
fn a_times_s(a: &Matrix, s: &[u32]) -> Vec<u32> {
    a.data
        .chunks_exact(a.cols)
        .map(|row| {
            row.iter()
                .zip(s)
                .fold(0u32, |acc, (&x, &y)| acc.wrapping_add(x.wrapping_mul(y)))
        })
        .collect()
}

/// `Query(i)`: the two query vectors for the cell at column `i % m` of row block `i / m`.
///
/// The index is checked against the dimensions before anything is sampled.
pub(crate) fn query<R: rand_core::CryptoRng + ?Sized>(
    i: u64,
    a1: &Matrix,
    a2: &Matrix,
    p: &Params,
    rng: &mut R,
) -> Result<(ClientState, Vec<u32>, Vec<u32>)> {
    let m = a1.rows;
    let rb = a2.rows;
    let n = a1.cols;
    let m64 = keyword_pir_core::num::u64_of(m);
    let i1 = to_usize(i / m64)?;
    let i2 = to_usize(i % m64)?;
    if i1 >= rb {
        return Err(Error::IndexOutOfRange {
            what: "cell",
            index: i,
            bound: m64 * keyword_pir_core::num::u64_of(rb),
        });
    }
    let big_delta = u32::try_from(p.big_delta()).map_err(|_| Error::invariant("Delta"))?;
    let half = u32::try_from(p.p / 2).map_err(|_| Error::invariant("p"))?;

    let mut secret1 = Zeroizing::new(vec![0u32; n]);
    Simple::sample_secret(rng, &mut secret1);
    let mut err1 = Zeroizing::new(vec![0u32; m]);
    Simple::sample_error(rng, &mut err1);
    let mut query1 = a_times_s(a1, &secret1);
    for (q, e) in query1.iter_mut().zip(err1.iter()) {
        *q = q.wrapping_add(*e);
    }
    query1[i2] = query1[i2].wrapping_add(big_delta);

    let mut secret2 = Zeroizing::new(vec![0u32; n]);
    Simple::sample_secret(rng, &mut secret2);
    let mut err2 = Zeroizing::new(vec![0u32; rb]);
    Simple::sample_error(rng, &mut err2);
    let mut query2 = a_times_s(a2, &secret2);
    for (q, e) in query2.iter_mut().zip(err2.iter()) {
        *q = q.wrapping_add(*e);
    }
    query2[i1] = query2[i1].wrapping_add(big_delta);

    // The corrections of `Recover`: the server added `p/2` to every database and hint entry.
    let neg_half_sum = |v: &[u32]| {
        half.wrapping_mul(v.iter().fold(0u32, |a, &b| a.wrapping_add(b)))
            .wrapping_neg()
    };
    let val1 = neg_half_sum(&query1);
    let val2 = neg_half_sum(&query2);
    let mut val3 = vec![0u32; n];
    for row in a2.data.chunks_exact(n) {
        for (v, &a) in val3.iter_mut().zip(row) {
            *v = v.wrapping_add(a);
        }
    }
    for v in &mut val3 {
        *v = half.wrapping_mul(*v).wrapping_neg();
    }

    Ok((
        ClientState {
            secret1,
            secret2,
            val1,
            val2,
            val3,
        },
        query1,
        query2,
    ))
}

/// Zero pad a vector to a multiple of `COMPRESSION` (`AppendZeros`) as a column matrix.
fn padded_column(v: &[u32]) -> Result<Matrix> {
    let mut data = v.to_vec();
    data.resize(v.len().div_ceil(COMPRESSION) * COMPRESSION, 0);
    Matrix::from_vec(data.len(), 1, data)
}

/// The three matrices of an answer (`msg.Data` of `Answer`): `h1` (`delta X x n`), `a2`
/// (`X n delta x 1`), `h2` (`delta X x 1`).
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct AnswerParts {
    pub(crate) h1: Vec<u32>,
    pub(crate) a2: Vec<u32>,
    pub(crate) h2: Vec<u32>,
}

/// `Answer`. `db` is the packed database, `q1` and `q2` the (unpadded) query vectors; the caller
/// has checked their lengths against `m` and `l/X`.
pub(crate) fn answer(
    db: &Matrix,
    server: &ServerState,
    q1: &[u32],
    q2: &[u32],
    p: &Params,
    x: usize,
) -> Result<AnswerParts> {
    let modulus = u32::try_from(p.p).map_err(|_| Error::invariant("p exceeds u32"))?;
    let delta = to_usize(p.delta())?;
    let q1 = padded_column(q1)?;
    let q2 = padded_column(q2)?;

    let mut a1 = mat_mul_vec_packed(db, &q1, BASIS, COMPRESSION)?;
    a1.transpose_and_expand_and_concat_cols_and_squish(modulus, delta, x, BASIS, COMPRESSION)?;
    let h1 = mat_mul_transposed_packed(&a1, &server.a2_transpose, BASIS, COMPRESSION)?;
    let a2 = mat_mul_vec_packed(&server.h1, &q2, BASIS, COMPRESSION)?;
    let h2 = mat_mul_vec_packed(&a1, &q2, BASIS, COMPRESSION)?;
    Ok(AnswerParts {
        h1: h1.data,
        a2: a2.data,
        h2: h2.data,
    })
}

/// `ReconstructElem` for one `Z_p` element: `(v + p/2) mod q mod p`.
fn element_of(v: u64, p: &Params) -> u32 {
    (((v + p.p / 2) % (1 << 32)) % p.p) as u32
}

/// `Recover`: the `x` elements of the record. `hint` is `H2` (`X n delta x n`), `answer` the three
/// parts (lengths checked by the caller), `state` the secrets and corrections of the query.
pub(crate) fn recover(
    hint: &[u32],
    answer: &AnswerParts,
    state: &ClientState,
    p: &Params,
    x: usize,
) -> Result<Vec<u32>> {
    let n = state.secret1.len();
    let delta = to_usize(p.delta())?;
    let nd = n * delta;
    let modulus = u32::try_from(p.p).map_err(|_| Error::invariant("p exceeds u32"))?;
    let s2: &[u32] = &state.secret2;
    let dot = |row: &[u32]| {
        row.iter()
            .zip(s2)
            .fold(0u32, |acc, (&a, &b)| acc.wrapping_add(a.wrapping_mul(b)))
    };
    // `h1` gets `val3[j]` added to every entry of column `j`: `(h1 + 1 val3ᵀ) s2 = h1 s2 + <val3, s2>`.
    let val3_s2 = dot(&state.val3);

    let mut elems = Vec::with_capacity(x);
    for e in 0..x {
        // The `n delta` entries of `a2` and the `delta` entries of `h2` of this element, offset-corrected.
        let mut vec = Zeroizing::new(Matrix::zeros(nd + delta, 1)?);
        for r in 0..nd {
            let hint_row = &hint[(e * nd + r) * n..(e * nd + r + 1) * n];
            vec.data[r] = answer.a2[e * nd + r]
                .wrapping_add(state.val2)
                .wrapping_sub(dot(hint_row));
        }
        for f in 0..delta {
            let h1_row = &answer.h1[(e * delta + f) * n..(e * delta + f + 1) * n];
            vec.data[nd + f] = answer.h2[e * delta + f]
                .wrapping_add(state.val2)
                .wrapping_sub(dot(h1_row).wrapping_add(val3_s2));
        }
        vec.round(p);
        vec.contract(modulus, delta)?;

        // `vec` is now `(H1[row][0..n], a1[row])`; `a1[row] - s1 . H1[row]` rounds to the element.
        let mut noised = vec.data[n].wrapping_add(state.val1);
        for (&s, &h) in state.secret1.iter().zip(&vec.data[..n]) {
            noised = noised.wrapping_sub(s.wrapping_mul(h));
        }
        elems.push(element_of(p.round(u64::from(noised)), p));
    }
    Ok(elems)
}
