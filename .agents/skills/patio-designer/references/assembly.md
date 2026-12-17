# Designing an assembly

Use this when parts mate or the product must hold another object. A stock piece can contain many components. Give each component a name that survives nesting and appears in the assembly instructions.

## Lay out the product in use

1. Choose a common frame. For a table stand, put Z = 0 on the table, X along its length and Y across it. Record each component's origin, local axes, thickness direction and visible face. Keep the transform from part to assembly separate from its rotation, flip and translation on the cutting sheet.
2. Place the item being held first. Measure its contact sections, shoulders, rim and extremes. Record the intended range and any assumed profile. Capacity alone does not determine the shape of a bottle. Reserve space for hands, insertion and removal.
3. Place supports at known stations. For a round section over a centred open seat, start with seat bottom = axis height − local radius. Test the actual section against the seat arc and lips across the full support thickness. A narrow or steep seat can lift the item above that estimate.
4. Record each [joint](joinery.md) once with its two component names, meeting plane, insertion direction, fixed datum and intended contact. Derive the two local cutouts from that record. Mark what should follow a thickness change.

## Try to assemble it

- Give the outlines thickness. Move each component from clear space into place in assembly order. Check the full path, including projecting tabs, ears, handles and nearby parts already installed. Check the reverse order if it must pack flat. A closed loop of mutually blocked insertions needs a different joint or split.
- At the seated position, check for unwanted intersections, gaps at stops and unsupported pieces. Distinguish intended bearing contact from overlapping solids. Repeat for loading and unloading the item. If using sections, identify the sections checked and any motion between them still unchecked.
- Trace the load to the supporting surface. Check all intended feet meet it and the item cannot roll, slip through or rock. For a static tipping check, project the combined centre of mass onto the table in empty and loaded states. Use measured masses and positions or label estimates. Check the distance to the nearest edge of the polygon formed by the contact points. A point on the edge has no tipping margin. Consider off-centre loading, sliding and weak sections separately.
- Repeat affected checks at the limits of the item and stock ranges. If mass, friction or strength is unknown, describe the remaining test. Start physical checks unloaded, then use a safe substitute before placing fragile or valuable items.

Deliver the overall dimensions, labelled parts and quantities, which faces point out, assembly order and an [assembled view](visualization.md) when available. Put essential directions and unresolved assumptions in the project notes. Keep the design relationships in the handoff where the project cannot store them.
