//! Randomness plumbing (D11). Query-time randomness is `&mut R` with `R: CryptoRng + ?Sized` from `rand_core` 0.10.
use rand_core::{TryCryptoRng, TryRng};
use std::convert::Infallible;

/// Sized shim so `&mut R` with `R: ?Sized` coerces to `&mut dyn CryptoRng` (erased layer).
///
/// `rand_core` 0.10 implements `TryRng`/`TryCryptoRng` for every `&mut T` by blanket impl, so
/// `let mut r = rng; let d: &mut dyn CryptoRng = &mut r;` also works; the named shim keeps the erased layer's
/// signatures explicit and survives a change of that blanket impl.
pub struct RngRef<'a, R: ?Sized>(pub &'a mut R);

/// Redacted: the generator's state is the client's randomness.
impl<R: ?Sized> std::fmt::Debug for RngRef<'_, R> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RngRef(..)")
    }
}

impl<R: rand_core::Rng + ?Sized> TryRng for RngRef<'_, R> {
    type Error = Infallible;

    fn try_next_u32(&mut self) -> Result<u32, Infallible> {
        Ok(self.0.next_u32())
    }

    fn try_next_u64(&mut self) -> Result<u64, Infallible> {
        Ok(self.0.next_u64())
    }

    fn try_fill_bytes(&mut self, dst: &mut [u8]) -> Result<(), Infallible> {
        self.0.fill_bytes(dst);
        Ok(())
    }
}

impl<R: rand_core::CryptoRng + ?Sized> TryCryptoRng for RngRef<'_, R> {}

#[cfg(test)]
mod tests {
    use super::*;
    use rand_chacha::ChaCha20Rng;
    use rand_core::{CryptoRng, Rng, SeedableRng};

    fn through_dyn<R: CryptoRng + ?Sized>(rng: &mut R) -> u64 {
        let d: &mut dyn CryptoRng = &mut RngRef(rng);
        d.next_u64()
    }

    #[test]
    fn shim_coerces_sized_and_unsized() {
        let mut a = ChaCha20Rng::from_seed([0u8; 32]);
        let mut b = ChaCha20Rng::from_seed([0u8; 32]);
        let expect = b.next_u64();
        assert_eq!(through_dyn(&mut a), expect);
        let mut c = ChaCha20Rng::from_seed([0u8; 32]);
        let unsized_ref: &mut dyn CryptoRng = &mut c;
        assert_eq!(through_dyn(unsized_ref), expect);
    }

    /// rand_chacha 0.10 gives the same stream as 0.9 for seed [0; 32] (checked against a 0.9 build).
    #[test]
    fn chacha20_stream_is_unchanged_from_0_9() {
        let mut r = ChaCha20Rng::from_seed([0u8; 32]);
        let v: Vec<u32> = (0..4).map(|_| r.next_u32()).collect();
        assert_eq!(v, [2917185654, 2419978656, 3848953152, 683509331]);
    }
}
