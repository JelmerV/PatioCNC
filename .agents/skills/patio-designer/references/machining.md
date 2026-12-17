# Operations and tooling

## Establish the setup per piece

Separate finished dimensions from measured stock, including any surfacing allowance. Identify material, orientation, usable area, workholding, XY and Z zero, machine travel and clearance. Resolve the actual tool from the project or library. Check cutter type, diameter, cutting length, stickout, shank and holder clearance, entry capability and machine limits. A nominal diameter settles only part of the question.

Do not infer a machine, post, feed, spindle speed or pass depth from a photograph or an example file. Keep unknown settings open. Use confirmed [machine and tool data](../../../../docs/features/machines-and-tools.md) and material guidance. Patio's suggested values are starting points to check against tooling data and a test cut. Preserve existing settings on review and flag conflicts.

## Choose a cut by the material that stays

| Intent | Candidate | Check before assigning |
|---|---|---|
| Keep the part inside a closed outline | Outside profile | Allow for cutter sweep beyond the part, entry and holding until release. |
| Keep the surrounding sheet | Inside profile | Confirm the internal radius, waste retention and access. |
| Follow a line | On-line profile | Use a centreline. Check groove width, depth and any open ends. |
| Clear a recess | Pocket | Check closed boundaries, islands, floor thickness and entry room. |
| Make a tool-sized hole | Drill | Confirm the drill, centre, depth reference and breakout allowance. |
| Mill a larger circular hole | Bore | Use an eligible smaller flat or bull nose end mill. Check the diameter rule and generation notes for skipped circles. |
| Carve lettering | V-carve | Check included angle, stroke width, counters and depth limit. Use a centreline operation for single-line artwork. |
| Make a fitted insert | Inlay pair | Check mirrored orientation, fit allowance, both stock pieces and their zeros. |
| Sculpt a surface | Relief | Check model scale, height range, roughing allowance and finishing access. |

Consult the current [operation rules](../../../../docs/features/operations.md) and [relief guide](../../../../docs/features/pen-relief-photo.md) for tool restrictions. For example, Patio omits a bore at or below 1.02 times cutter diameter. A 6.1 mm hole with a 6 mm end mill fails this test even though the cutter is smaller. Preserve the requested hole size and choose a suitable tool.

## Order and optimize

1. Identify what keeps each feature located. Prepare reference faces first if needed. Cut features that need a rigid blank before weakening it. Plan waste retention for internal through-cuts as well as the final perimeter.
2. Rough before finishing. Use the built-in finish option for a wall allowance when appropriate. Choose rest machining only for material a smaller cutter can usefully reach. Check that the design still preserves necessary webs.
3. Group compatible regions when the piece, setup, tool, depth, pass strategy, direction, entry and predecessors agree. Keep separate operations for different constraints or required ordering. Patio can reorder shapes within one operation for shorter travel.
4. Minimize changes of tool and wasted stock within those constraints. Check any tabs, clamps, lead-ins, safe travel and access after nesting. A shorter sequence that releases the work early fails.
5. Compare valid alternatives using the same stock, machine, tools and settings. Report measured or estimated changes in time, number of tool changes or blanks consumed. Label qualitative expectations when there is no generated comparison.
