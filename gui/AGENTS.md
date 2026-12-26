# Desktop app (`gui/`)

The GUI draws, reads input and calls core functions. An `if` that changes the project belongs in `src/` with a test.

- Find the file in the [module map](../docs/architecture/modules.md#gui-crate-guisrc). Edits are named core commands (`patiocnc_core::commands`) whose result goes through `App::command`; `App::edit` is a test fixture.
- Menus, the palette, shortcuts and right-click menus all read `ACTIONS` (`src/app/actions.rs`); add an action there, not a hand-wired branch.
- A tool that changes the selected shapes is registered in core (`patiocnc_core::tools`: descriptor, settings form, pure plan); `toolhost.rs` runs it as a task in the inspector (`toolhost/panel.rs`: title, scrolling fields, Apply and Close pinned below) and `tool_act!` makes its action. No `App` field, dialog module, buttons or place of its own. Lines a form cannot hold go in the host's `lead` and `extras`, laid out for the inspector's width at both text scales: `audit::tasks` and `toolhost::panel::tests` loop over the registry and try the new tool by themselves. A tool that cannot be a form (it picks in the drawing, or is not about shapes) is an entry in `WINDOWS` (`app/tool_windows.rs`) that says why, never a hand-wired call in `main.rs`.
- What a click, drag, hover or Esc does on the drawing belongs to a canvas tool: its entry in `TOOLS` (`canvas/tools/`) with its step rule and hooks, or for a mode that takes the pointer before any tool (tab placement, point editing) its entry in `SESSIONS`; not a new arm in `canvas/interact.rs`.
- What is drawn over the design to inform, not to edit (markers, guides, previews of checks, the toolpath), is an overlay: its module and entry in `OVERLAYS` (`canvas/overlays/`) with its layer, steps, visibility and View menu switch (the toggle action is built from it); not a new block in `canvas/render.rs`. It reads an immutable `OverlayFrame`; what is expensive is a memo prepared in `RenderPrep`, never work per frame.
- A file a person chooses is read and written with `App::file_work` (`app/file_work.rs`), never on the UI thread: a network folder can
  take many seconds to answer. The same goes for asking whether it exists.
- Every user-facing string goes through `tr`/`tr_f`; colours, shapes and sizes come from the theme; a greyed-out control says why (`why` in core). The source lints in `src/lints/` check all three.
- How a screen must look and behave (neutral surfaces, one place per function, every state designed, both modes): the [interface standards](../docs/engineering/interface.md). Read them before adding or moving a control.
- GUI tests live next to the code and run as threads of one process: give anything a test writes its own config folder (`toolmgr::config_dir`). The language is global and `App::new` sets it from the preferences: a test in another language runs in a child process and sets the language after every app's start (`audit::cards_in_one_language`). `fuzz::settle` waits for the toolpath, not for its checks: a test that examines frames calls `App::finish_checks` first, or draws both states as that audit does.

**Plans.** Layout and interaction changes: the [workspace plan](../docs/plans/workspace.md) (see package status and remaining gates). Writer migration and tool registries: the matching phase of the [editing plan](../docs/plans/editing.md).

**Focused checks.** `cargo test -p patiocnc-gui <module>::`, then look at the window: `scripts/shot.sh` ([screenshots](../docs/screenshots.md)); a missing picture is a failure. `scripts/shot-sweep.py` when many windows change.
