#!/usr/bin/env bash
# scripts/archive-run.sh -- checksums and summary of an archived results directory
# (results/aws-20261011, the AWS paper run, tag aws-run-1).
#
# Write mode (default) regenerates, inside <run-dir>,
#   summary.md   scripts/summarize-run.py over every answer.csv and setup.csv found
#                below <run-dir>; the measured CSVs are only read;
#   SHA256SUMS   sha256 of every file below <run-dir> except SHA256SUMS itself and
#                criterion/ (Criterion's own cache, not committed), one
#                "<hash>  ./<path>" line per file, sorted by path.
# --check verifies instead and changes nothing: every listed file matches, every
# file below <run-dir> (except those two exclusions) is listed, and summary.md is
# byte-identical to a fresh summary.
#
# Usage:
#   scripts/archive-run.sh [--check] <run-dir>
#
# Examples:
#   scripts/archive-run.sh --check results/aws-20261011
#   scripts/archive-run.sh results/aws-20261011
set -euo pipefail
export LC_ALL=C
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=scripts/lib.sh
source "$SCRIPT_DIR/lib.sh"

if [[ "${1:-}" == -h || "${1:-}" == --help ]]; then usage; exit 0; fi

CHECK=0
if [ "${1:-}" = "--check" ]; then CHECK=1; shift; fi
[ $# -eq 1 ] || die "usage: archive-run.sh [--check] <run-dir> (see --help)"
RUN_DIR="$1"
[ -d "$RUN_DIR" ] || die "archive-run: no such directory: $RUN_DIR"
RUN_DIR="$(cd "$RUN_DIR" && pwd)"

# _files: every file below RUN_DIR except SHA256SUMS and criterion/, as ./<path>, sorted.
_files() {
  ( cd "$RUN_DIR" && find . -type f -not -name SHA256SUMS -not -path '*/criterion/*' | sort )
}

# _summary <out>: summary.md for the CSVs below RUN_DIR.
_summary() {
  local answer=() setup=() d
  while IFS= read -r d; do answer+=("$RUN_DIR/$d"); done < <(cd "$RUN_DIR" && find . -name answer.csv -exec dirname {} \; | sort)
  while IFS= read -r d; do setup+=("$RUN_DIR/$d"); done < <(cd "$RUN_DIR" && find . -name setup.csv -exec dirname {} \; | sort)
  python3 -I "$SCRIPT_DIR/summarize-run.py" \
    --answer ${answer[@]+"${answer[@]}"} --setup ${setup[@]+"${setup[@]}"} --out "$1" >/dev/null
}

_sha256_line() { # <./path>: "<hash>  ./path"
  printf '%s  %s\n' "$(sha256_file "$RUN_DIR/$1")" "$1"
}

if [ "$CHECK" -eq 1 ]; then
  [ -f "$RUN_DIR/SHA256SUMS" ] || die "archive-run: $RUN_DIR/SHA256SUMS is missing"
  ( cd "$RUN_DIR" && { shasum -a 256 -c SHA256SUMS >/dev/null 2>&1 || sha256sum -c SHA256SUMS >/dev/null; } ) \
    || die "archive-run: a listed file does not match $RUN_DIR/SHA256SUMS"
  unlisted="$(comm -13 <(awk '{print $2}' "$RUN_DIR/SHA256SUMS" | sort) <(_files))"
  [ -z "$unlisted" ] || die "archive-run: files not listed in SHA256SUMS: $(printf '%s' "$unlisted" | tr '\n' ' ')"
  tmp="$(mktemp)"
  trap 'rm -f "$tmp"' EXIT
  _summary "$tmp"
  cmp -s "$tmp" "$RUN_DIR/summary.md" || die "archive-run: summary.md differs from a fresh summary of the CSVs"
  ok "archive-run: $RUN_DIR: $(wc -l <"$RUN_DIR/SHA256SUMS" | tr -d ' ') file(s) verified, summary.md reproduced"
  exit 0
fi

_summary "$RUN_DIR/summary.md"
{ while IFS= read -r f; do _sha256_line "$f"; done < <(_files); } >"$RUN_DIR/SHA256SUMS"
ok "archive-run: wrote $RUN_DIR/summary.md and $RUN_DIR/SHA256SUMS ($(wc -l <"$RUN_DIR/SHA256SUMS" | tr -d ' ') files)"
