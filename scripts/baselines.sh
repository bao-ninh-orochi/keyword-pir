#!/usr/bin/env bash
# baselines.sh -- re-measure RisePIR (IKPIR), KPIR-index and ChalametPIR on this
# machine, at their pinned commits, so Table III has a same-session external
# number beside each native row (the drift table, `docs/paper-numbers.md`).
#
# Every baseline is cloned into
#   ${KWPIR_BASELINES_DIR:-${XDG_CACHE_HOME:-$HOME/.cache}/keyword-pir/baselines}/<name>
# (outside any directory tree that has a Cargo.toml, otherwise cargo finds this
# workspace root) and checked out at the commit scripts/lib.sh pins. The script
# never edits a baseline's source or build profile; the one file it adds is the
# lockfile ChalametPIR ships without (scripts/baselines/chalamet-7a709e6.
# Cargo.lock, copied byte for byte). Builds use `cargo +1.85.0 ... --locked`.
# Results are copied under --dir, with one row per invocation in
# baselines_provenance.csv and each invocation's own log under logs/.
#
# Usage:
#   scripts/baselines.sh [--only ikpir|kpir-index|chalamet] [--dir DIR]
#                        [--dev] [--dry-run] [--force] [--fetch-only]
#
#   --only NAME   Run just one baseline (default: all three).
#   --dir DIR     Where results and the provenance CSV land (default:
#                 $KWPIR_RESULTS_DIR/baselines, else results/baselines).
#   --dev         Re-measure at the smallest m each baseline supports, as a
#                 pipeline test of this script, never a paper number. Skips
#                 the 24 GB RAM guard below.
#   --dry-run     Print what would be cloned, built and run, and do nothing
#                 else: no clone, no build, no directory is created. Safe on
#                 a machine without access to the private ChalametPIR repo.
#   --fetch-only  Clone (or update) each selected baseline and check it out at its
#                 pinned commit, then stop: no build, no run, no provenance row
#                 and no results directory. A checkout that already holds the
#                 pinned commit is not fetched again, so a later run needs no
#                 network credential. reproduce-paper.sh runs this once before
#                 its first step, while the SSH agent is still forwarded.
#   --force       Run ChalametPIR at value_bits=8192 (1 kB) even when this
#                 machine reports under 24 GB of RAM (it peaks at about 11-13
#                 GB). Ignored under --dev.
#
# Runs (`docs/paper-numbers.md`):
#   IKPIR         headtohead_answer for RisePIR-S and RisePIR-F: arity 2,
#                 bucket size 4 (D110, the native RisePIR configuration; D45
#                 had 4 and 1), value_bits in {2048, 8192}, backend in
#                 {simple, frodo}: four runs. The bucket count comes from
#                 IKPIR's own paper_num_buckets, read by sourcing IKPIR's own
#                 scripts/lib.sh in a subshell, never in this shell.
#   KPIR-index    its own scripts/headtohead.sh 1000000 (value_bytes 256, 1024).
#   ChalametPIR   server_answer only (the Answer column), through its own
#                 env-var knobs. The repository is private: it needs the
#                 forwarded SSH agent (ssh -A; the default URL is the ssh
#                 one) or, with an https KWPIR_CHALAMET_REPO_URL, your own
#                 gh login.
#
# Output, under --dir (the layout `keyword-pir-bench report` and `drift` read):
#   ikpir/ikpir-server/ikpir_headtohead_server_answer.csv
#   kpir/kpir-index/kpir_headtohead.csv
#   chalamet/chalamet_server_answer.csv
#   baselines_provenance.csv   (one row per invocation above)
#   logs/                      (each invocation's `time` and build/bench log)
#
# Env overrides: KWPIR_IKPIR_REPO_URL, KWPIR_KPIR_INDEX_REPO_URL,
# KWPIR_CHALAMET_REPO_URL (scripts/lib.sh; the commits are not overridable);
# KWPIR_BASELINES_DIR (checkout location). Runs alone: check_idle first.

# Adapted from LanePIR scripts/baselines.sh @ 13b6a5a (Apache-2.0).

set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=scripts/lib.sh
source "$SCRIPT_DIR/lib.sh"

if [[ "${1:-}" == -h || "${1:-}" == --help ]]; then usage; exit 0; fi

# ---------------------------------------------------------------------------
# Flags
# ---------------------------------------------------------------------------

ONLY=""
DIR_ARG=""
DEV=0
FORCE=0
DRY_RUN=0
FETCH_ONLY=0
while [ $# -gt 0 ]; do
  case "$1" in
    --only) ONLY="${2:?--only needs a NAME (ikpir, kpir-index or chalamet)}"; shift 2 ;;
    --dir) DIR_ARG="${2:?--dir needs a DIR}"; shift 2 ;;
    --dev) DEV=1; shift ;;
    --dry-run) DRY_RUN=1; shift ;;
    --force) FORCE=1; shift ;;
    --fetch-only) FETCH_ONLY=1; shift ;;
    *) die "unknown flag: $1 (see --help)" ;;
  esac
done

case "$ONLY" in
  "" | ikpir | kpir-index | chalamet) : ;;
  *) die "--only must be one of: ikpir kpir-index chalamet (got '$ONLY')" ;;
esac

# ---------------------------------------------------------------------------
# Setup: repo root, checkout base, results dir, provenance CSV
# ---------------------------------------------------------------------------

ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
ORIG_CWD="$(pwd)"
cd "$ROOT"

[ "$FETCH_ONLY" -eq 1 ] || check_toolchain

# Not under this checkout: a baseline cloned inside this tree makes cargo walk
# upward to this repo's own workspace Cargo.toml and refuse to build any
# baseline that has no [workspace] table of its own (ChalametPIR). Fixing that
# would mean editing a baseline's manifest, which this script never does, so
# the checkout lives in a user cache directory outside any working tree.
CHECKOUT_BASE="${KWPIR_BASELINES_DIR:-${XDG_CACHE_HOME:-$HOME/.cache}/keyword-pir/baselines}"
# Resolved first: a relative path would slip past the guard below and land
# inside this checkout. A relative value is taken against the invoking directory.
case "$CHECKOUT_BASE" in
  /*) : ;;
  *) CHECKOUT_BASE="$ORIG_CWD/$CHECKOUT_BASE" ;;
esac
case "$CHECKOUT_BASE" in
  "$ROOT"/*) die "KWPIR_BASELINES_DIR ($CHECKOUT_BASE) is inside this checkout; cargo would find $ROOT/Cargo.toml. Use a directory outside it." ;;
esac

if [ "$FETCH_ONLY" -eq 1 ]; then
  # Nothing is built or run: no provenance, no results directory.
  DIR=""
  [ "$DRY_RUN" -eq 1 ] || mkdir -p "$CHECKOUT_BASE"
elif [ "$DRY_RUN" -eq 1 ]; then
  : "${KWPIR_RUN_ID:=$(default_run_id)}"
  : "${KWPIR_MACHINE:=$(machine_tag)}"
  export KWPIR_RUN_ID KWPIR_MACHINE
  DIR="${DIR_ARG:-${KWPIR_RESULTS_DIR:-$ROOT/results}/baselines}"
else
  check_rustflags
  check_idle
  export_provenance
  DIR="${DIR_ARG:-$KWPIR_RESULTS_DIR/baselines}"
  mkdir -p "$CHECKOUT_BASE" "$DIR" "$DIR/logs"
fi
LOG_DIR="$DIR/logs"

PROVENANCE_CSV="$DIR/baselines_provenance.csv"
PROVENANCE_HEADER="baseline,repo_url,commit,toolchain,criterion_version,release_profile,lockfile,run_id,machine,script,csv,started_utc,finished_utc,exit_code"

_init_provenance_csv() {
  if [ -f "$PROVENANCE_CSV" ]; then
    local first_line
    first_line=$(head -n 1 "$PROVENANCE_CSV")
    [ "$first_line" = "$PROVENANCE_HEADER" ] \
      || die "$PROVENANCE_CSV already exists with a different header -- refusing to mix row shapes"
  else
    printf '%s\n' "$PROVENANCE_HEADER" >"$PROVENANCE_CSV"
  fi
}
[ "$DRY_RUN" -eq 1 ] || [ "$FETCH_ONLY" -eq 1 ] || _init_provenance_csv

TOOLCHAIN=$(rustc_version)

# Dev-scale key counts: small enough that setup takes seconds, large enough
# for each baseline's own construction to succeed (a handful of keys can starve
# a Binary Fuse Filter's peeling step or a PLA fit).
IKPIR_DEV_NUM_KEYS=200
KPIR_DEV_M=200
CHALAMET_DEV_NUM_KEYS=2000

# ---------------------------------------------------------------------------
# Small helpers
# ---------------------------------------------------------------------------

should_run() {
  [ -z "$ONLY" ] || [ "$ONLY" = "$1" ]
}

_utc_now() { date -u +%Y-%m-%dT%H:%M:%SZ; }

# A command run through run_timed_capturing_rss is exec'd by /usr/bin/time,
# which cannot see this shell's functions, so every baseline invocation runs as
# `bash -c "$_CD_THEN_EXEC" bash <dir> <cmd...>`: a real bash process that cd's
# into the checkout and execs the command, so relative paths resolve and no
# directory change leaks back into this shell.
# shellcheck disable=SC2016  # intentionally literal: read by the nested bash -c
_CD_THEN_EXEC='cd "$1" || exit 1
shift
exec "$@"'

# _plan <text...>: dry-run narration.
_plan() { log "dry-run: $*"; }

# _baseline_checkout <name> <url> <commit>: clone (or reuse and update) <url>
# under $CHECKOUT_BASE/<name>, check out <commit> exactly, verify
# `git rev-parse HEAD` and that no tracked file differs from it (a local edit
# would be built and measured under a row that claims the pinned commit), and
# print the path. Untracked files (the copied ChalametPIR Cargo.lock) are fine.
_baseline_checkout() {
  local name="$1" url="$2" commit="$3"
  local dir="$CHECKOUT_BASE/$name"
  if [ -d "$dir/.git" ] && git -C "$dir" cat-file -e "$commit^{commit}" 2>/dev/null; then
    # Already here: no network, hence no credential, is needed.
    log "$name: $commit is already in $dir; no fetch needed"
  elif [ -d "$dir/.git" ]; then
    log "$name: fetching into the existing checkout at $dir"
    ( cd "$dir" && git fetch --quiet origin ) || die "$name: git fetch failed in $dir (a private repo needs ssh -A or gh auth login)"
  else
    log "$name: cloning $url"
    # Never delete what this script did not create: only an empty directory
    # may be replaced.
    if [ -e "$dir" ]; then
      rmdir "$dir" 2>/dev/null || die "$name: $dir exists, is not a git checkout and is not empty; remove it or set KWPIR_BASELINES_DIR"
    fi
    git clone --quiet "$url" "$dir" || die "$name: git clone failed (a private repo needs ssh -A or gh auth login)"
  fi
  git -C "$dir" diff --quiet HEAD -- \
    || die "$name: $dir has local modifications to tracked files; discard them (git -C $dir status) or remove the checkout"
  ( cd "$dir" && git checkout --quiet "$commit" ) || die "$name: git checkout $commit failed in $dir"
  local head
  head=$(cd "$dir" && git rev-parse HEAD)
  [ "$head" = "$commit" ] || die "$name: checked out $head, expected $commit"
  git -C "$dir" diff --quiet HEAD -- \
    || die "$name: $dir differs from $commit after checkout; remove the checkout"
  printf '%s\n' "$dir"
}

# _resolved_crate_version <Cargo.lock> <crate>: the version Cargo resolved for
# <crate>, read from the lockfile's own [[package]] table. Empty if absent.
_resolved_crate_version() {
  local lockfile="$1" crate="$2"
  awk -v pkg="$crate" '
    /^\[\[package\]\]$/ { in_pkg = 0 }
    /^name = / { name = $0; gsub(/^name = "|"$/, "", name); in_pkg = (name == pkg) }
    in_pkg && /^version = / { v = $0; gsub(/^version = "|"$/, "", v); print v; exit }
  ' "$lockfile"
}

# _manifest_profile <dir>: the effective release/bench profile a baseline's own
# Cargo.toml sets, as a comma-free string for the provenance CSV's
# release_profile column ("bench lto=fat cgu=1"; "default" for a key it leaves
# unset). Only the lto and codegen-units keys are read.
_manifest_profile() {
  awk '
    /^\[/ { sec = ($0 ~ /^\[profile\.(release|bench)\]/) }
    sec && /^[[:space:]]*lto[[:space:]]*=/ { v = $0; sub(/^[^=]*=[[:space:]]*/, "", v); gsub(/["[:space:]]/, "", v); lto = v }
    sec && /^[[:space:]]*codegen-units[[:space:]]*=/ { v = $0; sub(/^[^=]*=[[:space:]]*/, "", v); gsub(/["[:space:]]/, "", v); cgu = v }
    END { printf "bench lto=%s cgu=%s\n", (lto == "" ? "default" : lto), (cgu == "" ? "default" : cgu) }
  ' "$1/Cargo.toml"
}

# _physical_ram_gb: physical RAM in whole GiB; 0 if unknown, which trips the
# Chalamet guard conservatively rather than skipping it.
_physical_ram_gb() {
  case "$(uname -s)" in
    Linux)
      awk '/MemTotal/{printf "%d", $2/1048576; found=1} END{if (!found) print 0}' /proc/meminfo 2>/dev/null || echo 0
      ;;
    Darwin)
      local bytes
      bytes=$(sysctl -n hw.memsize 2>/dev/null) || bytes=0
      awk -v b="$bytes" 'BEGIN{printf "%d", b/1073741824}'
      ;;
    *) echo 0 ;;
  esac
}

# _append_provenance_row <baseline> <repo_url> <commit> <toolchain>
#   <criterion_version> <release_profile> <lockfile> <script> <csv>
#   <started_utc> <finished_utc> <exit_code>
# The CSV is never quoted (D81 (1)), so each field is checked for the
# characters that would misparse as a column or row boundary.
_append_provenance_row() {
  local baseline="$1" repo_url="$2" commit="$3" toolchain="$4"
  local crit_ver="$5" profile="$6" lockfile="$7" script="$8"
  local csv="$9" started="${10}" finished="${11}" code="${12}"
  local field
  for field in "$baseline" "$repo_url" "$commit" "$toolchain" "$crit_ver" \
    "$profile" "$lockfile" "$KWPIR_RUN_ID" "$KWPIR_MACHINE" "$script" \
    "$csv" "$started" "$finished" "$code"; do
    case "$field" in
      *,* | *$'\n'*) die "_append_provenance_row: field contains a comma or newline: '$field'" ;;
    esac
  done
  printf '%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s\n' \
    "$baseline" "$repo_url" "$commit" "$toolchain" "$crit_ver" "$profile" "$lockfile" \
    "$KWPIR_RUN_ID" "$KWPIR_MACHINE" "$script" "$csv" "$started" "$finished" "$code" \
    >>"$PROVENANCE_CSV"
}

# _ikpir_paper_num_buckets <dir> <arity> <bucket_size>: IKPIR's own
# paper_num_buckets, read by sourcing IKPIR's scripts/lib.sh in a subshell
# (it defines its own log/ok/warn/die, which must not shadow ours).
_ikpir_paper_num_buckets() {
  local dir="$1" arity="$2" bs="$3"
  # shellcheck source=/dev/null  # IKPIR's own lib.sh, fetched at runtime
  ( cd "$dir" && source scripts/lib.sh && paper_num_buckets "$arity" "$bs" )
}

# _park_chalamet_results <dir>: Chalamet appends to <dir>/results/chalamet_*.csv
# (relative to its own CWD, not overridable) and the checkout is a persistent
# cache, so rows of earlier sessions and --dev rehearsals accumulate. Move them
# into results/previous-<UTC>/ before this invocation: the copy below then holds
# this invocation's rows only.
_park_chalamet_results() {
  local dir="$1" f stamp parked=0
  stamp=$(date -u +%Y%m%dT%H%M%SZ)
  for f in "$dir"/results/chalamet_*.csv; do
    [ -e "$f" ] || continue
    mkdir -p "$dir/results/previous-$stamp"
    mv "$f" "$dir/results/previous-$stamp/"
    parked=1
  done
  [ "$parked" -eq 0 ] || log "chalamet: moved earlier results/chalamet_*.csv to $dir/results/previous-$stamp/"
}

# _copy_chalamet_results <dir>: copy the rows this invocation wrote.
_copy_chalamet_results() {
  local dir="$1" f found=0
  mkdir -p "$DIR/chalamet"
  for f in "$dir"/results/chalamet_*.csv; do
    [ -e "$f" ] || continue
    cp "$f" "$DIR/chalamet/"
    found=1
  done
  [ "$found" -eq 1 ] || warn "chalamet: no results/chalamet_*.csv found under $dir after the run"
}

# ---------------------------------------------------------------------------
# IKPIR
# ---------------------------------------------------------------------------

run_ikpir() {
  local num_keys=1000000 vb be nbtext=" --num-buckets <paper_num_buckets 2 4>"
  [ "$DEV" -eq 1 ] && num_keys=$IKPIR_DEV_NUM_KEYS && nbtext=""
  if [ "$DRY_RUN" -eq 1 ]; then
    _plan "ikpir: clone $KWPIR_IKPIR_REPO_URL into $CHECKOUT_BASE/ikpir, check out $KWPIR_IKPIR_COMMIT"
    for vb in 2048 8192; do
      for be in simple frodo; do
        _plan "ikpir: scripts/bench.sh headtohead_answer --arity 2 --bucket-size 4$nbtext --num-keys $num_keys --value-bits $vb --backend $be"
      done
    done
    return 0
  fi
  log "ikpir: checking out $KWPIR_IKPIR_COMMIT"
  local dir
  dir=$(_baseline_checkout ikpir "$KWPIR_IKPIR_REPO_URL" "$KWPIR_IKPIR_COMMIT")
  ( cd "$dir" && check_rustflags && check_idle )

  local crit_ver
  crit_ver=$(_resolved_crate_version "$dir/Cargo.lock" criterion)
  [ -n "$crit_ver" ] || crit_ver=unknown

  # RisePIR-S and -F: arity 2, bucket size 4 (D110). Paper-scale bucket counts
  # only make sense at paper-scale m; at --dev scale bench.sh's own default fits.
  local arity=2 bs=4 nb="" extra log_file started finished rc script_desc
  if [ "$DEV" -ne 1 ]; then
    nb=$(_ikpir_paper_num_buckets "$dir" "$arity" "$bs")
  fi
  for vb in 2048 8192; do
    for be in simple frodo; do
      extra=()
      [ -n "$nb" ] && extra=(--num-buckets "$nb")
      log_file="$LOG_DIR/ikpir-a${arity}-b${bs}-vb${vb}-${be}.log"
      started=$(_utc_now)
      rc=0
      run_timed_capturing_rss "$log_file" bash -c "$_CD_THEN_EXEC" bash "$dir" \
        env "IKPIR_RESULTS_BASE=$DIR/ikpir" ./scripts/bench.sh headtohead_answer \
        --arity "$arity" --bucket-size "$bs" ${extra[@]+"${extra[@]}"} \
        --num-keys "$num_keys" --value-bits "$vb" --backend "$be" || rc=$?
      finished=$(_utc_now)
      script_desc="scripts/bench.sh headtohead_answer --arity $arity --bucket-size $bs${nb:+ --num-buckets $nb} --num-keys $num_keys --value-bits $vb --backend $be"
      _append_provenance_row ikpir "$KWPIR_IKPIR_REPO_URL" "$KWPIR_IKPIR_COMMIT" "$TOOLCHAIN" "$crit_ver" \
        "$(_manifest_profile "$dir")" Cargo.lock "$script_desc" \
        "ikpir/ikpir-server/ikpir_headtohead_server_answer.csv" "$started" "$finished" "$rc"
      [ "$rc" -eq 0 ] \
        || die "ikpir headtohead_answer failed (arity=$arity bucket_size=$bs value_bits=$vb backend=$be); see $log_file"
    done
  done
  ok "ikpir -> $DIR/ikpir/ikpir-server/ikpir_headtohead_server_answer.csv"
}

# ---------------------------------------------------------------------------
# KPIR-index
# ---------------------------------------------------------------------------

run_kpir_index() {
  local m=1000000
  [ "$DEV" -eq 1 ] && m=$KPIR_DEV_M
  if [ "$DRY_RUN" -eq 1 ]; then
    _plan "kpir-index: clone $KWPIR_KPIR_INDEX_REPO_URL into $CHECKOUT_BASE/kpir-index, check out $KWPIR_KPIR_INDEX_COMMIT"
    _plan "kpir-index: scripts/headtohead.sh $m (KPIR_RESULTS_BASE=$DIR/kpir)"
    return 0
  fi
  log "kpir-index: checking out $KWPIR_KPIR_INDEX_COMMIT"
  local dir
  dir=$(_baseline_checkout kpir-index "$KWPIR_KPIR_INDEX_REPO_URL" "$KWPIR_KPIR_INDEX_COMMIT")
  ( cd "$dir" && check_rustflags && check_idle )

  local crit_ver
  crit_ver=$(_resolved_crate_version "$dir/Cargo.lock" criterion)
  [ -n "$crit_ver" ] || crit_ver=unknown

  local log_file started finished rc script_desc
  log_file="$LOG_DIR/kpir-index-headtohead.log"
  started=$(_utc_now)
  rc=0
  run_timed_capturing_rss "$log_file" bash -c "$_CD_THEN_EXEC" bash "$dir" \
    env "KPIR_RESULTS_BASE=$DIR/kpir" ./scripts/headtohead.sh "$m" || rc=$?
  finished=$(_utc_now)
  script_desc="scripts/headtohead.sh $m"
  _append_provenance_row kpir-index "$KWPIR_KPIR_INDEX_REPO_URL" "$KWPIR_KPIR_INDEX_COMMIT" "$TOOLCHAIN" "$crit_ver" \
    "$(_manifest_profile "$dir")" Cargo.lock "$script_desc" "kpir/kpir-index/kpir_headtohead.csv" "$started" "$finished" "$rc"
  [ "$rc" -eq 0 ] || die "kpir-index headtohead.sh failed (m=$m); see $log_file"
  ok "kpir-index -> $DIR/kpir/kpir-index/kpir_headtohead.csv"
}

# ---------------------------------------------------------------------------
# ChalametPIR
# ---------------------------------------------------------------------------

run_chalamet() {
  local lockfile="$ROOT/scripts/baselines/chalamet-7a709e6.Cargo.lock"
  [ -f "$lockfile" ] || die "chalamet: $lockfile is missing (see REPRODUCIBILITY.md, section 7)"
  local num_keys=1000000 vb
  [ "$DEV" -eq 1 ] && num_keys=$CHALAMET_DEV_NUM_KEYS
  if [ "$DRY_RUN" -eq 1 ]; then
    _plan "chalamet: clone $KWPIR_CHALAMET_REPO_URL (private; ssh -A or gh login) into $CHECKOUT_BASE/chalamet, check out $KWPIR_CHALAMET_COMMIT"
    _plan "chalamet: copy $lockfile (sha256 $(sha256_file "$lockfile")) to Cargo.lock"
    for vb in 2048 8192; do
      _plan "chalamet: CHALAMET_NUM_KEYS=$num_keys CHALAMET_VALUE_BITS=$vb cargo +$PINNED_RUSTC bench --locked --bench server_answer"
    done
    return 0
  fi
  log "chalamet: checking out $KWPIR_CHALAMET_COMMIT"
  local dir
  dir=$(_baseline_checkout chalamet "$KWPIR_CHALAMET_REPO_URL" "$KWPIR_CHALAMET_COMMIT")
  # chalamet ships no lockfile (its Cargo.toml pins criterion only as a semver
  # range and .gitignore excludes Cargo.lock): copy the one this repo commits
  # so the build is reproducible instead of re-resolving.
  cp "$lockfile" "$dir/Cargo.lock"
  ( cd "$dir" && check_rustflags && check_idle )

  local crit_ver ram_gb
  crit_ver=$(_resolved_crate_version "$dir/Cargo.lock" criterion)
  [ -n "$crit_ver" ] || crit_ver=unknown
  ram_gb=$(_physical_ram_gb)

  # The ChalametPIR fork has no [profile] of its own (cargo's default: thin
  # local LTO, 16 codegen units). The environment below gives it the profile of
  # the native rows and of the other two baselines, without editing its manifest.
  local chalamet_profile="bench lto=fat cgu=1 debug=true (env)"
  _park_chalamet_results "$dir"

  local log_file started finished rc script_desc
  for vb in 2048 8192; do
    if [ "$DEV" -ne 1 ] && [ "$vb" -eq 8192 ] && [ "$ram_gb" -lt 24 ] && [ "$FORCE" -ne 1 ]; then
      warn "chalamet: skipping value_bits=8192 (1 kB) -- ${ram_gb} GB RAM reported, need >= 24 GB (pass --force to override)"
      continue
    fi
    log_file="$LOG_DIR/chalamet-answer-only-vb${vb}.log"
    started=$(_utc_now)
    rc=0
    run_timed_capturing_rss "$log_file" bash -c "$_CD_THEN_EXEC" bash "$dir" \
      env "CHALAMET_NUM_KEYS=$num_keys" "CHALAMET_VALUE_BITS=$vb" "CHALAMET_LWE_DIM=1566" \
      "CHALAMET_BATCH=64" "CHALAMET_SAMPLE_SIZE=100" "CHALAMET_WARMUP_SECS=3" \
      "CHALAMET_MEASUREMENT_SECS=5" "CHALAMET_MAX_MEM_GB=64" \
      "CARGO_PROFILE_BENCH_LTO=fat" "CARGO_PROFILE_BENCH_CODEGEN_UNITS=1" "CARGO_PROFILE_BENCH_DEBUG=true" \
      cargo "+$PINNED_RUSTC" bench --locked --bench server_answer || rc=$?
    finished=$(_utc_now)
    script_desc="cargo +$PINNED_RUSTC bench --locked --bench server_answer (CHALAMET_NUM_KEYS=$num_keys CHALAMET_VALUE_BITS=$vb)"
    _copy_chalamet_results "$dir"
    _append_provenance_row chalamet "$KWPIR_CHALAMET_REPO_URL" "$KWPIR_CHALAMET_COMMIT" "$TOOLCHAIN" "$crit_ver" \
      "$chalamet_profile" chalamet-7a709e6.Cargo.lock "$script_desc" \
      "chalamet/chalamet_server_answer.csv" "$started" "$finished" "$rc"
    [ "$rc" -eq 0 ] || die "chalamet server_answer failed (num_keys=$num_keys value_bits=$vb); see $log_file"
  done
  ok "chalamet -> $DIR/chalamet/"
}

# ---------------------------------------------------------------------------
# Dispatch
# ---------------------------------------------------------------------------

if [ "$FETCH_ONLY" -eq 1 ]; then
  if [ "$DRY_RUN" -eq 1 ]; then
    should_run ikpir && _plan "fetch-only: ikpir $KWPIR_IKPIR_REPO_URL @ $KWPIR_IKPIR_COMMIT into $CHECKOUT_BASE/ikpir"
    should_run kpir-index && _plan "fetch-only: kpir-index $KWPIR_KPIR_INDEX_REPO_URL @ $KWPIR_KPIR_INDEX_COMMIT into $CHECKOUT_BASE/kpir-index"
    should_run chalamet && _plan "fetch-only: chalamet $KWPIR_CHALAMET_REPO_URL @ $KWPIR_CHALAMET_COMMIT into $CHECKOUT_BASE/chalamet"
    ok "baselines.sh --fetch-only dry-run complete (nothing was cloned)"
    exit 0
  fi
  should_run ikpir && _baseline_checkout ikpir "$KWPIR_IKPIR_REPO_URL" "$KWPIR_IKPIR_COMMIT" >/dev/null
  should_run kpir-index && _baseline_checkout kpir-index "$KWPIR_KPIR_INDEX_REPO_URL" "$KWPIR_KPIR_INDEX_COMMIT" >/dev/null
  should_run chalamet && _baseline_checkout chalamet "$KWPIR_CHALAMET_REPO_URL" "$KWPIR_CHALAMET_COMMIT" >/dev/null
  ok "baselines.sh --fetch-only complete: the selected baselines are at their pinned commits under $CHECKOUT_BASE"
  exit 0
fi

if [ "$DRY_RUN" -eq 1 ]; then
  log "dry-run: nothing is cloned, built or written; results would land in $DIR"
fi
should_run ikpir && run_ikpir
should_run kpir-index && run_kpir_index
should_run chalamet && run_chalamet

if [ "$DRY_RUN" -eq 1 ]; then
  ok "baselines.sh dry-run complete (nothing was executed)"
else
  ok "baselines.sh complete -> $DIR"
fi
