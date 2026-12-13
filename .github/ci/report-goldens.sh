#!/usr/bin/env bash
set -euo pipefail

base=$1
head=$2
output=$3
mkdir -p "$output"

if [[ -z $base || $base == 0000000000000000000000000000000000000000 ]]; then
  # A manual run or first push of a new branch reviews the checked-out commit against its first parent.
  base=$(git rev-parse --verify --quiet "${head}^" || true)
fi

if [[ -z $base ]]; then
  base=$(git hash-object -t tree /dev/null)
elif ! git cat-file -e "${base}^{commit}" 2>/dev/null; then
  # Multi-commit pushes and force pushes can put the old tip outside the shallow checkout.
  git fetch --no-tags --depth=1 origin "$base"
fi

paths=(':(glob)tests/data/*.snapshot.nc' ':(glob)tests/golden/**/*.nc' ':(glob)tests/golden/**/*.notes.txt')
git diff --no-ext-diff --no-textconv --name-status "$base" "$head" -- "${paths[@]}" > "$output/golden-files.txt"

{
  printf '## Committed golden-file changes\n\n'
  if [[ -s "$output/golden-files.txt" ]]; then
    count=$(wc -l < "$output/golden-files.txt")
    printf '%s changed paths. Review each change and its reason in the commit. The full patch and path list are in workspace-diagnostics.\n\n' "$count"
    sed -n '1,30s/^/    /p' "$output/golden-files.txt"
    if (( count > 30 )); then
      printf '\nShowing the first 30 paths.\n'
    fi
    # The matrix files have -diff in .gitattributes. Force readable G-code and notes in the review patch.
    git diff --text --no-ext-diff --no-textconv "$base" "$head" -- "${paths[@]}" > "$output/golden.patch"
  else
    printf 'No tracked G-code snapshots or golden matrix files changed.\n'
    rm "$output/golden-files.txt"
  fi
} | tee -a "$GITHUB_STEP_SUMMARY"
