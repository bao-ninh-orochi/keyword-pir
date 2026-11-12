# Claim index

One row per claim of the paper that has a claim-named test. `scripts/check-claims.sh` checks that every row has a
page `docs/math/<label with ':' as '-'>.md` and a test file `crates/*/*/tests/<label with ':' and '-' as '_'>.rs`
(D95: `cor:bff-merge` gives `cor_bff_merge.rs` and `cor-bff-merge.md`), and that the `paper_label` of every page is
in this index. The number is front matter only (D71); renumbering the paper changes no file name.

| Label | Paper number | Status | Test | Page |
|---|---|---|---|---|
| `thm:generic` | Theorem 1 | statistical | `crates/compose/compose/tests/thm_generic.rs` | [thm-generic](math/thm-generic.md) |
| `thm:partite` | Theorem 2 | exact + statistical | `crates/compose/compose/tests/thm_partite.rs` | [thm-partite](math/thm-partite.md) |
| `prop:interleave` | Proposition 1 | exact | `crates/compose/compose/tests/prop_interleave.rs` | [prop-interleave](math/prop-interleave.md) |
| `thm:hom` | Theorem 3 | exact | `crates/compose/compose/tests/thm_hom.rs` | [thm-hom](math/thm-hom.md) |
| `thm:lane` | Theorem 4 | statistical | `crates/compose/compose/tests/thm_lane.rs` | [thm-lane](math/thm-lane.md) |
| `cor:bff-merge` | Corollary 1 | statistical | `crates/adapters/bff/tests/cor_bff_merge.rs` | [cor-bff-merge](math/cor-bff-merge.md) |
| `lem:lift` | Lemma 1 | exact | `crates/adapters/ribbon/tests/lem_lift.rs` | [lem-lift](math/lem-lift.md) |
| `prop:anylane` | Proposition 5 | statistical | `crates/adapters/ribbon/tests/prop_anylane.rs` | [prop-anylane](math/prop-anylane.md) |
| `app:anylane` | Appendix C (any-lane) | statistical | `crates/adapters/ribbon/tests/app_anylane.rs` | [app-anylane](math/app-anylane.md) |
| `fig:expansion` | Figure 7 (expansion) | statistical | `crates/adapters/ribbon/tests/fig_expansion.rs` | [fig-expansion](math/fig-expansion.md) |
| `cor:lanepir` | Corollary 2 | statistical | `crates/adapters/ribbon/tests/cor_lanepir.rs` | [cor-lanepir](math/cor-lanepir.md) |
| `app:layouts` | Appendix B (layouts) | exact | `crates/adapters/pla/tests/app_layouts.rs` | [app-layouts](math/app-layouts.md) |
| `prop:frodo-hom` | Proposition 2 | statistical | `crates/pir/lwe/tests/prop_frodo_hom.rs` | [prop-frodo-hom](math/prop-frodo-hom.md) |
| `prop:lin` | Proposition 3 | exact | `crates/pir/lwe/tests/prop_lin.rs` | [prop-lin](math/prop-lin.md) |
| `app:pq` | Appendix A-I (plaintext modulus) | exact | `crates/pir/lwe/tests/app_pq.rs` | [app-pq](math/app-pq.md) |

## Notes

- **`app:proofs` is exempt.** It is the appendix that holds the proofs of the claims above, not a claim itself, so it
  has no row, page or test; `scripts/check-claims.sh` skips the label by name.
- **`app:interleave` is an alias of `prop:interleave`.** Appendix D gives the interleaving compiler in full; it has no
  row, page or test of its own, as for `app:lanepir`, and the alias is recorded on the page
  [prop-interleave](math/prop-interleave.md).
- **`prop:rect` (Proposition 4, "One query reads a rectangle") has no row.** The final paper states that the named
  tests cover every theorem, lemma and corollary and Propositions 1 to 3 and 5, so this proposition is deliberately
  untested, and `scripts/claims-exempt.txt` lists it. A row needs a page and a claim-named `prop_rect.rs`; an
  exhaustive test on tiny shapes (`rho, L <= 3`, `p` in `{2, 4}`) is feasible and is open (issue #210).
- **`scripts/check-claims.sh --paper FILE`** (the paper's `main.tex`, which is not in this repository) checks that every
  `\label{thm|prop|lem|cor|app:...}` is an index row or is listed with its reason in `scripts/claims-exempt.txt`, and
  that every index label exists in the paper; run it by hand after editing the paper's claims. The numbers in the
  `Paper number` column and on the pages follow the final paper's `.aux` and are not checked by the script.
- **`app:lanepir` is an alias of `cor:lanepir`** (D95). The index has no alias column, so the alias is recorded on the
  page [cor-lanepir](math/cor-lanepir.md) only; a paper that uses either label resolves to the same page and test.
- A claim whose status is `statistical` uses the Clopper-Pearson helpers of the testkit at alpha = 1e-6 with fixed
  seeds (`docs/testing.md`); `exact` claims are checked exhaustively or by an identity.
