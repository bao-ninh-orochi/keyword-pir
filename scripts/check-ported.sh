#!/usr/bin/env bash
# scripts/check-ported.sh -- provenance of ported code (`CLAUDE.md` section 10, D76).
#
# Every crate keeps a `ported.lock` next to its Cargo.toml:
#   crates/<group>/<dir>/ported.lock
# a CSV with the header line
#   path,source_repo,commit,sha256,verbatim
# and one row per ported file:
#   path        file path relative to the repository root
#   source_repo repository the file was ported from (as written in the header)
#   commit      full or abbreviated commit sha of the source (as in the header)
#   sha256      sha256 (hex) of the file BODY at the time of the port
#   verbatim    true | false
# Fields contain no commas.
#
# Header of a ported file. A ported file starts, on line 1, with
#   // PORTED-FROM: <repo> <path> @ <sha> (<licence>)        ('#' for shell/python)
# followed by further comment lines (the `// Changed:` paragraph listing every
# edit). The HEADER BLOCK is line 1 up to, but excluding, the first empty line
# (an empty line has zero bytes before the newline). Every header line must start
# with the comment marker of line 1. The empty line is a separator and belongs to
# neither part. The BODY is every byte after that empty line to the end of the
# file. The sha256 in the lock is over exactly those bytes.
#
# Checks (any failure exits 1):
#   1. every row names an existing file;
#   2. every file under crates/ whose line 1 starts with the PORTED-FROM marker
#      has a row in the ported.lock of its own crate, and that row's repo and
#      commit equal the header's;
#   3. for rows with verbatim=true, the sha256 of the current body equals the
#      lock's sha256;
#   4. the header block is well formed (comment lines, terminated by an empty line).
#
# Usage: scripts/check-ported.sh [<root>]    (root defaults to the repo root)
#        scripts/check-ported.sh --print-sha <file>   print the body sha256
set -euo pipefail
source "$(dirname "$0")/lib.sh"
export LC_ALL=C

# header_end FILE: print the line number of the first empty line, or nothing.
header_end() { awk 'length($0) == 0 { print NR; exit }' "$1"; }

# body_sha FILE: sha256 of the bytes after the first empty line.
body_sha() {
  local f="$1" n
  n="$(header_end "$f")"
  [ -n "$n" ] || return 1
  tail -n +"$((n + 1))" "$f" | sha256_of
}

if [ "${1:-}" = "--print-sha" ]; then
  [ -f "${2:-}" ] || die "usage: check-ported.sh --print-sha <file>"
  body_sha "$2" || die "$2: no empty line terminating the header"
  exit 0
fi

root="${1:-$(cd "$(dirname "$0")/.." && pwd)}"
cd "$root"
tmp_rows="$(mktemp)"
tmp_files="$(mktemp)"
trap 'rm -f "$tmp_rows" "$tmp_files"' EXIT
fail=0
bad() { warn "$*"; fail=1; }

# Marker detection on line 1.
is_ported() { head -n 1 "$1" 2>/dev/null | grep -qE '^(//|#) PORTED-FROM: '; }

# header_field FILE N: whitespace-separated word N of "<repo> <path> @ <sha> (<lic>)".
header_field() {
  head -n 1 "$1" | sed -E 's#^(//|\#) PORTED-FROM: ##' | awk -v n="$2" '{print $n}'
}

# ---- 1, 3, 4: walk the locks -------------------------------------------------
nlocks=0
nrows=0
for lock in crates/*/*/ported.lock; do
  [ -f "$lock" ] || continue
  nlocks=$((nlocks + 1))
  head -n 1 "$lock" | grep -qx 'path,source_repo,commit,sha256,verbatim' \
    || bad "$lock: header line must be 'path,source_repo,commit,sha256,verbatim'"
  # `|| [ -n "$path" ]` keeps a last row that has no trailing newline: `read`
  # returns non-zero on it, and the row would otherwise skip every check below.
  tail -n +2 "$lock" | while IFS=, read -r path repo commit sha verbatim || [ -n "$path" ]; do
    [ -n "$path$repo$commit$sha$verbatim" ] || continue
    printf '%s\n' "$path|$repo|$commit|$sha|$verbatim"
  done > "$tmp_rows"
  while IFS='|' read -r path repo commit sha verbatim; do
    nrows=$((nrows + 1))
    case "$path" in
      "$(dirname "$lock")"/*) ;;
      *) bad "$lock: row path is not under the lock's own crate: $path"; continue ;;
    esac
    if [ ! -f "$path" ]; then
      bad "$lock: row names a missing file: $path"
      continue
    fi
    if ! is_ported "$path"; then
      bad "$path: listed in $lock but line 1 is not a PORTED-FROM header"
      continue
    fi
    if [ -z "$(header_end "$path")" ]; then
      bad "$path: header block is not terminated by an empty line"
      continue
    fi
    n="$(header_end "$path")"
    if head -n "$((n - 1))" "$path" | grep -qvE '^(//|#)'; then
      bad "$path: header block has a line that is not a comment"
    fi
    case "$verbatim" in
      true)
        cur="$(body_sha "$path")"
        [ "$cur" = "$sha" ] || bad "$path: verbatim body changed (lock $sha, now $cur)"
        ;;
      false) ;;
      *) bad "$lock: verbatim must be true or false for $path (got '$verbatim')" ;;
    esac
    [ "$(header_field "$path" 1)" = "$repo" ] \
      || bad "$path: header repo '$(header_field "$path" 1)' differs from lock '$repo'"
    [ "$(header_field "$path" 4)" = "$commit" ] \
      || bad "$path: header commit '$(header_field "$path" 4)' differs from lock '$commit'"
  done < "$tmp_rows"
  done

# ---- 2: every PORTED-FROM file is in its own crate's lock --------------------
nfiles=0
if [ -d crates ]; then
  find crates -type f -not -path '*/target/*' -not -name ported.lock -not -name NOTICE.md \
    -not -name Cargo.lock | sort > "$tmp_files"
  while IFS= read -r f; do
    is_ported "$f" || continue
    nfiles=$((nfiles + 1))
    crate="$(printf '%s' "$f" | cut -d/ -f1-3)"
    lock="$crate/ported.lock"
    if [ ! -f "$lock" ] || ! grep -q "^$f," "$lock"; then
      bad "$f: has a PORTED-FROM header but no row in $lock"
    fi
  done < "$tmp_files"
fi

[ "$fail" -eq 0 ] || die "ported-file provenance check failed"
ok "ported.lock: $nlocks lock(s), $nrows row(s), $nfiles ported file(s) verified"
