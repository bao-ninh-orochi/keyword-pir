#!/usr/bin/env bash
# scripts/check-claims.sh -- claim sync (design 08 section 5, decision D71).
#
# docs/math.md is the index of the paper's claims. Each index row is a markdown
# table row whose first cell is a backticked paper label such as `thm:generic`
# or `lem:lift`. For every row this script checks:
#   * the page docs/math/<slug>.md exists, where the page slug replaces ':' by '-';
#   * a test file <label with ':' replaced by '_'>.rs exists under
#     crates/*/*/tests/ (the claim-named test) and holds at least one `#[test]`
#     that is not `#[ignore]`d (an empty or all-ignored file proves nothing);
# and for every page docs/math/*.md that its front matter `paper_label:` is
# present and is in the index. `app:proofs` is exempt (a container of proofs).
# If docs/math.md exists but no row parses, the script fails (a renamed column
# or unquoted labels must not turn the check off); without docs/math.md it passes.
#
# With --paper FILE (the paper's main.tex) it also checks that every
# \label{thm|prop|lem|cor|app:...} of the paper is an index row or is listed in
# scripts/claims-exempt.txt (label|reason), and that every index label exists in
# the paper. The paper is not part of this repository, so CI does not pass it;
# run it by hand after editing the paper's claims.
#
# Usage: scripts/check-claims.sh [--paper FILE] [<root>]
set -euo pipefail
source "$(dirname "$0")/lib.sh"

paper=""
if [ "${1:-}" = "--paper" ]; then
  paper="${2:?--paper needs the path of main.tex}"
  shift 2
fi
root="${1:-$(cd "$(dirname "$0")/.." && pwd)}"
exempt="$(cd "$(dirname "$0")" && pwd)/claims-exempt.txt"
if [ -n "$paper" ]; then
  [ -f "$paper" ] || die "--paper: no such file: $paper"
  paper="$(cd "$(dirname "$paper")" && pwd)/$(basename "$paper")"
fi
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

if [ ! -f "$index" ]; then
  ok "no $index yet"
  exit 0
fi
[ -n "$labels" ] || die "$index lists no claim: no table row starts with a backticked label such as \`thm:x\`"

# live_tests FILE: the number of #[test] functions of FILE that are not
# #[ignore]d. A run of consecutive attribute lines ending at a `fn` is one item.
live_tests() {
  awk '
    /^[[:space:]]*#\[/ { if ($0 ~ /#\[test\]/) t = 1; if ($0 ~ /#\[ignore/) ig = 1; next }
    /^[[:space:]]*(\/\/.*)?$/ { next }
    { if (t && !ig) n++; t = 0; ig = 0 }
    END { print n + 0 }
  ' "$1"
}

n=0
for label in $labels; do
  n=$((n + 1))
  [ "$label" = "app:proofs" ] && continue
  page="docs/math/$(printf '%s' "$label" | tr ':' '-').md"
  tfile="$(printf '%s' "$label" | tr ':-' '__').rs"
  [ -f "$page" ] || bad "$label: missing page $page"
  tpaths="$(ls crates/*/*/tests/"$tfile" 2>/dev/null || true)"
  if [ -z "$tpaths" ]; then
    bad "$label: missing test file crates/*/*/tests/$tfile"
  else
    live=0
    for tp in $tpaths; do live=$((live + $(live_tests "$tp"))); done
    [ "$live" -gt 0 ] || bad "$label: $tfile has no #[test] that is not #[ignore]d"
  fi
done

if [ -d docs/math ]; then
  for page in docs/math/*.md; do
    [ -f "$page" ] || continue
    # shellcheck disable=SC2016
    pl="$(sed -n -E 's/^paper_label:[[:space:]]*`?([a-z]+:[A-Za-z0-9_-]+)`?.*/\1/p' "$page" | head -n 1)"
    [ -n "$pl" ] || { bad "$page: no 'paper_label:' in the front matter"; continue; }
    printf '%s\n' "$labels" | grep -qx "$pl" || bad "$page: paper_label '$pl' is not in $index"
  done
fi

if [ -n "$paper" ]; then
  # Labels of the paper's claims. An index row (or an exempt entry) must cover each.
  plabels="$(grep -oE '\\label\{(thm|prop|lem|cor|app):[A-Za-z0-9_-]+\}' "$paper" \
    | sed -E 's/^\\label\{(.*)\}$/\1/' | sort -u || true)"
  [ -n "$plabels" ] || bad "$paper: no \\label{thm|prop|lem|cor|app:...} found"
  for pl in $plabels; do
    printf '%s\n' "$labels" | grep -qx "$pl" && continue
    if [ -f "$exempt" ] && grep -qE "^$pl\|" "$exempt"; then continue; fi
    bad "$paper: \\label{$pl} is neither in $index nor in scripts/claims-exempt.txt"
  done
  for label in $labels; do
    case "$label" in fig:*|app:proofs) continue ;; esac
    printf '%s\n' "$plabels" | grep -qx "$label" || bad "$label: in $index but not a \\label of $paper"
  done
fi

[ "$fail" -eq 0 ] || die "claim sync failed"
ok "claim sync: $n claim(s) checked"
