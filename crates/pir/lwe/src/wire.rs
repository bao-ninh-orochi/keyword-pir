//! `Wire` forms of the LWE objects (design 04 sections 2 and 10.1, D51).
//!
//! - [`LweQuery`] and [`LweAnswer`] are one leaf vector: a `u32` count, then the elements
//!   (`payload_len = 4·len`, `encoded_len = 4 + payload_len`).
//! - [`LwePublic`] is a 20-byte header (`flavor`, `kappa`, `centering`, a zero pad byte, then `n`,
//!   `rho`, `L`, `w` as `u32` little-endian), the 32-byte matrix seed, and the hint as a leaf vector
//!   (`payload_len = 52 + 4nω`, `encoded_len = payload_len + 4`).
//!
//! `decode` is context-free and never trusts a count: every header field is range-checked and the
//! hint count must equal `n·ω` and fit in the remaining bytes BEFORE anything is allocated.

use keyword_pir_core::wire::{LEAF_COUNT_BYTES, get_u32s, put_u32s, take};
use keyword_pir_core::{Error, Limits, Result, Seed, Wire};

use crate::engine::{Answer, Query};
use crate::lwe::{LweAnswer, LwePublic, LweQuery};
use crate::matrix::Hint;
use crate::params::{Centering, MAX_LWE_DIM, MAX_PLAINTEXT_BITS};
use crate::size::{HEADER_BYTES, SEED_BYTES};

impl Wire for LweQuery {
    fn payload_len(&self) -> usize {
        4 * self.0.as_slice().len()
    }
    fn encoded_len(&self) -> usize {
        LEAF_COUNT_BYTES + self.payload_len()
    }
    fn encode_into(&self, out: &mut Vec<u8>) {
        put_u32s(out, self.0.as_slice());
    }
    fn decode(input: &mut &[u8]) -> Result<Self> {
        Ok(LweQuery(Query::from_vec(get_u32s(input)?)))
    }
}

impl Wire for LweAnswer {
    fn payload_len(&self) -> usize {
        4 * self.0.as_slice().len()
    }
    fn encoded_len(&self) -> usize {
        LEAF_COUNT_BYTES + self.payload_len()
    }
    fn encode_into(&self, out: &mut Vec<u8>) {
        put_u32s(out, self.0.as_slice());
    }
    fn decode(input: &mut &[u8]) -> Result<Self> {
        Ok(LweAnswer(Answer::from_vec(get_u32s(input)?)))
    }
}

/// `HEADER_BYTES + SEED_BYTES` as `usize` (52).
const FIXED_BYTES: usize = (HEADER_BYTES + SEED_BYTES) as usize;

const fn centering_byte(c: Centering) -> u8 {
    match c {
        Centering::Canonical => 0,
        Centering::Centered => 1,
    }
}

fn read_u32(input: &mut &[u8], what: &'static str) -> Result<u32> {
    let b = take(input, 4)?;
    let a: [u8; 4] = b.try_into().map_err(|_| Error::Wire { what })?;
    Ok(u32::from_le_bytes(a))
}

impl Wire for LwePublic {
    fn payload_len(&self) -> usize {
        FIXED_BYTES + 4 * self.hint.as_slice().len()
    }
    fn encoded_len(&self) -> usize {
        self.payload_len() + LEAF_COUNT_BYTES
    }
    fn encode_into(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&[self.flavor, self.kappa, centering_byte(self.centering), 0]);
        for x in [self.lwe_dim, self.rows, self.lanes, self.width] {
            out.extend_from_slice(&x.to_le_bytes());
        }
        out.extend_from_slice(self.matrix_seed.as_bytes());
        put_u32s(out, self.hint.as_slice());
    }
    fn decode(input: &mut &[u8]) -> Result<Self> {
        let head = take(input, 4)?;
        let (flavor, kappa, centering, pad) = (head[0], head[1], head[2], head[3]);
        if pad != 0 {
            return Err(Error::Wire { what: "header pad" });
        }
        if !matches!(flavor, 1 | 2) {
            return Err(Error::Wire { what: "flavor" });
        }
        if kappa == 0 || u32::from(kappa) > MAX_PLAINTEXT_BITS {
            return Err(Error::Wire { what: "kappa" });
        }
        let centering = match centering {
            0 => Centering::Canonical,
            1 => Centering::Centered,
            _ => return Err(Error::Wire { what: "centering" }),
        };
        let lwe_dim = read_u32(input, "n")?;
        let rows = read_u32(input, "rows")?;
        let lanes = read_u32(input, "lanes")?;
        let width = read_u32(input, "width")?;
        if lwe_dim == 0 || lwe_dim > MAX_LWE_DIM {
            return Err(Error::Wire { what: "n" });
        }
        if rows == 0 || lanes == 0 || width == 0 {
            return Err(Error::Wire { what: "shape" });
        }
        let omega = lanes.checked_mul(width).ok_or(Error::Wire {
            what: "lanes * width",
        })?;
        let seed: [u8; 32] = take(input, 32)?
            .try_into()
            .map_err(|_| Error::Wire { what: "seed" })?;
        let count = read_u32(input, "hint count")?;
        if u64::from(count) != u64::from(lwe_dim) * u64::from(omega) {
            return Err(Error::Wire { what: "hint count" });
        }
        // The count is checked against the remaining bytes before any allocation (ONR-005).
        let bytes = usize::try_from(count)
            .ok()
            .and_then(|c| c.checked_mul(4))
            .ok_or(Error::Wire { what: "hint count" })?;
        let raw = take(input, bytes)?;
        let data: Vec<u32> = raw
            .chunks_exact(4)
            .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .collect();
        // Decode is context free: the input slice already bounds the allocation.
        let hint = Hint::from_parts(
            lwe_dim,
            omega,
            data,
            &Limits {
                max_buffer_words: u64::MAX,
            },
        )?;
        Ok(LwePublic {
            rows,
            lanes,
            width,
            lwe_dim,
            kappa,
            centering,
            flavor,
            matrix_seed: Seed::from_bytes(seed),
            hint,
        })
    }
}
