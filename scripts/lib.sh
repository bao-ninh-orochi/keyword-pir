#!/usr/bin/env bash
# scripts/lib.sh -- shared helpers for keyword-pir's scripts.
#
# Sourced, never executed: `source "$(dirname "$0")/lib.sh"`. Bash 3.2
# compatible (macOS /bin/bash): no associative arrays, no mapfile, no
# ${var^^}. It does not set shell options; callers run under
# `set -euo pipefail`. Later PRs extend it (check_toolchain, check_rustflags,
# run_step, export_provenance; design 10 section 8).

log()  { printf '[kwpir] %s\n' "$*" >&2; }
ok()   { printf '[kwpir]  ok  %s\n' "$*" >&2; }
warn() { printf '[kwpir] warn %s\n' "$*" >&2; }
die()  { printf '[kwpir] die  %s\n' "$*" >&2; exit 1; }

# usage: print the leading comment block of the calling script (after the
# shebang) up to the first non-comment line.
usage() {
  awk 'NR == 1 { next } /^#/ { sub(/^# ?/, ""); print; next } { exit }' "$0"
}

# repo_root: absolute path of the repository root (parent of scripts/).
repo_root() {
  cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd
}

# sha256_of: print the sha256 (hex) of stdin; works with GNU and macOS tools.
sha256_of() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum | awk '{print $1}'
  else
    shasum -a 256 | awk '{print $1}'
  fi
}
