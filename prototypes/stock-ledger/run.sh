#!/bin/bash
# run.sh WORKTREE CASE: the probe on one case of mk.py. Give every worktree its own CARGO_TARGET_DIR: with a shared one,
# cargo can reuse the other worktree's build of the library and both runs then measure the same generator.
P=$(cd "$(dirname "$0")" && pwd); W=$(cd "$1" && pwd)
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$W/target}
cd "$W" && FILE=$P/cases/$2.json CELL=${CELL:-0.1} PASSES=${PASSES-1} cargo test --release --test integration toolpath_hunt::probe::file -- --ignored --nocapture 2>/dev/null | grep -E "^   op|^      p|refused|panicked|${EXTRA:-zzzz}" | sed "s|^|$2 |" | cut -c1-${WIDTH:-330}
