# Changes in 0.8.0

Moved here from the [changelog](../CHANGELOG.md), which has the later releases.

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
  ([docs/posts/authoring.md](posts/authoring.md)).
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
