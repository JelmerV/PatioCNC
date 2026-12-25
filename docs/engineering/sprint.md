# Autonomous sprint workflows

The [sprint skill](../../.agents/skills/sprint/SKILL.md) defines a provider-neutral protocol. The
[deterministic validator](../../.github/ci/check-sprint.py) evaluates supplied facts. The
[GitHub adapter](../../.github/ci/sprint-github.py) reads GitHub and Git and can integrate one task at a time.
The host coordinator launches and supervises agent contexts, allocates worktrees and handles escalations.

## Authorization and recovery

1. A maintainer approves the target `sprint/<slug>`, its tasks or plan increments, exclusions and budgets.
   Identify the trusted coordinator GitHub login through the maintainer or trusted runtime configuration.
2. Start the branch at the fetched `main`. GitHub needs a comparison commit before opening a PR. Use the
   authorized plan commit or a single empty bootstrap commit. Open the consolidated draft with
   `gh pr create --draft --base main --head sprint/demo` before assigning implementation.
3. Record the authorization in the draft description and post the following single-line record as a comment
   using the trusted coordinator identity. The authenticated comment is authoritative because writers
   can edit a PR description. Amend authorization with a later comment from that identity. Retain the
   original record and pin each task PR number when allocated. Replacing a pinned PR requires explicit
   maintainer authorization and reconciliation of the previous review history.

```text
Sprint-Authorization: {"target":"sprint/demo","tasks":[{"id":"task-a","branch":"sprint-demo/task-a","pr":123,"owns":["docs/a.md"],"depends_on":[]}],"exclusions":["src/"],"budgets":{"task_limit":1,"correction_cycles":3},"reviewers":["reviewer-login"],"integration_branches":[]}
```

`pr` may be omitted until the coordinator allocates it. `depends_on` lists approved task IDs. In a task
contract, use exact PR numbers such as `Depends on: #123, #98`. `main`, the current sprint branch and
explicitly authorized additional sprint branches are allowed prerequisite targets. Git must prove the
prerequisite merge commit is in the refreshed target and candidate ancestry. Record any time or cost
bounds in the authorization and enforce them in the coordinator runtime.

After losing coordinator context, start from the consolidated draft and the trusted login. The draft
holds authorization, the target branch holds plans and integrated code, and task PRs hold claims,
reviews and evidence. Recovery reads open PRs across the repository, including drafts and other bases.
The authenticated consolidated draft is the scope record for child tasks. Its cumulative diff does
not reserve files from its own tasks. Retain that draft through the sprint and update it for closeout.

```bash
repo=OWNER/REPOSITORY
target=sprint/demo
envelope=120
coordinator=COORDINATOR_LOGIN
task_pr=123

python3 .github/ci/sprint-github.py recover \
  --repo "$repo" --target "$target" --envelope "$envelope" --coordinator "$coordinator"
python3 .github/ci/sprint-github.py check \
  --repo "$repo" --target "$target" --envelope "$envelope" --coordinator "$coordinator" --pr "$task_pr"
```

Before claiming or transferring paths, check both declarations and actual changes on every overlapping
open PR. The previous owner must narrow its claim and remove overlapping changed files, or finish or
close its PR. An acknowledgement in `Owns` is descriptive. Overlapping globs and shared contract families
serialize. Glob components support `*`, `?`, bracket classes and a whole-component `**` for zero or more
directories. Ambiguous intersections are treated as conflicts.

## Leftovers and translations

Both are done once, not in every task, so they neither block a merge nor cause conflicts. Do them at the end of the sprint,
or in a PR of their own while the next step is already being built, when no open task owns the same files.

**Leftovers.** The coordinator keeps one list, `## Leftovers`, in the consolidated draft's description. Each non-blocking
finding gets a line with its PR, file and what is wrong. Fix them together in one or a few PRs. Before closeout every line is
fixed, or marked as not done with the reason, for the maintainer.

**Translations.** A task that adds or changes a text writes the English only and runs `patio-i18n extract`, so
`locales/template.json` matches the code. It does not translate. Only when it removed or changed an existing text does it
also run `patio-i18n sync` for each language, because `tests/i18n.rs` refuses texts that the code no longer has; the new
entries stay empty and show in English. One PR then translates everything new ([how](../translating.md#when-the-english-changes)).
The sprint is not ready for `main` until `patio-i18n check` counts nothing missing for Dutch, German, French and Spanish.

A conflict in `locales/*.json` is never merged by hand: take the target branch's files, then run `extract` and `sync` again.
The translation PR is the exception: it keeps its own files and runs the same two commands. That is why the validator does not
count `locales/*.json` as an ownership overlap. The files still belong in `Owns`.

## Review record format

A fresh reviewer works in a clean checkout and returns a verdict bound to the exact candidate. Keep
implementation and review contexts distinct. For a [light](testing-and-performance.md#review-depth) change, the check of a
fix is a new record on the new SHA, by the same reviewer if possible, with the line
`Review-Scope: fix since <reviewed SHA>`. The coordinator accepts that line only on a light change, and only after a
complete review of the named SHA. Use one of these authentication paths:

- A separate, preapproved GitHub reviewer login submits a native approval or request for changes. The
  adapter checks the authenticated author, GitHub's review state and commit, and the structured verdict.
  An ordinary comment or a `COMMENTED` review carries no native approval.
- Both workers can use the same GitHub account. The fresh reviewer sends the verdict back through the
  runtime's own subagent result channel. The coordinator compares the returned SHA with the assigned
  head, confirms the fresh read-only context and publishes the verdict as a PR comment under a separately
  authenticated coordinator login. Add `Review-Context: <runtime invocation ID>` and
  `Coordinator-Attestation: independent` to that comment. Keep the coordinator's credential outside
  both worker environments, including ambient `GH_TOKEN` and shared `gh` credential storage. A trusted
  maintainer can publish the comment on behalf of a coordinator that cannot isolate credentials.
  An implementer's claim about a review context carries no authority.

```text
Reviewer-Role: independent-review
Review-SHA: <full 40-character candidate SHA>
Verdict: APPROVE
Blocking: none
Optional: none
Residual gaps: <what was not verified>
```

For `REQUEST_CHANGES`, give a path, line, reproduction and impact in `Blocking`. Several rejections
of the same candidate consume one correction cycle. A fourth rejected SHA exhausts a three-cycle
budget. A dismissed approval cannot authorize integration. A dismissed structured rejection still
counts toward the budget. A correction produces a new SHA and needs fresh evidence and review.
A trusted coordinator can halt or pause a task with an `Escalation:` comment.

## Verification and serialized integration

Put one JSON record on the contract's `Evidence:` line. The validator uses the actual Git diff, including
both sides of renames, to derive a minimum verification row. Use a stronger row when the semantic risks
require it and include results for every applicable row in a mixed diff.

```text
Evidence: {"sha":"0123456789abcdef0123456789abcdef01234567","checks":{"docs":"passed","sizes":"passed","ci-scripts":"passed"}}
```

| Row | Mandatory check IDs |
|---|---|
| Docs | `docs`, `sizes` |
| CI | `docs`, `sizes`, `ci-scripts` |
| Leaf | `focused-tests`, `fmt`, `clippy` |
| Shared contract or integration | `fmt`, `clippy`, `nextest`, `shared-process` |

For each test-bearing Cargo check, use a result object such as
`"shared-process":{"status":"passed","tests":42}`. Put command output, counts and optional skips
below the contract. The [verification matrix](testing-and-performance.md#verification-matrix) defines
the commands and when process-wide state raises the gate.

The adapter requires the complete job set from the latest matching **Tests** pull request run and attempt,
including Windows for non-Markdown changes. The run must match the PR number and both current SHAs.
Body edits reuse code CI. The adapter checks the current contract and ownership directly. A retarget
needs a run for the new base. Bring the candidate up to date and push it to trigger that run.

Configure strict up-to-date required status checks on the sprint branch, with `test` from GitHub Actions
as the required aggregate check. Leave merge queues and auto-merge off for the sprint. GitHub only
pins the candidate head on merge. To prevent a late retarget from merging elsewhere, use a dedicated
merge credential and an active repository branch ruleset restricting updates to all refs except the
exact authorized sprint branch. The adapter accepts audited Team and SSH deploy key bypass entries
on that rule. The merge login must be outside every bypass team and the credential must be able to
read the rule and its team memberships. If the repository cannot establish this fence, use maintainer
integration. The check command reports missing protection before any merge attempt.

Use a trusted checkout and its linked worktrees as the single integration host. Serialize ownership
changes, task PR edits, retargets and merges through the coordinator while the integration lock is held.
The adapter runs on POSIX hosts and its lock is local to Git's common directory. The adapter refreshes the eligibility snapshot, rechecks
the target and PR and invokes `gh pr merge --merge --match-head-commit SHA`. It verifies the resulting
merge ancestry before releasing the lock.

When the protected sprint branch is ready, run `merge` using the same arguments as `check`.
At closeout, run the final verification and independent review, then update the existing consolidated
draft with task PRs, merge and review SHAs, escalations and final evidence. Leave the merge to `main`
with the maintainer.

## Claude Code smoke test

Run this in an authorized scratch repository with the sprint files and a disposable `sprint/claude-smoke`
branch. Use a real coordinator session and a native reviewer account, or an isolated coordinator login
for the shared-worker-account route. The session can exercise both routes without merging.

```bash
claude --version
gh auth status
claude '/sprint Run a dry integration smoke on sprint/claude-smoke for one Markdown task that owns docs/claude-smoke.md. Use task_limit=1 and correction_cycles=3. Open and record the consolidated draft first. Use the Agent tool for a fresh Implementer in a task worktree and a separate fresh read-only Independent Reviewer on the exact pushed SHA. Record both invocation IDs. Stop after the GitHub adapter check. Leave all PRs open.'
```

1. Observe distinct Agent invocations. Confirm the implementer posted full-SHA `docs` and `sizes`
   results and the reviewer returned the same SHA.
2. On the shared-account route, post the review block using the task-author account and run `check`.
   Confirm the review cannot authorize integration. Then publish the actual fresh review result from
   the isolated coordinator login and rerun `check`. On the native route, submit with
   `gh pr review "$task_pr" --approve --body-file review.txt` under the allowlisted login.
3. Exit Claude Code, start a new session, and run `recover` with the consolidated PR number and trusted
   login. Confirm it recovers the same task and candidate from GitHub and Git. Push a new task commit
   without refreshing evidence or review and confirm `check` blocks the new SHA.

Claude Code discovers the provider-neutral skills via `.claude/skills`. If the runtime cannot isolate
workers, keep them serial. If it cannot launch a fresh reviewer or establish review provenance, stop
for independent review. Other runtimes can use the same protocol with their own routing and isolation.
