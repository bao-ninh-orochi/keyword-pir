# Claim index

One row per claim of the paper that has a claim-named test. `scripts/check-claims.sh` checks that every row has a
page `docs/math/<label with ':' as '-'>.md` and a test file `crates/*/*/tests/<label with ':' as '_'>.rs`, and that
the `paper_label` of every page is in this index. The number is front matter only (D71); renumbering the paper
changes no file name.

| Label | Paper number | Status | Test | Page |
|---|---|---|---|---|
| `thm:generic` | Theorem 1 | statistical | `crates/compose/compose/tests/thm_generic.rs` | [thm-generic](math/thm-generic.md) |
| `thm:partite` | Theorem 2 | exact | `crates/compose/compose/tests/thm_partite.rs` | [thm-partite](math/thm-partite.md) |
| `prop:interleave` | Proposition 1 | exact | `crates/compose/compose/tests/prop_interleave.rs` | [prop-interleave](math/prop-interleave.md) |
| `thm:hom` | Theorem 3 | exact | `crates/compose/compose/tests/thm_hom.rs` | [thm-hom](math/thm-hom.md) |
| `thm:lane` | Theorem 4 | statistical | `crates/compose/compose/tests/thm_lane.rs` | [thm-lane](math/thm-lane.md) |
