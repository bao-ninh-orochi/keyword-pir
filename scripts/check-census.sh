#!/usr/bin/env bash
# scripts/check-census.sh -- the statistical-assertion census (decision D84 (6)).
#
# Every statistical assertion of the workspace is a call of one of the testkit helpers `claim_not_refuted`
# (one-sided, alpha = 1e-6) or `rate_in` (two-sided, so it counts twice). This script counts call sites, not
# evaluations: a call site runs once per conformance suite or loop iteration (228 evaluations in the census's unit in
# one Tiny workspace run, measured), so the budget of 1000 keeps margin over the real count. Each integration-test
# binary is a separate process, so an in-process registry cannot span the workspace. With fixed seeds a test always
# passes or always fails, so the budget bounds the chance that a seed-stream change (a hash-tag bump, a rename) trips
# some assertion by 1000 * 1e-6 = 1e-3.
#
# Doc comments and the helper definitions are not counted. Usage: scripts/check-census.sh [<root>]
set -euo pipefail
source "$(dirname "$0")/lib.sh"

root="${1:-$(cd "$(dirname "$0")/.." && pwd)}"
cd "$root"
limit=1000

count() {
  # $1 = helper name; prints the number of call sites (definitions and comments excluded).
  { grep -rnE --include='*.rs' "\\b$1\\(" crates 2>/dev/null || true; } \
    | { grep -vE "fn $1|^[^:]+:[0-9]+:[[:space:]]*//" || true; } | wc -l | tr -d ' '
}

one="$(count claim_not_refuted)"
two="$(count rate_in)"
total=$((one + 2 * two))
log "claim_not_refuted call sites: $one, rate_in call sites: $two (counted twice) -> $total of $limit"
[ "$total" -le "$limit" ] || die "statistical census $total exceeds $limit"
ok "statistical census $total <= $limit"
