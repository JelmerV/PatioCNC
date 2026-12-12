# Controllers other than GRBL

[Product follow-ups](plans/product.md) lists the next G-code styles in this order: Smoothieware and Duet / RepRapFirmware, then a generic
Fanuc-style output. This page gathers what is actually documented about the first two, so that a post package for
either can be planned against evidence instead of guesswork.

Nothing on this page has been run on a controller or on a machine. Every new style stays marked
"untested on a machine" until someone runs it on the hardware; that rule is in [Product follow-ups](plans/product.md). Where a fact could not
be sourced it is marked **not confirmed** rather than guessed.

## What PatioCNC's post engine can already say

A post is a package: a `post.toml` manifest plus templates. The built-ins live under `src/post/builtin/` and are
chosen by the `Dialect` enum in `src/post/builtin.rs` (line 9, with `ALL` at line 12):

| `Dialect` | Folder | Manifest |
|---|---|---|
| `Grbl` | `grbl` | `src/post/builtin/grbl/post.toml` |
| `GrblHal` | `grblhal` | `src/post/builtin/grblhal/post.toml` |
| `FluidNc` | `fluidnc` | `src/post/builtin/fluidnc/post.toml` |
| `Mach` | `mach` | `src/post/builtin/mach/post.toml` |
| `Marlin` | `marlin` | `src/post/builtin/marlin/post.toml` |

Adding a dialect means a new folder, a variant in that enum and its `ALL`, `key()` and `source()` entries. None of
that is done here: this page is research only.

### The capability keys that exist today

The manifest's `[caps]` table is read into `Caps` in `src/post/mod.rs` (the struct starts at line 104; the enums
`ArcSupport`, `ToolChangeMode`, `SpindleCtl`, `DwellUnit` and `CommentStyle` sit below it in the same file). The keys
in use in the current packages are:

| `[caps]` key | Values seen in the built-ins | Meaning |
|---|---|---|
| `arcs` | `"xy"`, `"none"`, `"helical"` | `G2`/`G3` support; `helical` is today written as `xy` |
| `max_arc_sweep` | `180` | the longest arc the fitter may write, in degrees |
| `tool_change` | `"manual"`, `"atc"` | stop and ask the operator, or `T# M6` and carry on |
| `tool_numbers` | `"first_use"` | numbering when neither the rack nor the tool gives one |
| `length_offset` | `false` | the post writes `G43 H#` itself after a tool change |
| `spindle` | `"controlled"`, `"manual"` | `M3`/`M5` written by the post, or run by hand |
| `dwell` | `"seconds"`, `"milliseconds"` | what `G4 P` means; `"none"` drops the pause with a note |
| `comments` | `"paren"`, `"semicolon"` | how a comment is written; `"none"` writes none |
| `wcs_count` | `1`, `6`, `9` | `G54`–`G59`, plus `G59.1`–`G59.3` for 9 |
| `max_line_len` | not set in any built-in | the longest line the controller reads (`Caps::max_line_len`) |

The per-machine `[properties]` the engine reads are the same four in every package: `line_numbers` (bool),
`arcs` (bool), `start_code` and `end_code` (text). The templates are the handlers the engine calls:
`on_open`, `on_section`, `on_section_end`, `on_section_tool`, `on_rapid`, `on_linear`, `on_circular`, `on_dwell`,
`on_command` (with `?spindle_on`, `?spindle_off`, `?stop`, `?optional_stop`), `on_comment` and `on_close`.
`src/post/engine.rs` renders them; `src/post/describe.rs` turns the caps into the one-line summary and the warnings
shown before an export; `src/post/check.rs` holds the read-back checks.

That model is what a new controller has to fit into. The verifier and the read-back checks run on the produced
text, not on the dialect, so a new style is checked by the same tools as the existing ones.

## Smoothieware

### What it is and where the documentation lives

Smoothieware is an open-source G-code interpreter and motion controller, documented at
<https://smoothieware.org/>. The documentation is a page per command at the site's top level, for example
<https://smoothieware.org/g10> (work offsets) and <https://smoothieware.org/g28> (homing), with the whole list
under "Using Smoothie → Supported G-Codes" at <https://smoothieware.org/supported-g-codes>. The firmware is at
<https://github.com/Smoothieware/Smoothieware>; for the parser and the exact accepted words that repository is the
real reference.

The spindle module is documented at <https://smoothieware.org/spindle-module>. That page states plainly that the
module "is NOT compiled into the normal smoothie build, you need to use the CNC build". A spindle-controlling post
therefore assumes a CNC build, not the default firmware. Which boards the firmware runs on is **not confirmed** from
the pages read here; the project publishes its own hardware (the Smoothieboard family) but that page was not read.

### What its G-code expects

Paraphrased from <https://smoothieware.org/supported-g-codes> unless a quotation is given:

- **Units.** `G20` is inch mode and is converted internally to millimetres; `G21` is millimetre mode and is the
  default. Both are modal.
- **Distance mode.** `G90` absolute and `G91` relative (listed on the same page; the descriptions were not read in
  detail here).
- **Coordinate systems.** `G54`–`G59.3` are listed. A work offset can be set with the LinuxCNC-style forms
  `G10 L2` and `G10 L20`, which the page calls "Set workspace coordinates" (see <https://smoothieware.org/g10>).
  `G10 L1` is a *tool* offset, one per extruder, `P` being the extruder number plus one.
- **Arcs.** `G2` clockwise and `G3` counter-clockwise, "rotating around point with relative coordinates IJ". The
  page's examples use `I`/`J` only; an `R` form is **not confirmed**. `G17`/`G18`/`G19` select the plane and are
  modal.
- **Spindle.** `M3` starts the spindle, `M3 S5000` also sets 5000 RPM, `M5` stops it; the last RPM is remembered for
  the next `M3` without `S`. `M4` (anticlockwise) is **not confirmed** from the pages read here. `M957` reports the
  set speed and PWM, `M958` reads or sets the PID terms
  (<https://smoothieware.org/spindle-module>). Spindle speed limits are configuration (`spindle.max_pwm`,
  `spindle.default_rpm`), not G-code words, so a post cannot state a limit in the program.
- **Feed rate.** `F` is in millimetres per minute and is remembered by later `G0`/`G1` moves (the page says
  "specified in millimetres/minute" and "remembered by subsequent commands").
- **Dwell.** `G4 S` or `G4 P`; "in grbl mode P is float seconds to comply with gcode standards". In the default
  (non-GRBL) mode the unit of `P` is **not confirmed**.
- **Home, probe and stop.** `G28` homes the given axes or all of them, but the page warns that "in CNC/grbl mode
  this is move to park position, use `$H` to home" (see <https://smoothieware.org/g28>). `G28.1`/`G28.2` set and
  return to a predefined position, `G28.3` sets a home position by hand, `G28.5` clears the homed flag. `G38.2` is
  listed as a probing move; its exact parameter set was **not confirmed**. `M112` is listed as the emergency stop;
  the firmware's own rule is that after a halt the position is unknown and the machine must be homed, and the
  source comment in `src/modules/communication/GcodeDispatch.cpp` says so ("After HALT you should HOME as position
  is currently unknown"). The M-codes allowed while halted are listed in that file's `allowed_mcodes` array
  (line 34) and include 2, 5, 9 and 30.
- **Program end.** `M2` and `M30` both appear in that allowed-while-halted list, so both are known to the dispatcher.
  Their exact difference (whether `M30` deletes a file as it does on some other firmwares) is **not confirmed**.
- **Comments and line numbers.** Not read here; **not confirmed**. `N` line numbers with an optional checksum are
  parsed by the dispatcher in `src/modules/communication/GcodeDispatch.cpp` (the `N`-first-line path in the source),
  and `M110` sets the current line number.
- **Unknown words.** The dispatcher parses strictly and answers with an error rather than ignoring an unknown
  command. The error prefix differs between GRBL mode and normal mode (`error:` versus `Error:` in the source);
  the exact list of tolerated words is **not confirmed**. A post should therefore emit only documented words.

### What the current post engine already covers

Everything a Smoothieware post needs for 2.5D work is expressible today without new code: `arcs = "xy"` with
`max_arc_sweep`, `G54`–`G59` through `wcs_count = 6`, `G90`/`G20`/`G21` via the `{units}` template word,
`G4` dwell in seconds, `M3`/`M5` with `S` through `spindle = "controlled"`, `F` in units per minute, and parenthesised
comments through `comments = "paren"`. A first package could be the GRBL manifest with a different `[post] name`.

### Gaps for a Smoothieware post

- **`G10 L2`/`L20` work-offset setting.** The engine selects a work coordinate system (`{wcs}`) but has no handler
  and no caps key for *writing* an offset. If a post is to set the zero itself, the manifest needs a way to emit a
  `G10 L2 P…` line, for example a new template or a documented start-code convention in `docs/posts/authoring.md`.
- **Spindle build dependency.** The spindle module needs the CNC build. Nothing in the manifest can say "this post
  assumes a CNC build"; that belongs in the package comments and in the "untested on a machine" note.
- **No spindle speed limit.** `max_pwm`/`default_rpm` are firmware configuration, so a post cannot express a limit;
  the manifest has no key for one and none is needed unless the engine is to clamp `S`.
- **GRBL-mode ambiguity.** In GRBL mode `G28` parks and `G4 P` is seconds; in the default mode the meanings differ.
  The manifest can only describe one dialect, so the package must say which mode it targets.
- **Comments, line numbers and `M30` semantics** are **not confirmed**; a package cannot be written defensibly until
  they are checked against the manual or the source.
- **Verification.** A new golden pair under `tests/data/` plus cases in `tests/golden.rs`, and a `--check-post` run,
  would be needed; no new verification code should be necessary because the checks read the text.

### Representative future golden cases

1. **Two operations, one manual tool change.** A project with a pocket and an outside profile, two different tools,
   arcs on. Expected shape: one `(PatioCNC - …)` header, `G21 G90`, a `G54`, an `M3 S…`, `G2`/`G3` with `I`/`J`,
   a stop with the tool name, and `M5` before the end. This exercises `wcs_count`, `arcs`, `spindle` and the manual
   tool-change path.
2. **Inch export of the same project.** The same file with inches selected: `G20` in `on_open`, coordinates to four
   decimals, feeds to two. This exercises `{units}` and the `inch_decimals` formats.
3. **A pause and a pen dwell.** A project with a dwell and a stop: `G4 P…` plus the `?stop` line. This pins the
   dwell unit and shows whether the stop message survives in parentheses.

## Duet / RepRapFirmware

### What it is and where the documentation lives

RepRapFirmware (RRF) is the firmware of the Duet controllers; the documentation is at
<https://docs.duet3d.com/> and the G-code reference used here is
<https://docs.duet3d.com/User_manual/Reference/Gcodes>. The list of commands it does *not* implement is
<https://docs.duet3d.com/User_manual/Reference/Gcodes_not_implemented>. The source is at
<https://github.com/Duet3D/RepRapFirmware>. The G-code page says the commands "follow the NIST GCode Interpreter
Version 3 standard", and names the Duet 2 series and later Duets as the hardware it discusses (`G10` is "Supported
on the Duet 2 series and later Duets"; `M453` notes "Duet 2 supports 4 spindles max").

RRF has device modes. `M453` selects CNC mode; `M452` selects laser mode; `M451` selects FFF mode
(<https://docs.duet3d.com/User_manual/Reference/Gcodes>). The mode matters: `G0` and `M3`/`M5` behave differently in
each.

### What its G-code expects

Quoted or paraphrased from the G-code reference page:

- **Units.** `G21` is millimetres and is the default; `G20` is inches. `G20` "only affects: G0 to G3, G10 L2 and
  L20, the target coordinates of G38.2 to G38.5, G92, M206, M585 and M675". Each input channel keeps its own units
  flag; the default is `G21`.
- **Distance mode.** `G90` absolute, `G91` relative; `G93` is inverse-time feed. `M82` and `M83` set absolute and
  relative extrusion; on a CNC there is no extrusion axis, so they are irrelevant but harmless.
- **Coordinate systems.** `G54` selects system 1, `G55` system 2, and so on to `G59` for system 6; `G59.1`,
  `G59.2` and `G59.3` select systems 7, 8 and 9. A work offset is set with `G10 L2 Pn …` (origin of system *n*
  from the given coordinates) or `G10 L20 Pn …` (origin relative to the current position). `G92` sets the user
  position and, with an axis parameter, marks that axis as homed. `G53` makes the rest of the line machine
  coordinates and is not modal.
- **Arcs.** `G2`/`G3`, with the centre given by `I`, `J`, `K` or by `R`. From RRF 3.6.2 on, a centre-word arc whose
  start and end radii differ by more than 0.0022 mm in CNC mode (0.05 mm in FDM/laser mode) is refused with "final
  radius not equal to initial radius" and aborts the job or macro. That is a real constraint on a fitted-arc post:
  the fitter must keep the endpoints exact in the written units.
- **Feed rate.** `F` is millimetres per minute. Each channel keeps its own feed flag; if `config.g` sets none, the
  default is 3000 mm/min. In CNC and laser mode a `G0` runs at the maximum feed rate set by `M203` and its `F` is
  ignored. `G0 F1500` sets the flag without moving.
- **Spindle.** `M3` starts the spindle clockwise, `M3 Snnn` sets the RPM in CNC and FFF mode (`S` is laser power
  0–255 in laser mode), and `M5` stops it. `M4` (anticlockwise) is **not confirmed** from the pages read here,
  though the `M453` description speaks of a reverse/forward port. Without `S`, `M3` uses the current tool's spindle
  RPM. `M453` (select CNC mode) and `M950` (create the spindle, with `L` giving the RPM at full PWM) are
  configuration, not program output.
- **Coolant.** `M7` (mist), `M8` (flood) and `M9` (coolant off) are **not implemented**. The reference says a macro
  of that name (`/sys/M7.g` and so on) can be written. A post that emits `M8` therefore depends on the user having
  written that macro.
- **Tool change.** There is no native `M6`. `Tn` selects tool *n*; the firmware then runs `tfree<n>.g`, `tpre<n>.g`
  and `tpost<n>.g` and applies the tool's `G10` offset. `T1 P0` selects without running macros. The
  not-implemented list has "M6: Tool Change - Tool change macros and entering Tn commands allow for greater
  functionality", so an `M6` in a file would be looked up as `/sys/M6.g`. The "stops and asks the operator"
  convention has no dedicated command; `M0` (stop) or `M1` (conditional stop) serve that purpose.
- **Probing and homing.** `G28` homes all axes, `G28 XZ` homes the named ones; `G31` reports or sets the probe
  trigger height; `G38.2` to `G38.5` are straight probing moves with an optional `F`. `M112` is the emergency stop.
  `M0` stops, `M1` sleeps or conditionally stops.
- **Program end.** `M2` terminates the job and "behaves just like M0"; it is supported from v3.5.0. `M30` **deletes
  a file on the SD card** — it must never be written as an end-of-program word.
- **Comments.** "GCode comments begin at a semicolon, and end at the end of the line." In CNC mode a bracketed
  `(comment)` is also a comment, but parentheses inside `{ }` are subexpressions, and comments cannot nest. So both
  styles work in CNC mode; semicolons everywhere.
- **Line numbers.** `N` is optional and must be the first field; RRF does not check that they are consecutive and
  does not ask the host to resend. `M110` is accepted and does nothing. Line endings may be `\n` or `\r\n`. A line
  including the command is limited to 255 characters.
- **Unknown words.** From RRF 2.03 on, an unimplemented G- or M-command runs `/sys/G<code>.g` or `/sys/M<code>.g` if
  that macro exists; otherwise it is an error. A post can therefore rely on nothing it does not emit itself, and
  an accidental `M7` silently does nothing only when the user has not written that macro.

### What the current post engine already covers

`wcs_count = 9` covers `G54`–`G59.3`; `arcs = "xy"` with `max_arc_sweep` covers `G2`/`G3` in `I`/`J`;
`spindle = "controlled"` covers `M3 S`/`M5`; `dwell = "seconds"` covers `G4 P`; `comments = "paren"` or
`"semicolon"` covers both comment styles; `tool_change = "atc"` covers `T#` plus the controller's own change, and
`"manual"` covers a stop. `G21 G90 G17 G94` in `on_open` is already the shape the Mach package writes.

### Gaps for a Duet / RepRapFirmware post

- **No `M6` exists.** `tool_change = "atc"` writes `T{n} M6` (the Mach template). For RRF the correct line is `T{n}`
  alone, or `T{n} P0`. The manifest cannot vary the tool-change template per mode, so a Duet package needs its own
  `on_section_tool = "T{tool.number} …"` — possible today — but `caps.tool_change = "atc"` also tells the engine the
  machine halts at the change, which a tool with no macros may not do.
- **Coolant words have no meaning.** `M7`/`M8`/`M9` are macros at best. There is no caps key for coolant at all, so
  a post must simply omit them; if coolant is ever wanted, a manifest key and a template would have to be added.
- **Device mode is assumed.** `M3`/`M5` and `G0` semantics depend on `M453`/`M452`/`M451` being set in `config.g`.
  The manifest cannot state "this post assumes CNC mode"; that must be a package comment and a documented
  precondition.
- **Arc radius tolerance.** RRF 3.6.2 on refuses an `I`/`J` arc whose written radii disagree by more than 0.0022 mm
  in CNC mode. The fitter works on rounded output today, but a Duet package should say so and a golden case should
  pin an arc that survives the check.
- **`G10 L2` offset writing** has the same gap as for Smoothieware: the engine selects a system but cannot write an
  offset line without a new template.
- **`M30` must not be emitted.** The Mach package ends with `M30`; copying it would delete a file. A Duet package
  needs `M2` in `on_close`, and a verification check that no `M30` appears would be worth adding.
- **Line length.** 255 characters per line including the command; `max_line_len` exists but is unset in every
  built-in, so a Duet package should set it and a golden case should show a long comment line being refused.

### Representative future golden cases

1. **Two tools, a contour and a pocket, CNC mode assumed.** Expected shape: `G21 G90`, a `G54`, `M3 S…`, `G2`/`G3`
   with `I`/`J`, a `T2` tool select (no `M6`), and `M5` before `M2` at the end. This pins the tool-change template
   and proves no `M30` is written.
2. **Arc-heavy export.** A circle and a rounded rectangle with arcs on. The golden file pins the `I`/`J` values and
   gives a case to check against the 0.0022 mm radius rule.
3. **Imperial export.** The same project in inches: `G20`, four-decimal coordinates, `F` to two decimals, `G54`
   unchanged. This exercises the unit flag and the `G20` note in the reference (only the listed codes change units).

For all three the golden data belongs under `tests/data/` with the cases in `tests/golden.rs`, exactly as the
existing dialects are tested, and each package's first comment must say it is untested on a machine.

## Sources

- <https://smoothieware.org/> — the project's documentation home; its "Using Smoothie → Supported G-Codes"
  section links the command list below.
- <https://smoothieware.org/supported-g-codes> — the supported G-code list: `G0`/`G1` with `F` in mm/min, `G2`/`G3`
  with `I`/`J`, `G4 S`/`P`, `G10 L1`/`L2`/`L20`, `G17`–`G19`, `G20`/`G21`, `G28` and its variants, `G38.2`,
  `G54`–`G59.3`, `G90`/`G91`, and the CNC/GRBL-mode caveat on `G28`.
- <https://smoothieware.org/g10> — the per-command page for the work-offset forms (`G10 L2`/`L20`) and the
  extruder tool offset (`G10 L1`).
- <https://smoothieware.org/g28> — the per-command page for homing and the park-position behaviour in CNC mode.
- <https://smoothieware.org/spindle-module> — `M3 S`, `M5`, `M957`, `M958`, the CNC-build requirement and the
  `max_pwm`/`default_rpm` configuration.
- <https://github.com/Smoothieware/Smoothieware> — the firmware source: `src/modules/communication/GcodeDispatch.cpp`
  for `N` line numbers, `M110`, the `allowed_mcodes` list (line 34) and the HALT/home message (line 163);
  `src/modules/communication/utils/Gcode.cpp` for the word parser.
- <https://docs.duet3d.com/> — the Duet documentation home.
- <https://docs.duet3d.com/User_manual/Reference/Gcodes> — the RRF G-code reference: comments, units, distance
  mode, `G10`, `G53`–`G59.3`, arcs and the radius-tolerance error, feed rate, `M0`/`M1`/`M2`, `M3`/`M5`, `M82`/`M83`,
  `M110`, `M112`, `M453`, `G28`, `G38.2`, the `T` command and its macros, the 255-character line limit and the
  macro fallback for unknown words.
- <https://docs.duet3d.com/User_manual/Reference/Gcodes_not_implemented> — `M7`/`M8`/`M9` as macros, and `M6` as a
  macro rather than a native command.
- <https://github.com/Duet3D/RepRapFirmware> — the RRF source repository.

## Not verified

- No controller was run. No machine was run. No output from any post package in this repository was sent to a
  Smoothieware or Duet board.
- Smoothieware: the comment syntax, line-number tolerance, the default-mode unit of `G4 P`, the `R` form of arcs,
  `M4`, the exact `G38.2` parameters, the difference between `M2` and `M30`, and the supported board list are
  **not confirmed** from the pages and source read here.
- RepRapFirmware: `M4` was not read directly; the behaviour of `M6` without a user macro was not run.
- Vendor storefronts were not used; only the documentation sites and the GitHub repositories listed above were
  consulted, and only the pages cited here were read in full.
- Every claim above is documentation or source reading, not measurement. The "untested on a machine" marking stands
  for any package built from this page.
