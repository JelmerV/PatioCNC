# Writing a post package

A *post* turns the program PatioCNC generates (a list of events: moves, tool changes, spindle, stops, comments) into G-code
for one controller. Every post is a **package**: a TOML manifest with the controller's capabilities, number formats, words,
the motion group and one small text template per event. An optional `post.rhai` provides handlers that need logic. The five
built-in dialects are packages embedded in the binary: [`src/post/builtin/`](../../src/post/builtin) (`grbl`, `grblhal`, `fluidnc`, `mach`, `marlin`).

The post belongs to the machine, and the machine manager edits it: File → Machines…, the **Post** tab picks a built-in or
the machine's own post, **Customise…** copies a built-in into the machine's folder as `post.toml` to edit there (then **Reload**), the
settings of `[properties]` are a form (checkboxes, number fields, drop-downs, text boxes, with each property's `title`), and **Test post**
shows what `--check-post` prints for the machine, beside the file. A machine names a built-in (`"post": "builtin:grbl"`) or has its own
package in its folder (`"post": "local"`, see "A machine with its own post" below), and its property values are saved with it.
Nothing else is a post: a machine with no `post`, or with a dialect name as versions before 0.8.0 wrote it (`""`, `"mach"`,
`"grblhal"`), is refused where it is read, imported or exported, with a message that names the value; choose its post again.
The first machine with its own post ships with PatioCNC: the TX-35 tool changer, [`examples/machines/tx35/`](../../examples/machines/tx35)
(see "The TX-35 package" at the end). Check a package with

```bash
patio-gcode --check-post path/to/post.toml        # or a machine folder, a folder with post.toml, builtin:grbl, builtin:mach, ...
patio-gcode --check-post path/to/machine-folder --imperial
```

(`cargo run --bin patio-gcode -- --check-post …` from the source tree.) It prints a load error (file, line, what to do) and
exits with 1. A successful check prints the capabilities and properties (with the machine's values, for a machine folder) on stderr and the fixed test
program (`post::test_program`: two tools, every kind of event, an arc and a stop) as your package writes it on stdout.

## The worked example: GRBL

[`src/post/builtin/grbl/post.toml`](../../src/post/builtin/grbl/post.toml), section by section.

```toml
[post]
format_version = 1
name = "GRBL"            # written in the first comment: (PatioCNC - GRBL)
extension = "nc"
line_ending = "lf"
```

`format_version` must be `1`: a manifest for another version is refused with a message, before anything else is read.
`extension` is the file name's ending when the export or `patio-gcode -o` is given a name without one; `line_ending = "crlf"`
ends every line of the file (the summary at the top included) with CR LF, `lf` joins the lines with LF as PatioCNC always did. The extension
is a filename suffix without a leading dot: letters, digits, `_`, `-` and internal dots, beginning with a letter or digit and ending
without a dot. Empty means no suffix. Paths and other characters are rejected with the manifest line before export.

```toml
[caps]
arcs = "xy"               # G2/G3 in the XY plane
max_arc_sweep = 180
tool_change = "manual"    # the program stops and asks the operator to change the tool
tool_numbers = "first_use" # tools without a rack slot or a number of their own: 1, 2, 3... by first use
length_offset = false
spindle = "controlled"    # M3 / M5
dwell = "seconds"         # G4 P<seconds>
comments = "paren"
wcs_count = 6             # G54 to G59
```

The generator reads the capabilities **before** it generates, so they decide which events exist:

| Key | Values (default first) | What it changes |
|---|---|---|
| `arcs` | `xy`, `helical`, `none` | `none`: no arc fitting at all, and a note ("This post writes no arcs …"). `helical` fits what `xy` fits (XY arcs) for now. |
| `max_arc_sweep` | `180` | Degrees of the longest fitted arc, more than 0 and at most 180. |
| `tool_change` | `manual`, `atc` | `manual`: a stop with "Change tool to …, then touch off Z0 and resume" before each change. `atc`: no stop; the machine stands still at the change (the next move starts from rest in the time estimate), and the first move after it goes across at the height the changer left the tool (X and Y both written), then down at rapid on Z alone to the safe height. |
| `tool_numbers` | `required` with `atc`, `first_use` with `manual` | How a tool gets the number `{tool.number}` writes when neither the machine's tool rack nor the tool itself gives one (see "Tool numbers" below). `required`: such a tool stops the export, naming it. `first_use`: 1, 2, 3… in order of first use, skipping the numbers numbered tools of the program have. The built-in Mach3 / LinuxCNC is an `atc` post with `first_use`. |
| `length_offset` | `false`, `true` | The post writes `G43 H{tool.offset}` after every tool change (with `atc`, the default `on_section_tool` adds it). The work Z is then only known once the first tool's `G43` is in, so the program has no lift before its first tool change (lift in machine coordinates in `on_open`, `G53 G0 Z0`), and the first move after a tool change is split as for every `atc` post (above). The export checks the text for all of it (below). With `atc`, `required` and `false`, the export notes that every tool after the first relies on the controller's own length handling. |
| `spindle` | `controlled`, `manual` | `manual`: no spindle commands and no spin-up wait; the program stops and asks the operator to start the spindle (and to stop it before a pause, a tool change and at the end). |
| `dwell` | `seconds`, `milliseconds`, `none` | The unit of `{P}`. `milliseconds`: seconds × 1000, for controllers whose `G4` reads `P` as milliseconds (Marlin); give `P` a format with `decimals` (the Marlin built-in has `decimals = 0`), as seconds × 1000 is not always a whole number in floating point. `none`: no spin-up wait, and `{P}` has no value. |
| `comments` | `paren`, `semicolon`, `none` | How comment lines, the exported summary and split annotations are written (`none` omits them). |
| `wcs_count` | `6` | Work offsets the controller has: 1 to 9. The job's choice beyond that is written as G54. |
| `max_line_len` | none | A longer line stops the export. |

```toml
[properties]
line_numbers = { type = "bool", default = false, title = "Line numbers (N10, N20…)" }
arcs = { type = "bool", default = false, title = "Arcs (G2/G3) for circles and rounded corners" }
start_code = { type = "text", default = "", title = "Start code: your own lines after the setup, before the first move" }
end_code = { type = "text", default = "", title = "End code: your own lines just before the program ends" }
```

The settings of the machine manager's G-code block, as properties (see "Properties" below): PatioCNC reads these four names
itself. A post that leaves one out has no such setting (no line numbers, arcs only for trochoidal loops, no start or end code),
and the machine manager greys the control out.

```toml
[format]
xyz = { decimals = 3, inch_decimals = 4, length = true }   # X12.7, X0
feed = { decimals = 1, inch_decimals = 2, length = true }
rpm = {}                  # as it is: S18000
seconds = {}              # as the program gives it: P2, P0.13
```

A format: `decimals` (0 to 9; left out: the number as it is, in its shortest form), `inch_decimals` (for inch output; the
built-ins write inches, user posts are mm only), `trim` (default `true`: `1.5`, `0`; `false` keeps the zeros: `1.500`,
`0.000`, and needs `decimals`), `length` (divided by 25.4 in inch output). Numbers are rounded the way PatioCNC always
rounded them (JavaScript's `toFixed`: an exact tie goes up), and zero is never written `-0`. The four formats above are
the defaults; a package's `[format]` adds formats or replaces them by name.

```toml
[words]
X = { format = "xyz", mode = "as_given" }   # written when the move gives the axis
Y = { format = "xyz", mode = "as_given" }
Z = { format = "xyz", mode = "as_given" }
I = { format = "xyz", incremental = true }
J = { format = "xyz", incremental = true }
F = { format = "feed", mode = "as_given" }  # written when the feed changed, and after a tool change or a pause
S = { format = "rpm" }
P = { format = "seconds" }
```

The words the engine gives values: `X Y Z` (the target of a move; with `:park`, the park position), `I J` (the arc centre
from its start: `incremental = true` is the only kind), `F` (feed), `S` (spindle speed), `P` (dwell). Tool and offset
numbers are variables (`T{tool.number}`), not words. The **mode** decides when a word is written:

| Mode | Written when |
|---|---|
| `as_given` | the event gives it: an axis the move changes, the feed when the generator says it changed (or after a tool or pen selection or a pause). The built-ins use it, so their text is the generator's decision. |
| `modal` (or `modal = true`) | its text differs from what this word wrote last. After a tool change and a stop (the changer or the operator may have moved the machine) it is written again on the next move along it: X and Y on a move across, Z on a move up or down. A reset never adds an axis to a move, so the X/Y move after a tool change does not come down from the changer's height on the way. A section start changes nothing. |
| `always` (the default, or `modal = false`) | it has a value: an axis writes the full position on every move. |

Defaults when a word is left out: X, Y, Z and F `as_given`, the others `always`, in the formats above.

```toml
[modal]
motion = { codes = ["G0", "G1", "G2", "G3"], always = ["G0", "G1", "G2", "G3"] }
```

`{G}` is the motion code of a move (`G0` rapid, `G1` cut, `G2`/`G3` arc). A code in `always` is written on every move; the
others only when the motion changes (TX-35 style: `always = ["G0", "G2", "G3"]` leaves out repeated `G1`). `motion` is the
only group; left out, every code is written every time.

```toml
[templates]
on_open = "{units} G90 G17 G94 {wcs}"
on_section = ""
on_section_end = ""
on_section_tool = "(Tool: {tool.name|comment})"
on_rapid = "{G} {X} {Y} {Z}"
on_linear = "{G} {X} {Y} {Z} {F}"
on_circular = "{G} {X} {Y} {I} {J} {F}"
on_dwell = "G4 {P}"
on_command = """
?spindle_on: M3 {S}
?spindle_off: M5
?stop: M0 ; {message}
?optional_stop: M1 ; {message}
"""
on_comment = "({text})"
on_close = """
G0 {X:park} {Y:park}
M2
"""
```

What it writes for the test program (`patio-gcode --check-post builtin:grbl`):

```
(PatioCNC - test program)
(Stock 100 x 50 x 12 mm; XY0 = lower-left corner of stock, Z0 = top surface)
G21 G90 G17 G94 G54
G0 Z5
(Tool: 1/8in flat -end- mill)
M3 S18000
G4 P2
(Operation 1: outside, tool 3.175 mm)
G0 X10 Y-2.5
G0 Z0.5
G1 Z-1 F250
(Pass 1)
G1 X20 F800
G1 X30 Y10
G3 X20 Y20 I-10 J0
G0 Z5
M5
M0 ; Change tool to 6 mm, then touch off Z0 and resume
(Tool: 6 mm)
M3 S12000
G4 P2
(Operation 2: pocket, tool 6 mm)
G0 X40 Y20
G1 Z-0.5 F300
G4 P0.13
G1 X50 Y20 F1000
G0 Z5
M5
M0 ; Operation 2 done: resume when ready
M5
G0 X0 Y0
M2
```

grblHAL and FluidNC are this file with another `name`. Mach3 / LinuxCNC changes `tool_change` to `atc` (with
`tool_numbers = "first_use"`, so a tool without a rack slot keeps its order-of-first-use number), `wcs_count` to 9,
writes `G40 G49 G80` in `on_open`, `T{tool.number} M6 (Tool {tool.number}: {tool.name|comment})` and `M0 ({message})`.
Marlin sets `spindle = "manual"` and `comments = "semicolon"` and writes its stops `M0 {message|plain}`.

## Handlers

Each event goes through one handler. A handler left out of `[templates]` gets the default below; `""` writes nothing.

| Handler | Called for | Flags (`?name:`) | Variables and words | Default |
|---|---|---|---|---|
| `on_open` | the setup, after the two header comments | | | `{units} G90 G17 {wcs}` |
| `on_section` | an operation starts | | `section.number`, `section.name` | nothing (the generator writes the operation's description as comments) |
| `on_section_tool` | a tool is put in: the first, and each change | `first`, `has_next` | `tool.number`, `tool.offset`, `tool.name`, `next_tool.number`, `next_tool.offset`, `next_tool.name`; `{S}` the speed it starts at | `manual`: `(Tool: {tool.name\|comment})`; `atc`: `T{tool.number} M6 (Tool {tool.number}: {tool.name\|comment})`, and `G43 H{tool.offset}` with `length_offset`. The tool only: the spindle stop before it and the start after it are events of their own (below) |
| `on_section_end` | an operation ends (after its pause) | | `section.number`, `section.name` | nothing |
| `on_rapid` | a rapid move | | `{G} {X} {Y} {Z}` | `{G} {X} {Y} {Z}` |
| `on_linear` | a cutting move | | `{G} {X} {Y} {Z} {F}` | `{G} {X} {Y} {Z} {F}` |
| `on_circular` | an arc (fitted, or an arc event) | | `{G} {X} {Y} {Z} {I} {J} {F}` | `{G} {X} {Y} {Z} {I} {J} {F}` |
| `on_dwell` | the spin-up wait, a requested dwell | `spin_up`, `requested` | `{P}` | `G4 {P}` |
| `on_command` | spindle start and stop, operator stops | `spindle_on`, `spindle_off`, `stop`, `optional_stop`, `coolant_on`, `coolant_off` | `{S}` (spindle_on), `message` (stops) | `M3 {S}`, `M5`, `M0 ({message\|comment})`, `M1 (…)`, `M8`, `M9` |
| `on_comment` | a comment | `info`, `operation`, `pass`, `warning` | `text` | `({text})` |
| `on_close` | the end of the program | | `{X:park} {Y:park} {Z:park}` | `G0 {X:park} {Y:park}`, `M30` |

In every handler: `units` (`G21` or `G20`), `wcs` (the work offset), `prop.<name>` (a property's value), and any true/false
property as a flag. `tool.number` is the tool's resolved number and `tool.offset` its length offset register (see "Tool
numbers").

**One spindle start and one stop per tool.** At a tool change the program sends three things in order: the spindle stop
(`SpindleOff`, through `on_command ?spindle_off`, when the spindle runs; see `stop_spindle_before_tool_change` below), the tool
(`on_section_tool`), and the spindle start (`SpindleOn`, through `on_command ?spindle_on`, with `{S}`). So `on_section_tool` writes the
tool and its offset only: an `M5` or an `M3` in it would come on top of the program's own (`M5` twice, `S18000M03` then `M3 S18000`),
and the export refuses both. Write the spindle start in the form your controller wants in `on_command` (`?spindle_on: {S}M03`).

## Tool numbers

The rack slot belongs to the machine, not the tool. At export, each tool the program uses gets its number, first match wins:

1. the machine's tool rack: an entry `{ "tool_id": "…", "number": 5, "length_offset": 15 }` in the machine's `toolTable`;
2. the tool's own `number` (set in the tool manager);
3. the order of first use (1, 2, 3…), only when `caps.tool_numbers = "first_use"`; these numbers skip every number that
   steps 1 and 2 gave to a tool of the same program, so a numbered tool used later never shares its number.

With `tool_numbers = "required"` a tool that reaches step 3 stops the export with its name. Two different tools of one
program on the same number stop the export with every post. `{tool.offset}` is the rack entry's `length_offset` (when the
number came from the rack), else the tool's own `length_offset`, else the number: `T5` gets `H5`. A program split into one
file per tool numbers each file on its own, so with `first_use` a tool can have another number in its own file than in the
whole program; give the tools rack slots when that matters.

The spindle start, the spindle stop and the stop for the operator must write a line (with `atc`, the tool change too): a
template that writes nothing for one of them stops the export, so a stop can never vanish from a program.

## Template rules

- A template is lines; blank lines and the whitespace around each line are left out.
- `{X}` is a word: its letter and value, or nothing (by its mode). `{X:park}` is the park position (axes the park does not
  give: the current position). `{G}` is the motion code. Write `{S}`, not `S{S}`: the word writes its letter, and a letter
  right before its own word is a load error.
- `{name}` is a variable; `{name|comment}` makes it safe inside a comment (plain ASCII, `(` `)` as `-`, `″` and `"` as
  `in`, `~` as `-` and no `!`: GRBL acts on both even in a comment); `{name|plain}` makes it a plain message (ASCII, no `;`
  `(` `)` `!`, `~` as `-`, a space between a letter and a number so "Z0" does not read as a move, trimmed). `{{` and `}}` write braces.
- A placeholder with no value takes the whitespace before it with it: `{G} {X} {Y} {Z}` writes `G0 X10 Z5` when Y did not
  change. A line with placeholders of which none has a value is left out (a move that writes nothing, a park the program
  does not have). A cut that moves no axis only sets the feed (the built-ins write `G1 F800`); with a `modal` F it writes no
  line, and the next cut carries the new feed (`X21.588F800.0`, as VCarve writes it).
- `?name: rest` writes `rest` only when the flag or true/false property `name` is on; `?!name: rest` only when it is off.
- A line that is `( … )` as a whole is a comment, written in the post's comment style: `paren` as it is, `semicolon` as
  `; …` (trimmed), `none` not at all. A `( … )` that ends a command line is an inline comment: ` (…)`, ` ; …` or left out.
  The machine's own start and end lines get the same treatment for whole-line `( … )`. A `;` in a template is plain text,
  so a paren-comment post can still write GRBL's `M0 ; message` for senders that show it.
- Nothing else: no loops, no expressions. Everything is checked when the package loads: an unknown word, variable, filter,
  flag, property, handler or key is an error with the file, the line and the fix, and so is a word or variable used in a
  handler where it has no value (`{tool.number}` in `on_rapid`).

Arcs need no template work: the engine fits runs of short cuts as arcs (on the numbers as your formats write them, from where
the program has the tool; the text of other lines, a stop message or a tool name, gives no position) and renders each through
`on_circular`, in any format, whenever `caps.arcs` is not `none` and the machine has the `arcs` property on (trochoidal loops
always). Line numbers (`N10`, step 10) and the machine's own start and end code are added by the engine after everything else,
for a package that has the `line_numbers`, `start_code` and `end_code` properties. With `caps.dwell = "none"` a requested dwell
(a pen's rest) is left out and the export notes how many.

## Properties

```toml
[properties]
stop_spindle_before_tool_change = { type = "bool", default = true, title = "Stop spindle (M5) before M06" }
park_z = { type = "number", default = 30, title = "Park height" }
```

Types: `bool`, `int`, `number`, `text`, `enum` (with `options = ["a", "b"]`). A `bool` property switches `?name:` lines;
any property is written with `{prop.name}`. Inline values must contain no CR or LF, including manifest defaults and enum
options chosen as defaults. Put multiline startup commands in `start_code` without interpolating it inside a template line.

The values are the machine's: `post_props` in its `machine.json` (and in the project's copy of the machine), a property left
out takes the package's default. The machine manager's Post tab is a form made from the package's `[properties]`; a value equal to
the package's default is not stored, so a machine follows the default when the package changes it.

```json
"post": "local",
"post_props": { "stop_spindle_before_tool_change": true, "line_numbers": true, "start_code": "M8\nG4 P1" }
```

A value of the wrong type (`"line_numbers": "yes"`, an enum value not among its options) and a name the package does not have
(a typo such as `stop_spindel_before_tool_change`) stop the export with the machine, the property and what it must be: a
mistyped name would otherwise leave a setting the person believes is on at its default. A whole number is fine for a `number`.

Six property names are **well known**: PatioCNC reads them itself, so a package that has one must give it this type. The five
built-ins have the first four (`line_numbers`, `arcs`, `start_code`, `end_code`, all off or empty by default); the TX-35 package has
`arcs` (on by default), `start_code`, `end_code`, `stop_spindle_before_tool_change` and `park_z` besides its own `preselect_next_tool`.

| Name | Type | What reads it |
|---|---|---|
| `line_numbers` | bool | the engine numbers every line (`N10`, step 10), after everything else |
| `arcs` | bool | the engine fits arcs over the whole program, not only trochoidal loops |
| `start_code`, `end_code` | text | the engine puts these lines in before the first lift and before the last line (blank lines and the spaces around a line left out; whole-line `( … )` in the comment style, its comments in plain ASCII without `!` and with `~` as `-`) |
| `stop_spindle_before_tool_change` | bool | the generator (whether the program stops the spindle before a tool change) and the export's tool-changer check (below) |
| `park_z` | number | the generator: the park height at the end (mm, work Z), and the lift before every tool change of an `atc` post |

`stop_spindle_before_tool_change` (the machine's value, else the package's default), on an `atc` post that has it: on, the program
stops the spindle once before every tool change while it runs (a `SpindleOff`, written by `on_command ?spindle_off`; none before the
first tool, none after a pause that stopped it already); off, the program writes no stop of its own and the controller's tool-change
macro stops the spindle. A post without the property (the built-in Mach3 / LinuxCNC) gets the stop as PatioCNC always wrote it. The
export reads the finished text and refuses it, with the property on, when an `M6` comes while the spindle runs or an `M5` right before
an `M6` finds the spindle stopped already (a stop written twice); with it off, when an `M5` comes right before an `M6`.

`park_z`: the program's last move goes up to this height, then across to X0 Y0 (`on_close` writes `G0{Z:park}` before
`G0{X:park}{Y:park}`; the cross-check requires that order), and on an `atc` post every tool change starts with a lift to it (as
Vectric lifts to its home Z). Never lower than the program's last lift: the export notes when it raises it. The machine's own parking height
(`park` in `machine.json`, mm above the stock) takes its place at the end of the program, not before a tool change. A post without `park_z`
(every built-in) parks at the height of its last lift, or, with a parking height set, gets one more rapid up to it before `on_close`.

## Rhai handlers

Put `post.rhai` beside `post.toml` in a local package. Define a function with a name from the [handler table](#handlers)
and two parameters. Each such function takes over its handler. The other events use their manifest or default templates.
The manifest supplies the capabilities, formats and properties for both kinds of handler.

This property under `[properties]` lets the author turn on a section label for a machine.

```toml
label_sections = { type = "bool", default = false, title = "Label each section" }
```

```rhai
fn on_section(event, ctx) {
    if ctx.props.label_sections {
        block("(Section {section.number}: {section.name|comment})");
    }
}
```

The script can define helper functions at the top level. Each handler receives a fresh event and a read-only context.
`ctx.props` contains the validated property values, with defaults applied. `ctx.units` is the units word, `ctx.wcs` is
the work offset word, and `ctx.safe_z` is the safe height in millimetres. A `number` property is a Rhai float even when
the machine supplies a whole number. An `int` is a Rhai integer, and `text` and `enum` are strings.

`event.flags` contains the boolean flags from the handler table for that handler. Missing optional values within a
handler's event are `()`. Each event has the following additional fields.

| Handler | Fields |
|---|---|
| `on_open` | `flags` only |
| `on_section`, `on_section_end` | `section.number` (one-based), `section.name` |
| `on_section_tool` | `tool`, `next_tool` (each with `number`, `offset`, `name`), `rpm` for the upcoming spindle start |
| `on_rapid`, `on_linear`, `on_circular` | Target `x`, `y`, `z` in mm, and `x_given`, `y_given`, `z_given` for the axes the event supplies. Linear and circular moves also have `feed` (mm/min) and `write_feed`. Circular moves have offsets `i` and `j` in mm from the start, and `clockwise`. |
| `on_dwell` | `dwell` in the unit declared by `caps.dwell`, or `()` for `none` |
| `on_command` | `rpm` on spindle start, `message` for a stop |
| `on_comment` | `text` |
| `on_close` | `park.x`, `park.y`, `park.z` in mm, with `()` for axes left out of the park |

Use these helpers for output.

- `block("{G}{X}{Y}{Z}{F}")` requests one line. The engine expands words, conditions and filters using the template
  rules above. Adjacent words suit a compact dialect, while spaces between the placeholders keep the words apart.
  Values interpolated into a block must fit on one line. A motion handler can use the provided words to retain the
  manifest's rounding and modal behavior.
- `comment(text)` filters plain text for a comment and uses the post's comment style.
- `warning(text)` adds an export note.
- `error(text)` stops export at the call's file and line.

The engine handles line numbers and the source map. Arc fitting calls `on_circular` for a fitted run and treats each
scripted non-motion event as a boundary. Test the script with `patio-gcode --check-post` using the machine folder,
package folder or its `post.toml`. That command renders the fixed test program. A project export also reads back
the final text and checks its motion and, for tool changers, tool changes and offsets.

The sandbox has no filesystem, network or process APIs. It accepts up to 64 KiB of source, 64 functions, 32 levels
of syntax nesting, 16 call levels and 64 active variables per scope. The operation budgets are 100,000 per event and
20 million per render. Values can hold up to 16 KiB of string data and up to 256 array entries and 256 map entries,
including nested values. Map keys have a 128-byte limit. Assign to local variables to build new arrays or maps.
The script can make up to 64 output requests per event and 250,000 per render, with 4,096 bytes per line and
16 MiB of script output per render. A script error or a limit violation aborts the export.

## A machine with its own post

A machine is a folder under PatioCNC's config folder (`~/.config/patiocnc/machines/<folder>/` on Linux, set
`PATIOCNC_CONFIG_DIR` to use another): `machine.json` with the machine's settings, and for a post of its own the package
beside it.

```
machines/tx35/
  machine.json     # "post": "local", "post_props": {...}, the tool rack ("toolTable"), work area, speeds...
  post.toml        # capabilities, formats, properties and templates
  post.rhai        # optional Rhai handlers
```

Edit the package files there, then use **Reload** in the machine manager to read them back. A project carries a copy of its machine, and with `"post": "local"` that copy carries the package's
files and their SHA-256 (`post_package`), so the project writes the same G-code on any computer and generating reads no
file, including when a handler is scripted. When the copy differs from the package in the installed folder of the same machine, `patio-gcode` says so (and uses the
project's copy); the app asks which one to use when the project is opened ("Use the machine's current post" or "Keep the project's
post"; until you answer, the installed one is in use). A package that
does not load, or a machine with `"post": "local"` and no `post.toml`, stops the export with the machine, the folder, the file,
the line and the fix: there is never a silent fall back to a built-in.

```bash
patio-gcode job.project.json --machine ~/.config/patiocnc/machines/tx35 -o job      # job.nc (the post's extension)
patio-gcode --check-post ~/.config/patiocnc/machines/tx35                            # with the machine's property values
```

`--machine` uses the folder's machine (its post, properties and tool rack) instead of the project's copy. A user post writes
millimetres only: an inch program (`--imperial`, a machine set to inches) is refused with a message. To start from a
built-in, copy its manifest from [`src/post/builtin/`](../../src/post/builtin) into the folder and set `"post": "local"`; the
same project then writes the same bytes until you change it. File → Machines → Export writes the folder as one
`.patiomachine` file (a zip of `machine.json` and the post files; a post that does not load is not exported), and "From a
file…" imports one into a new folder.

## What the export checks in your text

Every program a post writes is read back by `verify`, which parses the final text itself and shares no code with the engine.
What it knows of your package is a small description built from the manifest: the comment style, that `I`/`J` are from the
arc's start, whether every motion code is written on every move (`[modal] motion always`), the dwell unit and the decimals
of `X`/`Y`/`Z`/`I`/`J`. It reads text without spaces (`G1X74.934Y70.699Z8.200`, `M06T11`, `G43H11`), lines that continue the
last motion (`X76.242Y69.401`), padded numbers and line numbers. Two checks stop the export:

- **The moves are the program's moves.** Each move line must go where the program's next move goes, in order, within half a
  unit of your last decimal (0.0005 mm with 3 decimals) plus 1e-9. A fitted arc must end where the cuts it replaces end, with
  every one of them on the arc within the fitter's tolerance (0.005 mm) plus the rounding of the numbers, going round its way.
  A move the program has that goes nowhere at your resolution (a feed-only `G1 F800`, a modal word that does not change) may be
  missing; a template line that goes nowhere (`G0{Z:park}`) may be extra. The machine's own start and end code is not checked
  (the export notes it when it has moves). The error names the line, its text and where the program goes instead.
- **With `tool_change = "atc"`, tool changes are safe:** the `T` loaded at each `M6` is the tool the program changes to (and
  every `T` word is one of its tools); the spindle runs for every cutting move (a pen draws with it off: after `(Pen: …)`, or after
  an `M6` with a pen's tool number when the post writes no comments) and starts once per tool (an `M3` while it runs at that speed,
  with no `M5` or `M6` since, is refused); with `stop_spindle_before_tool_change` on, no `M6` while it runs and one `M5` per tool
  change, with it off no `M5` right before an `M6`. With `length_offset = true`: no Z move in work coordinates before the first `M6`
  and its `G43` (`G53 G0 Z0` is in machine coordinates), a `G43` with that tool's `H` after every `M6` before the first Z move, and
  after every `M6` X and Y first: the first move that moves Z moves Z alone. An `M6` of a tool changer leaves the tool clear above
  the work, so the first sideways move after it is not taken for a move at an unknown height.
- **A park with a height** (`park_z`) goes up first, then across.

## The TX-35 package

[`examples/machines/tx35/`](../../examples/machines/tx35) is a machine folder with its own post: the TX-35's VCarve post
(`tests/data/tx35/TX-35_ATC.pp`) as a package, the manifest the spec shows (section "Post packages"). Its README says what it writes,
its settings, how to put your tools in its rack and what to check on the machine before cutting. What it uses of this page:

- no spaces and padded numbers (`trim = false`: `X74.232`, `Z14.280`, `F2500.0`), `modal` X, Y, Z and F, `G1` only when the motion
  changes (`always = ["G0", "G2", "G3"]`), no comments, no dwell, CR LF, `.nc`;
- `on_section_tool` writes `M06T{tool.number}`, the pre-selected next tool (`?preselect_next_tool:`) and `G43H{tool.offset}`; the
  spindle stop and start are `on_command`'s (`M5`, `{S}M03`);
- the properties `stop_spindle_before_tool_change` (default on), `preselect_next_tool` (off), `arcs` (on) and `park_z` (29.52, VCarve's
  home Z).

`tests/tx35.rs` compares what it writes with the VCarve files: header, tool changes and footer line for line but `M5` before each
`M06`, the first tool loaded before the first move and an `M5` before the park; the word style of every move.
