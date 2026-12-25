# Document and geometry

## Data

- A project is `ProjectFile { data: ProjectData, .. }` (`src/model.rs`), saved as JSON. The structs mirror the file
  format of the old browser app; keys this version does not know are ignored.
- The project carries a copy of its machine (`ProjectData.machine`): the post it names (`"builtin:<name>"` or `"local"`), the post's
  property values, the tool rack and, for a post of its own, the post's files with their hash. So a project writes the same G-code on
  any computer and generating reads no file.
- Translate supported names once at [import](../legacy.md). Machine files of older versions are refused, never filled in (decision G23). A pre-0.8 project opens (its drawing, tools and operations),
  but its machine copy names no post reference, so it cannot export until its machine is chosen again (`machines::old_machine_note`). Another migration handles the project-wide air-cut switch, which
  goes onto each operation (dropping it would cut what was meant as an air cut).
- Lengths are millimetres; feeds are mm/min. Loop points are integers in 1/1000 mm.
- `ProjectData` holds the stock, `sheets` (the second and further [sheets](#sheets)), `loops` (every drawn shape), `groups` (placed text, imports, linked features and generated sets), `layers`, `arrays` (live grid
  arrays: only their originals are shapes in `loops`), `parts` and `instances` (groups, called Parts in the code: a `PartDef` holds shapes in its own
  coordinates, each `PartInstance` places it, moved, turned, mirrored, skipped or hidden; a `PartDef` can place others through `children`;
  one that is placed more than once is a linked group), `cut_order` (below), `ops` (operations), `tools`, `clamps`, the
  optional `backdrop` picture and 3D `relief`, and the machine.
- Every shape, Part, Part shape, instance and further sheet has an id from one id space (`ids`), so the selection is a set of ids and the kind of
  each follows from the id (`selection::SelItem`). Ids at or above `expand::EXPANDED_ID` belong to shapes the expansion makes and are
  never saved.
- A shape group may carry the **saved record of a generated set** (`ShapeGroup::generated`, `model::generated`): what it takes
  to make the set again with the settings it was made with (a box's form values and plates, the sources of a relief from shapes,
  a fitted set's drawing). It is optional and not written when absent. It is read leniently: a record of a kind or version this
  build does not know, or one that does not read, is dropped and the file still loads, the shapes staying ordinary shapes. A
  record must name exactly its shapes in its scope (the drawing or one Part); `model::generated::repair` drops one that no longer
  does, on load and after structural commands (it runs with `shapes::repair_refs`), and `ids::normalize` drops one that names an
  id two shapes share before it renumbers them. A reference is dropped, never pointed at another shape. A field added to a record
  raises that kind's version, because an older build writes a record of a version it knows back without the keys it does not
  know.
- **One expansion** (`expand`): live arrays and Parts become plain shapes before anything cuts them. `expand::for_cutting` (and
  `cutting`) gives the project as it is cut: array copies, the shapes of every instance that is not skipped, and the Part tabs of
  manual-tab operations, with no array, Part or instance left. An operation that cuts whole layers (`OpParams.layers`) is linked
  there to every shape on them, once, so the generator only ever reads links; `ProjectData::cut_by` and `op_cuts` answer "which
  operations cut this shape" the same way for the window. `expand::for_display` gives the synthetic shapes the canvas draws and
  picks, each with its provenance (`ShapeRef`: the source shape, the instance, the array cell, skipped). Generation, the checks, the
  sheets, the setup sheet and the stale-operation test all go through `for_cutting`, so the strategies, the posts and the readers never
  see a Part or an array (`tests/independence.rs` checks this).
- **Groups inside groups** (`nesting`): `Defs::levels` is the one walk through an instance and the groups nested in it, with the
  placements composed; cutting, display, picking, boxes and Ungroup use it. `nesting::check` bounds depth and size and
  refuses circles; the loader, every typed edit and generation ask it. A project without nested groups has no such limit.
- **The group editor** works on a project of its own (`parts::edit_session`), one for each open level. `ProjectData.opened`, which is never
  saved, says where the group was opened and which definitions have copies outside it: those count as linked (`nesting::elsewhere`).
  *Done* (`commands::parts::commit_session`) writes back
  everything the session changed, as one step: the Part, the groups made in it (they become groups inside the Part), and the rest of
  the project, field by field (`parts::session::carry_over` names every field, so a new one does not compile until it is decided on).
  A Part cannot hold a live array: its copies become shapes and groups, with a note. What the project refuses changes nothing and
  leaves the editor open with the edits, and says why; what was to follow (Save, an export, leaving Design) does not happen.
  `cut_order::keep_edited` keeps the cutting order. When `cut_order` cannot name it for a new linked copy, that copy becomes a
  group of its own, with a note.
- **Grouping originals of a live array** (`parts::make_part`): the instance is an original in their place when what is cut stays
  exactly the same; else, or when the selection is not all of one array, the array is flattened first and its copies stay as loose
  shapes, with a note (`parts::live` decides, for ungrouping too).
- **Ungrouping a live array's original** (`parts::breaking::break_all`): the loose shapes are the array's originals when what
  is cut stays exactly the same; else the array is flattened and its copies are broken up too, with a note.
- **The cutting order** is the default (loose shapes, their array copies, instances, their copies) unless `cut_order` names grouped
  shapes among the loose ones (`cut_order` module). A shape in a linked copy has no name of its own there, so an order that would
  need one is refused, and `arrays::flatten` then makes the copies groups of their own.
  When something goes, `cut_order::keep_rest` keeps the order of the rest; a step that cannot, and an ungrouping that cuts in
  another order, says so in a note.
- **Group commands** (`commands::groups`) are worked out on a copy of the project and are all or nothing. `cut_order::keep` puts the
  shapes back in their order, and `parts::same` compares what is cut before the step is made: the same shapes, order, start points
  and tabs. When a start point or tab comes out a rounding error away, the program itself is compared. `why::groups` holds the
  reasons for a refusal. One locked member locks a new group, and a locked group is not opened for editing until it is unlocked
  (`why::groups::open`). `parts::make_part` alone promises less: start points and tabs stay to the last bit where a value for that
  exists.
- **Design tools on groups** (`parts::lift`): a tool sees the shapes of the selected unlinked groups loose, where they are on the
  stock and with their own ids, and what it leaves goes back into the group it came from, or into the nearest group around all its
  sources. Shapes it did not change are put back to the bit. `ToolContext::lifted` and `lift::through` do this, so a tool sets
  `TypedTool::THROUGH_GROUPS` and knows nothing of groups. The order is
  repaired with `keep_rest` while the shapes are loose, and `cut_order::keep_lowered` gives it to the groups; `keep_rest` is not used
  after that. A group with linked copies or in a live array is
  refused with the reason.
- **Groups of PutiaCNC projects** become groups on opening, by the same code as the command ([L-PROJ-05](../legacy.md)). The model has no
  other kind of user group.
- **The mark `PartDef::whole`** is set on groups made with the Group command and on PutiaCNC groups, and stays through every group
  command, the group editor and copies. Imports and generators do not set it. Only `pick::whole_group` reads it: a click on a shape of
  a marked group is meant for the whole group in Operations too. It is not written when it is not set.
- **A layer** is selected with `objects::select_layer`: loose shapes and the shapes of groups at any depth, each by its own id. An id
  of a group's shape stands for that shape in every copy, so an operation or another layer given to it reaches all of them.
- A `LoopData` is either a legacy shape (its points `pts` and drawn-shape hints are its geometry) or a native one (CV2a): its contour (`model::native`) is authoritative and its `pts` are derived from it at 0.005 mm, never saved. An edit that changes the points, the closure or a drawn-shape hint without knowing the contour makes it a legacy shape: `LoopData::native` then answers `None` and a save writes the points (`shapes::make_polygon` drops the contour explicitly). Move, rotate, mirror, scale, array copies and Part placement keep it native (`LoopData::transform_native`; a non-uniform scale turns arcs into cubics, and `ce` becomes the earlier bound times the map's largest stretch plus the new error). Files carry native geometry in within a budget of derived points per load (`native::with_point_budget`); `commands::curves` adds and edits it (add a contour, replace one as one undo step or as a continuous drag, reverse, convert to polyline). An edit that would take the project's native points past `MAX_LOAD_POINTS` is refused (`EditError::TooManyCurvePoints`), so every saved file opens again. An edit that turns a native shape into a polyline is made, and `Document::take_follow_note` names it, saying that Undo brings the curves back (the CVD4 amendment); converting on purpose gives no note.
- Each `LoopData` has `ops: Vec<OperationId>`: operation IDs referencing the same editable geometry. The scalar JSON `op` number is accepted (0 = none); shared geometry uses an array. Membership edits affect only the chosen operation. Split exports intersect memberships before generation, so a shared outline cannot leak another operation into a file.
- `LoopData::grp` names the text, import, linked feature or generated set a shape belongs to. A placed text and a linked feature are
  selected, moved and copied as one unit; an import's shapes are not.
  `selection::unit_of` is the single place that decides this. For Align, Distribute and Nest, `selection::join_linked` also puts a
  linked result in one unit with its selected sources.
- A linked feature (`shapes::linked`: Tile Fill, Linked Offset, Fillet and Inlay) is a `ShapeGroup` with `linked` set: its settings
  and the stable ids of its sources. Its shapes are ordinary outlines that operations cut. `Document` refreshes them after every edit,
  in the same undo step, in dependency order, and skips a feature whose inputs did not change (`linked::Memo`). The refresh repeats
  until a pass changes nothing (an inlay follows whatever its pocket cuts, which can be another feature's result), so a refreshed
  project is one a further refresh leaves alone. An invalid or outdated
  feature keeps its last outlines; generation refuses it when an operation cuts them (`linked::check_cutting`). A feature can also be
  in a Part, with all its sources (`why::make_part` refuses to take it apart): refresh and check then work on that definition alone
  (`linked::scope`). A Part that is only moved has its results made where they are on the stock, so they round as on the drawing. Where
  a definition is placed more than once, its first cut copy counts for that. When another copy counts from then on (delete, Skip
  cutting, turn), the results stay as they are, up to 1/100 mm from what the settings make there (`linked::kept`); one that is
  further away, or that cannot be made there at all, loses its link and is named in the follow note. The
  exception to rigid placement is a plug put on a sheet: it stays in its place there wherever its Part goes, so moving that Part
  writes its definition, and the Part can be cut in one place only. A linked pocket whose plug is cut has
  exactly one plug, which fits it: `check_cutting` refuses anything else, on the drawing too (a project with one opens and keeps its data, but
  gives the reason instead of a program until corrected). Loose outlines are what
  the feature makes, point for point. The group editor shows a group on the stock but
  stores feature settings in the group's own coordinates; a tile fill is made in those there too (`linked::scope::in_opened`), so the
  editor shows what the group makes. Ungrouping (`parts::breaking`) keeps the outlines that are cut:
  a feature the drawing does not make just so loses its link and is named in the follow note. An inlay stays linked at any angle:
  when its Part is turned or mirrored, the plug beside the pocket gets the optional `turn_deg`, the directions its settings count in
  (`linked::placed`), and its outlines keep the rounding, and after half a turn the order, they had there. The key is written only
  for such a plug and does not raise
  the file version.
  Its last step, and that of Unlink, is `linked::keep_outlines`: it compares what is cut before with what is cut after the
  refresh that follows, and unlinks a feature or does nothing, with the reason, when that differs. A result changes
  only through its sources or its settings: `why::linked`, `why::reshape` and `why::reshape_selection` refuse editing it alone.
  The refresh is journaled: see [editing and saved state](#editing-and-saved-state).


## Sheets

A project can have several sheets of material ([plan](../plans/sheets.md)), side by side in the one drawing. In the app
only an inlay's plug makes a second one so far. The generator itself takes one sheet: it refuses such a project as a whole
(`pipeline::resolve_job`), so programs come from `sheets::generate_cached`.

- Sheet 1 is `ProjectData::stock` with `clamps`, its corner at (0, 0); its id is `ObjectId::NONE`. The others are `ProjectData::sheets`. Read them through `sheets::all`.
- A shape is cut from the sheet that covers most of its bounding box (`sheets::Places`), decided on the expanded shapes and never stored. With one
  sheet everything is on it. With several, what touches none is not cut.
- `sheets::jobs` gives one ordinary one-sheet project per sheet, with every operation under its own number; `sheets::generate_cached` runs
  the ordinary generator on each.
- An inlay's plug is beside its pocket or was put on a sheet: `OpParams::sheet` (`Some(NONE)` is the first). It says where the plug is made;
  what cuts it, and what its depths are measured against, is still the sheet it lies on. `shapes::put_plug_on_sheet`
  is the one way to change it. A sheet made for a plug goes when the plug leaves it and nothing else is cut from it (`sheets::plugs::release`).
  When a plug's sheet is removed, the plug stays where it is drawn, beside its pocket from then on.
- Nothing asks `data.stock` how thick the stock is: `sheets::under` says it for shapes (nothing, one thickness, or several), `sheets::Cuts` which
  sheets, thicknesses and materials each operation cuts, `sheets::or_first` which sheet an id means. `tests/sheet_tools.rs` lists the files that
  may read the first sheet themselves, each with its reason. The app's active sheet is `CanvasState::sheet`, read with `App::active_sheet`; a tool gets
  it in `ToolContext::sheet`.
- A generated set (fingers, a box, fitted joints) is made for the thickness it lies on. A new thickness makes again only the sets on that sheet, and a
  set moved to another thickness is made for it in the same step. A drag does that once, as its last frame
  (`Document::follow_moves_at_end`), so passing over a sheet changes nothing. Over two thicknesses it stays as it was, with a note; beside the sheets it keeps
  the thickness it was made for.
- A sheet with the Z zero of the first one keeps it when that changes (`sheets::zero`). Each sheet has its own checks (`checks::run_sheet`): most read the
  sheet's one-sheet project, a `Stage::Sheets` check reads the whole project too (another Z zero, a plug on another sheet than its pocket).
- `sheets::check` (at most 200, whole-millimetre places, no two over each other) is applied by the loader and by every edit.
- `commands::sheets` changes them, one step each. `sheets::layout` finds room for a new sheet and moves the others, with everything on them,
  when one grows. The copies of a live array follow their originals. The returned `Effects` name what is no longer cut, or is cut from elsewhere. *Duplicate* leaves out an inlay, whose plug follows
  one pocket, and names it.

## Identity and durable state

Operation references use `Option<OperationId>` in Rust where absent, encoded as zero on disk. `LayerId::FIRST` is a real zero. Keep the integer allocation high-water mark across undo. Never substitute positional toolpath indices for persistent IDs.

Shapes, Parts, Part shapes and instances share one `ObjectId` space. The wire value is a bare `u64`. Zero means unassigned on a new shape or absent on a manual tab. `ObjectId::from_wire` preserves the full range so `ids::normalize` can repair zero, duplicate and reserved IDs together and follow unambiguous Part and tab references. The allocation counter `sid` remains a raw integer; the `Document` selection is a `Selection` (`BTreeSet<ObjectId>`), and picks, selection units and object-list rows carry `ObjectId` too. Display expansion carries a `SyntheticId` alongside unassigned geometry and `ShapeRef` provenance. Picks resolve to editable source IDs. The temporary cutting projection encodes the reserved numbers in loop and tab IDs so existing consumers see the same identities.

Use src/persist.rs for atomic replacement. A project save is `persistence::save_to` (core decides the file's name and which tools it carries; the app only picks the path). Project saves, abandoned-session snapshots (gui/src/recovery.rs, separate locks) and [setup restore](../user/recovery.md) have distinct lifetimes. A setup restore replaces local configuration and keeps the previous state. It excludes screen placement, recent projects and the open project’s copies. While the group editor is open, a snapshot holds the whole project with the edits made so far written back on a copy.

Unreadable settings and tool libraries are reported and moved aside by `persist::read_config`; core words the report (`SetAside::note`) and the app only shows it. If both moving and copying fail, the file stays where it is and the note says the next save replaces it with the defaults. Protect the original before retrying.


## Editing and saved state

`Document` is the production project writer. Its history is the inverse journal (`history::journal`): each step keeps the
typed `Change`s that undo it, its scope (drawing, project or both), a footprint of what it wrote and read, and the selection
around it. No step holds a project snapshot. `Document` takes only typed batches: `apply` (one step), `apply_selecting`
(one step that also sets the selection) and `apply_continuous` (a frame of the open gesture, closed by `end_continuous` and taken
back by `cancel_continuous`, which Esc calls during a canvas drag). Application commands in `src/commands/` build the batches:
hot paths (drags, nudges, node and tab edits, property values) build their replacements directly; structural commands (arrays,
Parts, generators, imports) run the existing project helpers on a private working copy and turn the
difference into typed changes (`commands::derived`, matched by stable id). The working copy never reaches the journal. The GUI
calls named commands only and never holds a project it can write to: the project panel's cards draw from the project as it
is and return what was asked for (`commands::panel::Intent`), which the panel makes after drawing, each as a frame of the
open gesture. Closure edits live in `commands::scripted` for tests, benchmarks and the screenshot scenes;
`gui/src/lints/writers.rs` keeps the rest of the GUI off them and off `&mut ProjectData` (the layer dialog's scratch copy aside). The document keeps a working copy equal
to the project between calls (`Document::take_working_copy`), so a gesture of working-copy frames clones the project only
after it changed. The refresh of linked features follows every batch and gesture frame that changed something: it runs
on a private copy, and what it changed joins the same journal entry as typed changes (`Journal::record_followed`; a gesture takes
it as part of the frame), so one undo takes back an edit together with what the results did to follow it. The pair is atomic: a
refresh the journal refuses refuses the edit or frame it follows (`EditError::FollowUp`), which changes nothing, keeps the redo list
and is reported like any refusal, so a result never stays behind its sources. Undo and redo never refresh: every
state an edit left is up to date, and a step that would reach one that is not is refused (`StepRefusal::Linked`), because the
steps still on the lists name the result's outlines as they were recorded. That is a drawing step that skips a later step of the
rest which a result reads too (the layers an inlay pocket cuts), or the redo of such a step after the drawing changed; a drawing
undo is also checked along the way the Edit menu then takes the skipped steps back, so the Edit menu's undo is not the one
refused (`Journal::step_keeps`). All of this costs copies of the project per step while the project has a linked feature, and
nothing otherwise. The headless `JournaledProject` neither refreshes nor checks. Generated
shapes (`generators`: the registry, its typed dependencies and the coordinator) are not refreshed by `Document`: a command
that changes what they depend on runs the coordinator on its working copy (`commands::regen`), so the edit and what followed it
are one batch, and undo and redo replay that batch without running a generator. A refused batch changes nothing; the document keeps the reason (`Document::take_refusal`) and the app shows it. A batch whose
edits cancel out (a shape replaced and restored, moved away and back, inserted and removed) records no step, keeps the redo list
and leaves the unsaved-changes flag and the edit version alone. A scoped undo or redo refuses a step that would have to skip a
later step it cannot commute with (`StepRefusal::Skips`); `Document::try_undo` and `try_redo` return why a step was not taken
(`StepFailure`: refused, or a replay that failed validation, which leaves the step on its list), and the app says so. A gesture
whose net change cannot be recorded is taken back; one that can be neither recorded nor taken back (only a project changed outside
its history can cause either) keeps its change, clears the undo and redo lists, whose steps no longer replay faithfully over it,
and is reported (`Document::take_gesture_failure`); an Esc that cannot take a gesture back keeps it as one step and says so. The automatic
tool and machine syncs record no step and discard the steps whose replay would overwrite what they synced; the app says which
(`Document::take_dropped_steps`, decision M16). The headless
`document::journaled` coordinator combines the same journal with typed gestures and saved identity. The
[editing plan](../plans/editing.md#migration-sequence-and-pilot) gives the order in which writers move to typed commands.

A command that takes a selection changes all of it or nothing: a placed Part, or a shape of one picked in Operations, is never left
behind by an edit of the loose shapes. Commands that move, copy or delete ask `why::group_shape`, those that change outlines ask
`why::in_part`. `tests/selection_routes.rs` lists every command that takes a selection; a new one fails there until it is added.

### History budget

The headless journal defaults to 60 entries across both stacks. It accepts a byte limit for measurement and policy testing. Eviction removes the farthest undo or redo before dropping any nearer step and retains the newest oversized entry alone. The estimate counts entries, labels, footprint and selection buffers, retained change payloads and their nested allocations. It counts each reachable relief or backdrop blob once across both stacks, including its reference counts. B-tree node storage is approximated. Allocator overhead, spare stack capacity, staging allocations, the pending gesture, saved and in-flight comparison data, and the current project are outside this metric. Run `cargo test --locked --release --test integration history_memory::journal_measurement -- --ignored --nocapture` in separate processes to measure the headless journal.
