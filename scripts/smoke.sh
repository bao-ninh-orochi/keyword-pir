#!/usr/bin/env bash
# Fast smoke test: run the answer and setup bench targets and the list, params,
# pins, expand, appb and report subcommands at tiny scale, end to end, into a
# throwaway results directory (results/.smoke), so the harness -- the recipe
# registry, the answer and setup benches, the CSV writer, pins, the expansion
# study, appb and the report generator -- is exercised in a few minutes (about a
# minute warm). It does not run the kernel_parity bench or the drift subcommand.
#
# The answer and setup benches run with reduced knobs (--samples 10
# --warmup-secs 1 --measurement-secs 1), which marks their rows contract = 0 on
# purpose. Smoke builds with `--features mock`; the paper runs never do. No
# recipe of m = 10^6 runs here. The script fails if any step exits non-zero, or
# if the generated report contains "error reading": a CSV that failed to parse,
# which `report` renders inline instead of aborting, so this script greps for it.
# CI runs it with RUSTFLAGS="" (lib.sh refuses any non-empty RUSTFLAGS, and any
# CARGO_PROFILE_* variable set on entry). Nothing here is measured, so the
# build drops LTO and uses 16 codegen units; the script exports those
# overrides itself after the guard.
#
# Usage:
#   scripts/smoke.sh
#
# Examples:
#   scripts/smoke.sh

# Adapted from LanePIR scripts/smoke.sh @ 13b6a5a (Apache-2.0).

set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=scripts/lib.sh
source "$SCRIPT_DIR/lib.sh"

if [[ "${1:-}" == -h || "${1:-}" == --help ]]; then
  usage
  exit 0
fi

ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
cd "$ROOT"

check_toolchain
check_rustflags
check_idle

# Smoke rows never touch the real results/ CSVs. A stale .smoke directory left
# by an interrupted run is removed first.
export KWPIR_RESULTS_DIR="$ROOT/results/.smoke"
rm -rf "$KWPIR_RESULTS_DIR"
export_provenance
export KWPIR_TABLE=dev

# Nothing is measured here: a cheap build is enough (the paper steps never set these).
export CARGO_PROFILE_BENCH_LTO=false CARGO_PROFILE_BENCH_CODEGEN_UNITS=16 CARGO_PROFILE_BENCH_DEBUG=0
export CARGO_PROFILE_RELEASE_LTO=false CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16

FEATURES=(--features mock)
BB=(cargo run --locked -q --release -p keyword-pir-bench "${FEATURES[@]}" --)
KNOBS=(--samples 10 --warmup-secs 1 --measurement-secs 1)

log "smoke: list"
"${BB[@]}" list --format sh > "$KWPIR_RESULTS_DIR/list.sh"
# shellcheck source=/dev/null  # generated at run time
source "$KWPIR_RESULTS_DIR/list.sh"

log "smoke: params --dev"
"${BB[@]}" params --dev --results-dir "$KWPIR_RESULTS_DIR"

log "smoke: pins --dev (written on the first run, verified on the second)"
"${BB[@]}" pins --dev --tables 2,3,setup --results-dir "$KWPIR_RESULTS_DIR"
"${BB[@]}" pins --dev --tables 2,3,setup --results-dir "$KWPIR_RESULTS_DIR"

log "smoke: answer and setup on the dev variants"
for v in "${KWPIR_DEV_VARIANTS[@]}" ${KWPIR_MOCK_VARIANTS[@]+"${KWPIR_MOCK_VARIANTS[@]}"}; do
  cargo bench --locked -p keyword-pir-bench "${FEATURES[@]}" --bench answer -- --recipe "$v" "${KNOBS[@]}"
  cargo bench --locked -p keyword-pir-bench "${FEATURES[@]}" --bench setup -- --recipe "$v" --trials 1
done

log "smoke: expand --dev"
"${BB[@]}" expand --dev --results-dir "$KWPIR_RESULTS_DIR"

log "smoke: appb --dev"
"${BB[@]}" appb --dev --m 20000 --lanes 7 --seeds 1 --results-dir "$KWPIR_RESULTS_DIR"

log "smoke: report --dev"
REPORT_DIR="$KWPIR_RESULTS_DIR/report"
"${BB[@]}" report --dev --results-dir "$KWPIR_RESULTS_DIR" --table2-from "$KWPIR_RESULTS_DIR" \
  --table3-from "$KWPIR_RESULTS_DIR" --out-dir "$REPORT_DIR"

if grep -rl "error reading" "$REPORT_DIR" >/dev/null 2>&1; then
  grep -rn "error reading" "$REPORT_DIR" >&2 || true
  die "smoke: the generated report contains \"error reading\" (see the line(s) above, under $REPORT_DIR)"
fi

rm -rf "$KWPIR_RESULTS_DIR"
ok "smoke: list, params, pins (twice), answer and setup x ${#KWPIR_DEV_VARIANTS[@]} dev and ${#KWPIR_MOCK_VARIANTS[@]} mock variants, expand, appb, report -- all passed"
