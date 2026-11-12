#!/usr/bin/env bash
# provision.sh -- one-shot provisioning for an already-running Ubuntu 24.04
# x86_64 VM (Google Compute Engine or AWS EC2): system packages, the pinned
# Rust toolchain, a clone of this repository and a release build. It never
# creates, stops, resizes or deletes an instance (no cloud CLI call of any
# kind) and stores no credential. Delivering the repository needs none either
# when --repo is a git bundle (below, the default way to put a private
# repository on a VM); the other ways use only what the operator's SSH agent or
# own `gh auth login` already authorizes.
#
# The AWS run (REPRODUCIBILITY.md, D115) uses two r7a.xlarge instances (AMD EPYC
# 9R14, 4 vCPU, 32 GiB) in us-east-1, created by the author by hand.
#
# WARNING: never touch the project VM `risepir-c3d`. The GCP paper VMs are
# `kwpir-a` and `kwpir-b` in project `risepir-poc`, created by the author by
# hand (the line below is documentation, nothing here runs it):
#
#   gcloud compute instances create kwpir-a --project risepir-poc \
#     --zone us-central1-c --machine-type n2d-standard-8 \
#     --image-family ubuntu-2404-lts-amd64 --image-project ubuntu-os-cloud \
#     --boot-disk-size 200GB --boot-disk-type pd-ssd
#   gcloud compute ssh kwpir-a --project risepir-poc --zone us-central1-c -- -A
#
# This script does not source lib.sh: it must run before the repository exists
# on the VM. Run it ON the VM, as your login user. Deliver the repository one of
# three ways, in this order of preference:
#   1. a git bundle, no credential on the VM (and no `ssh -A`: root or any
#      compromised process on a VM can use a forwarded agent as you for as long
#      as the session lasts). On the laptop:
#        git bundle create kwpir.bundle --all
#        scp kwpir.bundle <vm>:
#      then on the VM: provision.sh --repo ~/kwpir.bundle --ref paper-run-1
#   2. `gh auth login` on the VM, then an https:// --repo;
#   3. a forwarded SSH agent (`-A`) and the default git@ URL below. GitHub's
#      host key is checked against the fingerprints GitHub publishes
#      (https://api.github.com/meta, ssh_key_fingerprints) instead of being
#      accepted on first use.
#
# Usage:
#   scripts/cloud/provision.sh [--repo URL] [--ref REF] [--dir DIR] [--verify]
#
#   --repo URL   Repository to clone: a URL, or the path of a git bundle file
#                (default: git@github.com:bao-ninh-orochi/keyword-pir.git).
#   --ref REF    Branch, tag or commit to check out. Default: none. An existing
#                checkout keeps its HEAD (only the tags are fetched, so a VM
#                that was put on paper-run-1 stays there); a fresh clone stays
#                on the default branch. The paper runs use the tag paper-run-1.
#   --dir DIR    Where to clone it (default: $HOME/keyword-pir).
#   --verify     Install and clone nothing: check that the machine is ready
#                (rustc 1.85.0 default, the packages present, the upgrade
#                timers disabled, CPU and RAM as in the paper) and print
#                scripts/machine-info.sh if the checkout exists. Exit 1 if a
#                required item is missing. Warns (never fails) when the
#                checkout's HEAD is not exactly at a tag.
#
# Steps: (1) report cloud and machine type from DMI and warn, never refuse, if
# the CPU is neither an AMD EPYC 7B12 (GCP n2d-standard-8) nor an AMD EPYC 9R14
# (AWS r7a.xlarge) or RAM is under 30 GiB; (2) install
# build-essential pkg-config git time tmux rsync jq ca-certificates ("time"
# supplies /usr/bin/time, which Ubuntu does not ship); (3) disable
# unattended-upgrades and the apt timers so a background package operation
# cannot contend with a measurement run; (4) install rustup (minimal profile)
# and the pinned 1.85.0 toolchain; (5) clone, check out the ref; (6) cargo
# build --release --locked (default features: no mock, no fast-kernel);
# (7) print machine-info.sh --markdown.
#
# On a bare image run it in this order: `provision.sh --ref paper-run-1`, then
# `source ~/.cargo/env` (the rustup installer only edits the shell profile, so
# this session has no cargo on its PATH yet), then `provision.sh --verify`.

# Adapted from LanePIR scripts/aws/provision-r7a.sh @ 13b6a5a (Apache-2.0).

set -euo pipefail

log()  { printf '[provision] %s\n' "$*" >&2; }
ok()   { printf '[provision]  ok  %s\n' "$*" >&2; }
warn() { printf '[provision] warn %s\n' "$*" >&2; }
die()  { printf '[provision] die  %s\n' "$*" >&2; exit 1; }

usage() { awk 'NR == 1 { next } /^#/ { sub(/^# ?/, ""); print; next } { exit }' "$0"; }
if [[ "${1:-}" == -h || "${1:-}" == --help ]]; then usage; exit 0; fi

REPO="git@github.com:bao-ninh-orochi/keyword-pir.git"
REF=""
DIR="$HOME/keyword-pir"
VERIFY=0
while [ $# -gt 0 ]; do
  case "$1" in
    --repo) REPO="${2:?--repo needs a URL or a bundle path}"; shift 2 ;;
    --ref) REF="${2:?--ref needs a branch, tag or commit}"; shift 2 ;;
    --dir) DIR="${2:?--dir needs a DIR}"; shift 2 ;;
    --verify) VERIFY=1; shift ;;
    *) die "unknown flag: $1 (see --help)" ;;
  esac
done

PACKAGES="build-essential pkg-config git time tmux rsync jq ca-certificates"
missing=0
need() { warn "$*"; missing=1; }

# ---------------------------------------------------------------------------
# 1. Sanity-check the machine (warn, never refuse)
# ---------------------------------------------------------------------------

check_machine() {
  local vendor product cpu mem_kib mem_gib os_id os_version arch
  vendor=$(cat /sys/class/dmi/id/sys_vendor 2>/dev/null || echo unknown)
  product=$(cat /sys/class/dmi/id/product_name 2>/dev/null || echo unknown)
  log "cloud: vendor='$vendor' product='$product'"
  case "$product" in
    "Google Compute Engine" | r7a.*) : ;;
    *) warn "DMI product is '$product', expected 'Google Compute Engine' (GCP) or an r7a instance type (AWS)" ;;
  esac

  cpu=$(awk -F': ' '/^model name/{print $2; exit}' /proc/cpuinfo 2>/dev/null || true)
  log "cpu: ${cpu:-unknown}"
  case "${cpu:-}" in
    *"EPYC 7B12"* | *"EPYC 9R14"*) : ;;
    *) warn "CPU reports '${cpu:-unknown}', the paper machines are an AMD EPYC 7B12 (GCP n2d-standard-8) or 9R14 (AWS r7a.xlarge)" ;;
  esac

  mem_kib=$(awk '/MemTotal/{print $2; found=1} END{if (!found) print 0}' /proc/meminfo 2>/dev/null)
  mem_gib=$((mem_kib / 1048576))
  [ "$mem_gib" -ge 30 ] || warn "physical RAM reports about ${mem_gib} GiB, the paper machines have 31 to 32 GiB"

  if [ -r /etc/os-release ]; then
    # shellcheck disable=SC1091  # present on the Ubuntu VM this runs on
    os_id=$(. /etc/os-release 2>/dev/null && printf '%s' "${ID:-unknown}")
    # shellcheck disable=SC1091
    os_version=$(. /etc/os-release 2>/dev/null && printf '%s' "${VERSION_ID:-unknown}")
  else
    os_id=unknown; os_version=unknown
  fi
  arch=$(uname -m)
  if [ "$os_id" != "ubuntu" ] || [ "$os_version" != "24.04" ] || [ "$arch" != "x86_64" ]; then
    warn "OS reports $os_id $os_version ($arch), expected ubuntu 24.04 x86_64"
  fi
}

# pin_github_host_key: add github.com to known_hosts only with a key whose
# fingerprint is one GitHub publishes (https://api.github.com/meta,
# ssh_key_fingerprints, checked 2026-11-12), so the first connection is not
# trust-on-first-use. A host that is already known is left alone.
pin_github_host_key() {
  local fp_ed="+DiY3wvvV6TuJJhbpZisF/zLDA0zPMSvHdkr4UvCOqU"
  local fp_rsa="uNiVztksCsDhcc0u9e8BujQXVUpKZIDTMczCvj3tD2s"
  local fp_ecdsa="p2QAMXNIC1TJYWeIOttrVc98/R1BUFWu3/LiyKgUfQM"
  local keys line fp added=0
  mkdir -p "$HOME/.ssh" && chmod 700 "$HOME/.ssh"
  if ssh-keygen -F github.com -f "$HOME/.ssh/known_hosts" >/dev/null 2>&1; then
    log "github.com is already in known_hosts"
    return 0
  fi
  keys=$(mktemp)
  ssh-keyscan -t ed25519,rsa,ecdsa github.com >"$keys" 2>/dev/null || true
  while IFS= read -r line; do
    case "$line" in '' | '#'*) continue ;; esac
    fp=$(printf '%s\n' "$line" | ssh-keygen -lf - 2>/dev/null | awk '{print $2}')
    case "$fp" in
      "SHA256:$fp_ed" | "SHA256:$fp_rsa" | "SHA256:$fp_ecdsa")
        printf '%s\n' "$line" >>"$HOME/.ssh/known_hosts"
        added=$((added + 1))
        ;;
    esac
  done <"$keys"
  rm -f "$keys"
  [ "$added" -gt 0 ] || die "no github.com host key matched the fingerprints GitHub publishes; not adding any (check the network, or deliver a git bundle instead)"
  log "pinned $added github.com host key(s) in known_hosts"
}

# ---------------------------------------------------------------------------
# --verify: check only
# ---------------------------------------------------------------------------

verify() {
  local p timer
  check_machine
  for p in $PACKAGES; do
    if ! dpkg -s "$p" >/dev/null 2>&1; then need "package '$p' is not installed (run scripts/cloud/provision.sh without --verify)"; fi
  done
  for timer in apt-daily.timer apt-daily-upgrade.timer unattended-upgrades.service; do
    if systemctl is-enabled "$timer" 2>/dev/null | grep -qx enabled; then
      need "$timer is still enabled; a background upgrade can disturb a run"
    fi
  done
  if [ -f "$HOME/.cargo/env" ]; then
    # shellcheck disable=SC1091
    source "$HOME/.cargo/env"
  fi
  if command -v rustc >/dev/null 2>&1; then
    case "$(rustc --version)" in
      "rustc 1.85.0"*) ok "rustc: $(rustc --version)" ;;
      *) need "default rustc is '$(rustc --version)', expected 1.85.0" ;;
    esac
  else
    need "rustc is not on PATH"
  fi
  if [ -d "$DIR/.git" ]; then
    ok "checkout: $DIR at $(git -C "$DIR" rev-parse --short=12 HEAD) ($(git -C "$DIR" describe --tags --always 2>/dev/null || echo untagged))"
    if ! git -C "$DIR" describe --exact-match --tags HEAD >/dev/null 2>&1; then
      warn "checkout HEAD is not exactly at a tag; the paper runs use the tag paper-run-1 (git checkout paper-run-1, or provision.sh --ref paper-run-1)"
    fi
    if [ -f "$DIR/scripts/machine-info.sh" ]; then
      ( cd "$DIR" && bash scripts/machine-info.sh --markdown )
    fi
  else
    need "no checkout at $DIR"
  fi
  if [ "$missing" -ne 0 ]; then die "verify: the machine is not ready (see the warnings above)"; fi
  ok "verify: the machine is ready"
}

if [ "$VERIFY" -eq 1 ]; then
  verify
  exit 0
fi

check_machine

# ---------------------------------------------------------------------------
# 2. System packages
# ---------------------------------------------------------------------------

log "installing packages: $PACKAGES"
sudo apt-get update -y
# shellcheck disable=SC2086  # PACKAGES is a word list on purpose
sudo apt-get install -y $PACKAGES

# ---------------------------------------------------------------------------
# 3. Disable unattended upgrades and the apt timers
# ---------------------------------------------------------------------------

log "disabling unattended-upgrades and the apt timers"
sudo systemctl disable --now unattended-upgrades apt-daily.timer apt-daily-upgrade.timer \
  || warn "could not disable all apt/unattended-upgrades units (continuing)"
if command -v snap >/dev/null 2>&1; then
  sudo snap refresh --hold || warn "could not hold snap refreshes (continuing)"
fi

# ---------------------------------------------------------------------------
# 4. rustup and the pinned toolchain
# ---------------------------------------------------------------------------

if command -v rustup >/dev/null 2>&1; then
  log "rustup already installed"
else
  log "installing rustup (minimal profile, no default toolchain)"
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \
    | sh -s -- --profile minimal --default-toolchain none -y
fi
if [ -f "$HOME/.cargo/env" ]; then
  # shellcheck disable=SC1091  # only present once the rustup installer above has run
  source "$HOME/.cargo/env"
fi
command -v rustup >/dev/null 2>&1 || die "rustup is not on PATH (and $HOME/.cargo/env does not exist)"
log "installing the pinned toolchain: 1.85.0"
rustup toolchain install 1.85.0 --profile minimal
rustup default 1.85.0

# ---------------------------------------------------------------------------
# 5. Clone and check out
# ---------------------------------------------------------------------------

log "repository: $REPO @ ${REF:-<keep HEAD / default branch>} -> $DIR"
if [ -f "$REPO" ]; then
  git bundle verify "$REPO" >/dev/null || die "$REPO is not a valid git bundle"
  log "(a git bundle: no credential and no network needed to clone it)"
else
  log "(private repo: pass a git bundle, or run 'gh auth login' on this VM and pass an"
  log " https:// --repo, or connect with a forwarded SSH agent for the git@ URL; this"
  log " script never stores a credential of its own)"
  case "$REPO" in
    git@github.com:* | ssh://git@github.com/*) pin_github_host_key ;;
  esac
fi
if [ -d "$DIR/.git" ]; then
  if [ -n "$REF" ]; then
    warn "$DIR is already a git checkout; fetching and checking out $REF instead of re-cloning"
    ( cd "$DIR" && git fetch --quiet --tags origin && git checkout --quiet "$REF" ) \
      || die "git fetch/checkout $REF failed in $DIR -- check your SSH agent forward or gh auth login"
  else
    warn "$DIR is already a git checkout; keeping its HEAD (fetching tags only)"
    ( cd "$DIR" && git fetch --quiet --tags origin ) \
      || die "git fetch --tags failed in $DIR -- check your SSH agent forward or gh auth login"
  fi
else
  git clone "$REPO" "$DIR" \
    || die "git clone $REPO failed -- check your SSH agent forward or gh auth login"
  if [ -n "$REF" ]; then
    ( cd "$DIR" && git checkout --quiet "$REF" ) || die "git checkout $REF failed in $DIR"
  fi
fi
log "checkout: $(git -C "$DIR" describe --tags --always 2>/dev/null || echo untagged) ($(git -C "$DIR" rev-parse --short=12 HEAD))"

# ---------------------------------------------------------------------------
# 6. Build, then print the machine report
# ---------------------------------------------------------------------------

log "cargo build --release --locked (default features; this can take several minutes)"
( cd "$DIR" && cargo build --release --locked -p keyword-pir-bench )

if [ -f "$DIR/scripts/machine-info.sh" ]; then
  ( cd "$DIR" && bash scripts/machine-info.sh --markdown )
else
  warn "scripts/machine-info.sh is not present in this checkout; skipping the machine report"
fi

ok "provisioning complete: $DIR"
log "next: source ~/.cargo/env, then scripts/cloud/provision.sh --verify, then tmux new -s kw 'scripts/reproduce-paper.sh ...; exec bash' or, for the AWS run, 'scripts/cloud/run-set.sh ...; exec bash' (REPRODUCIBILITY.md)"
