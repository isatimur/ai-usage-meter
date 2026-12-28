#!/bin/sh
set -e
cd "$(git rev-parse --show-toplevel)"

REPO="isatimur/ai-usage-meter"
CHECKOUT="$HOME/Library/Caches/ai-usage-meter-ci"
LOCK="$CHECKOUT.lock"
LOG="$CHECKOUT.log"
BRANCH="${1:-$(git branch --show-current)}"

stop() {
  echo "$1" >&2
  exit 2
}

report() {
  gh api "repos/$REPO/statuses/$SHA" -f state="$1" -f context=macos -f description="$2" >/dev/null
}

[ -n "$BRANCH" ] || stop "Name a branch: scripts/ci-local.sh BRANCH"
BRANCH_IN_URL="$(jq -rn --arg name "$BRANCH" '$name | @uri')"
SHA="$(gh api "repos/$REPO/branches/$BRANCH_IN_URL" --jq .commit.sha)" ||
  stop "Cannot find '$BRANCH' in $REPO. If it is new, push it first. Code from a fork runs only on GitHub."
git fetch -q --prune origin
git merge-base --is-ancestor origin/main "$SHA" ||
  stop "'$BRANCH' does not have the newest main in it. Rebase and push first."
if [ -z "$1" ] && [ "$(git rev-parse HEAD)" != "$SHA" ]; then
  stop "Your newest commit is not on GitHub. Push it first."
fi
if [ -z "$1" ] && [ -n "$(git status --porcelain)" ]; then
  echo "Note: your uncommitted changes are not checked."
fi

mkdir "$LOCK" 2>/dev/null || stop "Another run is active. If it is not, delete $LOCK."
trap 'rmdir "$LOCK"' EXIT
trap 'exit 130' HUP INT TERM

if [ -e "$CHECKOUT/.git" ]; then
  git -C "$CHECKOUT" checkout -q --force --detach "$SHA"
  git -C "$CHECKOUT" clean -ffdxq -e target
elif [ -e "$CHECKOUT" ]; then
  stop "$CHECKOUT is damaged. Delete it and start again."
else
  git worktree prune
  git worktree add -q --detach "$CHECKOUT" "$SHA"
fi

START="$(date +%s)"
echo "Checking $BRANCH at $SHA. Log: $LOG"
if nice "$CHECKOUT/scripts/check-macos.sh" >"$LOG" 2>&1; then
  SECONDS_USED="$(($(date +%s) - START))"
  grep -E '^==>|^test result: ok\. [1-9]|TEST SUCCEEDED' "$LOG"
  report success "Passed on a local Mac in $SECONDS_USED s"
  echo "macos: passed in $SECONDS_USED s"
else
  report failure "Failed on a local Mac"
  tail -40 "$LOG"
  echo "macos: failed. Full log: $LOG" >&2
  exit 1
fi
