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
- **Ext 7d, this sprint's part:** the core setters (`opkind::edit::{get, set}`, `Setting::field_kind`), one control per field kind
  in `gui/src/fields.rs` that the tool forms, every length row of the operation cards and the multi-operation card draw, and the
  multi-operation card writing through the setters with the limits every selected kind allows (no literal 0.01–1000 mm). Left
  for later 7d work, needing no decision but more card churn than one reviewable PR: percent and seconds field kinds (the
  `NoSpec::Percent`/`Seconds` gaps), the card's angle, count, choice and tool rows (their drag step, decimals and combo widths
  differ from the forms', so sharing them changes how they look), the change list's labels from the table, and post property
  forms.

## Findings for the maintainer

- **The operator pause is ignored by Inlay, Plug and Relief.** The card shows *Pause after* for every kind
  (`opkind::shows`, `S::Pause => true`), but `inlay.rs` and `relief.rs` never call `PathBuilder::pause`, so no stop is written after
  those operations. Every other strategy writes it. Fixing it changes output (an `M0`/`M1` line where a pause is set), so it is
  left for a decision and not done in these structural PRs; their prepare keys include the pause (it is in `CommonSettings`), which
  only costs a re-prepare when it is edited.

- **Ext 7d needs two decisions before its multi-operation part is finished.** `tests/arch_settings_keys.rs` pins both, and
  re-pinning an `arch_*` test needs a recorded decision ([tests guide](../../../tests/AGENTS.md)):
  1. *Which kinds the multi-operation card offers a setting for.* It keeps its own list (`multiop::Field::applies`); deriving it
     from the card's table would also offer the depth of V-carve, Flute, Relief, Photo and Draw, the pass depth of V-carve,
     Flute, Drill, Inlay, Plug and Relief, the direction of V-carve, Inlay and Plug, the ramp of Inlay and Plug, tabs on the line
     and the air cut of Draw (`the_multi_operation_card_and_the_operation_card_disagree_on_these_kinds`). Some of those mean
     something else there (a relief's depth follows the model; a pen's depth is how far it presses).
  2. *Whether a typed depth on the multi-operation card still marks `dMan` on every kind.* The card marks it only on a relief
     (`on_change`); routing the multi-operation card through `on_change` alone stops writing `dMan` on the other kinds, which is
     one of the 7e write-backs (`a_multi_operation_edit_writes_its_settings_keys_and_a_depth_also_marks_it_typed`).
  Until then the multi-operation card writes through the setter and then marks `dMan` as before; nothing it offers changed.

## Steps

| Step | Branch | State |
|---|---|---|
| 7c Inlay/Plug | `ai/gracious-lovelace-ow6lej` | PR #163 |
| 7c Relief/Photo | `ai/gracious-lovelace-ow6lej-relief` | PR #169 |
| 7c Flute | `ai/gracious-lovelace-ow6lej-flute` | PR #171 |
| 7c cleanup (ToolRole, Bore) | `ai/gracious-lovelace-ow6lej-roles` | PR #173 |
| 7d setters and shared control | `ai/gracious-lovelace-ow6lej-forms` | implemented; multi-operation kinds and `dMan` wait for the decisions above |

## Evidence for Ext 7e

M15 asks whether to keep the flat `OpParams` or move to `{common, payload: tagged, retained}`, using round-trip evidence that
includes inactive settings. What the code shows after Ext 7c and this sprint's 7d part:

- **A kind change loses nothing.** For every pair of the 13 kinds, an operation with every setting set keeps its settings, its
  cache key and a save and load through a change of kind and back
  (`tests/arch_settings.rs::every_kind_keeps_every_setting_through_any_kind_change_and_back_and_a_save`, 156 pairs;
  `opsettings::tests::wall_settings_survive_a_kind_change` and `draw_settings_survive_a_kind_change_and_a_round_trip` for the
  resolved settings). Resolving never writes `OpParams`.
- **Inactive values are most of the store.** Of the 44 setting keys, 25 (profiles, pocket) to 38 (drill) are inactive for a given
  kind (`opkind::settings` against `WIRE_KEYS`). A tagged payload would hold them in `retained`.
- **Generation no longer reads the store.** Every strategy reads only `ResolvedOp`, and the prepare key hashes it, not
  `OpParams` (Ext 7c, PR #173). So the stored representation is now a question for the editors and files alone: the GUI cards
  (34 files under `gui/src` read `OpParams` fields), `opkind`, `multiop`, `op_presets`, `changes`, `shapes::new_op_params` and
  the file format, not the generator.
- **What does lose or invent values are three write-backs, none of them a kind change.** Each is pinned:
  1. *A relief that follows the model writes the model's height into `depth`* whenever another of its settings is edited: the
     card edits a copy whose depth it set to the model's (`gui/src/panels/project/operations.rs`, after `depth_follows_model`), and
     `commands::panel::settle` keeps it. The typed depth is lost; the cut is unchanged (`dMan` stays off).
  2. *A depth typed on the multi-operation card marks `dMan` on every kind* (`multiop::Edit::apply`), where the card marks it only
     on a relief; on the other kinds nothing reads it (decision 2 above).
  3. *A new operation inherits every key of the last one* except the links to the project and what its kind resets
     (`shapes::new_op_params`, M13; `a_new_operation_of_another_kind_inherits_every_key_but_these`), so it starts with other
     kinds' inactive values. Whether that cross-kind inheritance is intended is the 7e row's open question.

The flat store already does what `retained` would: a value its kind does not use survives every path except these three, and
they would write a tagged store the same way unless they are changed first.
