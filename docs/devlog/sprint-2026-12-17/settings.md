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
  The maintainer accepted this after the sprint.
- **Ext 7d, this sprint's part:** the core setters (`opkind::edit::{get, set}`, `Setting::field_kind`), one control per field kind
  in `gui/src/fields.rs` that the tool forms, every length row of the operation cards and the multi-operation card draw, and the
  multi-operation card writing through the setters with the limits every selected kind allows (no literal 0.01–1000 mm). Left
  for later 7d work, needing no decision but more card churn than one reviewable PR: percent and seconds field kinds (the
  `NoSpec::Percent`/`Seconds` gaps), the card's angle, count, choice and tool rows (their drag step, decimals and combo widths
  differ from the forms', so sharing them changes how they look), the change list's labels from the table, and post property
  forms.

## Findings for the maintainer

- **The operator pause is ignored by Inlay, Plug and Relief.** The card shows *Pause after* for every kind, but `inlay.rs` and
  `relief.rs` never call `PathBuilder::pause`. The maintainer reports it fixed in another session's PR; nothing here changes it.

- **Ext 7d's two decisions, answered after the sprint and recorded as M19 and M20 in the
  [model plan](../../plans/model.md#maintainer-decisions):**
  1. *Which kinds the multi-operation card offers a setting for* (M19): what the operation card shows and does not grey out for the
     kind, except the depth of a Relief, a Photo and a Draw operation. It now also offers, among others, the depth of V-carve and
     Flute, the pass depth (peck) of Drill and of Relief, Inlay and Plug, and the direction of V-carve, Inlay and Plug.
  2. *A typed depth marks `dMan` only on a relief* (M20), as on the card; the multi-operation card adds no follow-ups of its own.
  Both re-pin `tests/arch_settings_keys.rs`. While doing it, `opkind::edit::get` was found to read an unset pass depth from the
  main tool for every kind; a relief and an inlay cut in passes with their second tool, as their cards show, so it now does too.

## Steps

| Step | Branch | State |
|---|---|---|
| 7c Inlay/Plug | `ai/gracious-lovelace-ow6lej` | PR #163 |
| 7c Relief/Photo | `ai/gracious-lovelace-ow6lej-relief` | PR #169 |
| 7c Flute | `ai/gracious-lovelace-ow6lej-flute` | PR #171 |
| 7c cleanup (ToolRole, Bore) | `ai/gracious-lovelace-ow6lej-roles` | PR #173 |
| 7d setters and shared control | `ai/gracious-lovelace-ow6lej-forms` | PR #180, with M19 and M20 |

## Evidence for Ext 7e

M15 asks whether to keep the flat `OpParams` or move to `{common, payload: tagged, retained}`, using round-trip evidence that
includes inactive settings. What the code shows after Ext 7c and this sprint's 7d part:

- **A kind change loses nothing.** For every pair of the 13 kinds, an operation with every setting set keeps its settings, its
  cache key and a save and load through a change of kind and back
  (`tests/arch_settings.rs::a_bare_kind_change_and_back_writes_no_other_setting_and_a_save_keeps_every_field`, 156 pairs;
  `opsettings::tests::wall_settings_survive_a_kind_change` and `draw_settings_survive_a_kind_change_and_a_round_trip` for the
  resolved settings). Resolving never writes `OpParams`.
- **Inactive values are most of the store.** Of the 44 setting keys, 25 (profiles, pocket) to 38 (drill) are inactive for a given
  kind (`opkind::settings` against `WIRE_KEYS`). A tagged payload would hold them in `retained`.
- **Generation no longer reads the store.** Every strategy reads only `ResolvedOp`, and the prepare key hashes it, not
  `OpParams` (Ext 7c, PR #173). So the stored representation is now a question for the editors and files alone: the GUI cards
  (34 files under `gui/src` read `OpParams` fields), `opkind`, `multiop`, `op_presets`, `changes`, `shapes::new_op_params` and
  the file format, not the generator.
- **What does lose or invent values are three write-backs, none of them a kind change** (the second is gone since M20):
  1. *A relief that follows the model writes the model's height into `depth`* whenever another of its settings is edited: the
     card edits a copy whose depth it set to the model's (`gui/src/panels/project/operations.rs`, after `depth_follows_model`), and
     `commands::panel::settle` keeps it. The typed depth is lost; the cut is unchanged (`dMan` stays off).
  2. *A depth typed on the multi-operation card marked `dMan` on every kind*, where the card marks it only on a relief; on the
     other kinds nothing reads it. Removed in PR #180 (M20).
  3. *A new operation inherits every key of the last one* except the links to the project and what its kind resets
     (`shapes::new_op_params`, M13; `a_new_operation_of_another_kind_inherits_every_key_but_these`), so it starts with other
     kinds' inactive values. Whether that cross-kind inheritance is intended is the 7e row's open question.

The flat store already does what `retained` would: a value its kind does not use survives every path except the two write-backs
left (the relief's model depth and the inheritance of a new operation), and they would write a tagged store the same way unless
they are changed first.
