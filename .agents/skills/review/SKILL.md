---
name: review
description: Review a candidate independently of its author before integration.
---

# Review

Read Base and head SHAs, diff, plan acceptance criteria, docs/engineering/testing-and-performance.md and affected domain docs.

Start with a clean checkout. Trace changed behaviour through consumers and error paths. Challenge stale results, cancellation, save compatibility and verifier independence. Inspect fixtures and golden diffs. Reproduce high-risk cases and verify CI covers the head.

## Completion

Report actionable findings by severity with path, line, reproduction and impact. Distinguish blockers from suggestions and state residual gaps even with no findings.
