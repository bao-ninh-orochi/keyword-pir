#!/usr/bin/env bash
# scripts/check-wording.sh -- the banned server-work wording (decision D31).
#
# Describe server work by runs: "Answer runs k times, each on a database of N
# cells". The words "scan" and "scans" (case-insensitive, whole word) are not
# used for it. This script greps crates/ and docs/ and fails on any hit that
# scripts/wording-allow.txt does not list (path|fixed substring).
#
# Usage: scripts/check-wording.sh [<root>]   (root defaults to the repo root)
set -euo pipefail
source "$(dirname "$0")/lib.sh"

root="${1:-$(cd "$(dirname "$0")/.." && pwd)}"
allow="$(dirname "$0")/wording-allow.txt"
cd "$root"

dirs=""
for d in crates docs; do [ -d "$d" ] && dirs="$dirs $d"; done
[ -n "$dirs" ] || { ok "no crates/ or docs/ to check"; exit 0; }

# -w gives whole-word matching on GNU and BSD grep; `scanning`, `scanner`
# are not matched. target/ build output is skipped.
# shellcheck disable=SC2086
hits="$(grep -rniIwE 'scans?' --exclude-dir=target --exclude-dir=.git $dirs || true)"
[ -n "$hits" ] || { ok "no banned wording"; exit 0; }

bad=""
while IFS= read -r line; do
  [ -n "$line" ] || continue
  path="${line%%:*}"
  allowed=0
  if [ -f "$allow" ]; then
    while IFS='|' read -r apath asub; do
      case "$apath" in ''|'#'*) continue ;; esac
      if [ "$apath" = "$path" ] && printf '%s' "$line" | grep -qF -- "$asub"; then
        allowed=1
        break
      fi
    done < "$allow"
  fi
  [ "$allowed" -eq 1 ] || bad="$bad$line
"
done <<EOF2
$hits
EOF2

if [ -n "$bad" ]; then
  warn 'banned wording ("scan"/"scans"); say "Answer runs k times, each on a database of N cells":'
  printf '%s' "$bad" | sed 's/^/    /' >&2
  die "banned wording found"
fi
ok "no banned wording (allow-listed hits only)"
