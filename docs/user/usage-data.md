# Usage data

A release build of PatioCNC keeps a record of what you do in it and how long that takes, to help fix bugs and make the app
easier to use. It stays on your computer. PatioCNC has no code that sends it.

## What is recorded

- The actions you run and where you ran them from (menu, palette, shortcut, right-click menu, header).
- The workflow step, canvas tool, tool window, 3D view and palette as you change them, and whether a tool window was applied or
  closed.
- Clicks, double-clicks, drags, scrolls and zooms, with the part of the window they happened in (canvas, 3D view, header, side
  panels, toolbar, status bar, a window). Never the pointer's position and never a key you typed.
- Whether an edit changed the drawing, did nothing or was refused, and undo and redo. A drag, a held step arrow or a typed value
  is one edit.
- How long generation and background jobs took, and slow frames. The check of the desktop's theme, every few seconds, is recorded
  only when it fails.
- The kind of each message (information, warning, error), crashes by thread and code location, and the PatioCNC version, system,
  language, length unit, display scale and class of graphics driver.

File names, folders, drawings, text, tool names and G-code are never recorded.

## Where it is

The record is kept in the `usage` folder of the config folder (File → Preferences → *Open config folder*), one file per
day, written every few minutes and when the app closes. The last few minutes are not in the files until then. Files older than 90 days go, and the oldest go first when the folder would pass 50 MB.

The folder also holds `install-id`: a random number that lets the maintainer tell several bundles from the same install apart from
other people's. It is made on the first start and is not part of *Export app setup…*, so a setup you restore or hand to someone
else carries no id.

Development builds (`cargo run` without `--release`), tests and screenshot runs record nothing.

## Seeing it, sending it, deleting it

Help → *Usage data* lists the record line by line, newest first, so you can read what a bundle would hold.

- *Save bundle…* writes one zip with the record, the PatioCNC version and the crash reports of the config folder, where you choose.
  Send that file to the maintainer yourself, by mail or attached to an issue. The crash reports (`crash-*.txt`, also in the config
  folder) go in as they are: each holds the error message and where in the code it happened, and an error message can quote a
  piece of text the app was working on. Delete a report from the config folder before saving if you would rather not send it.
- *Delete…* deletes the record and the install id, and drops the events recorded and not yet written. What is recorded from then
  on gets a new id and starts a new session, so it cannot be joined to what was deleted. Crash reports are not deleted.

To stop recording, turn off *Record usage and performance on this computer* in File → Preferences → Privacy. What was recorded
until then stays until you delete it. The switch is part of *Export app setup…*: a setup you import sets it, and it takes effect
when PatioCNC starts again.
