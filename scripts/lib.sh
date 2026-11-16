#!/usr/bin/env bash
# scripts/lib.sh -- shared helpers for keyword-pir's scripts.
#
# Sourced, never executed: `source "$(dirname "$0")/lib.sh"`. Bash 3.2
# compatible (macOS /bin/bash): no associative arrays, no mapfile, no
# ${var^^}, no `local -n`, no `[[ -v x ]]`; empty arrays under `set -u` are
# expanded as ${a[@]+"${a[@]}"}. It does not set shell options; callers run
# under `set -euo pipefail`. Every variable it exports is prefixed KWPIR_
# (`REPRODUCIBILITY.md`). Sourcing it has no side effect beyond defining
# variables and functions.
#
# Sections: logging and small utilities; the baseline pins; provenance;
# running bench targets; the measurement-contract guards (check_toolchain,
# check_rustflags, check_idle, check_clean_tree); timed-run capture and
# run_step; machine information for scripts/machine-info.sh.

# Adapted from LanePIR scripts/lib.sh @ 13b6a5a (Apache-2.0).

# shellcheck disable=SC2034  # the registry variables are read by the scripts that source this file

# ---------------------------------------------------------------------------
# Logging and small utilities
# ---------------------------------------------------------------------------

log()  { printf '[kwpir] %s\n' "$*" >&2; }
ok()   { printf '[kwpir]  ok  %s\n' "$*" >&2; }
warn() { printf '[kwpir] warn %s\n' "$*" >&2; }
die()  { printf '[kwpir] die  %s\n' "$*" >&2; exit 1; }

# usage: print the leading comment block of the calling script (after the
# shebang) up to the first non-comment line.
usage() {
  awk 'NR == 1 { next } /^#/ { sub(/^# ?/, ""); print; next } { exit }' "$0"
}

# sha256_of: print the sha256 (hex) of stdin; works with GNU and macOS tools.
sha256_of() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum | awk '{print $1}'
  else
    shasum -a 256 | awk '{print $1}'
  fi
}

# sha256_file <path>: print the sha256 (hex) of a file.
sha256_file() {
  sha256_of < "$1"
}

# ---------------------------------------------------------------------------
# Pins (external code and toolchain)
# ---------------------------------------------------------------------------

PINNED_RUSTC=1.85.0

# The three baselines of `docs/paper-numbers.md` ("Baselines and the drift table"). The commits are the pins;
# KWPIR_*_REPO_URL may override the location, never the commit.
KWPIR_IKPIR_REPO_URL=${KWPIR_IKPIR_REPO_URL:-https://github.com/orochi-network/IKPIR.git}
KWPIR_IKPIR_COMMIT=fcfb2b540c1cfa92c2de5ec818db3aa9fc817395
KWPIR_KPIR_INDEX_REPO_URL=${KWPIR_KPIR_INDEX_REPO_URL:-https://github.com/bao-ninh-orochi/KPIR-index.git}
KWPIR_KPIR_INDEX_COMMIT=a448323c29a024061c070f339391bae45f759915
# Private: needs the forwarded SSH agent (hence the ssh URL: an https URL cannot use
# it) or, with an https override, the operator's own gh login.
KWPIR_CHALAMET_REPO_URL=${KWPIR_CHALAMET_REPO_URL:-git@github.com:bao-ninh-orochi/chalamet.git}
KWPIR_CHALAMET_COMMIT=7a709e68c835208f396cdc5f9715808e0b7791f8

# ---------------------------------------------------------------------------
# Provenance
# ---------------------------------------------------------------------------

# git_commit: 12 hex digits, with a -dirty suffix if the tree differs from HEAD:
# a modified or staged tracked file, an untracked file that is not git-ignored
# (a new recipe or source file), or a `.cargo/config*` file (git-ignored, yet it
# can change codegen). results/ is excluded: a run writes there. Every CSV row's
# git_commit column comes from this.
git_commit() {
  local hash status
  hash=$(git rev-parse --short=12 HEAD 2>/dev/null) || die "git_commit: not a git checkout"
  status=$(git status --porcelain --untracked-files=normal -- . ':!results' 2>/dev/null || true)
  if [ -z "$status" ] && ! [ -f .cargo/config.toml ] && ! [ -f .cargo/config ]; then
    printf '%s\n' "$hash"
  else
    printf '%s-dirty\n' "$hash"
  fi
}

# machine_tag: "<host> | <cpu model>", with any comma mapped to ';' so the
# value never breaks the CSV row it is embedded in (D81 (1)).
machine_tag() {
  local host cpu
  host=$(hostname -s 2>/dev/null || hostname)
  case "$(uname -s)" in
    Darwin) cpu=$(sysctl -n machdep.cpu.brand_string 2>/dev/null) ;;
    Linux)  cpu=$(grep -m1 '^model name' /proc/cpuinfo 2>/dev/null | sed 's/^model name[[:space:]]*:[[:space:]]*//') ;;
    *)      cpu="" ;;
  esac
  [ -n "${cpu:-}" ] || cpu="unknown"
  printf '%s | %s\n' "$host" "$cpu" | tr ',' ';'
}

rustc_version() {
  rustc --version
}

# default_run_id: UTC timestamp and host, the default KWPIR_RUN_ID.
default_run_id() {
  printf '%s-%s\n' "$(date -u +%Y%m%dT%H%M%SZ)" "$(hostname -s 2>/dev/null || hostname)"
}

# export_provenance: set the KWPIR_* variables every bench reads for its CSV
# provenance columns, plus CRITERION_HOME so Criterion's own cache lands under
# the run's results directory. KWPIR_TABLE (t2|t3|setup|exp|dev) is exported
# empty unless the caller set it; a reproduce step sets it per step.
export_provenance() {
  : "${KWPIR_RESULTS_DIR:=$(pwd)/results}"
  : "${KWPIR_RUN_ID:=$(default_run_id)}"
  : "${KWPIR_TABLE:=}"
  export KWPIR_RUN_ID KWPIR_RESULTS_DIR KWPIR_TABLE
  KWPIR_GIT_COMMIT=$(git_commit)
  export KWPIR_GIT_COMMIT
  KWPIR_MACHINE=$(machine_tag)
  export KWPIR_MACHINE
  KWPIR_RUSTC=$(rustc_version)
  export KWPIR_RUSTC
  KWPIR_RUSTFLAGS="${RUSTFLAGS:-none}"
  export KWPIR_RUSTFLAGS
  export CRITERION_HOME="$KWPIR_RESULTS_DIR/criterion"
  # KWPIR_DRY_RUN=1 (reproduce-paper.sh --dry-run, baselines.sh --dry-run)
  # creates nothing.
  [ "${KWPIR_DRY_RUN:-0}" = "1" ] || mkdir -p "$KWPIR_RESULTS_DIR"
}

# ---------------------------------------------------------------------------
# Running bench targets (the recipe registry is the bench binary's `list`, D36)
# ---------------------------------------------------------------------------

# run_bb <subcommand> [args...]: the keyword-pir-bench binary.
run_bb() {
  cargo run --locked -q --release -p keyword-pir-bench -- "$@"
}

# run_cli <subcommand> [args...]: the keyword-pir binary (the recipe registry's other reader).
run_cli() {
  cargo run --locked -q --release -p keyword-pir-cli -- "$@"
}

# load_recipes: defines KWPIR_T2_VARIANTS (23), KWPIR_T3_VARIANTS (12),
# KWPIR_SETUP_VARIANTS (4), KWPIR_DEV_VARIANTS, KWPIR_MOCK_VARIANTS and
# KWPIR_PAPER_RECIPES (not read by any script) from the recipe files (`keyword-pir-bench list --format sh`), so no script mirrors the
# registry by hand.
load_recipes() {
  local text
  text=$(run_bb list --format sh) || die "load_recipes: keyword-pir-bench list failed"
  eval "$text"
}

# ---------------------------------------------------------------------------
# Measurement-contract guards
# ---------------------------------------------------------------------------

# check_toolchain: dies unless `rustc --version` starts with "rustc 1.85.0".
# A different compiler is a confound: the paper's numbers, and the baselines'
# published ones, are measured on it.
check_toolchain() {
  local version
  version=$(rustc --version 2>/dev/null) || die "check_toolchain: rustc not found on PATH"
  case "$version" in
    "rustc $PINNED_RUSTC"*) : ;;
    *) die "check_toolchain: expected rustc $PINNED_RUSTC, got: '$version'" ;;
  esac
}

# contract_env: print, one NAME=value per line, every set environment variable
# that changes codegen or the compiler cargo runs: RUSTFLAGS and its two cargo
# spellings, CARGO_TARGET_<TRIPLE>_RUSTFLAGS, CARGO_PROFILE_{BENCH,RELEASE}_*,
# CARGO_BUILD_TARGET and RUSTC. Empty values do not count.
# The pattern is exported so a nested `bash -c` (toolchain.txt) uses the same one.
export KWPIR_CONTRACT_ENV_RE='^(RUSTFLAGS|CARGO_BUILD_RUSTFLAGS|CARGO_ENCODED_RUSTFLAGS|CARGO_TARGET_[A-Za-z0-9_]+_RUSTFLAGS|CARGO_PROFILE_(BENCH|RELEASE)_[A-Za-z0-9_]+|CARGO_BUILD_TARGET|RUSTC)=.'
contract_env() {
  env | grep -E "$KWPIR_CONTRACT_ENV_RE" || true
}

# check_rustflags [--allow-rustflags]: refuses a non-contract build: any
# variable of contract_env, or a `rustflags` line in a `.cargo/config.toml` or
# `.cargo/config` of the current directory or any ancestor, or in
# ${CARGO_HOME:-$HOME/.cargo}/config{,.toml} (cargo reads all of them; for
# example `-C target-cpu=native`). Checked relative to the current directory,
# so a caller that cd's into a baseline's checkout picks up that checkout's own
# config. --allow-rustflags downgrades the refusal to a warning.
check_rustflags() {
  local allow=0 reason="" first d f
  [ "${1:-}" = "--allow-rustflags" ] && allow=1
  first=$(contract_env | head -n 1)
  if [ -n "$first" ]; then
    reason="the environment sets $first"
  else
    d=$(pwd -P)
    while [ -z "$reason" ]; do
      for f in "$d/.cargo/config.toml" "$d/.cargo/config"; do
        if [ -f "$f" ] && grep -qE '^[^#]*rustflags' "$f" 2>/dev/null; then
          reason="$f sets rustflags"
          break
        fi
      done
      [ "$d" = / ] && break
      d=$(dirname "$d")
    done
    if [ -z "$reason" ]; then
      for f in "${CARGO_HOME:-$HOME/.cargo}/config.toml" "${CARGO_HOME:-$HOME/.cargo}/config"; do
        if [ -f "$f" ] && grep -qE '^[^#]*rustflags' "$f" 2>/dev/null; then
          reason="$f sets rustflags"
          break
        fi
      done
    fi
  fi
  if [ -n "$reason" ]; then
    if [ "$allow" -eq 1 ]; then
      warn "check_rustflags: $reason (continuing: --allow-rustflags)"
    else
      die "check_rustflags: $reason -- this would change codegen and invalidate the comparison (pass --allow-rustflags to override)"
    fi
  fi
}

# check_idle: warns (never dies) when the machine looks busy: load1 above 0.5
# (Linux) or 2.5 (Darwin), lists the top CPU consumers; on Darwin also warns
# on battery power or Low Power Mode. The steps `setup` and `baselines` run
# alone and call it first.
check_idle() {
  local os load1 threshold top_procs
  os=$(uname -s)
  case "$os" in
    Linux)  load1=$(awk '{print $1}' /proc/loadavg 2>/dev/null); threshold=0.5 ;;
    Darwin) load1=$(sysctl -n vm.loadavg 2>/dev/null | awk '{print $2}'); threshold=2.5 ;;
    *)      load1=""; threshold=0 ;;
  esac
  if [ -n "${load1:-}" ] && awk -v l="$load1" -v t="$threshold" 'BEGIN { exit !(l > t) }'; then
    warn "check_idle: load average $load1 is above $threshold -- machine looks busy"
    warn "check_idle: top CPU processes:"
    # Captured in full first: under pipefail an early-exiting reader would
    # deliver SIGPIPE to ps and fail the caller.
    top_procs=$(ps -Ao pcpu,pid,comm 2>/dev/null | sort -rn)
    printf '%s\n' "$top_procs" | awk 'NR <= 6' | while IFS= read -r line; do
      warn "  $line"
    done
  fi
  if [ "$os" = "Darwin" ] && command -v pmset >/dev/null 2>&1; then
    local batt_status pmset_g lpm
    batt_status=$(pmset -g batt 2>/dev/null)
    case "$batt_status" in
      *'Battery Power'*) warn "check_idle: running on battery power -- CPU frequency scaling may skew timings" ;;
    esac
    pmset_g=$(pmset -g 2>/dev/null)
    lpm=$(printf '%s\n' "$pmset_g" | awk '/lowpowermode/{print $NF}')
    if [ "$lpm" = "1" ]; then
      warn "check_idle: Low Power Mode is enabled -- the CPU is throttled"
    fi
  fi
  return 0
}

# check_clean_tree: warns when git_commit would carry -dirty: `git status
# --porcelain` (tracked changes and untracked, non-ignored files, results/
# excluded) lists something. Pins written by the `pins` step may dirty the tree.
check_clean_tree() {
  local dirty
  dirty=$(git status --porcelain --untracked-files=normal -- . ':!results' 2>/dev/null || true)
  if [ -n "$dirty" ]; then
    warn "check_clean_tree: the working tree has uncommitted or untracked files (rows will carry a -dirty git_commit):"
    printf '%s\n' "$dirty" | awk 'NR <= 10' | while IFS= read -r line; do
      warn "  $line"
    done
  fi
  return 0
}

# ---------------------------------------------------------------------------
# Timed-run capture and memory diagnostics
# ---------------------------------------------------------------------------

# Set by run_timed_capturing_rss (globals: the wrapped command's stdout must
# stream through untouched, so no command substitution).
PEAK_RSS_MIB="unknown"
# Major page faults (macOS: `time -l` "page faults", i.e. ru_majflt; Linux:
# "Major (requiring I/O) page faults"). Well under 1000 is normal.
MAJOR_PAGE_FAULTS="unknown"

# Set by run_timed_capturing_rss: the last 30 lines of the command's own stderr
# (without time's report), for run_step to show when the command fails.
LAST_STDERR_TAIL=""

# run_timed_capturing_rss <log-file> <cmd...>: runs cmd under the platform's
# `time -v` / `time -l`. cmd's stdout streams through live; its stderr is
# captured together with time's report into a temporary file, which is appended
# to <log-file> (so stderr does not appear on the terminal while the command
# runs). Sets PEAK_RSS_MIB, MAJOR_PAGE_FAULTS ("unknown" if not found) and
# LAST_STDERR_TAIL. Returns cmd's exit code.
run_timed_capturing_rss() {
  local log_file="$1"
  shift
  local time_err rc=0 os
  time_err=$(mktemp "${TMPDIR:-/tmp}/kwpir-time.XXXXXX")
  os=$(uname -s)
  # `|| rc=$?` keeps a failing command from tripping the caller's errexit while
  # leaving the caller's shell options alone.
  if ! command -v /usr/bin/time >/dev/null 2>&1; then
    warn "run_timed_capturing_rss: /usr/bin/time not found -- running without RSS capture"
    "$@" 2>"$time_err" || rc=$?
    cat "$time_err" >>"$log_file"
    LAST_STDERR_TAIL=$(tail -n 30 "$time_err")
    rm -f "$time_err"
    PEAK_RSS_MIB="unknown"
    MAJOR_PAGE_FAULTS="unknown"
    return $rc
  fi
  case "$os" in
    Darwin) /usr/bin/time -l "$@" 2>"$time_err" || rc=$? ;;
    Linux)  /usr/bin/time -v "$@" 2>"$time_err" || rc=$? ;;
    *)      "$@" 2>"$time_err" || rc=$? ;;
  esac
  cat "$time_err" >>"$log_file"
  # The command's own stderr ends where time's report begins (GNU: "Command
  # being timed:"; BSD: the "<s> real <s> user" line).
  LAST_STDERR_TAIL=$(awk '/^\tCommand being timed:/ { exit } /^ +[0-9.]+ real +[0-9.]+ user/ { exit } { print }' "$time_err" | tail -n 30)
  # Parsed per OS: GNU time's "Minor ... page faults" line also contains the
  # substring "page faults", so one format-agnostic pattern would misfire.
  case "$os" in
    Darwin)
      PEAK_RSS_MIB=$(awk '/maximum resident set size/{printf "%d", $1/1048576; found=1} END{if(!found) print "unknown"}' "$time_err")
      MAJOR_PAGE_FAULTS=$(awk '/page faults/{printf "%d", $1; found=1} END{if(!found) print "unknown"}' "$time_err")
      ;;
    Linux)
      PEAK_RSS_MIB=$(awk -F': ' '/Maximum resident set size/{gsub(/[^0-9]/,"",$2); printf "%d", $2/1024; found=1} END{if(!found) print "unknown"}' "$time_err")
      MAJOR_PAGE_FAULTS=$(awk -F': ' '/Major \(requiring I\/O\) page faults/{gsub(/[^0-9]/,"",$2); printf "%d", $2; found=1} END{if(!found) print "unknown"}' "$time_err")
      ;;
    *)
      PEAK_RSS_MIB="unknown"
      MAJOR_PAGE_FAULTS="unknown"
      ;;
  esac
  rm -f "$time_err"
  return $rc
}

# swap_usage: one-line, best-effort swap summary for a run log.
swap_usage() {
  case "$(uname -s)" in
    Darwin) sysctl -n vm.swapusage 2>/dev/null || echo "unknown" ;;
    Linux)  free -m 2>/dev/null | awk '/^Swap:/{print "used=" $3 "MiB total=" $2 "MiB"}' ;;
    *)      echo "unknown" ;;
  esac
}

# vm_decompressions: the global vm_stat "Decompressions" counter (Darwin only;
# the memory compressor can hand a page back without a major fault).
vm_decompressions() {
  case "$(uname -s)" in
    Darwin) vm_stat 2>/dev/null | awk -F'[: ]+' '/^Decompressions/{gsub(/\./,"",$2); print $2; found=1} END{if(!found) print "unknown"}' ;;
    *) echo "unknown" ;;
  esac
}

# vm_page_size: vm_stat's own page size in bytes (Darwin only).
vm_page_size() {
  case "$(uname -s)" in
    Darwin) vm_stat 2>/dev/null | awk -F'[()]' '/page size of/{n=$2; gsub(/[^0-9]/,"",n); print n; found=1} END{if(!found) print "unknown"}' ;;
    *) echo "unknown" ;;
  esac
}

# A step's own major page faults past this count draws a warning from run_step.
MAJOR_FAULTS_WARN=1000
# A step's own decompression delta (Darwin) past max(this floor, peak-RSS pages
# / 10) draws a warning.
DECOMPRESSIONS_WARN_FLOOR=10000

_kwpir_major_faults_warning() {
  local id="$1" faults="$2"
  [ "$faults" = "unknown" ] && return 0
  if [ "$faults" -gt "$MAJOR_FAULTS_WARN" ]; then
    warn "[$id] $faults major page faults (pages read back from disk) -- this step's footprint did not fit in memory; its timed columns should not be trusted. Reduce its memory use and re-run it alone."
  fi
  return 0
}

_kwpir_decompressions_warning() {
  local id="$1" delta="$2" page_size threshold peak_rss_pages
  [ "$delta" = "unknown" ] && return 0
  page_size=$(vm_page_size)
  threshold=$DECOMPRESSIONS_WARN_FLOOR
  if [ "$page_size" != "unknown" ] && [ "$PEAK_RSS_MIB" != "unknown" ]; then
    peak_rss_pages=$((PEAK_RSS_MIB * 1048576 / page_size))
    if [ $((peak_rss_pages / 10)) -gt "$threshold" ]; then
      threshold=$((peak_rss_pages / 10))
    fi
  fi
  if [ "$delta" -gt "$threshold" ]; then
    warn "[$id] $delta pages decompressed by the memory compressor (threshold $threshold) -- the footprint likely did not fit in RAM even though major faults stayed low. Reduce its memory use and re-run it alone."
  fi
  return 0
}

# run_step <id> <desc> <eta> <log_file> <cmd...>: runs cmd, timed, through
# run_timed_capturing_rss. Prints <eta> first (informational, so a long step
# is not mistaken for a hang); afterwards logs wall clock, peak RSS, major
# faults, swap before and after and (Darwin) the decompression delta to
# <log_file>, with warnings past the thresholds above. On a non-zero exit it
# shows the last 30 lines of the command's stderr, then stops the whole run and
# prints the exact command that resumes from this step: "$KWPIR_RESUME_PREFIX
# --resume-from <id>" (the reproduce script sets KWPIR_RESUME_PREFIX to its own
# invocation). The warn line and the resume line are appended to <log_file> too. With KWPIR_DRY_RUN=1 it prints
# the command and runs nothing.
run_step() {
  local id="$1" desc="$2" eta="$3" log_file="$4"
  shift 4
  log "[$id] $desc -- expected: $eta"
  if [ "${KWPIR_DRY_RUN:-0}" = "1" ]; then
    log "[$id] dry-run: $*"
    return 0
  fi
  local swap_before swap_after start end elapsed rc
  local decompressions_before decompressions_after decompressions_delta
  swap_before=$(swap_usage)
  decompressions_before=$(vm_decompressions)
  printf '[%s] swap before: %s\n' "$id" "$swap_before" | tee -a "$log_file"
  start=$(date +%s)
  rc=0
  run_timed_capturing_rss "$log_file" "$@" || rc=$?
  end=$(date +%s)
  elapsed=$((end - start))
  swap_after=$(swap_usage)
  decompressions_after=$(vm_decompressions)
  decompressions_delta="unknown"
  if [ "$decompressions_before" != "unknown" ] && [ "$decompressions_after" != "unknown" ]; then
    decompressions_delta=$((decompressions_after - decompressions_before))
  fi
  {
    printf '[%s] peak RSS: %s MiB\n' "$id" "$PEAK_RSS_MIB"
    printf '[%s] major page faults: %s\n' "$id" "$MAJOR_PAGE_FAULTS"
    printf '[%s] swap after: %s\n' "$id" "$swap_after"
    printf '[%s] vm_stat decompressions: +%s (before=%s after=%s)\n' \
      "$id" "$decompressions_delta" "$decompressions_before" "$decompressions_after"
    printf '[%s] wall clock: %dm%02ds\n' "$id" "$((elapsed / 60))" "$((elapsed % 60))"
  } | tee -a "$log_file"
  _kwpir_major_faults_warning "$id" "$MAJOR_PAGE_FAULTS"
  _kwpir_decompressions_warning "$id" "$decompressions_delta"
  if [ "$rc" -ne 0 ]; then
    # The warn line and the resume hint also go to the log: a tmux window that
    # closes on exit must not take the hint with it.
    local failed_msg resume_msg
    failed_msg="[$id] failed (exit $rc); see $log_file"
    warn "$failed_msg"
    printf '[kwpir] warn %s\n' "$failed_msg" >>"$log_file"
    if [ -n "$LAST_STDERR_TAIL" ]; then
      printf '[kwpir] last 30 lines of the failed command'"'"'s stderr:\n%s\n' "$LAST_STDERR_TAIL" >&2
    fi
    if [ -n "${KWPIR_RESUME_PREFIX:-}" ]; then
      resume_msg="[$id] fix the cause, then resume with: $KWPIR_RESUME_PREFIX --resume-from $id"
    else
      resume_msg="[$id] fix the cause, then resume with --resume-from $id"
    fi
    printf '[kwpir] die  %s\n' "$resume_msg" >>"$log_file"
    die "$resume_msg"
  fi
}

# ---------------------------------------------------------------------------
# Machine information (scripts/machine-info.sh)
# ---------------------------------------------------------------------------

# _kwpir_target_features: the compile-time CPU/SIMD features of this machine
# from `rustc --print cfg`: the eight names this workspace tracks, in a fixed
# order, joined with "+", or "none".
_kwpir_target_features() {
  local cfg_out feat="" name
  cfg_out=$(rustc --print cfg 2>/dev/null) || { echo unknown; return; }
  for name in sse2 sse4.2 avx avx2 fma avx512f neon sve; do
    case "$cfg_out" in
      *"target_feature=\"$name\""*)
        if [ -n "$feat" ]; then feat="$feat+$name"; else feat="$name"; fi
        ;;
    esac
  done
  [ -n "$feat" ] || feat="none"
  printf '%s\n' "$feat"
}

# _kwpir_machine_cache_darwin <l1dcachesize|l2cachesize|l3cachesize>: size in
# KiB; prefers hw.perflevel0.* (the performance cluster, which the legacy
# hw.* keys do not report on Apple Silicon).
_kwpir_machine_cache_darwin() {
  local key="$1" bytes label=""
  bytes=$(sysctl -n "hw.perflevel0.$key" 2>/dev/null)
  if [ -n "$bytes" ]; then
    label=" (performance cores)"
  else
    bytes=$(sysctl -n "hw.$key" 2>/dev/null)
  fi
  [ -n "$bytes" ] || { echo unknown; return; }
  awk -v b="$bytes" -v l="$label" 'BEGIN{printf "%d KiB%s", b/1024, l}'
}

_kwpir_machine_cores_darwin() {
  local logical p0_cpu p0_name p1_cpu p1_name physical
  logical=$(sysctl -n hw.logicalcpu 2>/dev/null)
  [ -n "$logical" ] || logical=unknown
  p0_cpu=$(sysctl -n hw.perflevel0.physicalcpu 2>/dev/null)
  p1_cpu=$(sysctl -n hw.perflevel1.physicalcpu 2>/dev/null)
  if [ -n "$p0_cpu" ] && [ -n "$p1_cpu" ]; then
    p0_name=$(sysctl -n hw.perflevel0.name 2>/dev/null)
    [ -n "$p0_name" ] || p0_name="perflevel0"
    p1_name=$(sysctl -n hw.perflevel1.name 2>/dev/null)
    [ -n "$p1_name" ] || p1_name="perflevel1"
    printf '%s %s + %s %s physical / %s logical\n' "$p0_cpu" "$p0_name" "$p1_cpu" "$p1_name" "$logical"
    return
  fi
  physical=$(sysctl -n hw.physicalcpu 2>/dev/null)
  [ -n "$physical" ] || physical=unknown
  printf '%s physical / %s logical\n' "$physical" "$logical"
}

# _kwpir_machine_cache_linux <L1d|L2|L3>: parsed from lscpu, whose field
# spelling differs by util-linux version; matches either.
_kwpir_machine_cache_linux() {
  local label="$1"
  command -v lscpu >/dev/null 2>&1 || { echo "unknown (lscpu not found)"; return; }
  lscpu 2>/dev/null | awk -v label="$label" '
    $0 ~ "^" label "( cache)?:" {
      sub("^" label "( cache)?:[ \t]*", "");
      print; found=1; exit
    }
    END { if (!found) print "unknown" }
  '
}

_kwpir_machine_cores_linux() {
  local logical physical
  logical=$(nproc 2>/dev/null) || logical=unknown
  if command -v lscpu >/dev/null 2>&1; then
    physical=$(lscpu 2>/dev/null | awk -F: '
      /^Core\(s\) per socket/{c=$2} /^Socket\(s\)/{s=$2}
      END{gsub(/[ \t]/,"",c); gsub(/[ \t]/,"",s); if (c != "" && s != "") printf "%d", c*s}
    ')
  fi
  [ -n "${physical:-}" ] || physical=unknown
  printf '%s physical / %s logical\n' "$physical" "$logical"
}

# _kwpir_machine_dmi_linux: the DMI vendor and product name. On Google Compute
# Engine the vendor reads "Google" and the product "Google Compute Engine"; no
# cloud API is called.
_kwpir_machine_dmi_linux() {
  local vendor="" product=""
  if [ -r /sys/devices/virtual/dmi/id/sys_vendor ]; then
    vendor=$(cat /sys/devices/virtual/dmi/id/sys_vendor 2>/dev/null)
  fi
  if [ -r /sys/devices/virtual/dmi/id/product_name ]; then
    product=$(cat /sys/devices/virtual/dmi/id/product_name 2>/dev/null)
  fi
  if [ -z "$product" ]; then
    printf '%s\n' "unknown (no /sys/devices/virtual/dmi/id/product_name)"
  elif [ -n "$vendor" ]; then
    printf '%s %s\n' "$vendor" "$product"
  else
    printf '%s\n' "$product"
  fi
}

_kwpir_machine_thp_linux() {
  local raw selected
  [ -r /sys/kernel/mm/transparent_hugepage/enabled ] || {
    echo "unknown (no /sys/kernel/mm/transparent_hugepage/enabled)"
    return
  }
  raw=$(cat /sys/kernel/mm/transparent_hugepage/enabled 2>/dev/null)
  selected=$(printf '%s\n' "$raw" | grep -o '\[[a-z]*\]' | tr -d '[]')
  [ -n "$selected" ] || selected="$raw"
  printf '%s\n' "$selected"
}

_kwpir_machine_os_release_linux() {
  local name
  if [ -r /etc/os-release ]; then
    name=$(awk -F= '/^PRETTY_NAME=/{gsub(/"/,"",$2); print $2}' /etc/os-release)
  fi
  [ -n "${name:-}" ] || name="Linux"
  printf '%s\n' "$name"
}

# _kwpir_machine_info_kv: the docs/bench-machine.md fields, one per line, as
# tab-separated "label<TAB>value" pairs; best-effort ("unknown" or "n/a", never
# a die) on every OS.
_kwpir_machine_info_kv() {
  local os os_line cpu cores_line mem_gib l1d l2 l3 dmi thp
  os=$(uname -s)
  case "$os" in
    Darwin)
      os_line="$(sw_vers -productName 2>/dev/null || echo macOS) $(sw_vers -productVersion 2>/dev/null || echo '?') (build $(sw_vers -buildVersion 2>/dev/null || echo '?')), kernel $(uname -r)"
      cpu=$(sysctl -n machdep.cpu.brand_string 2>/dev/null) || cpu=unknown
      [ -n "${cpu:-}" ] || cpu=unknown
      cores_line=$(_kwpir_machine_cores_darwin)
      mem_gib=$(awk -v b="$(sysctl -n hw.memsize 2>/dev/null || echo 0)" 'BEGIN{printf "%.0f", b/1073741824}')
      l1d=$(_kwpir_machine_cache_darwin l1dcachesize)
      l2=$(_kwpir_machine_cache_darwin l2cachesize)
      l3="n/a (no discrete L3 on Apple Silicon; a shared system-level cache instead)"
      case "$cpu" in *Intel*) l3=$(_kwpir_machine_cache_darwin l3cachesize) ;; esac
      dmi="n/a (Darwin has no DMI or instance-type concept)"
      thp="n/a (Darwin has no configurable transparent-huge-pages mode)"
      ;;
    Linux)
      os_line="$(_kwpir_machine_os_release_linux) $(uname -r)"
      cpu=$(awk -F': ' '/^model name/{print $2; exit}' /proc/cpuinfo 2>/dev/null)
      [ -n "${cpu:-}" ] || cpu=unknown
      cores_line=$(_kwpir_machine_cores_linux)
      mem_gib=$(awk '/MemTotal/{printf "%.0f", $2/1048576; found=1} END{if(!found) print "unknown"}' /proc/meminfo 2>/dev/null)
      l1d=$(_kwpir_machine_cache_linux L1d)
      l2=$(_kwpir_machine_cache_linux L2)
      l3=$(_kwpir_machine_cache_linux L3)
      dmi=$(_kwpir_machine_dmi_linux)
      thp=$(_kwpir_machine_thp_linux)
      ;;
    *)
      os_line="$os $(uname -r)"
      cpu=unknown; cores_line=unknown; mem_gib=unknown
      l1d=unknown; l2=unknown; l3=unknown; dmi="n/a"; thp="n/a"
      ;;
  esac
  printf 'OS and kernel\t%s\n' "$os_line"
  printf 'CPU model\t%s\n' "$cpu"
  printf 'Cores (physical / logical)\t%s\n' "$cores_line"
  printf 'Memory\t%s GiB\n' "$mem_gib"
  printf 'L1d cache\t%s\n' "$l1d"
  printf 'L2 cache\t%s\n' "$l2"
  printf 'L3 cache\t%s\n' "$l3"
  printf 'DMI product name / instance type\t%s\n' "$dmi"
  printf 'Transparent huge pages\t%s\n' "$thp"
  printf 'rustc\t%s\n' "$(rustc --version 2>/dev/null || echo unknown)"
  printf 'cargo\t%s\n' "$(cargo --version 2>/dev/null || echo unknown)"
  printf 'RUSTFLAGS\t%s\n' "${RUSTFLAGS:-none}"
  printf 'target_features\t%s\n' "$(_kwpir_target_features)"
  printf 'Captured (UTC)\t%s\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ)"
  printf 'git commit\t%s\n' "$(git_commit 2>/dev/null || echo unknown)"
}

# machine_info_full: the provenance block as plain "Label: value" lines.
machine_info_full() {
  _kwpir_machine_info_kv | while IFS="$(printf '\t')" read -r label value; do
    printf '%s: %s\n' "$label" "$value"
  done
  printf '\nEvery CSV row names its own machine and target_features column.\n'
}

# machine_info_markdown: the same fields as a bulleted Markdown block, ready to
# paste under a machine heading in docs/bench-machine.md.
machine_info_markdown() {
  _kwpir_machine_info_kv | while IFS="$(printf '\t')" read -r label value; do
    printf -- '- **%s**: %s\n' "$label" "$value"
  done
  # shellcheck disable=SC2016  # literal backticks for Markdown
  printf '\nEvery CSV row names its own `machine` and `target_features` column.\n'
}
