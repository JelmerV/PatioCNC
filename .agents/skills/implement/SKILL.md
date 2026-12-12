---
name: implement
description: Implement and verify a focused fix or an agreed plan increment.
---

# Implement

Read docs/engineering/development.md, rust-standards.md and testing-and-performance.md in that directory, domain docs and applicable plan.

Check the base and isolate concurrent builds in separate worktrees. Reproduce the problem or pin existing behaviour. Make the smallest coherent change and register new integration tests. Run focused tests serially. For CAM compare warm and cold generation, CLI diagnostics and verified output. Inspect affected UI screenshots.

## Completion

Run the full gate on the exact candidate. Review every snapshot diff, justify intentional changes in the commit and report evidence and limitations.
