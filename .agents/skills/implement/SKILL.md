---
name: implement
description: Implement and verify a focused fix or an agreed plan increment.
---

# Implement

Read the AGENTS.md of the folder you change, the work contract if there is one, and only the plan section it links. Look up commands in docs/engineering/development.md and the tier in testing-and-performance.md#verification-tiers when needed.

Check the base and isolate concurrent builds in separate worktrees. Reproduce the problem or pin existing behaviour. Make the smallest coherent change and register new integration tests. Run focused tests serially. For CAM compare warm and cold generation, CLI diagnostics and verified output. Inspect affected UI screenshots.

## Completion

Run the tier the change needs on the exact candidate, once: the full gate for shared contracts, persistence and CAM. Review every snapshot diff, justify intentional changes in the commit and fill the contract's Evidence line with commands, SHA, results and skips.
