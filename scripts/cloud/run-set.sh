#!/usr/bin/env bash
# run-set.sh -- the AWS paper run (CSF 2027, D115): one set of bench targets per
# invocation, each variant through scripts/lib.sh's run_step, which prints a
# per-step ETA first and, afterwards, logs wall clock, peak RSS, major page
# faults and swap to <results-dir>/run-set.log. Only the framework's own code
# runs (no baselines, no drift step); the answer set uses d = 3 for the BFF
# variants. The machine is an r7a.xlarge (AMD EPYC 9R14, 4 vCPU, 32 GiB).
#
# Sets:
#   answer       `cargo bench --bench answer -- --recipe V` for the 26 variants
#                of the run (both sizes of every scheme), KWPIR_TABLE=t2.
#   setup-256    `cargo bench --bench setup -- --recipe V --trials 3` for the 13
#                variants of the list at 256 B, KWPIR_TABLE=setup.
#   setup-1024   the same at 1024 B.
# The three sets split over two VMs (VM A: answer, then setup-256; VM B:
# setup-1024), each inside tmux; setup runs alone on its machine.
#
# KWPIR_TABLE is one of the five tags `t2 t3 setup exp dev` (schema
# `table` column): the bench copies any text into the column, but the report
# selects its inputs by exactly those tags and would silently drop a row tagged
# otherwise (for example `aws`). So answer rows are tagged `t2` and setup rows
# `setup`; point the report's --table2-from at the answer directory.
#
# A failed variant does not stop the run: it is appended to
# <results-dir>/run-set.failed (set, variant, UTC time; the command's own exit code is in run-set.log) and the loop
# goes on; a finished variant is appended to <results-dir>/run-set.done as
# "<set> <variant>". `--resume` skips the variants listed in run-set.done and so
# retries the failed ones. The summary at the end lists them, and the exit code
# is 1 if anything failed. A fresh run (no --resume) refuses a directory that
# already holds results of the same set: every CSV is append-only, so restarting
# from the top would duplicate rows.
#
# The run_id is drawn once and written to <results-dir>/run_id; the second set
# in the same directory reuses it, and a --resume draws "<that id>+r<UTC>", which
# sorts after the original (the report takes the latest run_id per cell) while
# the part before the '+' stays one session (reproduce-paper.sh does the same).
# An explicit KWPIR_RUN_ID is used as is.
#
# Before the first variant: machine.md and toolchain.txt (as the machine and
# toolchain steps of reproduce-paper.sh) and one release build plus
# `cargo bench --no-run`; then every variant of the set is checked to exist in
# the recipe registry (`keyword-pir-bench list`). The list of 26 variants below is
# still written by hand (no recipe tag or `list` array names the AWS set yet), so
# the count guard (EXPECT_COUNT) is what catches drift. Pins must already be in
# the recipes (a paper-scale recipe without pins refuses to run).
#
# Usage:
#   scripts/cloud/run-set.sh --set <answer|setup-256|setup-1024>
#                            --results-dir DIR [--resume] [--dry-run]
#
#   --set SET          Which set to run (above).
#   --results-dir DIR  Where this run's CSVs, log and bookkeeping land. A
#                      relative DIR resolves against the directory the script
#                      is invoked from.
#   --resume           Skip the variants already in run-set.done and allow a
#                      non-empty results directory.
#   --dry-run          Print the commands and run nothing (it still lists the
#                      registry, which builds the bench binary if missing).
#
# Examples:
#   scripts/cloud/run-set.sh --set answer --results-dir results/aws-a
#   scripts/cloud/run-set.sh --set setup-256 --results-dir results/aws-a
#   scripts/cloud/run-set.sh --set setup-1024 --results-dir results/aws-b --resume

set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=scripts/lib.sh
source "$SCRIPT_DIR/../lib.sh"

if [[ "${1:-}" == -h || "${1:-}" == --help ]]; then usage; exit 0; fi

ORIG_CWD="$(pwd)"
ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"

SET=""
RESULTS_DIR_ARG=""
RESUME=0
DRY_RUN=0
while [ $# -gt 0 ]; do
  case "$1" in
    --set) SET="${2:?--set needs answer, setup-256 or setup-1024}"; shift 2 ;;
    --results-dir) RESULTS_DIR_ARG="${2:?--results-dir needs a DIR}"; shift 2 ;;
    --resume) RESUME=1; shift ;;
    --dry-run) DRY_RUN=1; shift ;;
    *) { echo "unknown flag: $1"; usage; } >&2; exit 1 ;;
  esac
done
[ -n "$RESULTS_DIR_ARG" ] || die "run-set: --results-dir is required (see --help)"

# The answer list, in run order: Table II (d = 3 only), Table III and F1 rows.
ANSWER_VARIANTS=(
  "ibff-s@256,d3" "ibff-s@1024,d3" "ibff-f@256,d3" "ibff-f@1024,d3"
  "ibff-hom-f@256,d3" "ibff-hom-f@1024,d3"
  "kpir-kvs-s@256,d3" "kpir-kvs-s@1024,d3" "kpir-kvs-f@256,d3" "kpir-kvs-f@1024,d3"
  "kpir-hash-s@256" "kpir-hash-s@1024" "kpir-hash-f@256" "kpir-hash-f@1024"
  "risepir-s@256" "risepir-s@1024" "risepir-f@256" "risepir-f@1024"
  "chalamet-layout-f@256" "chalamet-layout-f@1024"
  "kpir-index-s@256" "kpir-index-s@1024"
  "lanepir-s@256" "lanepir-s@1024" "lanepir-f@256" "lanepir-f@1024"
)

# _size_of <variant>: the value size of a variant id, "256" for ibff-s@256,d3.
_size_of() {
  local s="${1#*@}"
  printf '%s\n' "${s%%,*}"
}

# _setup_variants <size>: the variants of the answer list at that size, in order.
_setup_variants() {
  local v
  for v in "${ANSWER_VARIANTS[@]}"; do
    [ "$(_size_of "$v")" = "$1" ] && printf '%s\n' "$v"
  done
  return 0
}

VARIANTS=()
case "$SET" in
  answer)
    BENCH=answer
    TABLE=t2
    TRIALS=()
    EXPECT_COUNT=26
    VARIANTS=("${ANSWER_VARIANTS[@]}")
    ETA="6-9 min per variant"
    ;;
  setup-256 | setup-1024)
    BENCH=setup
    TABLE=setup
    TRIALS=(--trials 3)
    EXPECT_COUNT=13
    while IFS= read -r v; do VARIANTS+=("$v"); done < <(_setup_variants "${SET#setup-}")
    ETA="3 trials per variant, runs alone"
    ;;
  "") die "run-set: --set is required (answer, setup-256 or setup-1024; see --help)" ;;
  *) die "run-set: unknown --set '$SET' (answer, setup-256 or setup-1024)" ;;
esac
[ "${#VARIANTS[@]}" -eq "$EXPECT_COUNT" ] \
  || die "run-set: set $SET has ${#VARIANTS[@]} variants, expected $EXPECT_COUNT (the list in this script is out of step)"

cd "$ROOT"
# The codegen guard also runs under --dry-run: the commands it prints are only
# valid for an environment the guard accepts.
check_rustflags
if [ "$DRY_RUN" -eq 0 ]; then
  check_toolchain
  check_idle
fi

case "$RESULTS_DIR_ARG" in
  /*) RESULTS_DIR="$RESULTS_DIR_ARG" ;;
  *) RESULTS_DIR="$ORIG_CWD/$RESULTS_DIR_ARG" ;;
esac
LOG_FILE="$RESULTS_DIR/run-set.log"
DONE_FILE="$RESULTS_DIR/run-set.done"
FAILED_FILE="$RESULTS_DIR/run-set.failed"

# Run id: see the header.
if [ -z "${KWPIR_RUN_ID:-}" ]; then
  if [ -s "$RESULTS_DIR/run_id" ]; then
    KWPIR_RUN_ID="$(head -n 1 "$RESULTS_DIR/run_id")"
    [ "$RESUME" -eq 0 ] || KWPIR_RUN_ID="$KWPIR_RUN_ID+r$(date -u +%Y%m%dT%H%M%SZ)"
  else
    [ "$RESUME" -eq 0 ] || warn "run-set: --resume without $RESULTS_DIR/run_id; drawing a fresh run_id"
    KWPIR_RUN_ID="$(default_run_id)"
  fi
fi
export KWPIR_RUN_ID

# A fresh run must not append to the CSVs of the same set a second time. The
# bookkeeping files catch a run that finished or failed a variant; the CSV
# itself also catches one killed before its first variant was recorded. setup.csv
# is shared by setup-256 and setup-1024 in one directory, so it counts only when
# no setup set has been recorded yet.
if [ "$RESUME" -eq 0 ] && [ "$DRY_RUN" -eq 0 ]; then
  for f in "$DONE_FILE" "$FAILED_FILE"; do
    if [ -f "$f" ] && grep -q "^$SET " "$f"; then
      die "run-set: $f already lists variants of set $SET -- pass --resume to continue, or use a new --results-dir"
    fi
  done
  case "$SET" in
    answer) _csv="$RESULTS_DIR/answer.csv"; _recorded="^answer " ;;
    *) _csv="$RESULTS_DIR/setup.csv"; _recorded="^setup-" ;;
  esac
  if [ -f "$_csv" ] && [ "$(wc -l <"$_csv")" -gt 1 ] \
    && ! { [ -f "$DONE_FILE" ] && grep -q "$_recorded" "$DONE_FILE"; } \
    && ! { [ -f "$FAILED_FILE" ] && grep -q "$_recorded" "$FAILED_FILE"; }; then
    die "run-set: $_csv already holds rows (a run that was killed before its first variant finished?) -- pass --resume, or use a new --results-dir"
  fi
fi

export KWPIR_RESULTS_DIR="$RESULTS_DIR"
export KWPIR_TABLE="$TABLE"
[ "$DRY_RUN" -eq 0 ] || export KWPIR_DRY_RUN=1
export_provenance
# run_step prints "<prefix> --resume-from <step>" on a failure; this driver has
# no such flag, so the trailing '#' keeps the printed line a pasteable command.
KWPIR_RESUME_PREFIX="scripts/cloud/run-set.sh --set $SET --results-dir $(printf '%q' "$RESULTS_DIR") --resume #"
export KWPIR_RESUME_PREFIX

# /usr/bin/time (run_step) execs its command directly and cannot see this
# shell's functions or redirections, so a step that needs either runs through a
# real bash -c (the same two snippets as reproduce-paper.sh).
# shellcheck disable=SC2016  # intentionally literal: read by the nested bash -c
_MACHINE_CAPTURE='"$1" --markdown >"$2"'
# shellcheck disable=SC2016
_TOOLCHAIN_RECORD='out="$1"
{
  rustc -vV
  cargo -V
  printf "Cargo.lock sha256: "
  (shasum -a 256 Cargo.lock 2>/dev/null || sha256sum Cargo.lock) | cut -d" " -f1
  printf "git describe: "
  git describe --tags --always --dirty 2>/dev/null || echo unknown
  printf "codegen environment (empty on a contract run): "
  env | grep -E "$KWPIR_CONTRACT_ENV_RE" | tr "\n" " " || true
  echo
} >"$out"
cargo build --release --locked -p keyword-pir-bench
cargo bench --no-run --locked -p keyword-pir-bench'

log "run-set: set=$SET run_id=$KWPIR_RUN_ID table=$TABLE dry_run=$DRY_RUN resume=$RESUME results=$RESULTS_DIR log=$LOG_FILE"
[ "$DRY_RUN" -eq 1 ] || mkdir -p "$RESULTS_DIR"
# The id of the first run; a resume or the next set derives from it.
if [ "$DRY_RUN" -eq 0 ] && [ ! -s "$RESULTS_DIR/run_id" ]; then
  printf '%s\n' "${KWPIR_RUN_ID%%+*}" >"$RESULTS_DIR/run_id"
fi

run_step machine "machine: provenance block" "seconds" "$LOG_FILE" \
  bash -c "$_MACHINE_CAPTURE" bash "$SCRIPT_DIR/../machine-info.sh" "$RESULTS_DIR/machine.md"

if [ "$DRY_RUN" -eq 0 ]; then
  check_clean_tree
fi
# Default features only: no mock, no fast-kernel (D81 (6)).
run_step toolchain "toolchain: record versions, build release, build the benches" \
  "a few minutes (release build)" "$LOG_FILE" \
  bash -c "$_TOOLCHAIN_RECORD" bash "$RESULTS_DIR/toolchain.txt"

# Every variant of the set must exist in the registry, before hours are spent.
registry=$(run_bb list --format table | awk '{print $1}') || die "run-set: keyword-pir-bench list failed"
for v in "${VARIANTS[@]}"; do
  printf '%s\n' "$registry" | grep -qxF -- "$v" || die "run-set: variant '$v' is not in the recipe registry (keyword-pir-bench list)"
done
ok "run-set: all ${#VARIANTS[@]} variants of set $SET resolve in the registry"

DONE=()
SKIPPED=()
FAILED=()
for v in "${VARIANTS[@]}"; do
  if [ "$RESUME" -eq 1 ] && [ -f "$DONE_FILE" ] && grep -qxF -- "$SET $v" "$DONE_FILE"; then
    log "[$SET] $v already done -- skipped (--resume)"
    SKIPPED+=("$v")
    continue
  fi
  [ "$DRY_RUN" -eq 1 ] || check_idle
  # A subshell: run_step ends a failed step with `die`, which must end this
  # variant, not the whole set.
  rc=0
  ( run_step "$SET" "$BENCH --recipe $v" "$ETA" "$LOG_FILE" \
      cargo bench --locked -p keyword-pir-bench --bench "$BENCH" -- --recipe "$v" \
      ${TRIALS[@]+"${TRIALS[@]}"} ) || rc=$?
  if [ "$rc" -eq 0 ]; then
    DONE+=("$v")
    [ "$DRY_RUN" -eq 1 ] || printf '%s %s\n' "$SET" "$v" >>"$DONE_FILE"
  else
    FAILED+=("$v")
    warn "run-set: [$SET] $v failed; continuing with the next variant"
    printf '%s %s %s\n' "$SET" "$v" "$(date -u +%Y-%m-%dT%H:%M:%SZ)" >>"$FAILED_FILE"
  fi
done

verb="done"
[ "$DRY_RUN" -eq 0 ] || verb="would run"
log "run-set: set $SET -- ${#DONE[@]} $verb, ${#SKIPPED[@]} skipped, ${#FAILED[@]} failed of ${#VARIANTS[@]}"
if [ "${#FAILED[@]}" -gt 0 ]; then
  for v in "${FAILED[@]}"; do warn "run-set: FAILED $v"; done
  warn "run-set: see $LOG_FILE and $FAILED_FILE; re-run the failed variants with: scripts/cloud/run-set.sh --set $SET --results-dir $RESULTS_DIR --resume"
  exit 1
fi
if [ "$DRY_RUN" -eq 1 ]; then
  ok "run-set: dry-run complete for set $SET"
else
  ok "run-set: set $SET complete -- results in $RESULTS_DIR"
fi
