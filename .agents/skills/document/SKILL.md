---
name: document
description: Update living knowledge after a change or retire a completed plan.
---

# Document

Read docs/README.md, ROADMAP.md, affected source, tests and public claims.

Distinguish shipped behaviour from intent. Update the owning domain page, guides and changelog where relevant. Preserve important decisions, regression evidence and benchmark data. Check Git already contains the substantive plan on main before removing it and updating the roadmap.

## Completion

Run cargo test --locked --test integration docs_links:: after staging. Check anchors, skill paths, images and website references separately. Confirm no stale routing or duplicate status records.
