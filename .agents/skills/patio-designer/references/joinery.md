# Sizing and checking joints

## Fit each pair

Measure the mating sheet at several places, accounting for surfacing and finish on contact faces. Specify the fit needed for assembly, disassembly or glue. Use the actual mating thickness for each slot, including when two sheets differ.

- For a sheet entering a perpendicular slot, use `slot width = mating thickness + total clearance`. A centred slot moves each wall by half the width change. If a datum wall must stay, move only the other wall and check the new centre. Check tight and loose extremes against the measured thickness range and cutting uncertainty.
- For opposing open cross-laps, establish the common seat in assembly coordinates. Within a shared vertical overlap from L to H, cut the upper opening down to S and the lower opening up to S. The depths H − S and S − L add to H − L. Check both residual webs. Equal depths work only when S is midway. On curved edges intersect the actual profile at both slot walls.
- Keep fit allowance separate from tool compensation. Draw finished edges for an offset profile. Applying a second cutter-radius adjustment changes the fit.

## Use the native tools

See [Fit joints, Finger joint, Box and Dogbone](../../../../docs/features/drawing.md). Use Finger joint or Box for new matching panels where applicable. For existing closed profiles try **Modify → Fit joints**. Compare detected thickness, candidates, mates and anchors with the intended pairs. Exclude decorative lookalikes and inspect copies, missed or unadjustable features and the overlay before accepting. A slot drawn with clearance can be wider than the original sheet. Check the detected feature kind. A cross-lap seat follows the assembly datum and can be much deeper than one thickness. Exclude a notch adjustment that would move that seat.

Record whether a fitted set or box follows stock thickness, uses an explicit value or has been detached. Plain contours need explicit edits. Check actual depths, tabs and membership again after refitting. Do not scale the entire product to change stock thickness.

A round cutter leaves internal radii. For a square mate choose a dogbone, a T-bone if the wall it cuts can spare the material, or a relieved mate. Round a tenon, the operation's *T-bone, short wall* puts the notch in the tenon, where the joint hides it. Check the retained side, the cutter's entry into the relief and the remaining web. Avoid applying both drawn and operation relief at one corner. Recreate fixed reliefs when the cutter changes.

## Check the machined opening

Regenerate and inspect the [current cuts](review.md). Where toolpath coordinates are available, measure the opening left by the swept cutter at the mouth, middle and near the seat, outside relief bulges. For parallel opposing wall passes with a straight end mill inside the slot, the finished span is the centreline separation **plus one cutter diameter**. Check the full seat and corner reach separately. Account for tabs and any stock left at depth. A bounding box or a coarse preview can hide a taper. Report sample locations, tolerance and the limits of the measurement. If only drawing dimensions are available, leave machined fit unverified.

## Test on scrap

For a fit-sensitive build with unverified clearance, offer or include a separate editable test pair. Copy the critical geometry and relief into small pieces with safe holding margins. Use the same stock, grain orientation, cutter and cutting strategy. Label variants by total clearance if comparing fits. The [fit test of the iris box](../../../../website/gallery/iris-box/example/0-fit-test.patio) does this for sliding parts: one small sheet with three plays around the chosen one, marked with dots. Check the test project like any other piece.

Deburr without widening the slot. For a removable snug cross-lap, the keys should seat flush by hand without splitting or rocking. If they bind, check thickness, actual cut width, taper and corner contact before widening. If loose, measure the excess. Carry the chosen adjustment back to every affected mate, regenerate and retest. Distinguish a proposed test from a measured result.
