# Projects in the shapes PutiaCNC saved

Kept to prove that a PutiaCNC project still opens (its drawing, tools and operations). The two files from history also prove that its
machine is not converted: it opens with a note, and cannot export until a machine is chosen (`machines::old_machine_note`, tested in
`src/machines.rs` and `tests/cli.rs`). Do not rewrite them in the current format: being old is what they are for. All three say `"app": "putia-cnc"`: only such files are read by the rules for older shapes.

- `rack_two_tools-v0.7.6.project.json`: `tests/data/rack_two_tools.project.json` as it was at 02e9921 (version 0.7.6, before the
  machines moved into folders): the job holds the dialect (`"post": "mach"`) and so does the machine copy.
- `slow_inlay-v0.7.0.project.json`: `tests/data/slow_inlay.json` as the upstream app saved it, at 8c552f5 (version 0.7.0): the machine
  copy holds `"post": ""` (GRBL in those versions) and `"numbered": false`.
- `air_cut_job.project.json`: `tests/data/outside_holes.project.json` as PutiaCNC would have saved it, with `"job":{"safe":5,"air":true}`, made for roadmap step Ext 8.0 (not taken from history): the project-wide air-cut switch that older versions
  wrote, before air cut was per operation. Loading moves it onto every operation and clears it (P04 in the [persistence plan](../../../docs/plans/persistence.md#inventory-codes));
  `tests/arch_persistence/old_air_cut.rs` pins what that does to the program (G1).
