//! The reserved domains of the crate's own functions (review #270): the public constructors reject them in
//! debug builds, the crate's own functions keep their outputs, and `new_reserved` is the explicit opt-out.

use keyword_pir_hash::{
    RESERVED_DOMAINS, Xof, derive_seed, derive_seed_indexed, fingerprint, hash_below, hash_u64,
    master_from_u64,
};

const S: [u8; 32] = [7; 32];

#[test]
fn reserved_list_is_the_documented_one() {
    assert_eq!(RESERVED_DOMAINS, ["seed", "seed/indexed", "fingerprint"]);
}

/// A reserved domain reproduces the crate's own outputs, which is exactly the accident the check prevents.
#[test]
fn new_reserved_reproduces_the_crates_own_outputs() {
    let mut out = [0u8; 32];
    Xof::new_reserved("seed", &S, 0, b"lane/free").read(&mut out);
    assert_eq!(out, derive_seed(&S, "lane/free"));
    Xof::new_reserved("seed/indexed", &S, 3, b"x").read(&mut out);
    assert_eq!(out, derive_seed_indexed(&S, "x", 3));
    let fp = Xof::new_reserved("fingerprint", &S, 0, b"k").next_u64();
    assert_eq!(fp, fingerprint(&S, b"k", 64).unwrap());
    // the crate's own functions work in debug builds and are unchanged
    assert_eq!(master_from_u64(1).len(), 32);
}

/// Other domains are untouched, whatever their prefix.
#[test]
fn other_domains_are_accepted() {
    for d in [
        "seeds",
        "seed/",
        "fingerprint2",
        "bff/positions",
        "",
        "Seed",
    ] {
        assert_eq!(
            Xof::new(d, &S, 0, b"k").next_u64(),
            Xof::new_reserved(d, &S, 0, b"k").next_u64()
        );
    }
}

#[cfg(debug_assertions)]
mod debug_only {
    use super::*;

    #[test]
    #[should_panic(expected = "reserved")]
    fn xof_new_rejects_seed() {
        let _ = Xof::new("seed", &S, 0, b"lane/free");
    }

    #[test]
    #[should_panic(expected = "reserved")]
    fn hash_u64_rejects_seed() {
        let _ = hash_u64("seed", &S, 0, b"lane/free");
    }

    #[test]
    #[should_panic(expected = "reserved")]
    fn hash_below_rejects_fingerprint() {
        let _ = hash_below("fingerprint", &S, 0, b"k", 10);
    }

    #[test]
    #[should_panic(expected = "reserved")]
    fn xof_new_rejects_seed_indexed() {
        let _ = Xof::new("seed/indexed", &S, 0, b"k");
    }
}

/// In release builds the check is off and the outputs equal the crate's own: nothing published changes.
#[cfg(not(debug_assertions))]
#[test]
fn release_builds_do_not_check() {
    let mut out = [0u8; 32];
    Xof::new("seed", &S, 0, b"lane/free").read(&mut out);
    assert_eq!(out, derive_seed(&S, "lane/free"));
    let want = u64::from_le_bytes(derive_seed(&S, "lane/free")[..8].try_into().unwrap());
    assert_eq!(hash_u64("seed", &S, 0, b"lane/free"), want);
}
