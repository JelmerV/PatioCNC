---
name: sprint
description: Coordinate an autonomous bounded sprint on a sprint integration branch by composing plan, implement, independent-review and integrate.
---
# Sprint

Run a maintainer-authorized bounded sprint on a dedicated integration branch (`sprint/<slug>`) without duplicating the rules of [plan](../plan/SKILL.md), [implement](../implement/SKILL.md), [independent-review](../independent-review/SKILL.md), [integrate](../integrate/SKILL.md) or [document](../document/SKILL.md). See [autonomous sprints](../../../docs/engineering/sprint.md) for the review record format, `check-sprint.py` checks, resumability commands and runtime adapters.

## Authorization and branch

1. Require a bounded sprint authorization from the maintainer naming the approved tasks or plan increments, the integration branch (`sprint/<slug>`, never `main`) and any constraints.
2. Fetch `origin/main` (or the existing `origin/sprint/<slug>` when resuming) and read `ROADMAP.md` and linked plans from that target branch. If the sprint has not started yet, create `sprint/<slug>` from `origin/main`, push it, and land any missing substantive plan via [plan](../plan/SKILL.md) before implementation.
3. Before allocating work, open the consolidated draft to `main` and record approved tasks, exclusions and budgets in its authenticated [authorization comment](../../../docs/engineering/sprint.md#authorization-and-recovery). Recover from that draft, the trusted coordinator login, Git and live PRs. Check ownership across all open PRs, including drafts and other bases.

## Roles and task execution

Keep four roles distinct and spawn fresh worker contexts wherever the host runtime supports them (if fresh contexts or write isolation are unavailable, state the limitation explicitly and do not treat self-review as independent approval):

- **Coordinator**: owns sprint scope, sequences the task graph, allocates [work contracts](../../../docs/engineering/development.md#work-contract) (`Target: sprint/<slug>`) and isolated worktrees, enforces budgets, routes review findings and triggers escalations.
- **Implementer** ([implement](../implement/SKILL.md)): runs in a fresh context and its own `git worktree` branched from the latest integrated `origin/sprint/<slug>` head, opens/updates the task PR targeting `sprint/<slug>`, runs the required [verification matrix](../../../docs/engineering/testing-and-performance.md#verification-matrix) row on the exact candidate SHA and records it in `Evidence`.
- **Independent Reviewer** ([independent-review](../independent-review/SKILL.md)): runs in a fresh context on a clean checkout, never edits code or implements its own fixes, and returns a structured review bound to the exact candidate head SHA using an [authenticated review path](../../../docs/engineering/sprint.md#review-record-format) separating concrete blocking findings from optional suggestions.
- **Integrator** ([integrate](../integrate/SKILL.md)): checks eligibility on the exact candidate head SHA, merges approved task PRs into `sprint/<slug>` and rechecks the resulting sprint head.

Leave translations and non-blocking leftovers out of the tasks: they are done [once, at the end or beside the next step](../../../docs/engineering/sprint.md#leftovers-and-translations).

Dependent tasks wait until every prerequisite merge commit in `Depends on` is proven in the target ancestry, then branch from the updated `origin/sprint/<slug>` head. Independent tasks with disjoint `Owns` (and no shared-contract conflict) may run concurrently in separate worktrees.

## Review-fix-reverify loop

1. After the complete CI suite is green and structured `Evidence` passes for the exact candidate SHA, invoke a fresh Independent Reviewer.
2. Require concrete blocking findings (`path`, `line`, `reproduction`, `impact`) for `REQUEST_CHANGES`. Optional improvements never block integration or consume a correction cycle; add them to the sprint's leftovers list.
3. Route blocking findings back to the Implementer, which produces a new commit, reruns required verification on the new SHA, waits for green CI and returns for review. The [review depth](../../../docs/engineering/testing-and-performance.md#review-depth) decides what follows: a strict change (G-code, cutting depth, saved files) gets a fresh complete review, a light one (windows, texts, docs) only a check of the fix.
4. Limit correction cycles to three (`<= 3` fix passes). Any new commit, rebase or conflict resolution invalidates earlier approval and verification evidence; reverify and re-review on the new SHA, to the same review depth.
5. If a later review finds the same kind of problem again (the same rule broken, even by another command), stop patching, also when correction cycles are left. Revise the design through [plan](../plan/SKILL.md) before the next fix; the cycles already used still count. Escalate if the new design needs maintainer approval.
6. When one strict requirement causes a second correction round, ask the maintainer whether it is really needed before starting that round. Say what the requirement is, what it has cost, and what a user would notice without it. Keep it until the maintainer drops it, and work on other tasks meanwhile.

## Autonomous integration into the sprint branch

Use the [serialized integration procedure](../../../docs/engineering/sprint.md#verification-and-serialized-integration) from the trusted integration checkout. Require current authorization, clear ownership, ancestry-proven prerequisites, a trusted independent verdict, explicit passing local checks, all expected CI jobs and strict branch protection. Never merge into `main` or bypass GitHub protection.

## Stop and escalate

Stop the affected task (leaving its PR open with an `Escalation:` note and evidence, never merging it) and pause its dependents on:

- unresolved correctness issues or repeated verification failures;
- incompatible or unapproved design decisions;
- scope expansion beyond the authorized sprint or task contract;
- exhausted correction-cycle (3) or sprint budgets;
- intentional compatibility changes (formats, CLI, legacy rules, re-pinning `arch_*.rs`);
- machining safety concerns requiring maintainer judgment (never treat simulation as machine validation).

Continue unrelated independent sprint tasks where possible and report all escalations clearly.

## Sprint closeout

When all authorized tasks are integrated (or explicitly escalated/deferred):

1. Finish the [leftovers and translations](../../../docs/engineering/sprint.md#leftovers-and-translations) that did not already land beside a later step.
2. Update `sprint/<slug>` against `origin/main` if needed and update living docs via [document](../document/SKILL.md) where relevant.
3. Run the [full integration gate](../../../docs/engineering/testing-and-performance.md#full-integration-gate-on-the-exact-candidate-commit) (or the highest matrix row touched by the cumulative diff) once on the exact final sprint head SHA.
4. Run a fresh [independent review](../independent-review/SKILL.md) over the entire cumulative diff `origin/main...sprint/<slug>`, resolving any blocking findings through the same bounded loop.
5. Update the existing consolidated draft PR (`--base main --head sprint/<slug>`) for maintainer merge, listing task-level traceability (task PR numbers, merge SHAs, scopes and review SHAs), completed work, escalated/deferred items, leftovers not done, outstanding risks and final-SHA verification evidence.
