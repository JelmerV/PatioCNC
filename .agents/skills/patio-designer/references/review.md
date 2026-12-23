# Review and delivery

Use the smallest check that can disprove a design choice early. Recheck the saved revision before delivery. Record the scope of each result so someone can distinguish an arithmetic fit check from a toolpath review.

## Check the design

- Compare actual dimensions, units, rotation, count, text and material orientation to the brief. Check the minimum gap, corner clearance, wall, floor and access for removal. Review the 2D composition at intended size.
- Inspect open and closed paths, duplicate contours, self-intersections, islands, unintended overlaps and tiny fragments. Track each required feature to an operation or mark it deliberately uncut.
- Reopen a saved copy. Compare geometry, operation order, tools, stock and editable relationships with the intended change. For a revision, also compare unaffected objects, layer-based assignments, repeated instances and separate pieces.

For an assembly, reconcile the component list with placed instances across all blanks. Check [assembly and loading](assembly.md) independently of the nesting. Repeat after changing thickness, anchors or handedness. Tie any [assembled views](visualization.md) to the same revision.

## Check the cut

For each stock piece, use current project settings and regenerate after edits. Treat stale, cancelled or missing results as unchecked. In the app, review generation notes and toolpath findings, then inspect the [3D replay](../../../../docs/features/preview.md) and toolpath view. With core access use [piece generation](../../../../src/sheets/jobs.rs) and [checks](../../../../src/checks.rs) with the matching piece data. Inspect each result even if generation returned successfully.

- Compare the cut side, XY extents, deepest cut and remaining stock against the design. Look for an omitted feature, accidental cut, untouched corner or release before the last dependent operation.
- For fitted features, [measure the opening](joinery.md#check-the-machined-opening) against the mate and intended clearance. Record whether the result comes from contours, calculated cutter sweep or a physical test.
- Check entry, transfers, retracts, tabs and workholding clearance. Investigate collisions, travel limits, shank contact, excessive cut depth and rapid moves through material. Report any fixture or holder absent from the model.
- For an inlay or split job, reconcile every output with its piece, orientation, tool list, work zero and setup change. A clean main piece says nothing about a plug on another blank.
- For a requested export, require a confirmed setup and current verified output. Follow [export and read-back](../../../../docs/features/export.md) and the [CAM contracts](../../../../docs/architecture/cam.md). Keep unresolved setup, unsafe findings or failed verification visible and withhold affected machine files. Never bypass checks or patch the generated text to suppress a finding.

## Report evidence

Give the file path if created, or the measured proposal if one was requested or authoring was unavailable. State what changed and which inputs control the result. List only checks actually performed, with revision and piece where relevant. Include consequential warnings and what is needed to resolve each. Say explicitly when a file was never reopened, a preview was unavailable or machining settings remain provisional.

## After a real cut

A result from the workshop is worth more than any calculation here. Ask what was measured: the play that worked, the real thickness, the time, what broke or needed sanding, and a photograph if there is one. Put the numbers where the next maker finds them, as the default of the generator or in the project notes, together with the wood and cutter they belong to. One good result shows that this setup worked. It does not prove others.
