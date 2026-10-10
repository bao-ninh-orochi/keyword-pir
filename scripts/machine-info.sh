#!/usr/bin/env bash
# Print this machine's provenance block: OS and kernel, CPU model, cores,
# memory, the L1d/L2/L3 cache sizes, the DMI vendor and product name (on
# Google Compute Engine "Google Google Compute Engine"), the transparent-huge-
# pages mode, the Rust toolchain (rustc, cargo, effective RUSTFLAGS,
# target_features), the capture date and the repository's git commit -- the
# fields docs/bench-machine.md records for the paper machine and the
# development machine. It calls no cloud API.
#
# Usage:
#   scripts/machine-info.sh [--markdown]
#
#   --markdown   Print a bulleted Markdown block instead of the plain
#                "Label: value" form, ready to paste under a heading in
#                docs/bench-machine.md.
#
# Examples:
#   scripts/machine-info.sh
#   scripts/machine-info.sh --markdown

# Adapted from LanePIR scripts/machine-info.sh @ 13b6a5a (Apache-2.0).

set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=scripts/lib.sh
source "$SCRIPT_DIR/lib.sh"

if [[ "${1:-}" == -h || "${1:-}" == --help ]]; then
  usage
  exit 0
fi

if [[ "${1:-}" == --markdown ]]; then
  machine_info_markdown
elif [ $# -eq 0 ]; then
  machine_info_full
else
  { echo "unknown flag: $1"; usage; } >&2
  exit 1
fi
