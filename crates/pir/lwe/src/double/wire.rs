//! `Wire` forms of the DoublePIR objects.
//!
//! - [`DoubleQuery`]: two leaf vectors, `q1` (`m` words) then `q2` (`l / w` words); `payload_len =
//!   4 (m + l/w)`, `encoded_len = payload_len + 8`.
//! - [`DoubleAnswer`]: three leaf vectors, `h1`, `a2`, `h2`; `payload_len = 4 delta w (2n + 1)`,
//!   `encoded_len = payload_len + 12`.
//! - [`DoublePublic`]: a 20-byte header (`flavor = 3`, `kappa`, two zero bytes, then `n`, `l`, `m`,
//!   `w` as `u32` little-endian), the two 32-byte matrix seeds and the hint as a leaf vector
//!   (`payload_len = 84 + 4 w n delta n`, `encoded_len = payload_len + 4`).
//!
//! `decode` is context-free and never trusts a count: every header field is range-checked and the
//! hint count must equal `w n delta n` and fit in the remaining bytes BEFORE anything is allocated.

use keyword_pir_core::wire::{LEAF_COUNT_BYTES, get_u32s, put_u32s, take};
use keyword_pir_core::{Error, Result, Seed, Wire};

use super::protocol::AnswerParts;
use super::{
    DoubleAnswer, DoublePublic, DoubleQuery, FLAVOR_ID, HEADER_BYTES, MAX_KAPPA, SEED_BYTES,
};
use crate::params::MAX_LWE_DIM;

impl Wire for DoubleQuery {
    fn payload_len(&self) -> usize {
        4 * (self.q1.len() + self.q2.len())
    }
    fn encoded_len(&self) -> usize {
        2 * LEAF_COUNT_BYTES + self.payload_len()
    }
    fn encode_into(&self, out: &mut Vec<u8>) {
        put_u32s(out, &self.q1);
        put_u32s(out, &self.q2);
    }
    fn decode(input: &mut &[u8]) -> Result<Self> {
        let q1 = get_u32s(input)?;
        let q2 = get_u32s(input)?;
        Ok(DoubleQuery { q1, q2 })
    }
}

impl Wire for DoubleAnswer {
    fn payload_len(&self) -> usize {
        4 * (self.0.h1.len() + self.0.a2.len() + self.0.h2.len())
    }
    fn encoded_len(&self) -> usize {
        3 * LEAF_COUNT_BYTES + self.payload_len()
    }
    fn encode_into(&self, out: &mut Vec<u8>) {
        put_u32s(out, &self.0.h1);
        put_u32s(out, &self.0.a2);
        put_u32s(out, &self.0.h2);
    }
    fn decode(input: &mut &[u8]) -> Result<Self> {
        let h1 = get_u32s(input)?;
        let a2 = get_u32s(input)?;
        let h2 = get_u32s(input)?;
        Ok(DoubleAnswer(AnswerParts { h1, a2, h2 }))
    }
}

/// `HEADER_BYTES + 2 SEED_BYTES` as `usize` (84).
const FIXED_BYTES: usize = (HEADER_BYTES + 2 * SEED_BYTES) as usize;

fn read_u32(input: &mut &[u8], what: &'static str) -> Result<u32> {
    let b: [u8; 4] = take(input, 4)?
        .try_into()
        .map_err(|_| Error::Wire { what })?;
    Ok(u32::from_le_bytes(b))
}

fn read_seed(input: &mut &[u8]) -> Result<Seed> {
    let b: [u8; 32] = take(input, 32)?
        .try_into()
        .map_err(|_| Error::Wire { what: "seed" })?;
    Ok(Seed::from_bytes(b))
}

impl Wire for DoublePublic {
    fn payload_len(&self) -> usize {
        FIXED_BYTES + 4 * self.hint.len()
    }
    fn encoded_len(&self) -> usize {
        self.payload_len() + LEAF_COUNT_BYTES
    }
    fn encode_into(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&[FLAVOR_ID, self.kappa, 0, 0]);
        for x in [self.lwe_dim, self.l, self.m, self.width] {
            out.extend_from_slice(&x.to_le_bytes());
        }
        out.extend_from_slice(self.a1_seed.as_bytes());
        out.extend_from_slice(self.a2_seed.as_bytes());
        put_u32s(out, &self.hint);
    }
    fn decode(input: &mut &[u8]) -> Result<Self> {
        let head = take(input, 4)?;
        let (flavor, kappa, pad) = (head[0], head[1], (head[2], head[3]));
        if pad != (0, 0) {
            return Err(Error::Wire { what: "header pad" });
        }
        if flavor != FLAVOR_ID {
            return Err(Error::Wire { what: "flavor" });
        }
        if kappa == 0 || u32::from(kappa) > MAX_KAPPA {
            return Err(Error::Wire { what: "kappa" });
        }
        let lwe_dim = read_u32(input, "n")?;
        let l = read_u32(input, "l")?;
        let m = read_u32(input, "m")?;
        let width = read_u32(input, "w")?;
        if lwe_dim == 0 || lwe_dim > MAX_LWE_DIM {
            return Err(Error::Wire { what: "n" });
        }
        if l == 0 || m == 0 || width == 0 || l % width != 0 {
            return Err(Error::Wire { what: "shape" });
        }
        let a1_seed = read_seed(input)?;
        let a2_seed = read_seed(input)?;
        let count = read_u32(input, "hint count")?;
        let delta = super::params::digits_of(1u64 << kappa);
        let expected = u64::from(width) * u64::from(lwe_dim) * delta * u64::from(lwe_dim);
        if u64::from(count) != expected {
            return Err(Error::Wire { what: "hint count" });
        }
        // The count is checked against the remaining bytes before any allocation (ONR-005).
        let bytes = usize::try_from(count)
            .ok()
            .and_then(|c| c.checked_mul(4))
            .ok_or(Error::Wire { what: "hint count" })?;
        let raw = take(input, bytes)?;
        let hint: Vec<u32> = raw
            .chunks_exact(4)
            .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .collect();
        Ok(DoublePublic {
            lwe_dim,
            kappa,
            l,
            m,
            width,
            a1_seed,
            a2_seed,
            hint,
        })
    }
}
