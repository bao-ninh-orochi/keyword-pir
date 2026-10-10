#!/usr/bin/env bash
# scripts/check-attribution.sh -- reject AI attribution (decisions D44, D72).
#
# Fails if any commit message in a range, or the pull request title or body,
# contains
#   * a `Co-Authored-By:` line naming Claude or Anthropic, or
#   * the phrase "Generated with" (the Claude Code footer).
# The match is case-insensitive.
#
# Usage:
#   scripts/check-attribution.sh [<commit-range>]
#
# Inputs (all optional):
#   <commit-range> / KWPIR_COMMIT_RANGE  a git range such as base..head. If
#                  neither is set, only HEAD is checked.
#   KWPIR_PR_TEXT_FILE   file whose contents (title and body) are checked.
#   GITHUB_EVENT_PATH    if set and the event has a pull_request, its title and
#                        body are read from it with jq (no `gh` needed in CI).
set -euo pipefail
source "$(dirname "$0")/lib.sh"

range="${1:-${KWPIR_COMMIT_RANGE:-}}"

# Case-insensitive extended regex; one alternative per line of policy.
coauthor='^[[:space:]]*co-authored-by:.*(claude|anthropic)'
footer='generated with'
fail=0

scan_text() { # label, text
  local label="$1" text="$2" hits
  hits="$(printf '%s\n' "$text" | grep -niE -e "$coauthor" -e "$footer" || true)"
  if [ -n "$hits" ]; then
    warn "AI attribution found in $label:"
    printf '%s\n' "$hits" | sed 's/^/    /' >&2
    fail=1
  fi
}

if [ -n "$range" ]; then
  commits="$(git rev-list "$range")"
else
  commits="$(git rev-parse HEAD)"
fi
n=0
for c in $commits; do
  n=$((n + 1))
  scan_text "commit $c" "$(git log -1 --format=%B "$c")"
done
log "checked $n commit message(s)"

if [ -n "${KWPIR_PR_TEXT_FILE:-}" ]; then
  [ -f "$KWPIR_PR_TEXT_FILE" ] || die "KWPIR_PR_TEXT_FILE not found: $KWPIR_PR_TEXT_FILE"
  scan_text "pull request text" "$(cat "$KWPIR_PR_TEXT_FILE")"
elif [ -n "${GITHUB_EVENT_PATH:-}" ] && [ -f "${GITHUB_EVENT_PATH}" ]; then
  jq -e . "$GITHUB_EVENT_PATH" >/dev/null 2>&1 || die "GITHUB_EVENT_PATH is not valid JSON: $GITHUB_EVENT_PATH"
  if [ "$(jq -r 'has("pull_request")' "$GITHUB_EVENT_PATH")" = "true" ]; then
    scan_text "pull request title" "$(jq -r '.pull_request.title // ""' "$GITHUB_EVENT_PATH")"
    scan_text "pull request body" "$(jq -r '.pull_request.body // ""' "$GITHUB_EVENT_PATH")"
    log "checked pull request title and body"
  fi
fi

if [ "$fail" -ne 0 ]; then
  die "AI attribution is forbidden on GitHub (no Co-Authored-By naming Claude/Anthropic, no 'Generated with' footer)"
fi
ok "no AI attribution"
