---
name: plan
description: Plan a cross-domain or multi-PR engineering change before implementation.
---

# Plan

Read ROADMAP.md, docs/plans/ and relevant architecture and tests.

Check main, branches and PR overlap. Identify existing owners and reuse their plan. State scope, exclusions, contracts, unresolved decisions, serial files, parallel boundaries, ordered increments, acceptance tests and rollback risks. Put complex work in docs/plans/ and link it from the roadmap. Use Git and CI for progress.

## Completion

Land the substantive plan before implementation in durable history. With squash merges, use a separate planning PR so a later deletion cannot erase the only copy.
