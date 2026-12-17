# Session 1B · Persistence and CAM foundations

## Work contracts

Base `origin/main` at `12234c4a6615c6a38edb50cc6e18b51a2e76df32` (#196).
The starting checkout was #195 (`4ba180acc7d8356ef2f8137728bc68b8ec98925f`).
PRs stay open for maintainer review. No hardware runs, golden updates, GUI changes,
new strategies or R4.1 implementation. Ext 6 and the UX audit remain separate.

1. **R4.0, A1 and focused R5.2**, branch `ai/cam-foundations-characterization`.
   Own this log and tests in cache, step_down, bore and vcarve_flat.
   Require unchanged output, independent replay, negative controls and measured baselines.
2. **Ext 8.4**, branch `ai/cam-foundations-air`. Own the model air decision,
   settings resolution, pipeline initial height, summary, setup sheet, G1 tests and legacy notes.
   Preserve both the wire field and the in-memory dry-run override.
3. **Automatic relief depth**, branch `ai/cam-foundations-relief-air`.
   Own relief preparation and its regression. Isolate any change to unsafe heights.

## Persistence reconciliation

The [previous report](../sprint-2026-12-17/persistence.md) left the version refusal
wording and C01 open. On the merged tree, `persistence::load_project_with_report`
and `compat` own the report, dialect detection and air conversion. Version 2
and the refusal naming both versions and recommending a newer reader are in
`persistence/mod.rs` (including a header probe on decode failure).
`validate_and_normalize` runs ID normalization before reference repair.
`project_for_save`, `to_wire` and `save_to` own file export. The config
set-aside tests, marker lint and M17 shape alias tests remain in place.
No second migration or wording change. G11's machine-index restore asymmetry
and the null-type message stay as recorded in [legacy](../../legacy.md).

G1 distinguishes imported projects (first lift Z5, operation rapid Z15, floor Z7
for 3 mm depth) from constructed jobs with the override (first lift Z15).
Dropping the latter also makes an unflagged operation cut at Z−3. Removing the
public override requires a caller migration decision. Inferring it from all
operations being flagged would change the first lift of saved projects.
