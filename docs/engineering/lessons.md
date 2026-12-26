# Lessons from the sprints

What the CAM, verification, persistence, import, Chamfer and workspace sprints taught that the code and the plans do not say. Distilled on 22 December 2026 from the sprint logs, which were then removed from the tree; the full logs are in the
[archive](../README.md#history). "Open" means open when its log closed: check the code and the [roadmap](../../ROADMAP.md) before
relying on it. Decisions live in the plans, not here.

## CAM foundations and diagnostics

- Air cut (G1): an imported project lifts first to Z5 (operation rapid Z15, floor Z7 for a 3 mm depth); a constructed job with the in-memory dry-run override lifts first to Z15. Dropping the override makes an unflagged operation cut at Z-3. Inferring it from "all operations flagged" would change the first lift of saved projects. Removing the public override needs a caller migration decision.
- A dry run really cut stock: a relief with automatic depth (pyramid scaled to 12 mm, stored depth 1 mm) replayed to Z-2. Fix: apply the 2 mm air margin to the effective depth, not the stored one, and keep any greater existing lift.
- `air_lift` raises by 10 mm or by depth + 2 mm, so a through-cut's lowest air move is only 2 mm above the stock. The summary now says "at least 2 mm" (`the_air_cut_row_states_the_clearance_the_lowest_move_keeps`). A clamp 2 to 10 mm high can still be hit in an air run.
- Open for the checks owner: `checks::Kind::ZTravel` compares stock plus the ordinary safe height against travel and can miss the higher above-stock retract of an air or relief job. Verify real machine headroom independently.
- Stale marks compare operation ids, order and the prepare/plan fingerprints. The exact incoming XYZ is in the plan memo only, so an upstream edit can change downstream travel while that operation's own fingerprint stays current. Keep export tied to the current complete job.
- Replay and verification: bore can emit native split arcs while estimates use 0.01 mm chords, so compare signed sweep, pitch and endpoints, never move counts. A source map alone cannot prove geometry: the bore negative control reverses a G3 without changing endpoints or source map and must be rejected by read-back.
- Characterization tests are only worth keeping with negative controls. The A1 replay check was proven against three mutations: no depth cap (2.222 mm instead of 2), first clearing layer skipped (1 mm against a 0.6 mm limit), clearance padding removed (margin outside 0.040 +/- 0.004 mm).
- R4.1 handoff, substance: extend `GenError` and `Note` in place (no second diagnostic system), keep string wrappers, ordering, operation identity, tool role and source errors; distinguish cancellation, empty work, invalid input, geometry, post and verification failures.
- R4.1 handoff, cancellation: check inside long planning loops, ordering, links, clearing, dressups, render and verification, and again before publication and after verification/retiming. Before the fix, a cancel during the last two stages still returned `Ok`; the GUI was safe only because it drops the superseded receiver.
- R4.1 handoff, cache: cache complete successes only; keep completed sibling entries and deterministic note order. Test stage-controlled cancel, retry on the same cache, replaced GUI jobs, lost workers and export after failure. A failed replacement clears old output.
- R4.1 handoff, rounding: keep half-away ties and binary decimal behaviour. Bound public precision before indexing the 40-digit buffer in `to_fixed_exact` (40 reads past the end; large scaled values overflow u128 earlier). Non-finite passthrough is not validation.
- `GenError::Failed` holds a `Box<Note>` at level Error; its `Display` text is byte-for-byte the old string. Before the typed model, consumers parsed text (setup sheet kept notes starting with the warning sign, `finish_program` matched `starts_with("Op ")`, `widgets::localize` rewrote mm lengths). Do not reintroduce text parsing.
- `verify` and `crosscheck` may not import `toolpath`, so they cannot take `toolpath::Cancel`. Calls that cannot be interrupted once started: `i_overlay` offsets and booleans (`clip.rs`), `boostvoronoi` `Builder::build`, `rest::cleanup_region`, `flute::sample`, `shapes::fit_circle`.
- Still untranslated on purpose (presentation work, not done): `no_toolpath_reason`, `inch_refused`, post load and render errors, the V-carve depth limit, every `internal:` message.
- Not done in diagnostics: shape ids in strategy notes (`Contour` carries no loop id); a tool id where a site knows only the role; `Diag::CutValues` cannot tell a tool value from the operation depth without splitting the variant in `src/opsettings.rs`; read-back hazards in the machine's own start/end code resolve at the post, not the machine.
- Hostile sweep (3000 cases, `SEED=11`, release) found two bugs that predate diagnostics: seed 159 (1,000,000 flutes, relief height 1e300) gives "estimated inf min" and non-finite replay moves; seed 1369 (pass depth 0.001 mm) is a valid 2.5 million line program that takes about 7 s and can outlast the harness's 30 s limit on a loaded host.
- Measurements: cache hits save most on V-carve preparation and planning (complex V-carve about 3.9 s cold, 84 ms with both hits), then relief preparation. The 5k grid still spends about 650 ms after both hits, most of it independent read-back and replay; profile emission, render and verification separately before optimising. Cancellation is usually under 10 ms but reached 158 ms on the grid: an early signal does not bound late-stage latency.
- A CLI run builds a fresh cache, so `PATIOCNC_NO_CACHE=1` against a normal run compares cold with disabled, not warm hits. Timings on a shared cloud host show trends only.

## Verification

- `patio-verify` has zero dependencies, so offline Flatpak packaging (`packaging/cargo-sources.json`) needed no change. Its independence is enforced three ways: `compile_fail,E0432` doctests, the source scan in `tests/independence.rs` (including `super::` paths, `#[path]`, `include!` and build scripts), and `tests/dependency_boundary.rs`.
- The dependency boundary test uses `cargo metadata --no-deps` because a resolve walk fails offline on a fresh `CARGO_HOME`. It fails closed when the `dependencies` or `targets` list is missing.
- Extraction paid off only for the edit loop of the extracted code: editing `verify.rs` or `replay.rs` went from about 6 s check / 12 s test to under 0.4 s / 1 s with `-p patio-verify`. Clean workspace build time changed by 2.5 percent.
- A pure-geometry crate (`clip`, `arcs`, `nest`, `rest`) was measured and deferred: 58 percent of the `clip::` loop (15 s of 26 s) is running the tests, not compiling; it enforces no safety boundary; `trim`, `cleanup` and `fit_joints` cannot join without a cycle through `model`/`shapes`. Revisit after native curves settle, against the 25 percent threshold of the structure plan.

## Persistence, settings and generators

- Refactors of the loader were proven with a baseline harness: `patio-gcode` on every checked-in project plus 20 malformed or historical variants, comparing exit code, stdout hash, full stderr and saved bytes. Pitfall: the harness was given paths relative to its own folder, so half of it silently saw only 20 of 43 inputs for three slices. Print the input count.
- Bug found by the harness: `compat::old_tab_ops` read the kind from `p.kind` while every file stores `p.type`, so the note said "Manual tabs of  1". The unit test used `"kind"` keys that only the bug read. Write fixtures in the real wire shape.
- A duplicated `job.post` key made the dialect rule's parse fail and the project exported as GRBL. Compatibility rules must fail closed: an unreadable job now counts as naming a dialect (`a_job_whose_old_keys_cannot_be_read_names_a_dialect`).
- `compat::Probe` reads the text once and keeps `data.job` and `data.ops` as raw slices so each rule parses only its slice; one rule's parse failure must not switch another rule off (`arch_persistence::compat`).
- Version policy: `project_for_save` stamps the current version, but `save_project` alone (the recovery snapshot) passes `v` through. A newer version is refused even when the rest of the file no longer decodes (header probe).
- Settings: a kind change and back loses nothing for all 156 kind pairs; 25 to 38 of the 44 setting keys are inactive for any one kind; generation reads only `ResolvedOp`, never `OpParams`. So the flat store versus tagged payload question (Ext 7e) only concerns editors and the file format.
- Two write-backs still lose or invent values: a relief that follows the model writes the model height into `depth` when another setting is edited (typed depth lost, cut unchanged); a new operation inherits every key of the last one (`shapes::new_op_params`), including other kinds' inactive values.
- `opkind::edit::get` read an unset pass depth from the main tool for every kind; relief and inlay cut passes with their second tool. Fixed, but check the role when adding a getter.
- The operator pause was ignored by Inlay, Plug and Relief (`inlay.rs`, `relief.rs` never called `PathBuilder::pause`) while the card offered it. A card row needs a test that the strategy reads it.
- Generators 5c stopped for maintainer decisions because nothing could be registered without new saved provenance: Box saved plain plates with no settings or link to its outside cut; Text depends on nothing and needs font bytes and a parameter channel; text along a path saved only a copy of the outline, not the source id; relief from shapes saved only the height map. Decisions D1 to D5 then approved saved records for all four and that a set turned or mirrored as a whole must not detach. Lesson: a generator that needs new persisted data is a format decision, so stop and ask before coding.
- Finger refit originally matched shapes against fingers cut on the bounding box, so any 90 degree turn or mirror detached the set. `joints/frame.rs` now fits the frame by least squares (within 2 um over 72 placements). A refit also used to drop each shape's layer.
- Generated records are optional and skipped when absent, so every checked-in project still saves byte-identical. Unknown kinds and later versions are dropped on load; `model::generated::repair` drops a record that no longer names exactly its group's shapes.
- Still open, fit joints: a box with fingers narrower than the stock (Box default 10 mm fingers at 12 mm stock) reads as a 10.5 mm design, because slotfit counts a notch deeper than wide as a slot. A typed design thickness works around it.
- Still open, fit joints: moving parts apart one by one (nesting) detaches the set; the overlay reuses operation hues for feature kinds; clicking a feature in the drawing and per-feature custom clearance are not done.
- Still open, boxes: a check that warns when an operation cutting plain plates is shallower than the stock would catch old boxes after a thickness change without needing provenance.
- `dxf::join` must keep a line drawn twice only once, or shapes such as the egg-crate sample do not close.

## Import checks

- Path reads are limited to 128 MiB plus one sentinel byte. `.svgz` is unzipped in core under that limit because usvg would unzip without one.
- A file whose suffix no importer claims decodes as the first entry of the kind the caller expects (`imports::decode_as`); a suffix of another kind is refused. Model content still relies on the mesh parser's sniffing.
- Cleanup and fitting never run as an edit during import; they are offers. Offers expire on an edit that keeps the selection, and must be tested through whole window frames.
- Drawing checks see unexpanded Parts, while the two CAM registrations expand cutting instances once and keep limits before simulation.
- Start-up notes (unreadable settings, legacy tool import, rolled-back restore) are shown after the startup import and replace its message and offers.

## Chamfer

- Maintainer decisions: run the tip 1 to 2 mm deeper when the V-bit allows (cleaner edge), with the overrun on the side another operation clears and counted in reach checks; clear first, then chamfer; a profile that frees its part (through, no tabs, no onion skin) always warns; a chamfer after such a profile warns, after tabs or onion skin it is fine.
- The automatic overrun is lowered in 0.05 mm steps until it fits cone length, flutes, stock and (inside) the shape; notes explain a lowered or absent overrun.
- New optional wire keys (`side`, `overrun`) re-pin `arch_settings_keys` and the fixture fingerprint in `src/toolpath/cache/tests.rs` (hashed as skipped fields) while the op key stays unchanged.
- Evidence at merge: full gate and i18n checks passed, one new golden case `tests/golden/opt-chamfer/`, no existing snapshot changed; the shot sweep was skipped and the card checked in one headless screenshot.
- Owed by a human: an air cut and a scrap cut before claiming a clean chamfer edge. Simulation is not machine validation.

## Workspace audit

- Method limits: an agent that has read the plans is not a first-time user, so its wrong turns are a floor. xdotool on Xvfb could not drag a window by its header, drag and drop a file, show real HiDPI scaling or use the native file portal.
- Fixed with tests, do not regress: a new operation of another kind never takes a depth at or past the stock; the Export dialog body scrolls with pinned buttons at 1354 x 640; a Flute pattern cannot widen the panel; "Outside the machine" names every operation; no "open shape skipped" for Flute or Draw; an end mill with no cutting length warns past three diameters; "Review warnings" is the primary gate button.
- Open (P0-2): the starter tools have `flute: 0.0` in `src/toollib.rs`. Seeding real cutting lengths changes pass plans and goldens, so it needs a deliberate change. The Box generator can still pick a 1 mm end mill for 12 mm plates (25 passes, about 2 hours).
- Open (P0-1, H1 rest): a new operation still inherits the previous operation's tool and other settings; only the through-depth case is guarded. A Profile created after a Drill took the drill's tool and 0.5 mm passes.
- Open (P1-3): hiding a drill point removes every sign of the hole from the canvas, but it is still drilled. Hidden geometry is cut; show its toolpath dimmed or mark the row.
- Hidden is not skipped: the eye only hides. The Job summary and the export review name operations that cut hidden shapes; a switch that leaves an operation out is [planned](../plans/skip-operation.md).
- Why there is one Checks list: findings appeared on six surfaces, the centred window covered the marker it was about and could not be moved, *Go to operation* did not focus the field, and the banner wrapped to four clipped lines. The count in the header, one list beside the inspector and a link to the field replaced all of them.
- Still open: an Offset copy silently joins the source's operation; text placed by canvas click runs off the stock; a new tool copies the selected tool's feeds; a circle 0.01 mm off its twin survives Clean up and is cut twice; tool changes are not marked in the lists; the Box layout can land outside the stock.
- Maintainer session H3: to widen a V-carve the maintainer offset the text and used "Replace with selection", so the editable text is no longer what is cut and nothing says so; a missing setting worked around with geometry.
- H4: the tool library has no drill-bit shape; a new 6 mm drill kept a 1 mm end mill's feeds. H5: TX-35 is not in the setup assistant or machine list, only reachable through File, Import machine with `examples/machines/tx35`; a hand-made machine with the generic post numbers tools T1 to T4 in order, which on an ATC can load the wrong tool.
- H6: the canvas fits to the machine, so a 2200 x 3400 machine shows 200 x 150 stock at 4 percent zoom. H9: banners and status text moved the layout under the pointer. H11: the stage flipped from Operations to Design while the tool library was open; not reproduced. H12: a drill left at its default 3 mm on 18 mm stock got no prompt; a tool's max pass raised to 10 mm got no comment.
- H8 was the "crash" the maintainer reported: a card row that widens leaves the right panel clipped until restart. Rows must wrap inside the panel.
- Still needs a person (human kit): clean F1 and F2 timings on a fresh config at 1354 x 640 (the recordings gave no complete F1 and an F2 with a changed task); three unassisted beginner exercises (engrave WELCOME, answer time/deepest cut/zero position, change 18 mm stock to 12 mm) with at most one prompt after three minutes stuck; first-click evidence for the Preview label and "Cut whole layers"; window drags, file drag and drop, real HiDPI and the native file portal; whether people read the hidden-layer note and the export gate. Rerun the same kit on the U5 build; targets include zero unsafe-cut errors and no profile left too deep or shallow.

## Workspace forms and editor

- Inspector width proof: `panels::tests::width_proof::the_operation_card_fits_the_inspector` draws eight cards at 360 and 400 points, text scale 1, 1.25 and 1.5, in English, Italian and pseudo (one child process per language), in mm, inch and fractional inch. All 162 combinations pass, so `RIGHT_W` is 360. Cost: at scale 1 about a third of sections stack labels above controls (triggers: the Corners switch and the tool picker). The canvas between panels at 1354 wide grew from 520 to 600 points.
- The proof fails on clipped text, a section wider than its width, a number in the wrong font or outside its field, or a representative value not shown whole. Numbers are never shrunk or shortened; only cutter names and choices may be cut with an ellipsis and read in full on hover and focus.
- Proof pitfalls: it first never opened Advanced, because cards read a context flag only `ui_frame` sets (`widgets::set_op_advanced`); assert that an Advanced row was drawn. egui paints only what is inside the window, so a card longer than the window passes unchecked unless guarded (`a_card_longer_than_the_window_fails_the_proof`). Measure with the scroll bar lane removed.
- Overflows the proof found: a shared line judged to fit 3 gaps too early; a unit column taking the width of a phrase; a check box measured in the body font (0.1 point short); the Export tab's two buttons 379 points wide in a 351 point panel at 360 x 1.5.
- Known limit: a two or three way switch that does not fit becomes a drop-down (`fields::choice`). They are different widgets, so crossing the breakpoint drops keyboard focus and closes an open drop-down.
- A layout group whose widest section disappears needs another pass; `Group::meet` alone cannot tell (`fields::row::plan::Settle`).
- Operation state lives in core (`src/opstate.rs`): Updating > Error > Warning > Nothing to cut > Up to date. While checks run, show Updating, not a tick. A dead check worker must not leave operations Updating for good. A clamp collision is an Error everywhere, yet no finding blocks export. A plug's own piece findings must be counted.
- Status bar: zones are measured for their widest content so nothing moves while drawing or generating; the bar is two lines at 1354 wide. "Update now" was not added because Design waits only 0.4 s and the button would flash.
- Nine-row regression gate: the ten-operation fixture (parameters from `two_ops_toolchange`, ids 3 to 10) must show nine whole rows at 1354 x 640 while Depth is being edited; the active operation stays selected through geometry edits; reorder is one drag or Alt+arrow with one undo step. The keyboard walkthrough is in `docs/ux-followups.md`.
- Keyboard pitfalls found only in a native X11 run with XTest keys, not by injected widget focus: the raw input hook removed Tab from an unfocused window; Escape had a second consumer that cleared the shape selection when closing a menu. Escape order: canvas session, tool window, drag or drawing tool first, then a docked inspector override; a pending operation drag cancels before inspector dismissal.
- The first Design fit at 1354 x 640 with 22 point text clipped the work zero. Remember the size at Fit and refit only while the view has not been adjusted.
- Narrow layouts break in overlays first: the Part editing bar hid the project panel at 680 x 640; Arrange and Toolpaths overlapped at 680 wide with 1.5x pseudo text; the inspector opened over Done in Place tabs. Add a sweep scene for each such conflict.
- An inspector that shows a trimmed display label while a name is typed corrupts the edit: bind fields to raw values.
- Minor items left open: import cards appear only in Design's Job setup; the Clamps header lost its keep-out subtitle; badge hover tips cannot be reached from the keyboard; a pocket's finishing steps sit above the checkbox that enables them.

## Workspace: Checks, Preview, tools and closing

- Numbers of the flows before and after are in the [closing record](../devlog/sprint-workspace-tasks/validation.md).
- A warning is worth as much as its way to the reader. Tracing every note of the generator, the post and the checks to the list found several that were shown nowhere (a V-bit into the table under a separate plug) or only in the export window. A new note goes through `checks::Finding` with an operation and a remedy; `checks::remedy` has a test for every kind.
- An export opened while the checks still run must ask when they are done. Test every state of the checks (running, failed, older than the project), not only the finished one.
- Look operations up by id. Places taken before a reorder named the wrong operation in the drawing, the time list and the notes.
- Several checks see one fault from different sides (tabs, order, loose part). Say it once: collect first, then drop what another line already tells, with a test per pair.
- A list and the counts that lead to it agree only when one function counts. The agreement test (`checkui::tests::agree`) plants findings and reads the header, the row, the inspector, the summary and the review from the screen, also while the program is out of date and with a group open.
- What floats over the drawing (the view cube, the piece switch, the notices) must be on the background layer, or a click raises it over an open window. `Order::Middle` is for windows.
- egui's CentralPanel is as wide as its space whatever `set_max_width` says; measure a layout inside a `ui.scope`. A test at a width that does not bind proves nothing: derive the width from what was measured.
- Tab order is the order in which widgets are made. A right-aligned row is walked from its right end, and a footer that is laid out first is reached first.
- Translate once, at the end, from one list of changed texts, and have a second reader look for one word per thing: two words for one thing across packages were the most common fault.

## Process

- Each review cycle was usually caused by one of: a code path the author did not exercise (the pieces path, plug pieces, Advanced rows), a file over the size ceiling, a clippy lint that only the CI toolchain raises, a doc claim such as "every check" that overstated the code, or an old test still asserting the previous behaviour.
- Split large files before the PR that pushes them over 40 KB. Twice a stack had to pull a later split forward, and `gui/src/main.rs` blocked a merge until its layout tests moved to `gui/src/tests/layout.rs`.
- Pre-existing bugs found during a structural PR were pinned as today's behaviour and listed for the maintainer, then fixed in the slice that owns the rule after a decision. This kept "identical output" claims checkable.
- Stacked PRs: when the base merges, GitHub retargets the next PR to main and the measured SHA is no longer the merged one. Record which SHA was measured and what review fixes changed afterwards.
- Parallel GUI sessions collided on `locales/`, the locale template, `gui/src/main.rs` and operation cards. Recheck open PR declarations and actual file lists before resuming, and reuse translated strings while another PR owns the locale files.
- Put candidate SHA, gate results and review verdict on the PR, not in a committed log; committing the record changes the tested commit.
- Screenshot sweeps need a render-ready wait; one early blank capture had to be repeated. `shot-sweep.py` baselines are local and untracked, so there is no pixel baseline to compare against. Full-width dialogs (Shortcuts) flag as panel occlusion and need a visual check.
- A quick fix is only quick when it touches no file another open PR owns and adds no string to every locale; otherwise it waited for the review follow-up.
- Code ported by a subagent (fit joints from slotfit) was accepted only after matching the reference tool's counts and values on its own samples (within 0.005 mm); deviations were written into the plan.

See also the [native curves lessons](lessons-native-curves.md).
