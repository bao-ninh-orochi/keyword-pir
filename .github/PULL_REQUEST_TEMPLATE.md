## What

<!-- What changed, in one or two sentences. -->

## Why

<!-- The reason; link the issue or design section (docs/design.md, docs/decisions.md D-number). -->

## How verified

<!-- Commands run and results: fmt, clippy, tests, doc, scripts/check-*.sh, cargo deny check.
     Manual gates (parity, kernel overhead) go here too. -->

## Relationships

<!-- Keep exactly one of the first two lines, and fill in Touches. -->
Independent
Depends on #<n>
Touches: <top-level paths the diff changes>

Closes #<n>   <!-- omit when there is no issue -->

## Checklist

- [ ] Commits are SSH-signed and use Conventional Commit messages
- [ ] No AI attribution in commits, title or body
- [ ] CI is green
- [ ] Docs, generated docs and `docs/math/` updated in this PR if a paper claim depends on the change
