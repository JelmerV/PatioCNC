# Sprint 2026-12-17: settings (Ext 7c rest, Ext 7d)

The maintainer's authorization for this sprint: finish Ext 7c one kind family per PR (Inlay/Plug, Relief/Photo, Flute, then the
cleanup that moves `OpPath::tool(which)`, `Item::Tool { which }` and the `ResolvedTools` index to `ToolRole`), then Ext 7d (shared
form renderer). Stacked PRs, each based on the previous step's branch, the first on `main`; nothing is merged by the sprint. Ext 7e
is the maintainer's decision: this sprint prepares its round-trip evidence ([below](#evidence-for-ext-7e)) and stops there.
Out of bounds: `gui/src/canvas/`, `src/persistence/` and the generators work (other sprints), golden files and TX-35 inputs.

Plan rows: [model plan, 7c and 7d](../../plans/model.md#r23-settings-and-resolved-operations).

## Scope decisions

- **Bore** is not in the authorized family list, and is the one cutting kind still resolved to `KindSettings::Cut`. It reads only
  its cut direction and pause past the common cut settings, so it is ported in the cleanup PR, which then has every kind ported.

## Findings for the maintainer

- **The operator pause is ignored by Inlay, Plug and Relief.** The card shows *Pause after* for every kind
  (`opkind::shows`, `S::Pause => true`), but `inlay.rs` and `relief.rs` never call `PathBuilder::pause`, so no stop is written after
  those operations. Every other strategy writes it. Fixing it changes output (an `M0`/`M1` line where a pause is set), so it is
  left for a decision and not done in these structural PRs; their prepare keys include the pause (it is in `CommonSettings`), which
  only costs a re-prepare when it is edited.

## Steps

| Step | Branch | State |
|---|---|---|
| 7c Inlay/Plug | `ai/gracious-lovelace-ow6lej` | PR #163 |
| 7c Relief/Photo | `ai/gracious-lovelace-ow6lej-relief` | PR #169 |
| 7c Flute | `ai/gracious-lovelace-ow6lej-flute` | PR #171 |
| 7c cleanup (ToolRole, Bore) | `ai/gracious-lovelace-ow6lej-roles` | implemented |

## Evidence for Ext 7e

Filled in at the end of the sprint, after Ext 7d.
