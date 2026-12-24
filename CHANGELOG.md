# Changelog

PatioCNC's releases, newest first. Up to 0.8.0 this fork was called PutiaCNC, after upstream: PutiaCNC is by tonyrh ([github.com/tonyrh/putiacnc](https://github.com/tonyrh/putiacnc)); this
fork adds machine-bound post processors and tool changer support on top of upstream's 0.7.6. GPL-3.0-or-later.

## Unreleased

- **Z0 is on the bed in a new project**, not on the top of the stock, also in the sample projects and the gallery. If you set Z0 on
  the stock by mistake, the tool now stays in the air instead of cutting into the bed. Depths count from the thickness in Job setup,
  so measure the stock. *Z zero* in Job setup changes it back. Projects you open keep their own Z zero.
  An inlay plug's own piece follows when you change *Z zero*, and a warning tells you when the files of a job have different ones.
  The label over the 3D preview now also counts Z from the work zero, as the G-code does.
- **The tool no longer creeps down after a tool change.** On a machine that changes its own tools (the Mach3 / LinuxCNC post), a V-bit
  went down at its plunge rate all the way from the tool changer's height. Every program now moves across first, then goes down at
  rapid to the safe Z, and only plunges from there. That first move now always gives both X and Y, also when only one of them changes.
- **Parking height of its own** (*File → Machines…*, below *Safe Z*): how far above the stock the tool goes up at the end of the
  program, with every post. Moves between cuts stay at the safe Z.
- **The TX-35 post has *Start code* and *End code***, as the built-in posts do, for lines such as raising the spindle cylinder and the
  dust cover at the end. Both are empty.
- **Click a toolpath to select its operation** in the Operations step, as a click on its row in the list does.
- **Windows can be moved by their header again**, such as *Offset* and *Tile Fill*.
- **Zooming in stops at the stock.** The view no longer goes through the material into a black screen, also when you orbit close to it.
- **Pocket with a *Corners* tool and corner relief:** the Corners tool now cuts the dogbones or T-bones, sized to its own diameter,
  and the main tool only clears the pocket. Before, the main tool cut them and the small tool then went round corners that were
  already open.
- **Windows installer:** PatioCNC now shows its own icon in the Start menu and on the taskbar. If you pinned it before, unpin it and
  pin it again.
- **Inlay V-bit passes:** *V-bit pass* under *Depth* sets how deep the V-bit of an inlay goes per pass, up to the bit's own pass
  depth. The end mill's setting is now called *Flat pass*.
- **Inlays spend less time in the air:** the V-bit cuts one outline to its full depth before the next, takes the nearest corner next,
  stays down between the rings of a floor it clears, and comes down at rapid to 0.5 mm above the wood. Not cut on a machine yet: do an
  air cut first.

### Changed: inlays that close

An inlay's plug used to stop above the surface, with open gaps, at every square corner, on narrow strokes and where the plug had a small
hole. The pocket and the plug are now cut to the same sloped wall everywhere, and the plug wedges on it. Worked out and simulated
([inlay fit](docs/engineering/inlay-fit.md)), not yet cut in wood: try the scrap test on that page first.

- **The plug seats on its walls**, with room under it for glue. *Room under plug* (0.3 mm) replaces the sideways glue gap. The
  plug's slope runs on 1 mm above the surface: tap it home, and plane or sand its back flush when the glue is dry.
- **Corners and narrow parts:** the V-bit goes into every inside corner, and along strokes too narrow for the full depth.
- **Floor the end mill cannot reach** (a narrow stroke, round a post) is cleared by the V-bit. This takes longer; a note says a
  thinner end mill is faster.
- **Holes in a plug** are cleared: by the end mill where it fits, by the V-bit elsewhere.
- **Pass depth:** the V-bit goes down in passes of its own pass depth, and no faster down than its plunge rate.
- **Rounded tips:** a V-bit with a tip radius no longer cuts the pocket wider than drawn. Where its round point cannot close a sharp
  corner or a narrow part, a warning gives the place, how far the plug stays up, the gap and the tip radius that would close it.
- **Two new warnings:** *Plug too close to its pocket*, when a wide end mill or V-bit would cut into the pocket beside the plug, and *Plug
  does not fit its pocket*, when the two have another V-bit or the plug is set deeper.
- **Projects with an inlay cut differently now.** A glue gap saved in a project is read as room under the plug; under 0.2 mm it gets a
  warning. Cut both halves again: a new plug does not fit a pocket cut with 0.9.1.

## 0.9.1

**This is a preview of 0.10.0. Before you use it:**

- **Projects may not carry over.** A project saved in 0.9.1 may not open in 0.10.0, so do not keep work in it that you cannot make
  again. The same goes for the tools, machines and settings you save in the app. PutiaCNC projects will still open.
- **Do an air cut first.** The toolpath fixes below, the change of *Climb* included, have not been tested on a machine yet. Run each
  program above the stock, then in scrap.
- **Windows and macOS warn about the app**, because it is not signed by a registered developer. Check that the file came from this
  releases page. On Windows, choose *More info*, then *Run anyway*. On a Mac, try to open the app once, then choose *Open Anyway*
  under *System Settings → Privacy & Security*.

The first release under the name PatioCNC. Curves are now kept as curves from drawing or import to the cut, the workspace has a
new layout, and there are two new operations (Bore and Chamfer), Fit joints and PDF import.

PatioCNC's G-code has been used for real cuts by the maintainer. That does not cover every post, machine and operation: where
a feature below says it has not been cut on a machine, run an air cut and a piece of scrap first, and check any program before
you trust it on your machine.

### Fixed: toolpaths that could break a bit or loosen a part

Found by a systematic search with an independent replay of the G-code. Nothing here has been cut on a machine: the first program
with such an operation deserves an air cut.

- **3D relief:** where the roughing did not go, the finishing and detail lines first go down in steps of the tool's own pass depth. A small
  ball no longer plunges to full depth in solid wood beside the model.
- **Tool changes and pauses:** after a tool change by hand or a pause the program lifts to the safe height before anything else, and
  the next move gives both X and Y.
- **Finishing pass:** a slot or neck that only the finishing pass fits in is cut in the depth passes, no longer at full depth in one go.
- **Wide stepover** (over half the tool, as *Surface the stock* uses): no strip or corner is left standing between the rings.
- **Trochoidal clearing with *Ramp in*:** the way down is a spiral round the first loop instead of a ramp in the full width.
- **Tabs:** the first pass with tabs after a ramp no longer cuts up to twice the pass depth, and a tab that would fall in a corner
  moves to where its full width stands.
- **Part cut loose:** tabs placed by hand on one part no longer silence the warning for the other parts of the operation.
- **Marlin:** a pause text such as "STEP 2" can no longer be read as a waiting time, and a change to a pen asks to stop a spindle
  that is run by hand. The summary at the top no longer says "No tool change" for a program that stops for one.
- **One file per operation:** a file no longer says "same tool" when the file before it ended with its *Corners* tool.
- **Draw:** shapes that share an edge keep their fill.
- **3D relief:** the roughing's rapids stay above wood that its cutter only touches with its side.
- **Machines with tool length offsets:** an operation that draws nothing no longer blocks *One file per operation*.
- **Inches:** a place in a message, such as "at 42.2, 31.1 mm", has both numbers in inches.

### Changed: Climb climbs

***Direction* was the wrong way round** in profiles, along the walls of pockets and V-carves, in chamfers and around inlays: *Climb*, the
default, cut them conventionally, and *Conventional* climbed. Now *Climb* has the wood on the right of the tool as it goes along, with the
spindle turning clockwise (M3): clockwise round the outside of a part, counter-clockwise round the inside of a hole or a pocket. *Bore*
and the rings inside a pocket already did, and stay as they were. The loops of trochoidal clearing always climbed; they now follow the
setting too.

- **Programs of existing projects turn round.** A project keeps the setting it was saved with, so generate its program again and expect the
  other direction, with other places where the tool goes down.
- **Profile on the line** goes round a closed shape as round the outside of a part, whichever way it was drawn. The way it was drawn used
  to decide.
- Climb milling leaves a cleaner edge, but it pulls the tool forward into the wood. On a light machine, or one with play in its screws or
  belts, take the first cut in scrap, or choose *Conventional*, which cuts these the way *Climb* did before.

### Changed: warnings that were missing, and gentler cuts

- **Part cut loose** now also looks at the wood that is left when all cuts are done. It finds the part whose tab a neighbouring cut took
  away, stands on waste or is thinner than the wood under it, the part in a hole that is only held by scrap, and what stands in a pocket
  that goes through.
- **Cut in a loose part** goes by the part that the cut is in: a tab on that part is enough, also when another part of the profile has none.
- **Adaptive clearing** opens each area along the wall with small circles, so the tool no longer cuts a slot in its full
  width. That takes longer. A warning says where a pocket is too narrow for it.
- **Trochoidal clearing with Conventional** no longer cuts across the corners of islands (up to 0.5 mm), and with *Helical entry* it
  starts with a spiral instead of a straight plunge.
- **New warnings:** a cut that runs through another part's holding tab, parts too close together to be cut apart, the piece that comes
  loose inside an *Inside* or *On the line* profile, the tool holder against the stock, and a safe height of 0.
- **Outlines drawn twice** in the same place are cut once, with a note, also when they start at another point or go the other way round.
  An outline almost on top of another one gets a warning.
- **Tool changes** by hand name the tool: "Change tool to 3 mm: Downcut 3 mm, then touch off Z0 and resume".
- **V-bits with a flat point:** a note says how much wider the walls come out than drawn.
- **Arcs:** a polygon is never written as a circle, and a straight edge between two gentle bends stays straight. The straight pieces
  that become an arc lie within 0.03 mm of it, where that was 0.12 mm.
- **Corner reliefs** are opened by the depth passes too, no longer by the finishing pass alone at full depth. Corners sharper than 45°
  go without, with a note.

### Curves, exactly

- **Curve shapes.** A shape can now be made of lines, circular arcs and Bézier curves instead of many short lines. The new
  **Path tool** (B) draws one node by node: click for a corner, press and drag for a smooth node, O for an arc through three
  points. The Circle tool draws exact circles.
- **Edit points edits nodes and handles** on a curve shape: drag nodes and handles, add a node on a segment, delete nodes,
  *Make corner* and *Make smooth*, turn a segment into a line, an arc or a curve, reverse, open or close the shape, or turn it
  into a polyline (Modify → Curve).
- **SVG and DXF import keeps curves.** Lines, arcs, cubic and quadratic curves, DXF bulges and splines up to degree 3 become
  curve shapes; a DXF `CIRCLE` and an SVG `circle` become exact circles. What cannot be kept exactly is named in the import
  message with its distance. Untick *File → Preferences → Drawing import → Keep curves of SVG and DXF drawings* to import
  polylines as before.
- **Cut within the job accuracy.** Profile, Pocket, V-carve and the other operations cut a curve shape within the job accuracy
  (0.02 mm by default, 0.005 to 0.10 mm), measured on the written G-code in mm and inches. With *Arcs (G2/G3)* on, circular
  parts are written as exact arcs where the post supports them.
- **The other tools say what they do to a curve.** Move, turn, mirror, resize, duplicate, Align, Array, Nest, Parts, Fit joints
  and Clean up keep a curve a curve. Offset keeps a circle a circle; Combine, Fillet and chamfer, Trim and the offset of other
  curves make a polyline: the tool says so beforehand, the message bar names the shapes afterwards, and Undo brings the curves
  back.
- **File format 3.** A project that holds a curve shape is saved as format 3, which an older version does not open. Projects
  without curve shapes are written as before.
- **V-carve floors and walls are tighter.** Flat-depth V-carves and tipped V-bits stay within 0.02 mm of the wall, and narrow
  slivers of a flat floor get their own passes. Programs for such V-carves are longer and take a little longer to work out.

### Importing

- **PDF import**: File → Import vectors, or drop the file on the window. The first page comes in at its physical size; filled
  paths become closed outlines and strokes follow their centre lines. Convert text to outlines first; images, shading, clipping
  masks and layer visibility are not read, so check the contours before machining.

### Languages

- **French and Spanish are new, and Dutch and German are complete.** Every text of the interface is translated in the four;
  Dutch and German were partial before. Italian still shows
  some newer texts in English.

### The new name: PatioCNC

- **The program is now PatioCNC.** The window, the menus, the About window, the installers and the G-code it writes carry the new
  name: a program starts with `(PatioCNC - <post>)` and its summary says "written by PatioCNC". The binaries are `patiocnc`,
  `patio-gcode` and `patio-i18n`; the crates `patiocnc-core` and `patiocnc-gui`; the app id `io.github.jelmerv.patiocnc`; the
  environment variables `PATIOCNC_*` and `PATIO_*` (the `PUTIACNC_*` ones are no longer read). The repository moves to
  `JelmerV/patiocnc`; GitHub forwards the old address.
- **New file names and format tags**: projects save as `.patio` (`"app": "patio-cnc"`), machines export as `.patiomachine`,
  setup backups as `.patiobackup`, tool libraries as `"patio-cnc-tools"`.
- **Your PutiaCNC files still open.** A `.putia` or `.putiacnc` project opens as it did; Save then asks for a new `.patio` name and
  never writes over the old file. PutiaCNC tool libraries, exported machines, setup backups and recovery snapshots import too. Each
  is translated to the current format in one step when it is read; nothing is written in an old format.
- **The PutiaCNC setup comes along.** On its first start PatioCNC copies the machines, tool libraries, preferences, workspaces and
  recovery snapshots from PutiaCNC's folder (`~/.config/putiacnc`, `%APPDATA%\PutiaCNC` or
  `~/Library/Application Support/PutiaCNC`) into its own, says so in a banner, and leaves PutiaCNC's folder as it is. A pre-0.8
  `machines.json` is left out, as before.
- **Installers**: `patiocnc-<version>-x86_64.AppImage`, `PatioCNC-<version>-macos.dmg`, `PatioCNC-<version>-windows-x86_64.zip`
  and `.msi`. The Windows installer is a new product: it installs beside an installed PutiaCNC rather than replacing it, so remove
  PutiaCNC in *Apps & features* yourself. On Windows, Linux and macOS, `.patio` files open PatioCNC on a double-click and show a
  PatioCNC document icon (a page with the P) in the file browser once PatioCNC is installed; on Linux and macOS it also offers
  to open `.putia` and `.putiacnc` files.
- **A new icon and look of its own**: a geometric P with a jade accent on a petrol tile, in every size from 16 px (hand-hinted
  for the smallest sizes) to 512 px, on the window, in About, the installers, the menu entry and the website, which also gets
  the PatioCNC colours.
- **The app wears it too.** Calm neutral surfaces with petrol (light) or jade (dark) for the selection, the focus ring and the
  main button; Inter for the interface and IBM Plex Mono for G-code, both built in; the mark in the header bar, About and the
  Setup welcome. Text and outlines meet the WCAG contrast levels in both themes (warning and secondary text are darker than
  before). *Preferences → Appearance* has *Colours: PatioCNC / Desktop* (the desktop's accent on grey, the look before) and
  *Use desktop fonts*.
- **Clearer controls.** Every text field shows a focus ring while you type in it, and keyboard focus on other controls is drawn in
  the same colour. Text on the accent (the main button, the selection, a chosen option) is readable at 4.5:1 in every mode,
  including *Colours: Desktop*: a light desktop accent is darkened a little, or gets dark text. Disabled icons are greyed like
  disabled text. Buttons, icons and text follow one set of sizes, and a larger UI font makes the side panels, the number fields
  and the operation cards larger with it.
- **A quieter workspace.** The panels and the window are neutral greys in both themes, and petrol or jade appears only where it
  means something: the main action, the selection, the focus ring, the chosen tool and workspace. Buttons, cards and toolbars
  lose their outlines (fields, check boxes and radio buttons keep theirs), and the floating toolbars over the drawing are lighter.
  An operation card has a neutral header with the operation's colour as a stripe on its left edge; the selected card is tinted
  and outlined in the accent. The default operation colours are softer and stay apart from each other and readable on the
  stock, and the default stock in the 2D drawing is a light sand instead of brown. Colours you gave a layer, the 3D materials and
  the G-code are unchanged.
- **The sample projects say PatioCNC.** The name plate engraves "PatioCNC"; the oval sign carries "PatioCNC", "design and CAM"
  and "free open source software" in Inter.

### Designing and editing

- **Join paths** (Modify menu): the selected open paths whose ends meet become one path, so an operation cuts them in one go, for
  example a curve and its mirrored copy as one flute. Curves stay curves. When it cannot join, the greyed-out command says why.
- **Fit joints** (Modify menu): a flat-pack design drawn for one sheet thickness (a laser box, an egg-crate, tab-and-slot
  furniture) fitted to the sheet you cut it from. Select its closed shapes: the window says what it found ("3 mm design: 24
  finger edges, 4 slots") and fits the finger edges, slots, tabs, notches and mortises to the stock, or to a thickness you
  type, with a fit (press, snug, slip, loose, or your own clearance); single joints can be switched off or given their own
  fit. OK makes the shapes a fitted set that keeps the design as drawn, so it follows the stock's thickness from then on
  and can be opened again to change its settings; an imported drawing keeps its name in the list. *View → Joints of fitted
  shapes* draws the joints of the selected set in a colour for each kind, and hovering one tells its size, what the fit
  does to it and what it joins. Detection and fitting are ported from [slotfit](https://github.com/JelmerV/slotfit).
- **Modifier keys while dragging**, as in LightBurn, PowerPoint and Figma: hold `Shift` to move the selection (or a point in the
  node editor) only horizontally, vertically or at 45° from where the drag started, and hold `Alt` or `Ctrl` (`Cmd` on a Mac) to move
  it freely, without the grid, object snap or alignment guides. Turning with the rotate handles still steps by 15° with `Shift`. On a
  resize handle, where `Shift` keeps proportions and `Alt` resizes from the centre, `Ctrl` turns snapping off. Help → Keyboard
  shortcuts lists them, and the hint line at the bottom of the drawing names the keys while a drag is under way.
- **Snapping is the same in every drawing tool.** The bolt circle, grid of points, polygon, star, circle, rectangle, ellipse, drill
  point, line, text start and Measure all take `Alt` or `Ctrl` (`Cmd`) to place off the grid and the shapes; rectangles and ellipses
  keep `Alt` for drawing from the centre, so there `Ctrl` turns snapping off. `Shift` now points the first hole of a bolt circle, the
  first corner of a polygon or star and a circle's radius horizontally, vertically or at 45° (before, `Shift` pointed a bolt circle
  or polygon straight up while the radius still came from the snapped pointer, so the first hole was not where the snap marker was);
  it keeps the next segment of a line at those angles, and makes the footprint of a grid of points square. The preview, the size
  readout, the coordinates and the shape made come from one reading of the drag, the start snaps with the keys held when the button
  went down, and the release position and keys make the shape. The snap marker shows only a snap point that is used: none while
  `Alt` or `Ctrl` is held, none for a resize corner or a square shape that misses it, none while hovering in the node editor. The
  alignment guides disappear while the selection is moved freely. Hidden shapes are no longer snapped to; the shapes of placed Parts
  are. A node, a resize, a clamp, the model, the backdrop and the pivot also follow the release position, and the pivot, clamps, model
  and backdrop move in a straight line with `Shift`.
- **Mirror-copy** (Modify → Mirror, the right-click menu and the command palette): a mirrored copy of the selection placed beside it
  (left to right) or above it (top to bottom), at the Array tool's spacing. The copy keeps its operations, layer, manual tabs and start
  points, and becomes the selection. A mirrored copy of a text is plain shapes, since its letters read backwards.
- **Linked Parts, in the core**: a project can hold Parts (shapes defined once) and instances that place them, moved, turned,
  mirrored, skipped or hidden, also inside a live array. They are cut exactly as their shapes would be, and drawn as live copies.
- **Parts in the Design step**:
  - Select shapes and press `Ctrl+Shift+P` (Edit → Make part) to make them a Part. An imported drawing has *Convert to Part* on
    its card.
  - Instances are moved, turned, mirrored, mirror-copied, duplicated, aligned, nested and arrayed in a grid like shapes.
  - Double-click an instance to edit its Part in place. The other placements follow each change live. Done or `Esc` applies
    the edit to every instance as one undo step.
  - The object list becomes *Objects & Parts*: each Part with its instances, and a scissors toggle to leave one out of the cut
    (*Skip cutting*).
  - *Make unique* gives an instance its own copy of the Part. *Break into shapes* turns it back into plain shapes.
- **Parts in the Operations step**:
  - A click on a placed Part picks its feature, the Part's shape on every instance at once ("Part feature · 3 instances").
  - Adding an operation, editing an operation's shapes, dragging the start point and placing manual tabs then apply to every
    instance, mirrored and turned ones included.
  - The operation cards count every placement ("4 shapes").
  - Deleting an instance says what each operation keeps.
  - With *Arrange* on, a click picks the whole instance.
- **Operations by layer**: an operation can cut whole layers (Edit shapes… → *Cut whole layers* on its card). Everything on a ticked
  layer is cut, also what is drawn on it later, Part shapes and hidden layers included, and a shape that is also linked by hand is
  cut once. The Layers list says which operations cut each layer.
- **A box remembers its settings.** The plates of a box made with Generate → Box are one group that keeps the settings it was made
  with. Select a plate and open the Box window again to edit the box: OK makes it again with the new sizes, dividers or lid, each
  plate where it stands (also one you moved, turned or mirrored), as one step to undo. A new plate goes to the right of the box,
  clear of what is drawn there, and a note says so when larger plates came to lie over one another. With *Follow the stock's
  thickness* (on by default) a new stock thickness makes the box again for it, its outside cut's depth too. A plate you changed
  by hand leaves the box and keeps its outline.
- **Text along a shape follows the shape.** A text set along a shape remembers that shape: move, resize or edit the shape and the
  letters are laid along it again in the same step, also inside a Part. Letters you moved or edited yourself stay as they are; a
  note says the text no longer follows, and one says so when the text's font is not on this computer.
- **A relief from shapes keeps its recipe.** It remembers the shapes and settings it was built from. *Edit…* in its card (or the
  Relief from shapes window with nothing selected) shows them, and OK builds it again. When its shapes change, the card says
  the relief is out of date and offers *Rebuild* (worked out in the background, back at the shapes' place and at full size) or
  *Keep as is*. Export waits while a 3D relief operation would carve an out-of-date relief, in the app and in `patio-gcode`.

- **Typed positions, lengths and radii on the canvas are in the unit you work in.** In inches the fields beside the pointer read
  millimetres; they now read inches, also as a fraction or with a unit typed after the number.
  A value that cannot be read is no longer taken for an empty field: Enter adds nothing and goes back to it.

### Operations

- **A pocket is finished before the next one starts.** With several pockets in one operation the tool changed pocket after every
  depth pass; it now cuts each to its full depth, finishing pass included, before it moves on. Inlays, cone tools and V-carve
  floors work the same way, and a deeper pass goes down fast through the air above the floor it left.
- **Parts are cut in rows, inside first.** A grid of parts, or of holes to drill, is cut row by row from the top of the sheet, each
  part's holes (to size) before its outline. *Profile on the line* now follows this too, and so do operations with more than 600
  contours, which were cut in order of size all over the sheet. Scattered shapes get a shorter route than nearest-first gave.
- **New check, *Cut in a loose part*:** an operation that cuts in a part after an earlier one has cut it free.
- **Bore (helical)**: a new operation that mills circles to size with a cutter smaller than the hole. The cutter spirals down
  inside the circle (3° by default, set under *Helix angle*, and never more than the pass depth in one turn), goes once round at
  the bottom and leaves by the centre. A hole wider than 1.9 cutter diameters is cleared at every depth pass with rings from
  the middle outwards, so no core is left to come loose at breakthrough. It takes a flat or bull nose end mill and cuts climb
  or conventional. Circles no wider than the cutter are left out with a note to use Drill; shapes that are not circles are left
  out too. With *Arcs (G2/G3)* on, the rings and the flat turns are written as arcs (two a turn with the built-in posts) and the
  helix as short lines; a post that declares helical arcs gets the helix as arcs with Z. With arcs off, or on a machine without
  them, everything is short lines within 0.01 mm of the circle. A project with a Bore operation is saved with the new type
  `"bore"`: an older version refuses that file as an unknown operation type. The paths are checked by replaying the written
  G-code against the hole's size; they have not been cut on a machine yet, so run an air cut and a piece of scrap first.
- **Chamfer**: a new operation that breaks the edge of a shape with a V-bit, engraving bit or tapered ball nose, on its outside
  (a part) or its inside (a hole, a cut-out, a pocket's rim). Set the chamfer's *Width* on the top face; its depth follows from
  the bit's angle. The tip runs offset away from the material and 1 mm deeper than the chamfer by default, so the flank of the
  bit cuts the edge rather than its tip; less where the bit's cone, its cutting length, the stock or a narrow shape leave no room
  (a note says why), and up to 2 mm under *Advanced options*. The card says how deep the tip goes and how far the bit reaches
  beyond the edge. A chamfer wider than the bit can cut, or a tool that is not a cone, is refused. A project with a Chamfer is
  saved with the new type `"chamfer"` and the keys `side` and `overrun`: an older version refuses that file as an unknown
  operation type. Checked by replaying the written G-code into a simulated stock; not yet cut on a machine, so run an air cut
  and a piece of scrap first.
- **Stroke carving: flip a path, and see it before it is cut.** *Flip selected paths* lets a taper come in at the other end of the
  paths you select, so grooves drawn back and forth can all run out on the same side. The drawing marks the end each path comes in
  at, and shows the line a side-to-side pattern weaves at once, also before the toolpath is ready or with the toolpaths hidden
  (*View → Stroke carving paths*). An older version opens a project with flipped paths and cuts them unflipped.
- **Paths joined by Trim or Clean up keep their direction.** An open path made of several runs the way the first of them ran. It
  used to be turned round, which put the *In* taper of a stroke carving at the wrong end.
- **New sample project, *Fluted column*:** seven grooves that run out at the capital, two woven bands and the column cut free.
- **New warnings about the order of the cuts.** A profile that cuts a part completely free (through the stock, no holding tabs)
  is always a warning: leave tabs or a thin skin. A Chamfer warns when it runs after the profile that cuts its part loose, before
  the cut that clears the side it reaches into, or when no earlier cut clears that side as deep as its tip goes.
  With *Cut through* on they go by the depth that is cut, not by the number typed before.

### Gallery

- **A tidier gallery**: the smaller projects are now sorted into first cuts, useful things and one card for each technique, each
  with a picture of the finished piece. New: a honeycomb trivet, a desk tray, a house sign, a sunburst panel and a landscape relief of
  Crater Lake. The phone stand is a new design that goes together, the finger-joint box is a storage box of 220 × 145 × 75 mm with
  three compartments, and the cutting board is larger, with a shallow groove and small lettering in the corner. The new designs have
  not been cut yet. The name plate, the oval sign and the two small reliefs stay under Generate → Sample projects; the pen holder is
  gone.
- **A star map of any night, made on the website**: the gallery's new star map page draws the sky over a place at a date and time and
  gives it as a PatioCNC project and an SVG: brass pins for the brightest stars, the Moon as an inlay in its phase, the
  constellations and your own words. The same scripts run on the command line (`website/gallery/star-map/`).
- **An iris box**: a round box whose lid opens like an iris when you twist it, with wooden blades that slide side by side. Its page
  moves the lid, takes your own size and wood, and gives every sheet as a PatioCNC project and an SVG (`website/gallery/iris-box/`).
  A small fit test comes with it, to find the right play on a scrap first.
- **A clamp rack** for the clamps you have: a free-standing plywood rack on casters, held together with wedges. List your clamps on
  its page, and the rack takes its height, its base and every slot from them. It gives each 2400 × 1200 mm sheet (or your own size)
  as a PatioCNC project and an SVG (`website/gallery/clamp-rack/`). It has not been built yet.
- **A robin feeder**: a hanging bird feeder shaped like a robin, with wings of carved feathers for a roof and no screws. All six parts
  come from one side of one 800 × 400 mm board, in one project (`website/gallery/robin-feeder.patio`). Its breast is a pocket for an
  inlay of red wood, or for paint. It has not been built yet.
- **A router bit holder and a collet holder** in the gallery: a rack from one 18 mm board for the bench or the tool wall. Each hole
  size is a live array, so the number and the diameter of the holes change in one place.

### 3D preview

- **The tool in use is drawn in its real shape** at the place the replay is: the cutter with its flutes, the shank and, when its
  size is known, the holder. The part inside the stock shows through faintly.
- **Zooming in stays quick.** Close to a pocket the picture took several times longer to draw than from far away; it now skips the
  open space over the pocket, smooths only edges and leaves out the moves that are off the picture. A busy toolpath is drawn from fewer points, which also makes playing it smoother.
- **Smoother walls, finer detail.** Walls cut by V-bits and ball noses no longer show small ripples, and long programs such as
  reliefs are simulated on several cores, with a finer grid in the same time.

### App setup backups

- **Export and import app setup** from File or Preferences. A `.patiobackup` carries settings, tool libraries, machines with their
  racks and custom posts, and remembered layouts. Import validates the file, stages the replacement and keeps a recovery copy of
  the previous setup, including pending edits. The open project retains its tools and machine.

### Machine catalogue

- **The TX-35 ATC is in the machine catalogue.** Pick it in the setup assistant or with *New machine → From the catalogue*: it
  comes with its own post, the post's settings and its safe Z, with no file to import. Its work area (2100 × 3100 × 200 mm) and
  rapid rate (25000 mm/min) are one TX-35's: change them if yours differs. Give your tools their slots in the *Tool rack* tab;
  the rack starts empty.

### Command line

- **A project's contents and problems as JSON.** `patio-gcode inspect` prints a project's shapes, operations, tools and problems for
  scripts and agents; `patio-gcode validate` also makes every program in memory, checks it, and exits with 3 when it finds an error.
  Neither changes the project or writes a file ([fields and exit codes](https://github.com/JelmerV/PatioCNC/blob/main/docs/reference/cli-json.md)).

### Changed

- **Two wrong warnings are gone.** A 3D relief or a photo no longer says that it has no shapes and that there is nothing to cut, and an
  inlay plug on its own piece of wood is no longer called a shape beyond the stock.
- **Holding tabs survive the finishing pass.** With *Finish* ticked on a profile, the finishing pass placed its tabs along its own
  path, from its own start, so they could fall between the tabs the depth passes left, and the part came loose. The tabs now go on
  the to-size path, the outline of the part, and every pass lifts over the same tabs. A depth-pass path too short for a tab no
  longer leaves the part without one while the preview shows a tab. Manual tabs stay where they were put when the spiral entry
  moves the start of a pass, and a pass that starts inside a tab no longer plunges to full depth there. Programs with tabs and a
  finishing pass, or with a manual tab over the start of a pass or manual tabs and the spiral entry, change; others are the same.
- **A lead-in over a holding tab no longer cuts down sideways into the stock.** With *Lead-in* and tabs on a profile, and a tab over
  the start of the path (one placed by hand there, or an automatic one with a finishing pass), every pass from the second one below
  the tab's top moved back to the start of the lead diagonally down, into stock that was not cut yet: up to several passes deep. It
  now moves back at the height of the tab's top. Only programs with a lead-in and a tab over the start change.
- **3D relief finishing goes down no faster than the plunge feed.** The finishing and detail lines ran at the cutting feed on every
  slope, so on a steep one the ball went down several times faster than its plunge feed. Such a move is now slowed, as V-carve and
  Flute already do; level and rising moves keep the cutting feed. The path is the same. The two relief samples take about 1 % and
  7 % longer.
- **Ramps and helical entries go down no faster than the plunge feed.** They ran at the cutting feed at every angle. A short,
  steep ramp (a 3 mm deep pass round a very small shape) went down at almost twice the plunge feed. Only programs with such steep
  entries change, and only in their feed.
- **Photo V-carve lines go down no faster than the plunge feed**, like 3D relief finishing above. Only the feed of the moves into
  darker parts changes, not the path. The photo portrait of the gallery takes 1.4 % longer; pictures with more sharp dark edges slow
  down more.
- **A pocket with very many rings is cleared to its middle, or refused.** Clearing stopped after 500 rings and left the rest uncut
  without a word: 49 × 49 mm in the middle of a 100 mm pocket with a 0.5 mm cutter at 10 % stepover. The same went for the Corners
  tool, an inlay's floor and the flat end mill of a V-carve. The limit is now 4000 rings, and what needs more is refused with the
  advice to raise the stepover. A V-carve with a ball nose in a very wide shape follows the same rule.
- **A pass depth of next to nothing is refused everywhere.** Pocket and Profile already refused more than 5000 passes. Now the
  Corners tool does too (it cut deeper per pass than you set), and so do an inlay's flat end mill, relief roughing and the
  finishing pass of the walls.
- **3D relief finishing leaves the top of the stock alone.** It ran along the light parts of a picture, and the margin around it,
  without cutting anything. The ball now goes straight across them, or lifts when that is quicker: a light picture with one dark
  spot takes a quarter of the time. What the ball would cut less than 0.03 mm deep stays, and uneven stock is no longer skimmed
  flat there: use *Surface the stock* first. A relief in which the ball does not reach below the top is not cut, and a note says
  so. (After PutiaCNC 0.7.7.)
- **Measure snaps to edges.** Where there is no corner, midpoint, centre or crossing within reach, a point lands on the nearest
  edge of a shape or of the stock, marked *Edge*. With Shift it lands where the horizontal or vertical line crosses the edge. The
  drawing tools do not snap to edges. (After PutiaCNC.)
- **Shapeoko 3, 4 and Pro in the machine catalogue**, eight sizes, each with the source of its figures. (After PutiaCNC 0.7.7.)
- **Inlay pocket, Inlay plug and 3D relief now stop when *Pause afterwards* is ticked.** These three operations showed the
  setting, and the setup sheet listed the pause, but the program never stopped after them. They now lift to their safe height,
  stop the spindle and wait with `M0` like every other operation. Only programs with a pause on one of these operations change.
- **Drill points a hole wider than the tool to Bore.** The note for such a hole now reads "use Bore to cut them to size" (it
  named Pocket or Profile inside before).
- **A corner relief is no longer reported as cutting past the design.** With *Corner relief* set to dogbone or T-bone on a Profile or a
  Pocket, the checks warned at the first corner, although the relief leaves the shape on purpose. A relief that reaches another
  part is still reported.
- **A project with an inlay on a live array no longer exports until the array is flattened** (Array → Flatten). A plug is made for
  one placement of its pocket, so the copies cannot share it. The same holds for an inlay on a Part placed more than once. The
  message names the operation and the way out.

## Earlier versions

0.8.0: [docs/changelog-0.8.md](docs/changelog-0.8.md).

0.7.6 and before are upstream PutiaCNC's releases: see [github.com/tonyrh/putiacnc](https://github.com/tonyrh/putiacnc/releases).
