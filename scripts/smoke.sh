#!/usr/bin/env bash
# Fast smoke test: run every bench target and every bench subcommand at tiny
# scale, end to end, into a throwaway results directory (results/.smoke), so the
# whole harness -- the recipe registry, the answer and setup benches, the CSV
# writer, pins, the expansion study, appb and the report generator -- is
# exercised in a minute or two.
#
# NOT YET WIRED (PR 9a draft). It is written against the keyword-pir-bench
# subcommands specified in the PR 8b brief. Until PR 9b wires and runs it, it
# refuses to run unless KWPIR_ALLOW_UNWIRED=1, and the file is deliberately not
# executable, so the existing CI smoke step (which runs it only when it is
# executable) keeps skipping it. PR 9b deletes the UNWIRED guard, runs
# `chmod +x scripts/smoke.sh`, and enables the CI step.
#
# The answer and setup benches run with reduced knobs (--sample-size 10
# --warmup-secs 1 --measurement-secs 1), which marks their rows contract = 0 on
# purpose. Smoke builds with `--features mock`; the paper runs never do. No
# recipe of m = 10^6 runs here. The script fails if any step exits non-zero, or
# if the generated report contains "error reading": a CSV that failed to parse,
# which `report` renders inline instead of aborting, so this script greps for it.
# CI runs it with RUSTFLAGS="" (lib.sh refuses any non-empty RUSTFLAGS).
#
# Usage:
#   scripts/smoke.sh
#
# Examples:
#   KWPIR_ALLOW_UNWIRED=1 scripts/smoke.sh

# Adapted from LanePIR scripts/smoke.sh @ 13b6a5a (Apache-2.0).

set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=scripts/lib.sh
source "$SCRIPT_DIR/lib.sh"

if [[ "${1:-}" == -h || "${1:-}" == --help ]]; then
  usage
  exit 0
fi

# PR 9b: delete this guard once the bench subcommands exist and smoke is green.
UNWIRED=1
if [ "$UNWIRED" -eq 1 ] && [ "${KWPIR_ALLOW_UNWIRED:-0}" != "1" ]; then
  die "smoke: not yet wired (PR 9a draft); the bench subcommands arrive in PR 8b and this script is run by PR 9b"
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

FEATURES=(--features mock)
BB=(cargo run --locked -q --release -p keyword-pir-bench "${FEATURES[@]}" --)
KNOBS=(--sample-size 10 --warmup-secs 1 --measurement-secs 1)

log "smoke: list"
"${BB[@]}" list --format sh > "$KWPIR_RESULTS_DIR/list.sh"
# shellcheck source=/dev/null  # generated at run time
source "$KWPIR_RESULTS_DIR/list.sh"

log "smoke: params --dev"
"${BB[@]}" params --dev --results-dir "$KWPIR_RESULTS_DIR"

log "smoke: pins --dev (written on the first run, verified on the second)"
"${BB[@]}" pins --dev --results-dir "$KWPIR_RESULTS_DIR"
"${BB[@]}" pins --dev --results-dir "$KWPIR_RESULTS_DIR"

log "smoke: answer and setup on the dev variants"
for v in "${KWPIR_DEV_VARIANTS[@]}"; do
  cargo bench --locked -p keyword-pir-bench "${FEATURES[@]}" --bench answer -- --recipe "$v" "${KNOBS[@]}"
  cargo bench --locked -p keyword-pir-bench "${FEATURES[@]}" --bench setup -- --recipe "$v" --trials 1
done

log "smoke: expand --dev"
"${BB[@]}" expand --dev --results-dir "$KWPIR_RESULTS_DIR"

log "smoke: appb --dev"
"${BB[@]}" appb --dev --m 20000 --lanes 7 --seeds 1 --results-dir "$KWPIR_RESULTS_DIR"

log "smoke: report --dev"
REPORT_DIR="$KWPIR_RESULTS_DIR/report"
"${BB[@]}" report --dev --results-dir "$KWPIR_RESULTS_DIR" --out-dir "$REPORT_DIR"

if grep -rl "error reading" "$REPORT_DIR" >/dev/null 2>&1; then
  grep -rn "error reading" "$REPORT_DIR" >&2 || true
  die "smoke: the generated report contains \"error reading\" (see the line(s) above, under $REPORT_DIR)"
fi

rm -rf "$KWPIR_RESULTS_DIR"
ok "smoke: list, params, pins (twice), answer and setup x ${#KWPIR_DEV_VARIANTS[@]} dev variants, expand, appb, report -- all passed"
