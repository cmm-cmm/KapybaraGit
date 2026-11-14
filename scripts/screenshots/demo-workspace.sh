#!/usr/bin/env bash
# A small demo workspace for screenshots: api, web, mobile and docs with local bare remotes,
# feature branches (some already merged into dev), a dirty file, a tag and two stashes in api.
# Usage: scripts/screenshots/demo-workspace.sh <empty-directory>
set -euo pipefail
out="$(mkdir -p "${1:?usage: demo-workspace.sh <directory>}" && cd "$1" && pwd)"
export GIT_AUTHOR_NAME="Ada Nguyen" GIT_AUTHOR_EMAIL=ada@example.test GIT_COMMITTER_NAME="Ada Nguyen" GIT_COMMITTER_EMAIL=ada@example.test
commit() { echo "$2" >> "$1/$2.txt"; git -C "$1" add -A; git -C "$1" commit -qm "$3"; }
for name in api web mobile docs; do
  repo="$out/projects/$name"
  git init -q -b dev "$repo"
  git init -q --bare "$out/remotes/$name.git"
  git -C "$repo" remote add origin "$out/remotes/$name.git"
  commit "$repo" readme "Initial $name"
  commit "$repo" config "Add configuration"
  git -C "$repo" branch main
  git -C "$repo" switch -q -c feature/login
  commit "$repo" login "Email sign-in"
  commit "$repo" login "Remember me option"
  git -C "$repo" switch -q -c feature/payments dev
  commit "$repo" payments "Card payments"
  git -C "$repo" switch -q -c fix/timeout dev
  commit "$repo" timeout "Raise request timeout"
  git -C "$repo" switch -q dev
  git -C "$repo" merge -q --no-ff -m "Merge fix/timeout into dev" fix/timeout
  git -C "$repo" branch release/2.0
  git -C "$repo" tag -a v1.1 -m "Release 1.1"
  git -C "$repo" -c push.negotiate=false push -q origin --all
  git -C "$repo" -c push.negotiate=false push -q origin --tags
  git -C "$repo" fetch -q origin
  for b in feature/login feature/payments fix/timeout main dev; do git -C "$repo" branch -q --set-upstream-to="origin/$b" "$b"; done
done
# Two stashes in api for the Stash tab: one from a feature branch, one on dev.
api="$out/projects/api"
git -C "$api" switch -q feature/login
echo "remember=true" >> "$api/login.txt"
git -C "$api" stash push -q -m "remember-me draft"
git -C "$api" switch -q dev
echo "timeout=30" >> "$api/config.txt"
echo "draft" > "$api/scratch.md"
git -C "$api" stash push -q -u -m "WIP dev: config.txt, scratch.md"
echo "local change" >> "$out/projects/web/readme.txt"
echo "draft" > "$out/projects/mobile/notes.md"
echo "$out"
