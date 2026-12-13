# Autonomous sprint workflows

Reference guide for running bounded multi-task sprints on PatioCNC. The procedural rules live in [`.agents/skills/sprint/SKILL.md`](../../.agents/skills/sprint/SKILL.md); the work contract format lives in [development](development.md#work-contract); verification rules live in the [verification matrix](testing-and-performance.md#verification-matrix). Standalone tasks targeting `main` remain unchanged.

## Branch and PR model

- **Sprint integration branch**: `sprint/<slug>`, branched from `origin/main` and pushed before task branches start. During the sprint, `origin/sprint/<slug>` is the authoritative source of `ROADMAP.md`, landed plans and integrated code.
- **Task branches**: each task branches from the latest fetched `origin/sprint/<slug>` head (`git fetch origin sprint/<slug>; git rev-parse origin/sprint/<slug>`) in its own `git worktree` (separate `target/`, see [several worktrees](development.md#several-agents-several-worktrees)), sets `Target: sprint/<slug>` in its work contract, and opens a PR with `--base sprint/<slug>`.
- **Ordering and parallelism**:
  - Dependent tasks (`Depends on:`) wait until every prerequisite PR has merged into `sprint/<slug>`, then branch from the updated `origin/sprint/<slug>` head.
  - Independent tasks with disjoint `Owns` (and no concurrent shared-contract domain) may run in parallel worktrees once each contract is allocated.
- **Consolidated PR to `main`**: when the sprint finishes, run the final integration gate and a fresh independent review over the full cumulative diff `origin/main...sprint/<slug>`, then open one PR (`--base main --head sprint/<slug>`) for maintainer review and merge. Preserve task-level traceability in the PR description (task PR `#NN`, merge commit SHA, scope and approved review SHA) along with completed work, escalated/deferred items, residual risks and final-SHA verification evidence. Never auto-merge into `main`.

## Review record format

Independent reviewers post a structured review block on the task PR (or the consolidated sprint PR) bound to the exact candidate commit SHA. Reviewers must never edit code or implement their own fixes.

```text
Reviewer-Role: independent-review
Review-SHA: <full-or-matching-head-sha>
Verdict: APPROVE | REQUEST_CHANGES
Blocking: none | <path>:<line> — <reproduction and concrete impact>
Optional: none | <non-blocking suggestions>
Residual gaps: <what was not verified, e.g. Windows smoke or machine checks>
Escalation: none | <category: reason>
```

Rules enforced by `.github/ci/check-sprint.py`:

- **`APPROVE`** requires `Review-SHA` matching the exact current candidate `HEAD`, `Reviewer-Role: independent-review` (never `self`, `implementer`, `author` or `same-context`), and `Blocking: none`.
- **`REQUEST_CHANGES`** requires concrete blocking findings in `Blocking:`. Optional suggestions never block integration or consume a correction cycle.
- **Correction-cycle limit**: up to three correction cycles (`<= 3` fix passes after rejection). A fourth `REQUEST_CHANGES` verdict exhausts the budget and triggers `Escalation` so the coordinator halts that task (and its dependents) without merging while unrelated tasks continue.
- **Staleness**: any new commit, rebase or conflict resolution produces a new head SHA that invalidates prior `Review-SHA` approval and `Evidence` SHA until both are refreshed on the new SHA.

## Deterministic validation

[`.github/ci/check-sprint.py`](../../.github/ci/check-sprint.py) provides pure-stdlib checks used both in CI and by coordinators/integrators:

1. **Contract and ownership check** (also run automatically by CI's `docs` job on every PR targeting `sprint/**` at `--stage claim`):

```bash
gh pr view 123 --json body --jq .body | python3 .github/ci/check-sprint.py contract \
  --body-file - \
  --stage ready \
  --target sprint/demo \
  --head-sha "$(gh pr view 123 --json headRefOid --jq .headRefOid)" \
  --repo . --base-ref origin/sprint/demo --head-ref HEAD \
  --open-prs open-prs.json --pr-number 123
```

2. **Autonomous sprint-branch integration eligibility** (run by the Integrator before `gh pr merge` into `sprint/<slug>`; unconditionally refuses `main`):

```bash
gh pr view 123 --json number,author,baseRefName,headRefName,headRefOid,body,files,reviews,comments,statusCheckRollup,isDraft > pr.json
gh pr list --state open --base sprint/demo --json number,baseRefName,headRefName,body,files,isDraft > open.json
gh pr list --state merged --base sprint/demo --json number,title,baseRefName,headRefName,mergeCommit > merged.json

python3 .github/ci/check-sprint.py eligible \
  --pr pr.json \
  --authorized-target sprint/demo \
  --open-prs open.json \
  --merged-prs merged.json \
  --repo . --target-head "$(git rev-parse origin/sprint/demo)"
```

CI runs the full `Tests` workflow on all PRs targeting `sprint/**` (via `pull_request:`) and on pushes/merges into `sprint/**` (via `push.branches: [main, 'sprint/**']`). See [`.github/ci/README.md`](../../.github/ci/README.md).

## Resuming after interruptions

Do not create a separate task tracker, execution ledger or devlog. Sprint state lives exclusively in:

1. **Git**: `origin/sprint/<slug>` commits, task branches and merge ancestry;
2. **Existing plans**: `ROADMAP.md` and `docs/plans/*.md` on `origin/sprint/<slug>`;
3. **GitHub PRs**: open, draft and merged PRs targeting `sprint/<slug>`, their work contracts, structured reviews and CI check runs.

After any crash, timeout or session handoff, fetch `origin`, query open and merged PRs targeting `sprint/<slug>`, and reconstruct every task's exact next action (`merged`, `ready-to-merge`, `needs-review`, `needs-fix`, `in-progress`, `ready-to-start`, `blocked`, `blocked-by-escalation`, `escalated`):

```bash
git fetch origin
python3 .github/ci/check-sprint.py reconstruct \
  --tasks sprint-tasks.json \
  --target sprint/demo \
  --open-prs open.json \
  --merged-prs merged.json \
  --repo . --target-head "$(git rev-parse origin/sprint/demo)"
```

`sprint-tasks.json` is an ephemeral JSON projection derived on the fly from the authorized prompt and plan table (`[{"id": "...", "branch": "...", "owns": [...], "depends_on": [...]}]`), not a committed state ledger.

## Running with Claude Code subagents

`.claude/skills` symlinks to `../.agents/skills`, so Claude Code discovers the `sprint` skill alongside `plan`, `implement`, `independent-review` and `integrate`.

1. **Coordinator prompt**: authorize a bounded sprint in the main Claude Code session naming the sprint branch (`sprint/<slug>`), the approved plan steps/tasks, and any explicit constraints or exclusions.
2. **Fresh subagents per role**:
   - Spawn an **Implementer** subagent per ready task, pointing it at a dedicated `git worktree` created from `origin/sprint/<slug>` and passing only its work contract and `.agents/skills/implement/SKILL.md`.
   - Spawn a fresh **Independent Reviewer** subagent (read-only tools / clean checkout, never the Implementer session) with `.agents/skills/independent-review/SKILL.md`, the PR diff against `origin/sprint/<slug>`, and the review record format above.
   - Spawn an **Integrator** subagent (or run the Integrator step after review + CI pass) with `.agents/skills/integrate/SKILL.md` to run `check-sprint.py eligible`, merge into `sprint/<slug>` via `gh pr merge`, and recheck the updated sprint head.
3. **Closeout**: after all non-escalated tasks merge into `sprint/<slug>`, run the final integration gate, spawn a fresh Independent Reviewer on `origin/main...sprint/<slug>`, and open one consolidated PR to `main`.

### Claude Code limitations

State these limitations plainly instead of simulating orchestration:

- **No subagent spawning or shared context**: if the host environment cannot launch fresh subagent contexts, independent review cannot be guaranteed in-session. Record `Reviewer-Role: same-context`, do not auto-merge, and escalate for external or maintainer review.
- **No worktree isolation**: if subagents must share a single working directory, run implementations strictly one at a time (never in parallel) because concurrent edits and Cargo target locks collide.
- **Missing GitHub write/merge access or CI access**: if `gh` lacks auth/permissions or branch protection blocks merge, stop before autonomous merge, report the verified candidate SHA and evidence, and leave merging to the maintainer.
- **Session timeouts**: if a session ends while waiting on CI or a long build, start a new session and resume from Git + GitHub PRs via `reconstruct`.

## Running with external CLI orchestration

Any external driver (shell script, CI runner, `claude -p`, `codex exec`, or another CLI agent) can execute the same provider-neutral contract by invoking fresh headless sessions per role:

```bash
# 1. Bootstrap or resume sprint state from Git + GitHub PRs
git fetch origin
TARGET=sprint/demo
gh pr list --state open --base "$TARGET" --json number,author,baseRefName,headRefName,headRefOid,body,files,reviews,comments,statusCheckRollup,isDraft > /tmp/open.json
gh pr list --state merged --base "$TARGET" --json number,title,baseRefName,headRefName,mergeCommit > /tmp/merged.json
python3 .github/ci/check-sprint.py reconstruct \
  --tasks /tmp/tasks.json --target "$TARGET" \
  --open-prs /tmp/open.json --merged-prs /tmp/merged.json \
  --repo . --target-head "$(git rev-parse "origin/$TARGET")" --json

# 2. Isolate each ready-to-start task in its own worktree (do not prefix with "$TARGET/", which collides with refs/heads/$TARGET in Git)
git worktree add "../patiocnc-task-a" -b "sprint-demo/task-a" "origin/$TARGET"

# 3. Invoke fresh headless worker processes per role (provider-specific binary):
#    - Implementer in ../patiocnc-task-a with .agents/skills/implement/SKILL.md + contract
#    - Independent Reviewer in a clean read-only checkout with .agents/skills/independent-review/SKILL.md
#    - Integrator running check-sprint.py eligible before `gh pr merge <N> --merge` into $TARGET
```

Use regular merge commits (`--merge`) or preserve task PR references in the consolidated PR so task-level commit and review traceability survives into `main`. Clean up finished worktrees with `git worktree remove` after their task PR merges.

### External CLI limitations

- **No interactive maintainer escalation**: headless drivers cannot obtain design approvals, compatibility sign-off or machining-safety judgment mid-run; they must post an `Escalation:` comment on the affected PR, pause its dependents, continue only unrelated tasks, and exit with a summary for the maintainer.
- **Offline or no-CI environments**: if GitHub Actions cannot run or be queried on the candidate SHA, `check-sprint.py eligible` fails on missing CI checks; do not stub or bypass CI to force autonomous merges.
- **Shared-process Rust gate**: CI never runs shared-process `cargo test --locked --workspace --no-fail-fast`; the implementer/integrator environment must run it locally whenever the verification matrix requires it.
- **No machine validation**: passing CLI orchestration, tests and simulation never substitutes for real hardware validation.
