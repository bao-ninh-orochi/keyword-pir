#!/usr/bin/env bash
# One-command reproduction of the paper's measured numbers: preflight,
# provenance, build, then every step in order -- machine, toolchain, pins,
# params, table2, table3, expansion, appb, setup, baselines, report, drift --
# each through scripts/lib.sh's run_step, which prints a per-step ETA first and,
# afterwards, logs wall clock, peak RSS, major page faults, swap before and
# after and (Darwin) the memory compressor's decompression delta to
# <results-dir>/reproduce.log.
#
# NOT YET WIRED (PR 9a draft). This script is written against the subcommands
# of keyword-pir-bench specified in the PR 8b brief (list, params, pins,
# expand, appb, report, drift, and the bench targets answer and setup). Until
# PR 9b wires and runs it, a real execution is refused unless
# KWPIR_ALLOW_UNWIRED=1; --help, --dry-run and `bash -n` work. PR 9b deletes
# the UNWIRED guard below.
#
# A step's failure stops the run and prints the exact --resume-from command:
# every CSV is append-only, so restarting from the top after a partial run would
# duplicate rows. A resumed step gets a new run_id, and the report takes the
# latest run_id per (recipe, variant, machine, table), so a re-run supersedes.
# Both machines of the paper run from one git tag (paper-run-1); rows carry a
# `table` column.
#
# --dev runs every step at dev scale (the dev-s, dev-f and tiny-* recipes, small
# grids for expand and appb, one setup trial) in minutes: a pipeline rehearsal,
# never a source of paper numbers. Pins go to results-dir/pins.dev.toml, written
# on the first run and verified on later runs (D81 (4)), so the tree stays clean.
#
# Usage:
#   scripts/reproduce-paper.sh [--dev] [--results-dir DIR] [--resume-from STEP]
#                              [--only STEP,..] [--tables 2,3,exp,setup]
#                              [--with-baselines] [--skip-setup]
#                              [--max-mem-gb N] [--dry-run]
#
#   --dev              Dev scale throughout (see above).
#   --results-dir DIR  Where this run's CSVs, log and report land (default
#                      results/run-<run_id>). A relative DIR resolves against
#                      the directory the script is invoked from.
#   --resume-from STEP Skip every step before STEP. Also allows a non-empty
#                      results directory, which is otherwise refused.
#   --only STEP,..     Run exactly the named steps, in canonical order.
#   --tables LIST      Filter the measuring steps: 2 = table2, 3 = table3,
#                      exp = expansion and appb, setup = setup. Default all.
#   --with-baselines   Include the baselines step (scripts/baselines.sh). It is
#                      also included when --only names it.
#   --skip-setup       Skip the setup step, by far the longest.
#   --max-mem-gb N     Memory preflight limit in GB for the benches (default
#                      90 percent of RAM, 28 GB on the 31 GiB paper machine).
#   --dry-run          Print the steps and the commands and run nothing.
#
# Steps (canonical order) and expected wall clock on the paper machine
# (n2d-standard-8, AMD EPYC 7B12; design 09 section 11):
#   machine     seconds                    toolchain  checks, release build
#   pins        write missing pins, verify the rest (exit 3 on drift);
#               the author's first run of the paper recipes takes about 1 h
#   params      seconds                    table2     21 variants, 6-9 min each
#   table3      12 variants, about 1.5 h   expansion  30-45 min
#   appb        minutes                    setup      60-90 min, runs alone
#   baselines   60-120 min, runs alone     report     seconds
#   drift       seconds (needs table3 and baselines in the same results dir)
#
# VM A: --only machine,toolchain,pins,params,table2,expansion,appb,report
# VM B: --only machine,toolchain,pins,params,table3,setup,baselines,report,drift
#       --with-baselines
#
# Examples:
#   scripts/reproduce-paper.sh --dev --results-dir results/dev-rehearsal
#   scripts/reproduce-paper.sh --only pins
#   scripts/reproduce-paper.sh --results-dir results/run-A --resume-from table2

# Adapted from LanePIR scripts/reproduce-all.sh @ 13b6a5a (Apache-2.0).

set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=scripts/lib.sh
source "$SCRIPT_DIR/lib.sh"

if [[ "${1:-}" == -h || "${1:-}" == --help ]]; then usage; exit 0; fi

ORIG_CWD="$(pwd)"
ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"

DEV=0
RESULTS_DIR_ARG=""
RESUME_FROM=""
ONLY=""
TABLES=""
WITH_BASELINES=0
SKIP_SETUP=0
MAX_MEM_GB=""
DRY_RUN=0
while [ $# -gt 0 ]; do
  case "$1" in
    --dev) DEV=1; shift ;;
    --results-dir) RESULTS_DIR_ARG="${2:?--results-dir needs a DIR}"; shift 2 ;;
    --resume-from) RESUME_FROM="${2:?--resume-from needs a STEP}"; shift 2 ;;
    --only) ONLY="${2:?--only needs STEP,..}"; shift 2 ;;
    --tables) TABLES="${2:?--tables needs a list such as 2,3,exp,setup}"; shift 2 ;;
    --with-baselines) WITH_BASELINES=1; shift ;;
    --skip-setup) SKIP_SETUP=1; shift ;;
    --max-mem-gb) MAX_MEM_GB="${2:?--max-mem-gb needs N}"; shift 2 ;;
    --dry-run) DRY_RUN=1; shift ;;
    *) { echo "unknown flag: $1"; usage; } >&2; exit 1 ;;
  esac
done

# PR 9b: delete this guard once the bench subcommands exist and a --dev run is green.
UNWIRED=1
if [ "$UNWIRED" -eq 1 ] && [ "$DRY_RUN" -eq 0 ] && [ "${KWPIR_ALLOW_UNWIRED:-0}" != "1" ]; then
  die "reproduce-paper: not yet wired (PR 9a draft); the bench subcommands arrive in PR 8b and this script is run by PR 9b. Use --dry-run to see the plan."
fi

STEPS="machine toolchain pins params table2 table3 expansion appb setup baselines report drift"

_known_step() {
  case " $STEPS " in *" $1 "*) return 0 ;; *) return 1 ;; esac
}
if [ -n "$RESUME_FROM" ] && ! _known_step "$RESUME_FROM"; then
  die "reproduce-paper: unknown --resume-from step '$RESUME_FROM' (known steps: $STEPS)"
fi
if [ -n "$ONLY" ]; then
  _only_list=$(printf '%s' "$ONLY" | tr ',' ' ')
  for _s in $_only_list; do
    _known_step "$_s" || die "reproduce-paper: unknown step '$_s' in --only (known steps: $STEPS)"
  done
fi
TABLES_LIST=""
if [ -n "$TABLES" ]; then
  TABLES_LIST=$(printf '%s' "$TABLES" | tr ',' ' ')
  for _t in $TABLES_LIST; do
    case "$_t" in 2 | 3 | exp | setup) : ;; *) die "reproduce-paper: unknown --tables entry '$_t' (use 2,3,exp,setup)" ;; esac
  done
fi

cd "$ROOT"
if [ "$DRY_RUN" -eq 0 ]; then
  check_toolchain
  check_rustflags
  check_idle
fi

# The run_id is fixed before the results directory is named after it.
: "${KWPIR_RUN_ID:=$(default_run_id)}"
export KWPIR_RUN_ID

if [ -n "$RESULTS_DIR_ARG" ]; then
  case "$RESULTS_DIR_ARG" in
    /*) RESULTS_DIR="$RESULTS_DIR_ARG" ;;
    *) RESULTS_DIR="$ORIG_CWD/$RESULTS_DIR_ARG" ;;
  esac
else
  RESULTS_DIR="$ROOT/results/run-$KWPIR_RUN_ID"
fi

if [ "$DRY_RUN" -eq 0 ] && [ -z "$RESUME_FROM" ] && [ -d "$RESULTS_DIR" ] \
  && [ -n "$(ls -A "$RESULTS_DIR" 2>/dev/null)" ]; then
  die "reproduce-paper: $RESULTS_DIR already exists and is not empty -- pass --resume-from STEP to continue a partial run, or remove or rename the directory to start a clean one"
fi

export KWPIR_RESULTS_DIR="$RESULTS_DIR"
[ -z "$MAX_MEM_GB" ] || export KWPIR_MAX_MEM_GB="$MAX_MEM_GB"
if [ "$DRY_RUN" -eq 1 ]; then
  export KWPIR_DRY_RUN=1
fi
export_provenance
LOG_FILE="$RESULTS_DIR/reproduce.log"

# The exact command that continues this run, printed by run_step on failure.
RESUME_PREFIX="scripts/reproduce-paper.sh --results-dir $RESULTS_DIR"
[ "$DEV" -eq 1 ] && RESUME_PREFIX="$RESUME_PREFIX --dev"
[ -z "$ONLY" ] || RESUME_PREFIX="$RESUME_PREFIX --only $ONLY"
[ -z "$TABLES" ] || RESUME_PREFIX="$RESUME_PREFIX --tables $TABLES"
[ "$WITH_BASELINES" -eq 0 ] || RESUME_PREFIX="$RESUME_PREFIX --with-baselines"
[ "$SKIP_SETUP" -eq 0 ] || RESUME_PREFIX="$RESUME_PREFIX --skip-setup"
[ -z "$MAX_MEM_GB" ] || RESUME_PREFIX="$RESUME_PREFIX --max-mem-gb $MAX_MEM_GB"
export KWPIR_RESUME_PREFIX="$RESUME_PREFIX"

# ---------------------------------------------------------------------------
# Which steps run
# ---------------------------------------------------------------------------

_in_list() { # _in_list <word> <list...>
  local w="$1"
  shift
  local x
  for x in "$@"; do
    [ "$x" = "$w" ] && return 0
  done
  return 1
}

_table_wanted() { # _table_wanted <2|3|exp|setup>
  [ -z "$TABLES_LIST" ] && return 0
  # shellcheck disable=SC2086  # TABLES_LIST is a word list
  _in_list "$1" $TABLES_LIST
}

# _selected <step>: --only wins; otherwise every step except baselines (which
# needs --with-baselines) and setup under --skip-setup; --tables filters the
# measuring steps either way.
_selected() {
  local step="$1"
  if [ -n "$ONLY" ]; then
    # shellcheck disable=SC2086  # _only_list is a word list
    _in_list "$step" $_only_list || return 1
  else
    case "$step" in
      baselines) [ "$WITH_BASELINES" -eq 1 ] || return 1 ;;
    esac
  fi
  case "$step" in
    table2) _table_wanted 2 ;;
    table3) _table_wanted 3 ;;
    expansion | appb) _table_wanted exp ;;
    setup) [ "$SKIP_SETUP" -eq 0 ] && _table_wanted setup ;;
    *) return 0 ;;
  esac
}

_reached_resume_point=0
[ -z "$RESUME_FROM" ] && _reached_resume_point=1
_at_or_after_resume() {
  if [ "$_reached_resume_point" -eq 1 ]; then return 0; fi
  if [ "$1" = "$RESUME_FROM" ]; then _reached_resume_point=1; return 0; fi
  return 1
}

# ETA text only, printed by run_step before each step.
_step_eta() {
  if [ "$DEV" -eq 1 ]; then
    case "$1" in
      machine | params | report | drift) echo "seconds" ;;
      *) echo "a minute or two" ;;
    esac
    return 0
  fi
  case "$1" in
    machine) echo "seconds" ;;
    toolchain) echo "a few minutes (release build)" ;;
    pins) echo "about 1 h on the author's first run, minutes when verifying" ;;
    params) echo "seconds" ;;
    table2) echo "6-9 min per variant, 21 variants" ;;
    table3) echo "about 1.5 h, 12 variants" ;;
    expansion) echo "30-45 min" ;;
    appb) echo "minutes" ;;
    setup) echo "60-90 min, runs alone" ;;
    baselines) echo "60-120 min, runs alone" ;;
    report) echo "seconds" ;;
    drift) echo "seconds" ;;
    *) echo "unknown" ;;
  esac
}

# ---------------------------------------------------------------------------
# Recipes (D36: the bench binary's `list` is the registry)
# ---------------------------------------------------------------------------

if [ "$DRY_RUN" -eq 1 ]; then
  KWPIR_T2_VARIANTS=("<21 variants from keyword-pir-bench list --format sh>")
  KWPIR_T3_VARIANTS=("<12 variants>")
  KWPIR_SETUP_VARIANTS=("<4 variants>")
  KWPIR_DEV_VARIANTS=("<dev-s dev-f tiny-* variants>")
else
  load_recipes
fi

BB=(cargo run --locked -q --release -p keyword-pir-bench --)
DEV_FLAG=()
[ "$DEV" -eq 1 ] && DEV_FLAG=(--dev)

# ---------------------------------------------------------------------------
# Steps
# ---------------------------------------------------------------------------

# /usr/bin/time (run_step) execs its command directly and cannot see this
# shell's functions or redirections, so a step that needs either runs through a
# real bash -c.
# shellcheck disable=SC2016  # intentionally literal: read by the nested bash -c
_MACHINE_CAPTURE='"$1" --markdown >"$2" && "$1" >"$3"'
# shellcheck disable=SC2016
_TOOLCHAIN_RECORD='out="$1"
{
  rustc -vV
  cargo -V
  printf "Cargo.lock sha256: "
  (shasum -a 256 Cargo.lock 2>/dev/null || sha256sum Cargo.lock) | cut -d" " -f1
  printf "git describe: "
  git describe --tags --always --dirty 2>/dev/null || echo unknown
} >"$out"
cargo build --release --locked -p keyword-pir-bench
cargo bench --no-run --locked -p keyword-pir-bench'

step_machine() {
  run_step machine "machine: provenance block" "$(_step_eta machine)" "$LOG_FILE" \
    bash -c "$_MACHINE_CAPTURE" bash "$SCRIPT_DIR/machine-info.sh" \
    "$RESULTS_DIR/machine.md" "$RESULTS_DIR/machine.txt"
}

step_toolchain() {
  if [ "$DRY_RUN" -eq 0 ]; then
    check_toolchain
    check_rustflags
    check_idle
    check_clean_tree
  fi
  # Default features only: no mock, no fast-kernel (D81 (6)).
  run_step toolchain "toolchain: record versions, build release, build the benches" \
    "$(_step_eta toolchain)" "$LOG_FILE" \
    bash -c "$_TOOLCHAIN_RECORD" bash "$RESULTS_DIR/toolchain.txt"
}

step_pins() {
  run_step pins "pins: write missing, verify present (exit 3 on drift)" \
    "$(_step_eta pins)" "$LOG_FILE" \
    "${BB[@]}" pins ${DEV_FLAG[@]+"${DEV_FLAG[@]}"} --results-dir "$RESULTS_DIR"
}

step_params() {
  local sel=""
  _selected table2 && sel="2"
  _selected table3 && sel="${sel:+$sel,}3"
  [ -n "$sel" ] || sel="2,3"
  run_step params "params: analytic constants and sizes" "$(_step_eta params)" "$LOG_FILE" \
    "${BB[@]}" params --tables "$sel" ${DEV_FLAG[@]+"${DEV_FLAG[@]}"} --results-dir "$RESULTS_DIR"
}

# _answer_loop <table> <variants...>: one answer bench per variant, KWPIR_TABLE set.
_answer_loop() {
  local table="$1" v
  shift
  export KWPIR_TABLE="$table"
  for v in "$@"; do
    run_step "$STEP_ID" "$STEP_ID: answer --recipe $v" "$(_step_eta "$STEP_ID")" "$LOG_FILE" \
      cargo bench --locked -p keyword-pir-bench --bench answer -- --recipe "$v"
  done
  export KWPIR_TABLE=""
}

step_table2() {
  STEP_ID=table2
  if [ "$DEV" -eq 1 ]; then
    _answer_loop dev "${KWPIR_DEV_VARIANTS[@]}"
  else
    _answer_loop t2 "${KWPIR_T2_VARIANTS[@]}"
  fi
}

step_table3() {
  STEP_ID=table3
  if [ "$DEV" -eq 1 ]; then
    log "[table3] dev: the dev variants already ran in table2"
    return 0
  fi
  _answer_loop t3 "${KWPIR_T3_VARIANTS[@]}"
}

step_expansion() {
  if [ "$DEV" -eq 1 ]; then
    run_step expansion "expansion: expand --dev" "$(_step_eta expansion)" "$LOG_FILE" \
      "${BB[@]}" expand --dev --results-dir "$RESULTS_DIR"
  else
    KWPIR_TABLE=exp run_step expansion "expansion: placement study (any-lane, hash-lane)" \
      "$(_step_eta expansion)" "$LOG_FILE" \
      "${BB[@]}" expand --m 1000000 --beta 128 --eta 4 --lanes 1,2,4,8,16,33,66,128 \
      --seeds 1..5 --variants any-lane,hash-lane --jobs 8 --results-dir "$RESULTS_DIR"
  fi
}

step_appb() {
  if [ "$DEV" -eq 1 ]; then
    run_step appb "appb: appb --dev" "$(_step_eta appb)" "$LOG_FILE" \
      "${BB[@]}" appb --dev --m 20000 --lanes 7 --seeds 1 --results-dir "$RESULTS_DIR"
  else
    KWPIR_TABLE=exp run_step appb "appb: keys whose probes share a lane" \
      "$(_step_eta appb)" "$LOG_FILE" \
      "${BB[@]}" appb --m 1000000 --lanes 69 --seeds 1..3 --results-dir "$RESULTS_DIR"
  fi
}

step_setup() {
  local v
  [ "$DRY_RUN" -eq 1 ] || check_idle
  export KWPIR_TABLE=setup
  if [ "$DEV" -eq 1 ]; then
    export KWPIR_TABLE=dev
    for v in "${KWPIR_DEV_VARIANTS[@]}"; do
      run_step setup "setup: --recipe $v (1 trial)" "$(_step_eta setup)" "$LOG_FILE" \
        cargo bench --locked -p keyword-pir-bench --bench setup -- --recipe "$v" --trials 1
    done
  else
    for v in "${KWPIR_SETUP_VARIANTS[@]}"; do
      run_step setup "setup: --recipe $v (3 trials)" "$(_step_eta setup)" "$LOG_FILE" \
        cargo bench --locked -p keyword-pir-bench --bench setup -- --recipe "$v" --trials 3
    done
  fi
  export KWPIR_TABLE=""
}

step_baselines() {
  [ "$DRY_RUN" -eq 1 ] || check_idle
  run_step baselines "baselines: IKPIR, KPIR-index, ChalametPIR" "$(_step_eta baselines)" "$LOG_FILE" \
    "$SCRIPT_DIR/baselines.sh" ${DEV_FLAG[@]+"${DEV_FLAG[@]}"} --dir "$RESULTS_DIR/baselines"
}

step_report() {
  local args=(--results-dir "$RESULTS_DIR" --out-dir "$RESULTS_DIR/report")
  if [ "$DEV" -eq 1 ]; then
    args+=(--dev)
  else
    # A VM has only its own tables: ask the report for those and verify those.
    _selected table2 && args+=(--table2-from "$RESULTS_DIR")
    _selected table3 && args+=(--table3-from "$RESULTS_DIR")
    if _selected baselines; then
      args+=(--baselines both --session)
    fi
  fi
  args+=(--verify)
  run_step report "report: CSVs -> report/{summary.md,tables.tex,est-map.md,setup.tex}" \
    "$(_step_eta report)" "$LOG_FILE" "${BB[@]}" report "${args[@]}"
}

step_drift() {
  run_step drift "drift: native Table III rows against the external runs" \
    "$(_step_eta drift)" "$LOG_FILE" \
    "${BB[@]}" drift --results-dir "$RESULTS_DIR" ${DEV_FLAG[@]+"${DEV_FLAG[@]}"}
}

# ---------------------------------------------------------------------------
# Run
# ---------------------------------------------------------------------------

log "reproduce-paper: run_id=$KWPIR_RUN_ID dev=$DEV dry_run=$DRY_RUN results=$RESULTS_DIR log=$LOG_FILE"
[ -z "$RESUME_FROM" ] || log "reproduce-paper: resuming from step '$RESUME_FROM'"
[ "$DRY_RUN" -eq 1 ] || mkdir -p "$RESULTS_DIR"

RAN=""
for step in $STEPS; do
  if ! _selected "$step"; then
    continue
  fi
  if ! _at_or_after_resume "$step"; then
    warn "[$step] skipped (before --resume-from $RESUME_FROM)"
    continue
  fi
  "step_$step"
  RAN="$RAN $step"
done

if [ "$DRY_RUN" -eq 1 ]; then
  ok "reproduce-paper: dry-run complete; steps that would run:${RAN:- none}"
  exit 0
fi

LATEST_LINK="$ROOT/results/latest"
mkdir -p "$ROOT/results"
if [ -L "$LATEST_LINK" ] || [ ! -e "$LATEST_LINK" ]; then
  # -n keeps the replacement from being fooled by a symlink that points at a
  # directory; the guard keeps it away from a real file or directory.
  ln -sfn "$RESULTS_DIR" "$LATEST_LINK"
else
  warn "reproduce-paper: $LATEST_LINK exists and is not a symlink -- left untouched"
fi

ok "reproduce-paper: complete -- steps:${RAN:- none}"
ok "reproduce-paper: report -> $RESULTS_DIR/report/summary.md (also est-map.md, tables.tex)"
ok "reproduce-paper: full log -> $LOG_FILE"
