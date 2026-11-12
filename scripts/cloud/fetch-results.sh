#!/usr/bin/env bash
# fetch-results.sh -- copy a results directory back from a paper VM to the
# author's laptop with `gcloud compute scp --recurse`. It only reads from the
# VM; it never creates, starts, stops or deletes an instance, and it refuses
# the project VM `risepir-c3d` (and any name or project containing "c3d").
#
# Runs on the laptop, never on the VM.
#
# Usage:
#   scripts/cloud/fetch-results.sh <instance> [zone] [--project P]
#                                  [--remote-dir DIR] [--local-dir DIR]
#
#   <instance>         The VM name, for example kwpir-a.
#   [zone]             Default us-central1-c.
#   --project P        Default risepir-poc.
#   --remote-dir DIR   Default ~/keyword-pir/results (the VM's results tree).
#   --local-dir DIR    Default results/<instance> (under the repository). It must
#                      not exist yet, or be empty: the remote directory itself is
#                      copied to it (its parent is created), so the run lands in
#                      results/<instance>/run-A, not results/<instance>/results/run-A.
#
# The final report of REPRODUCIBILITY.md reads
# --table2-from results/kwpir-a/run-A --table3-from results/kwpir-b/run-B
# (the VMs ran reproduce-paper.sh with --results-dir results/run-A and run-B).
#
# If the fetched directory carries a SHA256SUMS (written on the VM), every file is
# verified and a mismatch is fatal; without one the script says so. For the AWS
# layout (ssh and rsync, SHA256SUMS written for you) use fetch-results-ssh.sh.
#
# Example:
#   scripts/cloud/fetch-results.sh kwpir-a us-central1-c
#   scripts/cloud/fetch-results.sh kwpir-b us-central1-c
#   scripts/cloud/fetch-results.sh kwpir-b us-central1-c --local-dir results/vm-b

# Adapted from LanePIR scripts/aws/fetch-results.sh @ 13b6a5a (Apache-2.0).

set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=scripts/lib.sh
source "$SCRIPT_DIR/../lib.sh"

if [[ "${1:-}" == -h || "${1:-}" == --help ]]; then usage; exit 0; fi

[ $# -ge 1 ] || die "usage: fetch-results.sh <instance> [zone] [--project P] [--remote-dir DIR] [--local-dir DIR] (see --help)"
INSTANCE="$1"
shift
ZONE="us-central1-c"
if [ $# -ge 1 ] && [[ "$1" != --* ]]; then
  ZONE="$1"
  shift
fi

PROJECT="risepir-poc"
# shellcheck disable=SC2088  # a remote-side path: the tilde is for the VM's shell
REMOTE_DIR="~/keyword-pir/results"
LOCAL_DIR=""
while [ $# -gt 0 ]; do
  case "$1" in
    --project) PROJECT="${2:?--project needs a PROJECT}"; shift 2 ;;
    --remote-dir) REMOTE_DIR="${2:?--remote-dir needs a DIR}"; shift 2 ;;
    --local-dir) LOCAL_DIR="${2:?--local-dir needs a DIR}"; shift 2 ;;
    *) die "unknown flag: $1 (see --help)" ;;
  esac
done
[ -n "$LOCAL_DIR" ] || LOCAL_DIR="results/$INSTANCE"
LOCAL_DIR="${LOCAL_DIR%/}"
# A relative --local-dir is under the repository, as --help says, not under the
# directory the script is invoked from.
case "$LOCAL_DIR" in
  /*) : ;;
  *) LOCAL_DIR="$(cd "$SCRIPT_DIR/../.." && pwd)/$LOCAL_DIR" ;;
esac
REMOTE_DIR="${REMOTE_DIR%/}"

case "$INSTANCE$PROJECT" in
  *c3d*) die "refusing: '$INSTANCE' / '$PROJECT' names risepir-c3d, which this repository never touches" ;;
esac
command -v gcloud >/dev/null 2>&1 || die "gcloud is not on PATH (this script runs on the author's laptop)"

# scp -r into a directory that does not exist yet makes that directory a copy of
# the remote one; into an existing directory it would nest one level deeper.
if [ -d "$LOCAL_DIR" ] && [ -n "$(ls -A "$LOCAL_DIR" 2>/dev/null)" ]; then
  die "$LOCAL_DIR already exists and is not empty -- pass --local-dir with a new path, or move or remove it"
fi
[ -d "$LOCAL_DIR" ] && rmdir "$LOCAL_DIR"
mkdir -p "$(dirname "$LOCAL_DIR")"
log "gcloud compute scp --recurse $INSTANCE:$REMOTE_DIR -> $LOCAL_DIR (project $PROJECT, zone $ZONE)"
gcloud compute scp --recurse --project "$PROJECT" --zone "$ZONE" \
  "$INSTANCE:$REMOTE_DIR" "$LOCAL_DIR"
# Verify the files against the VM's SHA256SUMS when there is one.
if [ -f "$LOCAL_DIR/SHA256SUMS" ]; then
  ( cd "$LOCAL_DIR" && { sha256sum -c SHA256SUMS >/dev/null 2>&1 || shasum -a 256 -c SHA256SUMS >/dev/null; } ) \
    || die "a fetched file does not match $LOCAL_DIR/SHA256SUMS -- do not use $LOCAL_DIR"
  ok "fetched into $LOCAL_DIR; every file matches SHA256SUMS"
else
  warn "no SHA256SUMS in $LOCAL_DIR: the copy is unverified (write one on the VM, or use fetch-results-ssh.sh)"
  ok "fetched into $LOCAL_DIR"
fi
