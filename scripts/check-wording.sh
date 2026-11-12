#!/usr/bin/env bash
# scripts/check-wording.sh -- the banned server-work wording (decision D31).
#
# Describe server work by runs: "Answer runs k times, each on a database of N
# cells". Two things are banned in prose and code comments:
#   * the words "scan", "scans", "scanned", "scanning" (case-insensitive, whole
#     word) for server work;
#   * saying Answer runs "over/on the whole (entire) (relaxed) database" (Setup
#     may preprocess it).
# The script greps every text file of the tree (git ls-files plus untracked,
# non-ignored files; every file when root is not a git checkout),
# except itself and its allow-list, and fails on any hit that
# scripts/wording-allow.txt does not list (path|fixed substring).
#
# Usage: scripts/check-wording.sh [<root>]   (root defaults to the repo root;
#        may be run from any directory)
set -euo pipefail
source "$(dirname "$0")/lib.sh"

root="${1:-$(cd "$(dirname "$0")/.." && pwd)}"
allow="$(cd "$(dirname "$0")" && pwd)/wording-allow.txt"
cd "$root"

# The files to check, NUL-separated. -I below skips binary files.
files="$(mktemp)"
trap 'rm -f "$files"' EXIT
if git rev-parse --is-inside-work-tree >/dev/null 2>&1 && [ "$(git rev-parse --show-toplevel)" = "$(pwd -P)" ]; then
  git ls-files --cached --others --exclude-standard -z
else
  find . -type f -not -path './.git/*' -not -path '*/target/*' -print0
fi | grep -zvE '^(\./)?scripts/(check-wording\.sh|wording-allow\.txt)$' > "$files" || true
[ -s "$files" ] || { ok "no files to check"; exit 0; }

# \b gives whole-word matching on GNU and BSD grep (`scanner` is not matched).
# The second pattern is the other half of D31.
scan='scans?|scanned|scanning'
whole='(over|on) the (whole|entire) (relaxed )?database'
hits="$(xargs -0 grep -nHiIE -e "\\b($scan)\\b" -e "$whole" < "$files" 2>/dev/null || true)"
[ -n "$hits" ] || { ok "no banned wording"; exit 0; }

bad=""
while IFS= read -r line; do
  [ -n "$line" ] || continue
  path="${line%%:*}"
  path="${path#./}"
  allowed=0
  if [ -f "$allow" ]; then
    while IFS='|' read -r apath asub || [ -n "$apath" ]; do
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
  warn 'banned wording (scan, scans, scanned, scanning; "over the whole database"); say "Answer runs k times, each on a database of N cells":'
  printf '%s' "$bad" | sed 's/^/    /' >&2
  die "banned wording found"
fi
ok "no banned wording (allow-listed hits only)"
