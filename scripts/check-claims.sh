#!/usr/bin/env bash
# scripts/check-claims.sh -- claim sync (design 08 section 5, decision D71).
#
# docs/math.md is the index of the paper's claims. Each index row is a markdown
# table row whose first cell is a backticked paper label such as `thm:generic`
# or `lem:lift`. For every row this script checks:
#   * the page docs/math/<slug>.md exists, where the page slug replaces ':' by '-';
#   * a test file <label with ':' replaced by '_'>.rs exists under
#     crates/*/*/tests/ (the claim-named test);
# and for every page docs/math/*.md that its front matter `paper_label:` is in the
# index. `app:proofs` is exempt (a container of proofs). With no index rows the
# script passes. The --paper main.tex cross-check (every \label{thm:|prop:|lem:|
# cor:|app:|fig:} of the paper) is added when claims land.
#
# Usage: scripts/check-claims.sh [<root>]
set -euo pipefail
source "$(dirname "$0")/lib.sh"

root="${1:-$(cd "$(dirname "$0")/.." && pwd)}"
cd "$root"
index=docs/math.md
fail=0
bad() { warn "$*"; fail=1; }

labels=""
if [ -f "$index" ]; then
  # shellcheck disable=SC2016
  labels="$(grep -E '^\|[[:space:]]*`[a-z]+:[A-Za-z0-9_-]+`' "$index" \
    | sed -E 's/^\|[[:space:]]*`([a-z]+:[A-Za-z0-9_-]+)`.*/\1/' | sort -u || true)"
fi

if [ -z "$labels" ]; then
  ok "no claims listed in $index yet"
  exit 0
fi

n=0
for label in $labels; do
  n=$((n + 1))
  [ "$label" = "app:proofs" ] && continue
  page="docs/math/$(printf '%s' "$label" | tr ':' '-').md"
  tfile="$(printf '%s' "$label" | tr ':-' '__').rs"
  [ -f "$page" ] || bad "$label: missing page $page"
  if ! ls crates/*/*/tests/"$tfile" >/dev/null 2>&1; then
    bad "$label: missing test file crates/*/*/tests/$tfile"
  fi
done

if [ -d docs/math ]; then
  for page in docs/math/*.md; do
    [ -f "$page" ] || continue
    # shellcheck disable=SC2016
    pl="$(sed -n -E 's/^paper_label:[[:space:]]*`?([a-z]+:[A-Za-z0-9_-]+)`?.*/\1/p' "$page" | head -n 1)"
    [ -n "$pl" ] || continue
    printf '%s\n' "$labels" | grep -qx "$pl" || bad "$page: paper_label '$pl' is not in $index"
  done
fi

[ "$fail" -eq 0 ] || die "claim sync failed"
ok "claim sync: $n claim(s) checked"
