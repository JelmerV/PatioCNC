# Stock ledger probe (throwaway)

The prototype behind `docs/plans/stock-aware-planning.md`. It is not part of the product and is removed again in the commit
after the one that adds it. It builds on the toolpath hunt's harness (`tests/toolpath_hunt/`, pull request 313), so it needs a
checkout that has that folder.

```bash
./apply.sh <worktree>          # copies probe.rs into tests/toolpath_hunt/ and opens three items it reads
python3 mk.py                  # writes the small cases to cases/
./run.sh <worktree> t3-hunt    # one case; CELL, PASSES, DUMP, LINE, WHERE as in probe.rs
```

In the worktree, each `cargo test --release --test integration toolpath_hunt::probe::<name> -- --ignored --nocapture`:

| Test | What it prints | Settings |
|---|---|---|
| `samples` | every golden project: ledger size, time, the deepest bite and the load per tool | `CELL`, `ONLY`, `VERBOSE` |
| `jobs` | the hunt's random jobs: per kind how many tools bite deeper than their pass depth | `CELL`, `COUNT`, `SEED`, `LIST` |
| `one` | one random job with its passes | `SEED`, `PASSES` |
| `file` | one project file | `FILE`, `DUMP`, `LINE`, `WHERE` |
| `scale` | a 2440 x 1220 mm sheet of cabinet panels at five cell sizes | |
| `replan` | cold, warm and "one operation put in front" generation times with the cache | `ONLY` |
| `query` | what one question to the ledger costs | |

Everything it reports is a simulation on a grid. Nothing was cut on a machine.
