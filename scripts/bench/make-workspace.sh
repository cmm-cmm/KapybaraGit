#!/usr/bin/env bash
# Builds the benchmark workspace used in docs/history/improvements.md and docs/performance.md: 40 repositories, each with a bare
# remote; repo1 has 500 branches, the others 60, every branch tracking its remote.
# Usage: scripts/bench/make-workspace.sh <empty-directory>
set -euo pipefail
out="${1:?usage: make-workspace.sh <directory>}"
mkdir -p "$out"
ws="$(cd "$out" && pwd)/ws"
mkdir -p "$ws"
export GIT_AUTHOR_NAME=bench GIT_AUTHOR_EMAIL=bench@example.test GIT_COMMITTER_NAME=bench GIT_COMMITTER_EMAIL=bench@example.test
for i in $(seq 1 40); do
  n=60; [ "$i" = 1 ] && n=500
  repo="$ws/repo$i"
  git init -q -b dev "$repo"
  for c in $(seq 1 30); do echo "$c" > "$repo/f$((c % 5))"; git -C "$repo" add -A; git -C "$repo" commit -qm "c$c"; done
  for f in $(seq 1 200); do echo x > "$repo/file$f"; done
  git -C "$repo" add -A; git -C "$repo" commit -qm files
  git init -q --bare "$ws/remote$i.git"
  git -C "$repo" remote add origin "$ws/remote$i.git"
  for b in $(seq 1 "$n"); do echo "create refs/heads/feature/b$b HEAD"; done | git -C "$repo" update-ref --stdin
  git -C "$repo" push -q origin --all
  git -C "$repo" fetch -q origin
  for b in $(seq 1 "$n"); do git -C "$repo" branch -q --set-upstream-to="origin/feature/b$b" "feature/b$b"; done
done
echo "workspace ready: $ws"
