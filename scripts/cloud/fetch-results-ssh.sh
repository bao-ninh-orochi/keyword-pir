#!/usr/bin/env bash
# fetch-results-ssh.sh -- copy a results directory back from a paper VM over ssh and
# rsync, with checksums: the VM writes a SHA256SUMS over every file of the directory
# (CSVs, run.json, machine.md, toolchain.txt, run_id, logs), the files are copied, and
# the laptop verifies every one of them. A checksum mismatch, a listed file that is
# missing, or a file that is not listed makes the script fail, and the directory is
# left as fetched (renamed *.UNVERIFIED) so that it cannot be mistaken for a good run.
#
# The paper run (D115) came back by hand with an ad hoc SHA256SUMS; this is that step
# as a command. It works for any ssh-reachable host (the AWS instances of the paper
# run, a GCP VM through `gcloud compute ssh --dry-run` options), needs no cloud CLI,
# and only reads on the VM apart from writing SHA256SUMS in the results directory. It
# never creates, starts, stops or deletes an instance; terminating the instance
# afterwards (and deleting its volume) is yours: see REPRODUCIBILITY.md.
#
# Runs on the laptop, never on the VM. Needs ssh, rsync and sha256sum or shasum.
#
# Usage:
#   scripts/cloud/fetch-results-ssh.sh <ssh-target> [--remote-dir DIR] [--local-dir DIR]
#                                      [--ssh-opts "OPTS"]
#
#   <ssh-target>      user@host or an ssh config alias.
#   --remote-dir DIR  The VM's results directory to fetch (default ~/keyword-pir/results).
#                     Fetch one run or set at a time, for example
#                     ~/keyword-pir/results/aws-answer.
#   --local-dir DIR   Where the directory lands (default results/<ssh-target>; a relative
#                     path is under the repository). It must not exist yet or be empty.
#   --ssh-opts OPTS   Extra ssh options, split on spaces, for example
#                     "-i ~/.ssh/aws.pem -o StrictHostKeyChecking=yes".
#
# Example (the three directories of the AWS paper run):
#   scripts/cloud/fetch-results-ssh.sh ubuntu@a.example --remote-dir ~/keyword-pir/results/aws-answer \
#     --local-dir results/aws-a/aws-answer --ssh-opts "-i ~/.ssh/aws.pem"
#
# The report then reads the answer directory and both setup directories:
#   keyword-pir-bench report --table2-from results/aws-a/aws-answer \
#     --setup-from results/aws-a/aws-setup-256 --setup-from results/aws-b/aws-setup-1024 --verify
set -euo pipefail
export LC_ALL=C
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=scripts/lib.sh
source "$SCRIPT_DIR/../lib.sh"

if [[ "${1:-}" == -h || "${1:-}" == --help ]]; then usage; exit 0; fi

[ $# -ge 1 ] || die "usage: fetch-results-ssh.sh <ssh-target> [--remote-dir DIR] [--local-dir DIR] [--ssh-opts OPTS] (see --help)"
TARGET="$1"
shift
# shellcheck disable=SC2088  # a remote-side path: the tilde is for the VM's shell
REMOTE_DIR="~/keyword-pir/results"
LOCAL_DIR=""
SSH_OPTS=""
while [ $# -gt 0 ]; do
  case "$1" in
    --remote-dir) REMOTE_DIR="${2:?--remote-dir needs a DIR}"; shift 2 ;;
    --local-dir) LOCAL_DIR="${2:?--local-dir needs a DIR}"; shift 2 ;;
    --ssh-opts) SSH_OPTS="${2:?--ssh-opts needs OPTS}"; shift 2 ;;
    *) die "unknown flag: $1 (see --help)" ;;
  esac
done
case "$TARGET" in
  *c3d*) die "refusing: '$TARGET' names risepir-c3d, which this repository never touches" ;;
esac
case "$TARGET" in
  -*) die "refusing: '$TARGET' looks like an ssh option, not a target" ;;
esac
[ -n "$LOCAL_DIR" ] || LOCAL_DIR="results/${TARGET//[^A-Za-z0-9._-]/_}"
LOCAL_DIR="${LOCAL_DIR%/}"
case "$LOCAL_DIR" in
  /*) : ;;
  *) LOCAL_DIR="$(cd "$SCRIPT_DIR/../.." && pwd)/$LOCAL_DIR" ;;
esac
REMOTE_DIR="${REMOTE_DIR%/}"
command -v ssh >/dev/null 2>&1 || die "ssh is not on PATH"
command -v rsync >/dev/null 2>&1 || die "rsync is not on PATH"

if [ -d "$LOCAL_DIR" ] && [ -n "$(ls -A "$LOCAL_DIR" 2>/dev/null)" ]; then
  die "$LOCAL_DIR already exists and is not empty -- pass --local-dir with a new path, or move or remove it"
fi

# The ssh options are split on spaces on purpose (an option value with a space is not supported).
read -r -a SSH_ARGS <<<"$SSH_OPTS"

# 1. On the VM: a SHA256SUMS over every file except itself and Criterion's cache
# (~830 KB of intermediate files that the archive does not keep). The remote directory
# is passed as a quoted argument; the tilde of the default is expanded by the VM's shell.
log "writing SHA256SUMS on $TARGET:$REMOTE_DIR"
# shellcheck disable=SC2029  # the expansion on this side is intended
ssh ${SSH_ARGS[@]+"${SSH_ARGS[@]}"} "$TARGET" \
  "cd $REMOTE_DIR && find . -type f ! -name SHA256SUMS ! -path '*/criterion/*' -print0 | sort -z | xargs -0 sha256sum > SHA256SUMS && wc -l < SHA256SUMS" \
  || die "could not write SHA256SUMS on $TARGET:$REMOTE_DIR"

# 2. Copy the directory, without Criterion's cache.
mkdir -p "$LOCAL_DIR"
log "rsync $TARGET:$REMOTE_DIR/ -> $LOCAL_DIR"
rsync -a --exclude 'criterion/' -e "ssh ${SSH_OPTS}" "$TARGET:$REMOTE_DIR/" "$LOCAL_DIR/" \
  || die "rsync failed; $LOCAL_DIR holds a partial copy"

# 3. Verify on the laptop: every listed file matches, none is missing, none is unlisted.
verify() {
  [ -f SHA256SUMS ] || { warn "SHA256SUMS was not fetched"; return 1; }
  [ -s SHA256SUMS ] || { warn "SHA256SUMS is empty"; return 1; }
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum -c SHA256SUMS >/dev/null || return 1
  else
    shasum -a 256 -c SHA256SUMS >/dev/null || return 1
  fi
  local unlisted
  unlisted="$(comm -13 <(awk '{print $2}' SHA256SUMS | sort) \
    <(find . -type f ! -name SHA256SUMS ! -path '*/criterion/*' | sort))"
  if [ -n "$unlisted" ]; then
    warn "files not listed in SHA256SUMS: $(printf '%s' "$unlisted" | tr '\n' ' ')"
    return 1
  fi
}
if ( cd "$LOCAL_DIR" && verify ); then
  ok "fetched and verified $(wc -l <"$LOCAL_DIR/SHA256SUMS" | tr -d ' ') files into $LOCAL_DIR"
else
  mv "$LOCAL_DIR" "$LOCAL_DIR.UNVERIFIED"
  die "checksum verification failed; the copy is in $LOCAL_DIR.UNVERIFIED -- do not use it"
fi
