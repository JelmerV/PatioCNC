---
name: independent-review
description: Review a candidate independently of its author before integration.
---

# Review

Read the work contract (base and head SHAs, scope, owned files, acceptance), the diff, the AGENTS.md of each changed folder and only the plan sections the contract links.

Start with a clean checkout; build only to reproduce a finding. Check the diff stays inside the contract's scope and owned files. Trace changed behaviour through consumers and error paths. Challenge stale results, cancellation, save compatibility and verifier independence. Inspect fixtures and golden diffs. Reproduce high-risk cases and check the evidence against the matrix (docs/engineering/testing-and-performance.md#verification-matrix): CI on the exact head, plus the local shared-process run where the row requires it.

## Completion

Report actionable findings by severity with path, line, reproduction and impact. Distinguish blockers from suggestions and state residual gaps even with no findings.
