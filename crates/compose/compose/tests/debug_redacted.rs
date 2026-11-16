//! `Debug` of the reductions' client states and server databases is redacted (#126): the key, the PIR states, the
//! position of probe 0 and the databases never reach a log line.
use keyword_pir_compose::reduction::{
    GenericServerDb, GenericState, HomomorphicState, LinearServerDb, LinearState, PartiteServerDb,
    PartiteState,
};
use zeroize::Zeroizing;

/// A state type whose `Debug` would show its content if the reductions forwarded it.
#[derive(Debug)]
#[allow(dead_code)] // read by the derived `Debug` only
struct Loud(&'static str);

fn key() -> Zeroizing<Vec<u8>> {
    Zeroizing::new(b"secret-keyword".to_vec())
}

#[test]
fn client_states_do_not_print_key_or_pir_states() {
    let g = format!(
        "{:?}",
        GenericState {
            key: key(),
            states: vec![Loud("secret-state"), Loud("secret-state")],
        }
    );
    let p = format!(
        "{:?}",
        PartiteState {
            key: key(),
            states: vec![Loud("secret-state")],
        }
    );
    let h = format!(
        "{:?}",
        HomomorphicState {
            key: key(),
            states: vec![Loud("secret-state")],
            first_pos: Zeroizing::new(0x5ec2e7),
        }
    );
    let l = format!(
        "{:?}",
        LinearState {
            key: key(),
            state: Loud("secret-state"),
        }
    );
    for s in [&g, &p, &h, &l] {
        for leak in ["secret", "115", "5ec2e7", "6174"] {
            assert!(!s.contains(leak), "{s} shows {leak}");
        }
    }
    assert!(
        g.starts_with("GenericState") && g.contains("states: 2"),
        "{g}"
    );
    assert!(
        p.starts_with("PartiteState")
            && h.starts_with("HomomorphicState")
            && l.starts_with("LinearState")
    );
}

#[test]
fn server_databases_print_their_type_only() {
    let g = format!(
        "{:?}",
        GenericServerDb {
            pir: Loud("db-bytes"),
            aux: Loud("map")
        }
    );
    let p = format!(
        "{:?}",
        PartiteServerDb {
            pirs: vec![Loud("db-bytes")],
            aux: Loud("map")
        }
    );
    let l = format!(
        "{:?}",
        LinearServerDb {
            pir: Loud("db-bytes"),
            aux: Loud("map")
        }
    );
    for s in [&g, &p, &l] {
        assert!(!s.contains("db-bytes") && !s.contains("map"), "{s}");
    }
    assert!(
        g.starts_with("GenericServerDb")
            && p.starts_with("PartiteServerDb")
            && l.starts_with("LinearServerDb")
    );
}

/// #174: the keyword copy and the key-derived position of a client state are held in a wiping type, so a change to
/// a plain `Vec<u8>` or `u64` stops compiling. (Memory cannot be inspected after a drop in safe Rust; the type is
/// the checkable part of the policy in `SECURITY.md`.)
#[test]
fn client_states_hold_their_secrets_in_wiping_types() {
    let g = GenericState {
        key: key(),
        states: vec![Loud("")],
    };
    let p = PartiteState {
        key: key(),
        states: vec![Loud("")],
    };
    let h = HomomorphicState {
        key: key(),
        states: vec![Loud("")],
        first_pos: Zeroizing::new(1),
    };
    let l = LinearState {
        key: key(),
        state: Loud(""),
    };
    let keys: [&Zeroizing<Vec<u8>>; 4] = [&g.key, &p.key, &h.key, &l.key];
    let pos: &Zeroizing<u64> = &h.first_pos;
    assert_eq!((keys.len(), **pos), (4, 1));
}
