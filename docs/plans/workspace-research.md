# Workspace research: how other software lays out this work

Background for the [workspace proposal](workspace.md). The [target layout](workspace-layout.md) cites the pattern and
anti-pattern numbers below; the [user flows](workspace-flows.md) say where PatioCNC meets the same problems.

**Evidence quality.** Collected in December 2026 from search-result extracts of the linked pages. The session could not open the
pages themselves, so treat a quotation as "as returned by search" and open the source before relying on it. A line marked
*(recalled)* comes from memory, not a source. Carbide Create's v7/v8 layout, Carveco Maker and video or Reddit sentiment
returned nothing solid and are thin or absent. Nothing here was measured on PatioCNC: that is the audit's job (U0).

## Hobby and prosumer CAM

| Product | Layout and workflow | What users praise | What users complain about |
|---|---|---|---|
| **Vectric VCarve, Aspire, Cut2D** | Drawing tools left, Toolpaths tab right with the toolpath list under the create icons; side panels auto-hide unless pinned; F11/F12 switch a design and a machining layout; 2D and 3D are tabs that can be tiled. Select vectors, click a toolpath icon, fill a side form, Calculate. A material summary with *Set…* sits above the toolpaths. | Gradual learning curve; people move to it after outgrowing free tools. | A blank 3D view after closing the preview, and "Calculate did nothing", both caused by an invisible mode or option; a modal warning in the middle of a calculation; time estimates "way off"; rapid-gap fields hard to find. Recalculation after a drawing or material change is a manual command. |
| **Carbide Create** | Design, Toolpaths and (Pro) Model panes; commands depend on the selection; Job Setup holds stock, thickness and Z zero; simulation is a toggle. Toolpaths run top to bottom in groups; from v7 a toolpath can follow a layer and tabs belong to the vectors. Depth accepts `t` for stock thickness. | "Straightforward", good for a first machine. | Looking at a toolpath and pressing Cancel recalculates it; toolpaths reordered after edits and a workpiece was ruined; an old, too-deep value survived a stock change; hiding a layer does not disable its toolpaths; "clunky", "too many steps". |
| **Inventables Easel** | Canvas left, always-on 3D preview right; material and bit in a top bar; no operation list: cut depth and type live on the shape. A live rough time estimate, an exact one on Simulate; *Carve…* is a checklist walkthrough. | "About as easy as it gets." | Simulation hangs and cannot be dismissed; 54 simulated minutes became two hours; a vertical toolbar moved over the grid drew mostly negative replies. |
| **LightBurn, MillMage** | LightBurn: a Cuts/Layers list where a colour is an operation, with separate Output and Show toggles; dockable windows with *Reset to default layout*. MillMage separates operations from layers: an Operations window (top to bottom, Output toggle, short summary, double-click for the full editor), explicit *Assign shapes*, tools filtered by operation type, a Project Setup window, and a split preview (carved piece left, wireframe paths right). Warnings, errors and hints appear in the operations list. | Tool-change prompts; the preview. | Copying shapes does not copy their operations; multi-tool jobs ran through without pausing; LightBurn's default layout needs more than 768 px of height and docking loses panels. |
| **Estlcam** | Tool first, then click the geometry; the current tool applies to new toolpaths. v12 merged its windows into the main one. | Fast for simple parts. | Multi-selection is lost when a toolpath tool is clicked; toolpaths cannot be hidden; "parameter sets" cannot be overridden per toolpath. |
| **Kiri:Moto, Shaper Studio** | Kiri: Arrange → Slice → Preview → Export, operations in a bottom bar. Shaper: three modes, Design, Plan and Review (Alt+1/2/3). | A clear pipeline. | Kiri updates nothing automatically: re-slice after every change. |

Sources: Vectric [interface overview](https://docs.vectric.com/docs/V12.0/Aspire/ENU/Help/form/interface-overview/index.html),
[toolpath list](https://docs.vectric.com/docs/V12.5/Aspire/ENU/Help/form/toolpath-list/index.html),
[material setup](https://docs.vectric.com/docs/V12.5/Aspire/ENU/Help/form/material-setup-flat/index.html) and forum threads
[7539](https://forum.vectric.com/viewtopic.php?t=7539), [38361](https://forum.vectric.com/viewtopic.php?t=38361),
[40445](https://forum.vectric.com/viewtopic.php?t=40445); Carbide Create
[v7 notes](https://carbide3d.com/blog/carbide-create-v7/) and community threads on
[recalculation](https://community.carbide3d.com/t/dont-reecalc-toolpaths-just-because-i-looked-at-the-toolpath/83855),
[reordering](https://community.carbide3d.com/t/carbide-create-randomly-reorders-toolpaths-after-editing/19298),
[layers](https://community.carbide3d.com/t/visible-toolpaths-when-using-layers-in-carbide-create-pro/74952) and
[quality of life](https://community.carbide3d.com/t/anyone-else-think-this-software-needs-qol-updates/97739); Easel
[interface update](https://discuss.inventables.com/t/updates-to-the-easel-interface/16058),
[vertical toolbar](https://discuss.inventables.com/t/update-vertical-design-toolbar-in-easel-easel-pro/75301),
[time estimate](https://discuss.inventables.com/t/time-changes-once-project-starts/110433); MillMage
[operations window](https://docs.millmagesoftware.com/latest/Reference/OperationsWindow/),
[preview](https://docs.millmagesoftware.com/latest/Reference/Preview/) and
[tool changes](https://forum.lightburnsoftware.com/t/millmage-does-not-stop-for-a-tool-change/187986); LightBurn
[cuts and layers](https://docs.lightburnsoftware.com/2.1/Reference/CutsLayersWindow/) and
[docking](https://forum.lightburnsoftware.com/t/window-docking-issue/128439); Estlcam
[multi-selection](https://forum.v1e.com/t/applying-the-same-toolpath-to-multiple-drawing-objects-in-estlcam/53301); Kiri:Moto
[interface](https://docs.grid.space/kiri-moto/interface); Shaper Studio [release notes](https://www.shapertools.com/releases/studio).

## Professional CAM, slicers and design tools

| Product | What is worth knowing |
|---|---|
| **Autodesk Fusion (Manufacture)** | A browser tree of setups and operations on the left; every operation has the same five tabs (Tool, Geometry, Heights, Passes, Linking), which "greatly reduce the amount of scrolling"; a parameter's menu offers reset and *Make default*; tree rows carry badges for warnings and out-of-date toolpaths. The 2019 flat icons were harder to tell apart, and the old-toolbar toggle was temporary. Hobbyists call it "overwhelming" and ask for a beginner path. |
| **FreeCAD CAM** | A Job holds operations, stock and tool controllers. Its own FAQ has to explain why an operation can be edited in three places, and File → Export can write damaged G-code while Post Process is the right command. Its design guide fixes task panels at 360 px with roll-up sections. |
| **Onshape CAM Studio** | Users: it "doesn't feel like Onshape at all", and toolpath generation is "a complete mystery". A module that ignores its host's conventions costs trust. |
| **PrusaSlicer, OrcaSlicer, Bambu Studio, Cura** | Stage tabs (Prepare, Preview, Device); one button in a fixed corner that turns from Slice into Export, with time and material beside it; Simple/Advanced/Expert as a filter over one form; a marker and a reset arrow on every changed value; a settings search that jumps to the field; warnings as a list in the view, not as dialogs. Cura 4's floating settings panel "partially obscures my view" and a community plugin put the docked sidebar back. Bambu's object-level and global overrides confuse people. Cura's forms are generated from setting definitions. PrusaSlicer 3.0's preview says the old layout hid features and was hard to extend. |
| **Figma UI3** | The beta's floating panels were reverted to fixed, resizable ones because they "hindered people who spend many hours a day" in the tool. Remaining complaints: property sections that shift with the selection, and actions hidden behind "more". |
| **Blender 2.8** | Workspace tabs; a toolbar of active tools; tool settings in the editor's own header; a status bar that says what each mouse button and key does for the current tool; add-ons register panels into named tabs. A 2.7 keymap shipped beside the new defaults. |
| **Shapr3D** | The selection drives a short list of suggested tools with a *More* fallback. The 2023 refresh moved undo and redo, drew complaints about look-alike icons and extra clicks, offered no way back, and the buttons were moved back later. |
| **Affinity, Inkscape, Plasticity, VS Code, JetBrains** | A context toolbar between the toolbar and the canvas for the active tool (Affinity); a command palette (Inkscape 1.1, Plasticity, VS Code); toolbars that fold options away only when the window shrinks (Inkscape 1.4); an activity bar that switches side-bar views, a status bar with fixed zones, and extensions that contribute views and commands (VS Code); a compact mode and the old UI kept as a plugin until most people had switched (JetBrains). |

Guidance: progressive disclosure defers rare settings to a secondary place and wizards suit novices and infrequent processes
([NN/g](https://www.nngroup.com/articles/progressive-disclosure/), [wizards](https://www.nngroup.com/articles/wizards/)); an
inspector shows the selected item and sits on the trailing side
([Apple HIG](https://developer.apple.com/design/human-interface-guidelines/panels)); commands move into an overflow menu at width
breakpoints ([Windows command bar](https://learn.microsoft.com/en-us/windows/apps/design/controls/command-bar)); targets are at
least 24 × 24 px ([WCAG 2.2](https://www.w3.org/WAI/WCAG22/Understanding/target-size-minimum.html)); short English strings can
grow two- to threefold in translation ([W3C](https://www.w3.org/International/articles/article-text-size)).

Sources: Fusion [operation tabs](https://help.autodesk.com/cloudhelp/2018/ENU/Inventor-HSM/files/GUID-444E0952-F682-4252-BA32-0B6015F2802C.htm),
[browser warnings](https://help.autodesk.com/cloudhelp/ENU/Fusion-CAM/files/Fusion_CAM_reference_cam_browser_operation_warnings_html.htm),
[2019 UI](https://forums.autodesk.com/t5/fusion-360-design-validate/the-new-ui-why/td-p/8969869); FreeCAD
[CAM FAQ](https://wiki.freecad.org/CAM_FAQ) and [design guide](https://github.com/obelisk79/DevelopersHandbook/blob/main/designguide/elements.md);
Onshape [feedback thread](https://forum.onshape.com/discussion/29294/frc-cam-studio-feedback-thread); PrusaSlicer
[modes](https://help.prusa3d.com/en/article/simple-advanced-expert-modes_1765),
[2.3](https://blog.prusa3d.com/prusaslicer-2-3-is-out-paint-on-supports-ironing-and-more_42475/) and
[3.0 preview](https://blog.prusa3d.com/prusaslicer-3-0-preview-built-for-the-future-of-3d-printing_137672/); Cura
[4.0 interface thread](https://community.ultimaker.com/topic/25808-ultimaker-cura-a-new-interface/),
[sidebar plugin](https://www.github.com/fieldOfView/Cura-SidebarGUIPlugin) and
[definition files](https://github.com/Ultimaker/Cura/wiki/Definition-Files-Explained); Bambu
[overrides](https://forum.bambulab.com/t/do-settings-global-objekt-add-to-one-another/228754); Figma
[UI3 approach](https://www.figma.com/blog/our-approach-to-designing-ui3/) and
[properties panel](https://forum.figma.com/archive-21/ui3-properties-panel-gripes-8217); Blender
[2.80 UI notes](https://wiki.blender.org/release_notes/2.80/ui/); Shapr3D
[refresh thread](https://discourse.shapr3d.com/t/new-interface-is-clunky/27503); Affinity
[context toolbar](https://affinity.help/designer2/en-US.lproj/pages/Workspace/contextBar.html); Inkscape
[1.4 notes](https://wiki.inkscape.org/wiki/Release_notes/1.4); VS Code
[UX guidelines](https://code.visualstudio.com/api/ux-guidelines/overview); JetBrains
[new UI](https://www.jetbrains.com/help/idea/new-ui.html).

## Patterns to adopt

| # | Pattern | Seen in | Why it works |
|---|---|---|---|
| P1 | Soft stages as tabs, free to move between | Carbide Create, Shaper, slicers, Blender | Shows the order without forcing it; a returning user skips ahead |
| P2 | Geometry first, then the operation, in a side form that does not block the drawing | Vectric, MillMage, Carbide Create | The drawing stays visible while values change |
| P3 | One ordered list is the machine order, with a compact row and the full editor one step away | Vectric, MillMage, LightBurn, Fusion | The list stays readable however long a form is |
| P4 | Status on the row: up to date, updating, warning, error | Fusion, MillMage | The problem is shown where the user already looks |
| P5 | The same named sections in the same order for every operation | Fusion's five tabs, FreeCAD roll-ups | Position memory carries over to a new operation kind |
| P6 | Basic and advanced as a filter over one form, with a marker and reset on changed values | PrusaSlicer, Cura, Orca | One form to learn; "what did I change" has an answer |
| P7 | An inspector on the trailing side that follows the selection, with stable sections | Apple HIG, Figma, PrusaSlicer 3.0 | One place to edit whatever is selected |
| P8 | A docked context bar for the active tool or the selection | Affinity, Blender, Inkscape | Tool options without a floating window |
| P9 | One primary action in a fixed corner, with the result summary near it | Cura, Orca, PrusaSlicer | "What next" has one answer |
| P10 | A status bar with fixed zones and live hints for the active tool | Blender, VS Code | Teaches without tooltips; leaves the canvas clear |
| P11 | A command palette that shows shortcuts and reaches every command | VS Code, Inkscape, Plasticity | A new command is reachable before it earns a button |
| P12 | Warnings as a list that links to the cause, never a dialog in the middle of work | PrusaSlicer, MillMage | Nothing blocks, and the fix is one click away |
| P13 | A project-level stock and zero form, summarised beside the operations | Vectric, Carbide Create, MillMage | The most consequential settings stay in sight |
| P14 | Forms generated from setting definitions; features register into fixed slots | Cura, Blender, VS Code | A new setting gets search, reset and visibility for free |
| P15 | Empty states that offer the first action | NN/g | A new project is not a blank page |

## Anti-patterns to avoid

| # | Anti-pattern | Evidence |
|---|---|---|
| A1 | Panels and toolbars that float over the work | Figma reverted them; Cura 4 needed a plugin; Easel's toolbar thread |
| A2 | Inspector sections that reorder or jump with the selection | Figma UI3 |
| A3 | Common actions behind "more", or a redesign that adds clicks | Figma, Shapr3D |
| A4 | Moving controls people use by habit, with no way back | Shapr3D undo and redo; Fusion's temporary toggle |
| A5 | Look-alike icons without labels | Fusion 2019, Shapr3D |
| A6 | Two editors, or two export paths, for one thing | FreeCAD |
| A7 | Stale results that look current; recalculation as a side effect of looking | Vectric, Kiri, Carbide Create |
| A8 | Visible, enabled and layer-hidden states that disagree | Carbide Create |
| A9 | What the view shows depends on a mode nobody can see | Vectric |
| A10 | Modal warnings; work that cannot be cancelled | Vectric, Easel |
| A11 | Docking that loses panels or does not fit a small screen | LightBurn |
| A12 | Professional depth with no simple path | Fusion |
| A13 | Implicit tool changes | MillMage |

PatioCNC already avoids A7, A8 and A10 in substance: generation runs in the background, an edited operation is drawn as stale,
the eye never changes what is cut, and warnings do not block. The layout work must keep that.
