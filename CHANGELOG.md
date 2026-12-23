# Changelog

PatioCNC's releases, newest first. Up to 0.8.0 this fork was called PutiaCNC, after upstream: PutiaCNC is by tonyrh ([github.com/tonyrh/putiacnc](https://github.com/tonyrh/putiacnc)); this
fork adds machine-bound post processors and tool changer support on top of upstream's 0.7.6. GPL-3.0-or-later.

## Unreleased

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

### Changed: warnings that were missing, and gentler cuts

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

## 0.9.1

The first release under the name PatioCNC. Curves are now kept as curves from drawing or import to the cut, the workspace has a
new layout, and there are two new operations (Bore and Chamfer), Fit joints and PDF import.

PatioCNC's G-code has been used for real cuts by the maintainer. That does not cover every post, machine and operation: where
a feature below says it has not been cut on a machine, run an air cut and a piece of scrap first, and check any program before
you trust it on your machine.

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
  Neither changes the project or writes a file ([fields and exit codes](docs/reference/cli-json.md)).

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

## 0.8.0

The G-code is now written by a post processor that belongs to the machine, machines with a tool changer get a tool rack, and
designing is quicker: shared geometry, named objects, presets and a review before export.

### Upgrading

- **Settings and machine lists of earlier versions are not carried over.** The first start shows the default machine and a note that
  names the old machine list (`machines.json` in the config folder), which is left as it is. Set your machines up again in
  File → Machines (the setup assistant and the machine catalogue help).
- **Old projects open** with their drawing, tools and operations, and a banner asks you to choose their machine again. Until you do,
  the project cannot be exported: its machine is not converted, and it is never guessed (an old project is not read as GRBL).
  On the command line, give the machine with `--machine <folder>`.
- **Back up your config folder** if you want to keep the old one (`~/.config/putiacnc` on Linux, `%APPDATA%\PutiaCNC` on Windows,
  `~/Library/Application Support/PutiaCNC` on a Mac).
- Machine files: a machine is now exported and imported as one `.putiamachine` file. The older `.json` machine files do not import.
- The app id is `io.github.jelmerv.putiacnc` (desktop file, icons, AppStream), so this fork installs beside an upstream PutiaCNC. The
  update check looks at this repository's releases only.

### Designing and editing

- **Shared geometry**: one outline can be used by several operations (a profile and a pocket on the same shape) without copies;
  the selection shows the operations that use it, with attach, detach and a jump to each. Deleting a shape first says which
  operations lose it, with "Detach from this operation" instead.
- **Names and an object list**: name outlines ("Outer edge", "Lettering"); find, select, hide and lock them in a list.
- **Operation presets**: save an operation's settings and cutter as a named preset and apply it to other shapes; an operation shows
  whether it still matches its preset, with reapply and update.
- **Seeing the cut while designing**: hovering a shape, an operation or a path highlights the others; cutting-direction arrows,
  start markers and labels from the generated moves; a profile's start point can be dragged along its outline; the operations an
  edit has made out of date are marked as updating.
- **Moving and ordering**: alignment guides and clear-gap measurements while moving; operations reordered by dragging; several
  operations edited at once ("Mixed" where they differ); precision number fields with units and calculations, Escape restores the
  value.
- **Finding things and undoing them**: a command palette (Ctrl+K); named undo steps ("Resize rectangle") with a preview of what undo
  changes; every greyed-out control says why it cannot be used.
- **Saving and exporting**: projects save as `.putia` (`.putiacnc` and `.json` projects still open) and no longer embed a copy of
  the G-code (use Export G-code to write `.nc` files; older projects with an embedded `gcode` key still open); a quiet save state
  and the age of the recovery copy; a comparison with the last saved version; each project reopens with the workspace it was left in;
  a review of the stock, zero, operations, tools, time and warnings before exporting.

### Post processors per machine

- Each machine picks the post that writes its G-code (File → Machines, the new **Post** tab): one of the built-ins (GRBL, grblHAL,
  FluidNC, Mach3 / LinuxCNC, Marlin), which are now post packages run by one engine, or a **post of its own**: a `post.toml` in the
  machine's folder with the controller's capabilities, number formats, words and a template per event
  ([docs/posts/authoring.md](docs/posts/authoring.md)).
- **Customise…** copies a built-in into the machine's folder to edit there; **Open folder** and **Reload** follow your edits; a line
  under the picker says what the post can do.
- **Properties**: line numbers, arcs, your start and end code, and any setting a post declares are the post's settings, set per
  machine on the Post tab as a form. A misspelled or wrong-typed setting stops the export with the reason.
- **Test post** shows the post's test program beside its file, with what the check found.
- A project carries its machine's post, so it writes the same G-code on any computer. When the project's copy differs from the
  installed machine's, the app asks which one to use.

### Tool rack

- The new **Tool rack** tab: which tool sits in which slot (`T`) and its length offset register (`H`). The program writes them, and the
  tool library shows each tool's slot. A slot two tools share, a tool in two slots, slot 0 or a tool missing from the library is shown
  at its row; two tools on one number, or a tool without a slot on a post that needs one, stops the export.

### The TX-35 tool changer

- `examples/machines/tx35/` is a ready machine folder for the TX-35 with its automatic tool changer: its own post, matching the
  G-code of its VCarve post, with safer tool changes (`M5` before every `M06`, `G43 H` after it, the first move across and then down,
  a park height). Import it with File → Import machine…. Its work area and rapid rate are placeholders, and it has not been tried on
  the machine yet: read its README before the first cut.

### Machines as files

- File → Export machine… writes a machine as a `.putiamachine` file (its folder as a zip, its own post included). File → Import
  machine… shows what the file holds before anything is imported (the machine, its post and whether it loads, its settings, its rack
  by tool name) and asks whether to replace a machine with the same id.

### Command line

- `putia-gcode project.json --machine <folder>` writes the project with the machine in that folder instead of its own copy.
- `putia-gcode --check-post <folder | post.toml | builtin:<name>>` lints a post and prints the test program it writes; a post that
  does not load prints the file, the line and the fix.

### Checks before export

- The G-code is read back on its own before a file is saved: every move must be the program's (the motion cross-check), and on a tool
  changer every change must be safe (the spindle stopped by one `M5`, a `G43` with the tool's `H` before the first Z move, X and Y
  before Z after the change). A failure is an error, and nothing is written.

### Also new

- The G-code tab and the 3D preview point at the same step: click a line and the preview goes there; play the preview and the line
  follows. It works for every post, also one without comments.

### Fixed

- Marlin: a requested dwell (a pen's rest) is written as `G4 P<milliseconds>`, which is how Marlin reads `P` (it waited a thousandth
  of the time before).
- Marlin: the summary at the top of the file and the split files' notes use `;` comments, as the rest of a Marlin file does.
- Marlin: the plug piece's file names the piece in its header ("Plug piece …"), not "Stock".

## Earlier versions

0.7.6 and before are upstream PutiaCNC's releases: see [github.com/tonyrh/putiacnc](https://github.com/tonyrh/putiacnc/releases).
