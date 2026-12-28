#!/bin/sh
set -e
cd "$(dirname "$0")/.."

REPO="isatimur/ai-usage-meter"
CHECKOUT="${AIUM_CI_DIR:-$HOME/Library/Caches/ai-usage-meter-ci}"
LOCK="$CHECKOUT.lock"
LOG="$CHECKOUT.log"
SHA="$(git rev-parse HEAD)"

report() {
  gh api "repos/$REPO/statuses/$SHA" -f state="$1" -f context=macos -f description="$2" >/dev/null
}

git fetch -q origin
if [ -z "$(git branch -r --contains "$SHA" --list 'origin/*')" ]; then
  echo "Commit $SHA is not on a branch of $REPO. Push it first. Code from a fork runs only on GitHub." >&2
  exit 2
fi
if [ -n "$(git status --porcelain)" ]; then
  echo "Note: this checks commit $SHA. Your uncommitted changes are not in it."
fi

if ! mkdir "$LOCK" 2>/dev/null; then
  echo "Another run is active. If it is not, delete $LOCK." >&2
  exit 2
fi
trap 'rmdir "$LOCK"' EXIT
trap 'report error "Stopped on a local Mac"; exit 130' INT TERM

if [ -e "$CHECKOUT/.git" ]; then
  git -C "$CHECKOUT" checkout -q --force --detach "$SHA"
  git -C "$CHECKOUT" clean -ffdxq -e target
else
  git worktree add -q --detach "$CHECKOUT" "$SHA"
fi

START="$(date +%s)"
report pending "Running on a local Mac"
echo "Checking $SHA. Log: $LOG"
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
