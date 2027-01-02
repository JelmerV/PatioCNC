# Changelog

PatioCNC's releases, newest first. Up to 0.8.0 this fork was called PutiaCNC, after upstream: PutiaCNC is by tonyrh ([github.com/tonyrh/putiacnc](https://github.com/tonyrh/putiacnc)); this
fork adds machine-bound post processors and tool changer support on top of upstream's 0.7.6. GPL-3.0-or-later.

## Unreleased

**Not cut on a machine yet:** do an air cut first, then scrap.

**What no longer opens:** projects of 0.9.1 and earlier PatioCNC versions, and machines saved without a safe height. A message names the file,
which is not changed. PutiaCNC projects still open.

<!-- release-details -->

- **Groups can hold groups, on any layers.** *Group* (`Ctrl+G`) keeps the layers, operations and tabs of the shapes.
  Grouping can change the order in which shapes are cut; what is inside an outline is still cut first.
- **Double-click a group to open it.** `Esc` goes one level up.
- **Linked copies replace parts:** *Linked duplicate* (`Ctrl+Shift+D`) makes a copy that changes along, *Unlink* (`Ctrl+Shift+U`) makes one
  independent. `Ctrl+D` now makes an independent copy.
- **An imported drawing is one group.** Double-click it before you edit its points.
- **Resize a group** with its handles or its width and height, unless it has linked copies.
- **The design tools work on groups** without opening them, such as Offset, Fillet, Combine and Tile Fill.
- **Linked offsets, fillets, tile fills and inlays stay linked in a group.** An inlay whose pocket would need more than one plug is
  refused, with the reason.
- **Drawn shapes stay adjustable.** Type the corner radius of a rectangle, the sides of a polygon or the points of a star in the inspector,
  also after you moved, turned or resized it.
- **Drawn circles, ellipses and rounded corners are true curves**, so they can be cut with G2 and G3.
- **Fillets and dogbones are true arcs**, and the shape stays a curve. A dogbone keeps the tabs, start and operations of its shape.
- **Offset makes curves.** The offset of a slot is a slot. Without the originals it takes the place of its shape and keeps the operations, tabs
  and start.
- **Convert to curve** (*Modify → Curve*) turns imported and older outlines into curves, and can find the arcs in them.
- **Trim keeps curves.** What is left of a circle, a slot or a freehand curve is an exact part of it. The pointer jumps to the same crossings.
- **Edit points does more.** Drag a line or curve to bend it, make a node *Corner*, *Smooth* or *Symmetric*, and type the length and angle of
  a handle. It works on shapes of straight lines too.
- **Manual tabs and the start point stay where you put them** when you edit, resize, turn, copy or round an outline, trim or join paths,
  change a text, a box or finger joints, or put the plug of an inlay elsewhere. When the part they are on goes, a message says how many tabs
  moved or went.
- **A linked fillet stays on its corners** through every edit of its source, and keeps its tabs. When a corner goes, it goes on with the others.
- **Layers and Objects are two lists.** Click a layer to select what is on it; drag in Objects to move shapes into or out of a group.
- **A click takes the outline you touch**, no longer the empty inside of a shape. In Operations it takes the whole group, but one shape of an
  imported drawing.
- **One list of warnings.** *Checks* in the header counts every warning and opens the list. Each one names the operation, says what to do
  and leads to the setting. Export asks about them first, and they no longer move the drawing.
- **Several sheets in one project.** *+ Sheet* puts another board beside the first, with its own size, material, zero and clamps. A part is
  cut from the sheet it lies on, and each sheet gets its own G-code file.
- **Nest fills several sheets** and can add as many as the parts need. A sheet that is cut already can be locked for it.
- **Export is now Preview**, with the operations on the left and a *Job summary* on the right. *Export G-code…* is one button, in the header.
- **Every design tool opens in the side panel**, no longer over the drawing.
- **After an import** a message says what came in and how large it is, with the likely next steps as buttons.
- **A tool you add from an operation's tool list** is chosen for that operation when you come back.
- **Drag an operation by its whole row** to change the order.
- **Dialogs work alike:** *Cancel* and the main button at the bottom right, Enter for the main button, Esc for the window in front.
- **A blocked action says why.**
- **Z0 is on the bed in a new project**, no longer on top of the stock. If you set Z0 on the stock by mistake, the tool stays in the air
  instead of cutting into the bed. Projects you open keep their own Z zero.
- **Inlays close now.** The plug wedges on the walls of its pocket, also in corners and narrow parts. Cut both halves again: a new plug
  does not fit a pocket cut with 0.9.1. *Room under plug* replaces the glue gap.
- **Inlays cut faster**, with fewer lifts and a *V-bit pass* depth of their own.
- **V-carving calculates faster**, for text most of all.
- **New inlay warnings:** a plug that does not fit its pocket, one that is too close to it, and a rounded tip that leaves a gap.
- **Holding tabs no longer leave burn marks.** The tool ramps over them instead of stopping. Tabs keep their width and get sloping sides.
- **No more creeping down after a tool change:** the tool goes down at rapid to the safe height.
- **Parking height:** set how high the tool goes at the end of a program, in *File → Machines…*.
- **TX-35:** your own *Start code* and *End code*.
- **Opening a project with tools you do not have** asks which of your own tools take their place, in all operations at once. What is in
  your tool rack is suggested first. Undo puts the project's tools back.
- **One file per tool or operation** is not saved when a file would hit a clamp or leave the machine's travel where the whole job does not.
- **The cutting length** of an operation's second and corner tools is checked too.
- **A part cut out by separate open lines** gets the warning that it comes loose too.
- **Tool rack:** each slot can have a *Note*, for example for its collet, and can be an *Empty slot*.
- **Safer *Suggest for <material>*:** shallower passes with wide, long, tapered and profile cutters, lower feeds for fine tapered bits,
  and never a higher spindle speed than a large cutter's own. It now also sets the pass of V-bits.
- **Changing the tool** of an operation resets its custom feeds, and a pass that is too deep for the new tool.
- **Corner relief with a *Corners* tool:** that tool now cuts the dogbones or T-bones, sized to its own diameter.
- **Hidden corner relief:** *T-bone, short wall* cuts the notch into the side of a tenon, so the joint hides it.
- **Welcome to PatioCNC.** Explore an engraved sample in 3D, set up your machine, open a project or start with a blank drawing. Review the settings before applying them.
- **The setup assistant** never replaces machines or tools you already have, and waits when you start PatioCNC by opening a project.
- **A slow or missing network folder no longer freezes the window.**
- **Click a toolpath** to select its operation.
- **Space + drag moves the view**, in the drawing and in 3D. On a Mac, two fingers move it and a pinch zooms, and a project opens from Finder.
- **A path you are still drawing is kept** when you close the app or open another project: it becomes a shape, and you are asked to save.
- **Fixed for GRBL:** the notes at the top of a program with a tool change could stop it with an error or a feed hold. Warnings there are now
  in capitals. In pause messages, tool names and comments, `!` is left out and `~` becomes `-`.
- **Tracing noisy pictures:** *Blur*, *Smoothing* and *Simplify* clean up scans. *Smart cleanup* makes circles round and edges straight.
- **Fixed for large transparent pictures:** no dark edge or groove any more around the picture when you trace it or make a relief of it.
- **Fixed:** a new operation no longer misses its holding tabs after one with tabs placed by hand, *Save as* no longer replaces another
  project without asking, `Ctrl+S` works while you type in a field, windows can be moved by their header again, zooming in stops at the
  stock, Windows shows the PatioCNC icon (unpin and pin it again), copying an inlay no longer cuts too many plugs, and the copies of a live
  array stay on the drawing while you change it.

## 0.9.1

The first release under the name PatioCNC. [All changes in detail](https://github.com/JelmerV/PatioCNC/releases/tag/v0.9.1).

**This is a preview of 0.10.0. Before you use it:**

- **Projects may not carry over** to 0.10.0, nor the tools, machines and settings you save in the app. PutiaCNC projects will still open.
- **Do an air cut first**, then scrap. Not every post, machine and operation has been tried on a machine.
- **Windows and macOS warn about the app**, because it is not signed. Check that the file came from the releases page. On Windows, choose
  *More info*, then *Run anyway*. On a Mac, choose *Open Anyway* under *System Settings → Privacy & Security*.

### New

- **Curves stay curves**, from drawing or SVG and DXF import to the cut. The *Path tool* draws them and *Edit points* changes them.
- **PDF import.**
- **Bore** mills round holes to size, and **Chamfer** breaks an edge with a V-bit.
- **Fit joints** fits a flat-pack design to the thickness of your sheet.
- **Parts:** draw a shape once and place it many times. An edit or operation on one applies to all.
- **Operations by layer:** an operation can cut everything on a layer.
- **Generated shapes can be edited again:** boxes, text along a shape, and reliefs made from shapes.
- **Join paths** and **Mirror-copy**, and the same snapping and modifier keys in every drawing tool.
- **Stroke carving:** flip a path, and see the paths before they are cut.
- **A new look**, and complete French, Spanish, Dutch and German.
- **More projects in the gallery**, among them a star map, an iris box, a clamp rack and a bird feeder.
- **Machine catalogue:** the TX-35 ATC and the Shapeoko 3, 4 and Pro.
- **Back up and restore the app setup.** Your PutiaCNC files and setup come along.
- **Command line:** `patio-gcode inspect` and `validate` give a project's contents and problems as JSON.

### Changed

- **Climb and Conventional were swapped** in most operations and are now right. Existing projects cut the other way round: generate their
  programs again, and choose *Conventional* for the old direction.
- **Each pocket is finished before the next**, and parts are cut row by row, holes before outlines.
- **Adaptive clearing** no longer starts with a slot in the full width. It takes longer.
- **More warnings:** parts that come loose, tabs that are cut away, parts too close together, and the tool holder against the stock.
- **The 3D preview** shows the real tool, with smoother walls and quicker zooming.
- **An inlay on a live array** no longer exports until you flatten the array.

### Fixed

- **Too deep or too fast:** 3D reliefs, finishing passes, ramps, lead-ins and passes over tabs could cut deeper than the pass depth or go
  down faster than the plunge feed.
- **Tabs survive the finishing pass.** They could be cut away, so that the part came loose.
- **Clearing leaves no wood standing** with a wide stepover or in very large pockets.
- **Tool changes and pauses:** the tool lifts first, and the program names the tool to put in.
- **Pause afterwards** now also works after an inlay or a 3D relief.

## Earlier versions

0.8.0: [docs/changelog-0.8.md](docs/changelog-0.8.md).

0.7.6 and before are upstream PutiaCNC's releases: see [github.com/tonyrh/putiacnc](https://github.com/tonyrh/putiacnc/releases).
