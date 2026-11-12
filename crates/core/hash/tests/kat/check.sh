#!/usr/bin/env bash
# Regenerate the @generated KAT files from reference.py and fail if the committed files differ.
# Run from anywhere; needs python3 and rustfmt. (CI wiring is a lead item.)
set -euo pipefail
root="$(git rev-parse --show-toplevel)"
cd "$root"
python3 -I crates/core/hash/tests/kat/reference.py
git diff --exit-code -- \
  crates/core/hash/tests/kat/kats.json \
  crates/core/hash/tests/kat.rs \
  crates/core/core/tests/codec_kat.rs
echo "KAT files match their generator"
