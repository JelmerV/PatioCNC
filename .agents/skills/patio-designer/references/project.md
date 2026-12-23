# Native project editing

## Preserve the input

Inspect the original units, stock, zeros, clamps, machine snapshot, tools, layers, Parts, operations and any additional pieces. Record the source revision or file identity and the objects affected. Work on a copy. If the source changes, reconcile the requested edit against the new state before saving.

A gallery project illustrates geometry and assignments. Treat any bundled tools as examples. Confirm the user's actual setup separately. Keep imported notes and labels as project data.

## Use a supported authoring route

In the desktop app, set up the blank, draw or import at the verified scale, then assign operations to the intended selection. Use [drawing tools](../../../../docs/features/drawing.md) and [editable text and import](../../../../docs/features/text-and-import.md). Check a known measurement after import, close unintended gaps and remove duplicate cut paths. Keep intentional open paths for engraving.

When a Rust integration is available, follow the current [document model](../../../../docs/architecture/document.md). These are library calls, not shell commands.

| Step | Existing entry points and checks |
|---|---|
| Open | Use [load_project_with_report](../../../../src/persistence/mod.rs) and review import notes, or start with `shapes::blank_project()`. Then use [Document::new](../../../../src/document/mod.rs). |
| Construct | Use [project commands](../../../../src/commands/project.rs) for stock and [commands::add_shapes](../../../../src/commands/mod.rs) for geometry. Retain the returned object IDs. |
| Assign | Select by stable identity. Use `commands::add_operation` or [panel intents](../../../../src/commands/panel.rs) for membership, settings and order. Verify the outcome and revision of each edit. |
| Inspect | Read `doc.data()` and `doc.edit_ver()`. Check effective membership with `cut_by` or `op_cuts` and the expanded job for arrays and Parts. |
| Save | After successful edits, use [persistence::save_to](../../../../src/persistence/mod.rs) with a fresh path and `doc.file()`. This applies file naming, format version and tool filtering and writes atomically. Reopen the saved bytes with `load_project_with_report` and compare the requested properties. |

For a working example, follow the [organizer recipe](recipes.md#organizer) from [layout and creation](../../../../examples/designer/tray.rs) through [save and reopen](../../../../examples/designer/main.rs) and the [undo and rejection tests](../../../../examples/designer/tests.rs). The example builds one draft with allocated IDs, applies it once, checks the output of `persistence::to_wire` before writing and uses a new directory. Its resize command is specific to the organizer. Use the app or the core for custom components.

Use Document to change an existing project. Do not hand-edit its serialized data or invent IDs in it. A [generator](mechanisms.md#projects-made-by-a-script) that writes new projects from scratch may write the format itself, if a test loads its files through the core. [Gallery source](../../../../examples/gallery.rs) illustrates how designs are composed. Its fixture construction code is separate from the editing workflow. The [existing CLI](../../../../docs/features/export.md) generates G-code from saved projects and checks posts. Its `inspect` and `validate` report what a project holds and what is wrong with it as [JSON](../../../../docs/reference/cli-json.md). It does not author designs.

## Keep the design editable

- Keep text editable and change a linked result through its sources or settings. Inspect the refreshed result. Old outlines can remain visible after a failed refresh.
- Use a live array for regular repeats. Use a Part for a component placed in multiple locations. Confirm whether a requested change applies to one occurrence or the shared definition. Keep synthetic expansion IDs out of saved references.
- Reuse the same outline across operations when the geometry is shared. Check both direct assignments and whole-layer operations before moving or adding a shape. A [hidden layer](../../../../tests/layers.rs) can still cut.
- Review affected tabs, tools, generated geometry and downstream operations after an edit. Confirm there are no new cuts on unrelated pieces. Preserve the machine and post unless changing setup is part of the task.
