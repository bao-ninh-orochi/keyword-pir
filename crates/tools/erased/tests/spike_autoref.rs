//! Spike (b), D33 layer 2: the autoref probe for "an under-claimed capability is a test failure", on the pinned
//! Rust 1.85.0.
//!
//! The trick. A trait with an associated constant `IS = false` is implemented for **every** type; an *inherent*
//! constant `IS = true` is defined on a probe struct `P<T>` only `where T: Cap`. For a concrete `T`, the path
//! `P::<T>::IS` resolves to the inherent constant when the bound holds (inherent candidates are probed first, and
//! an impl whose where-clauses fail is not a candidate) and falls back to the trait constant otherwise. No
//! specialization.
//!
//! OUTCOME: PASSES on 1.85.0 for concrete types, including generic instances (`Wrapper<ToyPir>`), and in `const`
//! context. Inside a generic function the probe sees exactly the bounds written on that function (true under
//! `T: AdditivePir`, false under `T: IndexPir`), so it must be expanded at the concrete type; the registry
//! macros take `ty: $ty:ty` and do. The fallback "explicit list plus a review rule" is not needed.
#![allow(clippy::assertions_on_constants)] // the constants are the thing under test
mod common;
use common::*;
use keyword_pir_core::*;
use std::marker::PhantomData;

/// One probe struct and one fallback trait per capability (two inherent `IS` on one struct would clash).
macro_rules! probe {
    ($probe:ident, $fallback:ident, $cap:path) => {
        struct $probe<T>(PhantomData<T>);
        trait $fallback {
            const IS: bool = false;
        }
        impl<T> $fallback for $probe<T> {}
        impl<T: $cap> $probe<T> {
            #[allow(dead_code)]
            const IS: bool = true;
        }
    };
}

probe!(ProbeAdditive, NotAdditive, AdditivePir);
probe!(ProbeLinear, NotLinear, LinearAnswerPir);
probe!(ProbeMergeable, NotMergeable, Mergeable);

struct Wrapper<T>(T);
impl<T: IndexPir> IndexPir for Wrapper<T> {
    type Public = T::Public;
    type ClientPriv = T::ClientPriv;
    type ServerDb = T::ServerDb;
    type Query = T::Query;
    type QueryState = T::QueryState;
    type Answer = T::Answer;
    fn info(&self) -> PirInfo {
        self.0.info()
    }
    fn plain_space(&self) -> PlainSpace {
        self.0.plain_space()
    }
    fn plan(&self, s: &DbShape) -> Result<Plan> {
        self.0.plan(s)
    }
    fn plan_for(&self, pp: &Self::Public) -> Result<Plan> {
        self.0.plan_for(pp)
    }
    fn setup<R: keyword_pir_core::rand_core::CryptoRng + ?Sized>(
        &self,
        db: CellArray,
        ctx: &mut BuildCtx,
        rng: &mut R,
    ) -> Result<PirSetup<Self>> {
        let s = self.0.setup(db, ctx, rng)?;
        Ok(PirSetup {
            public: s.public,
            client: s.client,
            server: s.server,
        })
    }
    fn query<R: keyword_pir_core::rand_core::CryptoRng + ?Sized>(
        &self,
        pp: &Self::Public,
        c: &mut Self::ClientPriv,
        i: u64,
        rng: &mut R,
    ) -> Result<(Self::Query, Self::QueryState)> {
        self.0.query(pp, c, i, rng)
    }
    fn answer(
        &self,
        pp: &Self::Public,
        db: &Self::ServerDb,
        q: &Self::Query,
    ) -> Result<Self::Answer> {
        self.0.answer(pp, db, q)
    }
    fn recover(
        &self,
        pp: &Self::Public,
        c: &mut Self::ClientPriv,
        st: Self::QueryState,
        a: &Self::Answer,
    ) -> Result<Vec<u16>> {
        self.0.recover(pp, c, st, a)
    }
}

struct Nothing;

#[test]
fn probe_distinguishes_concrete_types() {
    assert!(<ProbeAdditive<ToyPir>>::IS);
    assert!(<ProbeLinear<ToyPir>>::IS);
    assert!(<ProbeMergeable<Direct>>::IS);
    // negative: the fallback constant
    assert!(!<ProbeAdditive<Nothing>>::IS);
    assert!(!<ProbeLinear<Direct>>::IS);
    assert!(!<ProbeMergeable<DirectLinear>>::IS);
    assert!(!<ProbeMergeable<Vec<u8>>>::IS);
    assert!(!<ProbeAdditive<DirectLinear>>::IS);
    // a generic instance: the wrapper is an IndexPir only, even though ToyPir inside is more
    assert!(!<ProbeAdditive<Wrapper<ToyPir>>>::IS);
}

#[test]
fn probe_is_usable_in_const_context() {
    const ADD: bool = <ProbeAdditive<ToyPir>>::IS;
    const NOT: bool = <ProbeAdditive<Nothing>>::IS;
    assert!(ADD && !NOT);
}

/// Inside a generic function the probe sees the written bounds only.
fn probe_with_bound<T: AdditivePir>() -> bool {
    <ProbeAdditive<T>>::IS
}

fn probe_without_bound<T: IndexPir>() -> bool {
    <ProbeAdditive<T>>::IS
}

#[test]
fn probe_inside_generics_sees_the_written_bounds() {
    assert!(probe_with_bound::<ToyPir>());
    assert!(
        !probe_without_bound::<ToyPir>(),
        "ToyPir is additive, but this fn only knows IndexPir"
    );
}
