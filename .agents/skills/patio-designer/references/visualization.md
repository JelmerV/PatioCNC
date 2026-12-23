# Reviewing the finished form

Choose the view that answers the question. Use the same saved revision and the same component names throughout.

| Question | View | Inspect |
|---|---|---|
| Will the sheet work? | Nested layout | Count, grain, visible faces, spacing and holding margins |
| What will be removed? | Toolpaths and simulated stock for each blank | Cut side, reliefs, skipped features, depths and tabs |
| Does the product work as a whole? | Assembled side and end views or sections | Mates, seats, contact points and clearances |
| Does the shape read well? | Three-quarter view with and without the item | Silhouette, negative space, proportion and occlusion |

Use the [local recipes](recipes.md) for the first two rows when available. Their verification covers the project and recorded piece previews. It does not check external assembly views.

For a multi-part build, derive an assembly illustration from the reopened contours, thicknesses, cut depths and [component placements](assembly.md). Include all instances, through holes, one-sided details and the supported item at its actual scale. A dimensioned projection is useful when solid rendering is unavailable. Label assumed item geometry, finishes and concept sketches. Leave concealed or unmodelled contacts unchecked until measured.

If the order is hard to infer, add a numbered exploded view with insertion arrows. Keep it separate from the seated view. Check orientation against the part labels on the sheet, especially after mirroring. Show which side of a decorated part faces out.

## Tools that are already here

Any tool that answers the question is fine. These exist and can be reused or taken apart:

- `designer preview` draws the layout, the paths and the simulated stock of each piece. See the [recipes](recipes.md).
- [heightmap](../../../../examples/heightmap.rs) writes the simulated surface as numbers, to render it or to compare it with the design.
- [gallery-render.py](../../../../scripts/gallery-render.py) renders a flat piece from that surface with Blender. [iris-render.py](../../../../scripts/iris-render.py) builds an assembly from the outlines and depths of its sheets, also pulled apart.
- An SVG from above, moved by a few lines of script, shows a mechanism in a browser. The [iris box page](../../../../website/gallery/iris-box.html) has one.

Try the camera and light at a small size with 8 to 16 samples and render in full once. Wood looks real when the grain follows each part and sharp edges are broken a little. Low side light brings out shallow cuts. Too much light makes dark wood grey. Say under a picture whether it is a render of the design, a render of the simulated cut, a screenshot or a photograph.

Record the source revision and item dimensions with the view. After an edit, rebuild affected views and repeat the dimensional checks. Omit a stale image. A plausible rendering alone cannot establish fit, strength or safe machining.
