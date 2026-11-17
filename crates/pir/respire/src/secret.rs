//! Wiping the client key: `Zeroize` for the ring and matrix types the key is made of.
//!
//! The vendored math types do not implement `Zeroize`. These impls live here, outside the ported files, and use only
//! their public fields and `Matrix`'s index operator. `IntMod` gets `Default` (zero) and the marker
//! `DefaultIsZeroes`, which makes `zeroize` overwrite each coefficient with a volatile write.
use crate::respire::math::int_mod::IntMod;
use crate::respire::math::int_mod_cyclo_crt_eval::IntModCycloCRTEval;
use crate::respire::math::int_mod_cyclo_eval::IntModCycloEval;
use crate::respire::math::matrix::Matrix;
use crate::respire::math::ring_elem::{RingElement, RingElementRef};
use zeroize::{DefaultIsZeroes, Zeroize};

impl<const N: u64> Default for IntMod<N> {
    fn default() -> Self {
        IntMod::from(0u64)
    }
}

impl<const N: u64> DefaultIsZeroes for IntMod<N> {}

impl<const D: usize, const N: u64> Zeroize for IntModCycloEval<D, N> {
    fn zeroize(&mut self) {
        self.evals.zeroize();
    }
}

impl<const D: usize, const N1: u64, const N2: u64> Zeroize for IntModCycloCRTEval<D, N1, N2> {
    fn zeroize(&mut self) {
        self.proj1.zeroize();
        self.proj2.zeroize();
    }
}

impl<const N: usize, const M: usize, R: RingElement + Zeroize> Zeroize for Matrix<N, M, R>
where
    for<'a> &'a R: RingElementRef<R>,
{
    fn zeroize(&mut self) {
        for i in 0..N {
            for j in 0..M {
                self[(i, j)].zeroize();
            }
        }
    }
}
