# Workspace sprint: validation

The closing record of the workspace sprint, December 2026. The baseline is the audit before it (U0, at `12234c4`). The numbers after
it are of the build of `da60b4b2`, which holds `main` up to `73824d09` (#369). What changed after that build is texts, one count and
the colour of a sign.

## The eight flows

Driven by an agent in the real program at 1354 × 640 with real pointer and key events (`xdotool` on a virtual X screen), after a fresh
setup assistant. A stand-in answered the system's file window. "Wrong" are turns that did not move the task on; their clicks are left
out of the other columns, as in the audit. Stage switches are those made by hand; the program itself goes to Operations when an
operation is added from Design, and to Preview at *Export G-code…*.

| Flow | Clicks before → after | Keys / characters | Stage switches | Scrolls | Wrong |
|---|---|---|---|---|---|
| F1 first run → export of a sample | 13 → 10 | 3 → 1, and the path | 2 → 0 | 4 → 1 | 0 → 0 |
| F2 a sign from scratch | 35 → 39, 1 drag each | 19 / ~86 → 8 / 22, and the path | 2 → 1 | 1 → 0 | 2 → 2 |
| F3 a messy DXF → export | 41 and 10 hovers → 22 | 14 / 6 → 2 / 3, and the path | 2 → 0 | 7 → 1 | 5 → 0 |
| F4 warnings → export | 3 → 3 to the question, 5 to the file | 1 → 1, and the path | 2 → 0 | 1 → 0 | 0 → 0 |
| F5 last of ten operations to the top | 1 drag → 1 drag | 0 | 0 | 0 → 1 | 0 → 1 |
| F5 one depth on four operations | 6 → 5 | 1 field | 0 | 2 → 0 | 0 |
| F5 save a preset | 3 → 2 | 0 | 0 | 0 | 0 |
| F6 stock thickness | 2 → 2 | 2 / 2 → 1 / 2 | 1 → 0 | 0 | 0 |
| F6 another cutter | 2 → 3 | 1 → 0 | 1 → 0 | 0 | 0 |
| F6 a machine that is not in the list | 9 → 10 | 2 / 6 → 0 | 1 → 0 | 3 → 0 | 1 → 0 |
| F7 offset by 3 mm | 5 → 5 | 1 / 1 | 0 | 0 | 1 with the array → 1 |
| F7 an array | 4 → 6 | 1 / 1 | 0 | 0 | 1 with the offset → 0 |
| F8 a 5 mm cutter from the tool list | 9 → 9 | ~24 → 23 characters | 0 | 2 → 0 | 1 → 1 |

What went up, and why:

- **F2, four clicks.** Two lead from the list of warnings to the holding tabs, which used to be scrolled to; one is *Export anyway*,
  asked because two cuts go deeper than three times the cutter while its cutting length is not set. Keys fell by more than clicks rose.
- **F4.** The two clicks after the question are *Export anyway* and *Export…*; the audit does not say whether it counted them.
- **F5, a scroll and a wrong turn.** Nine rows of ten are whole at this height, so the last one is scrolled to. A row is dragged by its
  left edge, which shows only on hover; dragging its name does nothing.
- **F6, one click each.** The operation is clicked first, because its form is no longer always open. The machine came from the
  catalogue instead of being typed. A machine that is in the list takes 3.
- **F7, two clicks.** *Array and copy* is behind `⋯` at this width, and *Close* is counted.
- **F7, the wrong turn.** The audit counted one for the offset and the array together. The one of now is another: the first click was
  inside a cut outline, which does not select it; a click on its line does.

The DXF of F3 was made again from its description in the audit (a double line, a double hole, an outline with a 0.3 mm gap, three
layers), so that row compares the same task and not the same file. F1 and F2 are **not timed**: only a person can say how long they take.

## Layout targets

| Target | Result |
|---|---|
| Change stock, cutter or machine without leaving the stage (F6) | Met |
| The findings of a job in one place (F4) | Met: one list; the header, the rows, the summary and the review count |
| One control to export on screen | Met, at every width |
| One shape selected at 1354 × 640 leaves the drawing 650 points wide, with nothing over it | Met: 690 |
| A tool does not hide what it works on (F7) | Met by the eight tools in the inspector. Array, Tile fill, Surface and Relief from shapes still open over the drawing |

## Duplicates

| Was there more than once | Now only | Kept so by |
|---|---|---|
| Undo and Redo | Header | `undo_and_redo_are_buttons_of_the_header_only` |
| *Export G-code…* | Header | `export_is_one_button_at_every_width_and_is_filled_in_preview` |
| The operation list | Navigator | `preview_has_the_operation_list_on_the_left_only` |
| Creating an operation | *+ Add operation* | `the_gallery_and_the_total_time_are_on_screen_once` |
| What the toolpath checks find | The Checks list | `a_finding_is_said_once_and_only_in_the_list` |
| Stock and zero | The job card, which opens Job setup | `the_job_card_opens_job_setup_and_keeps_the_replay` |
| Hints and the number selected | Status bar and context bar | `no_hint_text_is_drawn_inside_the_canvas` |
| The total time | Status bar | `the_gallery_and_the_total_time_are_on_screen_once` |

## Pictures

- `scripts/shot-sweep.py`, every state, light and dark: 306 pictures at 1354 × 640, 1500 × 900 and 1920 × 985, and 232 at 960 × 640
  and 680 × 640. It found no problem (a wrong size, an empty window, a missing panel). The pictures that differ from those taken before
  U4a are the ones meant to: Preview, the export review, the Checks count, the stage's name, and the notes of a tool rack from `main`.
- 84 pictures of seven states (a selected shape, Job setup, an operation, Preview, the Checks list, Box, the export review) in twelve
  combinations of 1354 × 640, 1354 × 820 and 1920 × 985, text at 1, 1.25 and 1.5, light and dark, English, Italian, German and the
  pseudo-language, mm, decimal and fractional inch. Each value occurs; not every combination does. They showed one fault, now fixed:
  *+ Add operation* was cut in Italian at 1.5 and in the pseudo-language at 1.25.
- Looked at by eye: contact sheets of the 84, and of the changed and the new states of the sweep.

## Not checked by anyone yet

An agent cannot do these, and nothing here stands in for them:

- a person timing F1 and F2, and a newcomer trying the program without help;
- a real machine: no program of this sprint was run, not in the air and not in wood. Previews and checks are calculations;
- Windows, a screen of high density, the desktop's own file window, and dragging a file onto the program;
- a screen reader.
