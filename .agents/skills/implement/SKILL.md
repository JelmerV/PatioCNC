---
name: implement
description: Implement and verify a focused fix or an agreed plan increment.
---

# Implement

Read the `AGENTS.md` of the folder you change, the work contract if there is one, and only the plan section it links. The verification matrix (`docs/engineering/testing-and-performance.md#verification-matrix`) says what the change must run and what CI covers.

With other agents active, start only once your contract is allocated or posted in a draft PR (`docs/engineering/development.md#work-contract`). Branch from the latest fetched target integration branch (`origin/main` for standalone work, or `origin/<target>` during a sprint), target the PR at that branch, and isolate concurrent builds in separate worktrees. Reproduce the problem or pin existing behaviour. Make the smallest coherent change and register new integration tests. Run focused tests serially. For CAM compare warm and cold generation, CLI diagnostics and verified output. Inspect affected UI screenshots.

**G-code or cutting order.** Work that can change either has a seeded random test before its first review: run the edit on many random projects, compare the cutting order and the G-code before and after, and allow only the intended difference. Extend an existing random suite (`docs/testing.md`) where one fits.

**After a blocking finding.** Before fixing it, name the rule it breaks and list in the PR every command or path that could break the same rule. Fix and test them together, not only the reported case.

**Translations and leftovers.** In a sprint, write the English texts only and leave non-blocking findings for later: [how both are handled](../../../docs/engineering/sprint.md#leftovers-and-translations). Standalone work translates its own texts.

## Completion

Run the matrix row for the change on the exact candidate, once; a filtered run with 0 tests is a failure. Review every snapshot diff, justify intentional changes in the commit and fill the contract's Evidence line with commands, SHA, results and skips. Then apply "Closing a task" in `AGENTS.md`.
