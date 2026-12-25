---
name: document
description: Update living knowledge after a change or retire a completed plan.
---

# Document

Documentation work needs no build. Read docs/README.md, ROADMAP.md, the affected source and tests, and public claims. Keep one source of truth per fact: link to it instead of copying it.

Distinguish shipped behaviour from intent. Update the owning domain page, guides and changelog where relevant. CHANGELOG.md is for users: one or two short lines per change, only on what they notice or must do. Causes, internals and evidence stay in the pull request and the domain page. Preserve important decisions, regression evidence and benchmark data. When a sprint has merged, move the lasting lessons of its `docs/devlog/sprint-<slug>/` logs to the [lessons pages](../../../docs/engineering/lessons.md), remove the logs and add the commit that still holds them to the [history](../../../docs/README.md#history). Check Git already contains the substantive plan on the target branch (`main`, or the sprint branch during a sprint) before removing it and updating the roadmap.

## Completion

Stage the files, then run python3 .github/ci/check-docs.py (links, anchors, skills, entry points; no build). A new folder AGENTS.md needs a CLAUDE.md beside it containing @AGENTS.md and a link from the root AGENTS.md. Confirm no stale routing or duplicate status records.
