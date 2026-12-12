# CAM and machine safety

## From a project to a file

```
ProjectData ──► toolpath::generate ──► Program (IR: events) ──► post (engine + package) ──► G-code text ──► file
                    │ asks post::for_machine          │                     │ source map: line → event
                    │ for the Caps first              │                     ▼
                    │                                 └──────► crosscheck ◄── verify::read (the text, read back)
                    ▼                                                          ▲
               moves, time estimate                                  ATC checks (verify::AtcCheck)
```

1. **Generator.** `toolpath::generate` walks the operations and pushes `Event`s (rapid, feed, tool change, spindle, dwell, stop,
   comments, program start and end) into a `Program` (`program.rs`). It asks the machine's post for its capabilities first
   (`post::for_machine` → `Caps`: who changes tools, who runs the spindle, work offsets, arcs) and holds no dialect branches. Tool
   numbers and length offsets come from the machine's rack (`toolnum`).
2. **Post.** The machine's post renders the program: one engine (`post/engine.rs`) runs a post package (a TOML manifest with templates,
   `post/manifest.rs`, `template.rs`), a built-in or the machine's own. It fits arcs on the numbers as written, applies the word modes
   and writes the start and end code; it returns the text and a source map (which event wrote each line).
3. **Read back.** Before anything is saved, the text is read back on its own: `verify::read` parses it with the post's description of
   its own words (`ReadBack`: comment style, dwell unit, tool-change form), `crosscheck` compares the moves it read with the program's
   motion events in order, and for a tool changer `verify::AtcCheck` checks every change (the spindle stopped by one `M5`, a `G43` with
   the tool's `H` before the first Z move, X and Y before Z after the change). A post that drops, swaps, mis-scales or bends a move, or changes a tool unsafely, stops the export.

**The independence rule:** `verify`, `replay` and `crosscheck`'s reader see only the final text. They share no code with `toolpath`
or the posts (not even a number parser), so a mistake in the generator or a post cannot hide itself in the check. `crosscheck` gets
the program's events from the generator, but pairs moves by order, never through the post's source map, which a broken post could
get wrong. What the replay needs from the project (where the work zero is, how a stop line carries its message, a tool's name as a
comment writes it) it works out itself; the move record it builds, like the generator, is plain data in `moves`. `tests/independence.rs`
reads the source of `verify`, `replay`, `crosscheck` and `moves` and fails on any path into `toolpath` or `post`, naming the line.


## Cache and geometry contracts

In src/toolpath/pipeline.rs resolve computational inputs once. Prepare independent misses in parallel, then plan in operation order. A preparation hit cannot certify motion. Key the plan by preparation, planning environment and exact incoming position. Include both tools, raw and effective machine constraints, clamps, holder, motion model and stock where they influence the result. Compare cold, warm and cache-disabled paths after edits. Rebuild render guards even on hits. See the [module map](modules.md) for the concrete types.

## V-carve regression boundaries

- Reject malformed clamps before planning and check cuts and flat clearing against the active tool envelope (#102). Exercise invalid and blocking clamps together and GUI export after a previously successful generation. A general warning or successful readback cannot establish physical clearance.
- Validate even full retracts against known travel, stick-out and obstacles. Unknown setup information cannot justify a shortcut. Keep conservative fallback distinct from proven clearance.
- Bound swept-depth evidence by segment endpoints. A sloping cut cannot clear beyond its end. Credit only stock actually removed by the accepted trajectory, including fitted arcs. Recheck walls, depth, engagement and stock evidence in execution order. Fall back to linear motion when proof fails.
- Keep independent replay and negative controls for missing cuts, excessive depth and unsafe links. Sampled coverage is not a continuous proof. See tests/vcarve_optimization.rs, tests/common/vcarve_clamps.rs and [historical measurements](../reference/benchmarks/README.md).
