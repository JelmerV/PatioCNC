# Groups and layers: later

Open ideas and known limits from the [groups and layers sprint](groups-and-layers.md), GL1 to GL6. None of them is in the sprint or authorized; the [roadmap](../../ROADMAP.md) decides what comes next. Each was checked against the code on 24 December 2026. Take a line out when it is built.

## Editing in groups

- Edit points, curve nodes, segment kinds, and opening or closing a curve on a shape in a group without opening the group first, a fresh import included. Every frame of a drag would have to go through the adapter of the design tools, which needs a design of its own.
- Moving a placed text onto a shape in a group: the text would change groups while it is edited.
- Alignment guides that also work with groups; they look at loose shapes only.
- *Don't cut this group* for a group inside a group; it is there for groups on the drawing only.
- One row in Objects for a generated set in a group, such as a box, instead of a row per shape.
- A new custom tile in an open turned group follows the directions of the group, not those of the drawing.
- A selection box takes a group whose visible shapes are all locked when it also holds a hidden shape that is not locked. Moving it is then refused with the reason.
- Closing a turned group can move its outlines by up to 0.003 mm, also when only a lock was changed.

## Cutting order

- Flattening live arrays of loose shapes when the project has two of them can change the order without a note.
- A command built on `commands::derived` drops the note that the order changed; `commands::derived_noting` returns it.
- *Unlink* on a group with linked groups in it can change the order when shapes are cut between those of the inner group. It says so; the stored order cannot name one copy of a group inside a group.
- The stored order is not always the shortest list that gives the same order.
- `cut_order::keep_rest` finds the place of what is left again after every step that removes something: make its search faster.

## Tabs

- Tabs near other walls of a curved outline: `other_walls` compares every segment with every segment.
- Take the places of even tabs from the toolpath that is already on screen, instead of working them out again when a group is closed.
- Raise the limit of 200,000 points (`parts::even_tabs`), above which even tabs outside the open group are spread along the outlines instead of kept where they were cut.
- Tabs placed by hand that are no longer used stay in the file.
- A tab in a file with neither a shape nor a place still opens; it should be refused or taken out with a note.

## Linked inlays

- A turned plug counts as up to date within 0.004 mm of its settings, so a smaller change may not draw it again.
- The names of a plug's shapes after half a turn of the group and then a change of the pocket.

## Window

- *Fit* can leave shapes under a warning in a small window (1024 × 640).
- The card on an empty drawing can lie over a warning, and the pointer over a warning keeps the shape of the drawing under it.
- When a program is refused, list the shapes it is about. The reason in the status bar is cut short.
- *Array and copy* says that *Update* changes the live array and not the selection, also when the selection is that array.

## Speed

- Opening a project with 200 detailed grouped outlines with start points takes about 1 s longer than with loose ones.
- Ungrouping 500 groups among 2,500 loose shapes takes 1.9 s, against 0.5 s before the sprint.
- 500 grouped outlines in Operations, fitted to the view, draw 8 % slower than before the chosen operation was part of the cache; still faster than loose ones.
- With 2,500 of 5,000 circles in an open group each edit takes 65 ms, because the shapes around the group are worked out from the whole project written back (`PartEditCtx::around`).
- *Trim* and *Extend* under the pointer take 0.35 s per frame among 5,000 circles, loose or grouped: every segment is compared with every shape (`src/trim.rs`, as before the sprint).

## Machines and backups

- *Test post* writes mm for a machine without units, while an export follows the units in use.
- Restoring a PutiaCNC backup: name the machines that are left out before the restore, and also when all of them are.
- A machine list of version 1 in a PutiaCNC backup.

## Code and tests

- Take `make_part`, `make_unique` and `break_into_shapes` out of core. The window no longer calls them, tests do; *Break into shapes* also reports a changed order for a group that is not cut.
- Random tests with texts and generated sets in groups inside groups.
