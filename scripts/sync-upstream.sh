#!/usr/bin/env bash
# Sync upstream updates from Hafij-BGE/work-suite into office-suite-android-apk.
# Usage: scripts/sync-upstream.sh [upstream-branch]
set -euo pipefail

BRANCH="${1:-claude/epic-mendel-wwoifc}"

if ! git remote get-url upstream-work-suite >/dev/null 2>&1; then
  git remote add upstream-work-suite https://github.com/Hafij-BGE/work-suite.git
fi

echo "Fetching upstream-work-suite ($BRANCH)..."
git fetch upstream-work-suite "$BRANCH"
echo "Merging upstream-work-suite/$BRANCH into $(git branch --show-current)..."
git merge --no-edit "upstream-work-suite/$BRANCH"
echo "Done. Review changes and run: packaging/android/build.sh debug all"
