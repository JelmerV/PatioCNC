# Reading usage bundles

People send usage bundles by hand (Help → *Usage data* → *Save bundle…*; see [usage data](../user/usage-data.md)). This page
says how the maintainer reads them. The design and the questions the reports answer are in the [usage plan](../plans/usage.md).

## Running the reports

```sh
cargo run --release --bin patio-gcode -- usage bundle-1.zip bundle-2.zip … --actions tests/data/usage/actions.txt
cargo run --release --bin patio-gcode -- usage *.zip --csv reports/     # one CSV file per report
```

- Bundles are joined by install id: two bundles from one install count as one install, and a day file sent in both is read
  once (the longer copy). A person with two computers is two installs.
- A session that ran past midnight is one session (its day files share the run id).
- `--actions` lists every action of the app, one name per line, so the actions nobody ran are listed too (with 0).
  `tests/data/usage/actions.txt` is that list for the current code; a GUI test keeps it up to date
  (`UPDATE_SNAPSHOTS=1 cargo test -p patiocnc-gui the_list_of_action_names`).
- A bundle written by a newer PatioCNC (a newer schema) is named in the overview and skipped, and so is a newer session
  inside an older bundle: nothing is guessed. A line that cannot be read is counted. A file that is not a usage bundle stops
  the command with its name and exit code 1.
- A session of an older schema is read by what that schema meant ([older traces](#older-traces)).
- Crash reports are counted in the overview, each once per install (every bundle carries every report still on the
  computer). Read them in the zip itself (`crash/`): they are the app's `crash-*.txt` files.

## The reports

| Report | Answers |
|---|---|
| overview | how many bundles, installs and sessions; how many ended cleanly; hours open and active; dropped events, unread lines, skipped schemas |
| sessions by version | which versions and platforms are in use |
| actions | what is used most, what is refused, how many installs use it, and what nobody ran |
| palette | searches that ended with no match or with Esc |
| steps | the share of time in Design, Operations and Export, and the time to the first export |
| edits | how many edits changed the project, did nothing (or were cancelled) or were refused; a drag or a typed value is one |
| undone within 5 s | actions people take back at once: the ones that surprise |
| errors and refusals | warnings and errors by the action that ran before them, refused edits by their reason (a refusal carries no action: refusals per action are the actions report's "refused" column) |
| performance by version and platform | generation p50/p95 and cache hits, frame p50/p95 (bin edges of the frame histogram) and slow frames |
| tools and tool windows | opened, applied and cancelled |
| interactions | clicks, drags, scrolls and zooms by part of the window |
| background jobs | how long each kind of job took, from its start until its worker finished, and how often a worker was lost |
| files | open, save and export times by format, and failures |
| crashes | by thread and place in the code |

Frame percentiles are the upper edge of the histogram bin they fall in (2, 4, 8, 16.7, 33.3, 50, 100, 250, 1000 ms; `>1000`
above). Bucketed counts (shapes, moves, sizes) are powers of ten, so no number identifies a project.

## Older traces

Schema 2 changed what some events mean. Sessions of schema 1 stay readable, and the reports keep apart what cannot be compared:

- **Job times.** In schema 1 a job's time ran until the app collected the result. A 3D preview made while the view was closed
  counted the time until someone opened it. Those times have rows of their own, *collected (schema 1)*: an upper bound, not the
  job's duration. From schema 2 on (*finished*) the time ends when the worker does.
- **Theme checks.** Schema 1 recorded every check of the desktop's theme (about 20 a minute). From schema 2 on only a lost one is
  recorded, so a `theme` row counts failures, not checks.
- **Edits.** Schema 1 recorded every frame of a drag or a held step arrow as an edit, so its edits are in a column of their own,
  *frames (schema 1)*, and its refusals count frames too. From schema 2 on an edit is one undo step (or one refusal or no-op).
  *Undone within 5 s* reads both alike: an edit that ends over a quarter of a second after an action takes the blame for the
  next undo, and in both schemas the last event of a drag is its end.

## Where the code is

`src/usage/report.rs` reads and joins the bundles (`load`) and builds the tables (`reports`); `src/bin/patio-gcode.rs` prints
them. The fixture of `tests/usage_report.rs` is the day files in `tests/data/usage/`, put into bundles by the test, with
every expected number counted by hand from those files: change a file there and recount.
