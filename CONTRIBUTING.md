# Contributing

This is a personal research repository (PGR workflow, see `CLAUDE.md` section 5). The
rules below apply to every change.

## Toolchain

Rust is pinned to **1.85.0** in `rust-toolchain.toml`; the paper's numbers and the
baselines were measured on it. Bump the pin deliberately, in its own PR, never as a
side effect of another change.

## Gates

Run before every push; CI runs the same list (`.github/workflows/ci.yml`):

```
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --all-features
scripts/check-ported.sh && scripts/check-claims.sh && scripts/check-wording.sh
scripts/check-attribution.sh origin/main..HEAD
cargo deny check
```

## Workspace conventions

- Crate manifests inherit the workspace keys (`version.workspace = true`, and so on) and
  `[lints] workspace = true`.
- Add a dependency to the root `[workspace.dependencies]` first, then reference it with
  `name = { workspace = true }`. Verify the latest stable version on the registry, its
  MSRV (at most 1.85), its licence and its upstream repository; run `cargo tree -d`.
- `unsafe` code is forbidden. Public items are documented (`missing_docs`).
- Server work is described by runs, never with the banned word (see `CLAUDE.md` section 9).

## Workflow

Branch `type/slug` off a synced `main`, open a PR (what, why, how verified, `Independent`
or `Depends on #n`, `Touches:`), get CI green, squash-merge, delete the branch. Commits
are SSH-signed and use Conventional Commits. There is no AI attribution in commits, PR
titles or bodies.

## Licensing

Apache-2.0, inbound = outbound. Ported code keeps its `PORTED-FROM` header and is listed
in its crate's `NOTICE.md` and `ported.lock`.

## How to add an index PIR

To be filled with the PR that stabilises the `IndexPir` traits (design 10 section 5).

## How to add an adapter

To be filled with the PR that stabilises the `Adapter` traits (design 10 section 5).
