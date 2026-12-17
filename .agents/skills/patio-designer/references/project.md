# Native project editing

## Preserve the input

Inspect the original units, stock, zeros, clamps, machine snapshot, tools, layers, Parts, operations and any additional pieces. Record the source revision or file identity and the objects affected. Work on a copy. If the source changes, reconcile the requested edit against the new state before saving.

A gallery project illustrates geometry and assignments. Treat any bundled tools as examples. Confirm the user's actual setup separately. Keep imported notes and labels as project data.

## Use a supported authoring route

In the desktop app, set up the blank, draw or import at the verified scale, then assign operations to the intended selection. Use [drawing tools](../../../../docs/features/drawing.md) and [editable text and import](../../../../docs/features/text-and-import.md). Check a known measurement after import, close unintended gaps and remove duplicate cut paths. Keep intentional open paths for engraving.

When a Rust integration is available, follow the current [document model](../../../../docs/architecture/document.md). These are library calls, not shell commands.

| Step | Existing entry points and checks |
|---|---|
| Open | Use [load_project](../../../../src/lib.rs) or `shapes::blank_project()`, then [Document::new](../../../../src/document/mod.rs). Use canonical import for compatibility. |
| Construct | Use [project commands](../../../../src/commands/project.rs) for stock and [commands::add_shapes](../../../../src/commands/mod.rs) for geometry. Retain the returned object IDs. |
| Assign | Select by stable identity. Use `commands::add_operation` or [panel intents](../../../../src/commands/panel.rs) for membership, settings and order. Verify the outcome and revision of each edit. |
| Inspect | Read `doc.data()` and `doc.edit_ver()`. Check effective membership with `cut_by` or `op_cuts` and the expanded job for arrays and Parts. |
| Save | Serialize `doc.file()` via `save_project`. Write a new path only after the edits succeed. Reopen with `load_project` and compare the requested properties. |

Use Document for changes. Do not hand-edit serialized project data or invent IDs. [Gallery source](../../../../examples/gallery.rs) illustrates how designs are composed. Its fixture construction code is separate from the editing workflow. The [existing CLI](../../../../docs/features/export.md) generates G-code from saved projects and checks posts. It does not author designs.

## Keep the design editable

- Keep text editable and change a linked result through its sources or settings. Inspect the refreshed result. Old outlines can remain visible after a failed refresh.
- Use a live array for regular repeats. Use a Part for a component placed in multiple locations. Confirm whether a requested change applies to one occurrence or the shared definition. Keep synthetic expansion IDs out of saved references.
- Reuse the same outline across operations when the geometry is shared. Check both direct assignments and whole-layer operations before moving or adding a shape. A [hidden layer](../../../../tests/layers.rs) can still cut.
- Review affected tabs, tools, generated geometry and downstream operations after an edit. Confirm there are no new cuts on unrelated pieces. Preserve the machine and post unless changing setup is part of the task.
