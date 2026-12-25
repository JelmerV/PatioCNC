---
name: plan
description: Plan a cross-domain or multi-PR engineering change before implementation.
---

# Plan

Planning needs no build. Read `ROADMAP.md` from the target integration branch (`main` for standalone work, or the authorized `sprint/<slug>` branch during a sprint), then only the plan sections and architecture pages for the domains involved (the folder `AGENTS.md` files name them), and the relevant tests.

Check the target branch, active branches and PR overlap. Identify existing owners and reuse their plan. State scope, exclusions, contracts, unresolved decisions, serial files, parallel boundaries, ordered increments, acceptance tests and rollback risks. Put complex work in `docs/plans/` and link it from the roadmap. End each increment with a work contract (`docs/engineering/development.md#work-contract`, setting `Target:` when targeting a sprint branch) so it can run in its own worktree; when you coordinate other agents, assign each its contract before it starts. Use Git and CI for progress.

Question strict requirements before building on them. For each one that will be costly to keep (exact order, identical output, compatibility), write what a user would notice without it, and ask the maintainer when the answer is "little".

Prefer a few big PRs to many small stacked ones, but put a change to how existing project data is stored and a change to behaviour in separate PRs. A sprint's final PR to `main` may hold both.

## Completion

Land the substantive plan before implementation in durable history on the target branch. With squash merges, use a separate planning PR so a later deletion cannot erase the only copy.
