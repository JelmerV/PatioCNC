# U0 human-validation kit

For the maintainer, to complete the parts of the [U0 audit](audit.md) that an agent cannot supply. It takes about an hour.
Run it on the baseline build (`main` at `12234c4`) now, and again on the U5 build with the same projects and the same window.

## Before you start

- Build: `cargo build -p patiocnc-gui` on the commit under test; note the commit, the OS, the screen size and its scaling.
- Use a fresh config folder so presets, recent files and the setup assistant behave as on a first run:
  `PATIOCNC_CONFIG_DIR=$(mktemp -d) target/debug/patiocnc` (on Windows set the variable to an empty folder).
- Window: 1354 × 640 for the timed runs, text scale 1 (the desktop default). If your screen cannot make that size, use the
  nearest and note it.
- Have a stopwatch and the [observation sheet](#observation-sheet) beside you. Count a wrong turn every time you click or
  open something that did not lead to the step you meant.

## F1 timing: first run to a first safe file

Start the clock when the program window appears with the setup assistant.

1. Go through the assistant: millimetres, pick a machine you own (or *Other*), keep the suggested tools.
2. Take the offered sample.
3. Find where you can see what will be cut, and where the program says what the machine will do and where zero is.
4. Make it an air cut (the sample's notes say how).
5. Export the G-code to a file. Stop the clock when the file is written.

Record: total time; time to step 3 (first view of the 3D result); wrong turns; whether you read "What this will do" to the end
without scrolling; and whether, before exporting, you could tell from the screen that every operation is an air cut.

## F2 timing: a sign from scratch

New project (Ctrl+N), close the assistant if it appears. Start the clock at the empty project.

1. Stock 250 × 120 × 18 mm, zero at the lower-left corner of the top.
2. A 230 × 100 mm rectangle with 10 mm corner radius, centred.
3. A line of text, about 25 mm high, centred on the sign.
4. Four drill points, 10 mm in from each corner of the rectangle.
5. Profile outside the rectangle, through, with tabs; Pocket the text 3 mm deep; Drill the points through.
6. Check it in 3D and read the estimated time.
7. Export the G-code. Stop the clock when the file is written.

Record: total time, wrong turns, stage switches, windows you dragged out of the way, and **the depth the Pocket had when it
was created** (before you changed it).

## Three unassisted beginner exercises

For a person who has never used PatioCNC and preferably never used CAM. Give them only the sentence in quotes and the
program on an empty project (fresh config folder, assistant completed by you with their machine). Do not help, hint or point.
If they are stuck for three minutes, ask "what are you looking for?", note the answer, and count the task as assisted.

1. **Engraved sign.** "Make a file that engraves the word WELCOME into the middle of this 200 × 150 mm board."
   Success: G-code exported, text inside the stock, an engraving or V-carve operation, depth less than the thickness.
2. **Check before cutting.** Open `docs/screenshot-projects/sign-mm.project.json`. "Before this goes to the machine, find out
   how long it takes, how deep it cuts at the deepest point, and where the machine's zero must be."
   Success: three correct answers (the estimated time the program shows, which depends on the machine; 18 mm; the lower-left
   corner of the stock top) and where each was found.
3. **Change late.** Same project. "The board you have is 12 mm thick, not 18. Make the file right for it."
   Success: stock thickness changed and every operation's depth checked against it, with the profile set to cut through 12 mm
   and not more than about 1 mm into the spoilboard; say which operations they checked and how.

## Observation sheet

One sheet per person per exercise. Fill in while watching; do not ask questions during the task.

| Field | Entry |
|---|---|
| Participant | Code, not name · first-cut / weekend maker / small-shop · CAM used before (none, which) |
| Build and window | Commit · OS · window size · text scale · language · units |
| Exercise | F1 / F2 / beginner 1 / 2 / 3 |
| Start and end time | |
| Completed | Unassisted / assisted (at which step) / not completed |
| First click for "where do I check the cut?" | Control clicked first |
| Wrong turns | One line each: where they went, what they wanted |
| Stage switches | Tally |
| Windows dragged out of the way | Tally |
| Scrolled to find a field | Which field |
| Said out loud | Short quotes about confusion, surprise or trust |
| Safety | Anything that would cut wrongly if run (depth, tool, zero, air cut forgotten, hidden-but-cut) |
| Confidence at the end | "How sure are you this will cut what you expect?" 1 (not) to 5 (fully), and why |

## Suggested success criteria for the comparison after U5

Compare the U5 run with this baseline, same projects, window and person where possible. The layout targets of the
[workspace plan](../../plans/workspace.md#validating-the-whole) still apply; these add the human side.

| Measure | Baseline (record now) | U5 target |
|---|---|---|
| F1 time to a written file | maintainer's time | not slower, or slower only with an accepted reason |
| F1 first click for "where do I check" | | the Preview stage or its tab |
| F2 time and wrong turns | maintainer's time and count | fewer wrong turns; time not worse by more than 10 % |
| F2 windows dragged | | 0 for hosted tools |
| F2 stage switches | 2 (agent count) | 2 or fewer |
| Beginner 1 unassisted completion | | at least 2 of 3 people |
| Beginner 2 correct answers without scrolling a panel | | all three found in the Job summary |
| Beginner 3: profile left too deep or too shallow | | 0 of 3 people |
| Unsafe-cut errors in any exercise | | 0 |
| Confidence score, median | | not lower |

A trade-off that misses one of these is recorded with its reason and the maintainer's acceptance, as the plan requires.
