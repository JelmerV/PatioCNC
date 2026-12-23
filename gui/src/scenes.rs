//! Start-up and screenshot scene hooks (`PATIOCNC_*` environment variables).
//!
//! All `PATIOCNC_*` variables read at start-up in `main.rs` and `gui/src/app/` live here so `App::new`
//! stays pure and tests never pick up ambient screenshot hooks. `main()` reads [`Scenes::from_env`]
//! once and passes it to [`App::with`]; `App::new` passes [`Scenes::default`].

use crate::app::{Action, App, ExportTab, Mode, Step, ToolWin};
use crate::machmgr::MachTab;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::ids::OperationId;
use patiocnc_core::shapes;
mod pen;
pub(crate) mod pointer;

/// Start-up overrides and screenshot scenes read from `PATIOCNC_*` environment variables.
///
/// Every field defaults to `None` / `false` / empty so [`Scenes::default`] is a no-op.
#[derive(Default, Clone, Debug)]
pub struct Scenes {
    /// `PATIOCNC_WIN=WxH`: explicit initial window size (disables saved position/maximized restore).
    pub win: Option<[f32; 2]>,
    /// `PATIOCNC_PRINT_VERSION_INFO`: print "Copy system info" on the first GL frame.
    pub print_version_info: bool,

    // --- Preferences / session overrides ---
    /// `PATIOCNC_LANG`: override UI language code (e.g. `en`, `it`, `pseudo`).
    pub lang: Option<String>,
    /// `PATIOCNC_UNITS=in|mm`: override display units (`Some(true)` = inches, `Some(false)` = mm).
    pub units: Option<bool>,
    /// `PATIOCNC_FRACTIONS=1|0`: override fractional-inch display.
    pub fractions: Option<bool>,
    /// `PATIOCNC_SPEED_UNIT=n`: speed unit index (0–2 mm, 3–5 inches) and matching display units.
    pub speed_unit: Option<usize>,

    // --- Generation / check runtime hooks ---
    /// `PATIOCNC_STALE_DEMO=k`: once the first toolpath finishes, edit operation `k` and stall the next generation.
    pub stale_demo: Option<usize>,
    /// `PATIOCNC_DEBUG_CHECKS`: print a summary of toolpath check findings to stderr.
    pub debug_checks: bool,
    /// `PATIOCNC_CHECK_SHOW=n`: press "Show in 3D" on check finding `n` once checks finish.
    pub check_show: Option<usize>,

    // --- Initial panel / tab / dialog flags applied before opening `arg` ---
    /// `PATIOCNC_OP_SEL=1,2`: pre-selected operation ids in the right panel.
    pub op_sel: Vec<OperationId>,
    /// `PATIOCNC_SHOW_HISTORY[=demo]`: open the History window (`=demo` also records three demo edits).
    pub show_history: Option<String>,
    /// `PATIOCNC_SHOW_CHECKS`: open the Warnings / checks window.
    pub show_checks: bool,
    /// `PATIOCNC_SHOW_TIME`: open the Estimated time window.
    pub show_time: bool,
    /// `PATIOCNC_TAB_GCODE`: select the G-code tab of `Export`'s panel (in `Export`, unless `PATIOCNC_STEP` says otherwise).
    pub tab_gcode: bool,
    /// `PATIOCNC_TAB_NOTES`: select the Notes tab of `Export`'s panel (in `Export`, unless `PATIOCNC_STEP` says otherwise).
    pub tab_notes: bool,
    /// `PATIOCNC_SHOW_EXPORT`: open the Export G-code window.
    pub show_export: bool,
    /// `PATIOCNC_EXPORT_SPLIT=tool|operation`: initial split choice in the Export window.
    pub export_split: Option<String>,
    /// `PATIOCNC_MACH_TAB=machine|post|rack`: initial tab of the Machines window.
    pub mach_tab: Option<MachTab>,
    /// `PATIOCNC_HIDE=left,right,machine,toolpaths,step`: hide side panels, machine area, toolpaths, or the 3D preview's step highlight.
    pub hide: Option<String>,
    /// `PATIOCNC_PANEL=left|right`: open this step's side panel, on demand if necessary.
    pub panel: Option<crate::frame::Side>,
    /// `PATIOCNC_SHOW_CONFIRM`: mark project modified and open the unsaved-changes quit prompt.
    pub show_confirm: bool,
    /// `PATIOCNC_STEP=design|operations|export`: the step of the workflow.
    pub step: Option<String>,
    /// `PATIOCNC_OPS_SPLIT`: the 3D preview beside the drawing in `Operations` (in `Operations`, unless `PATIOCNC_STEP` says otherwise).
    pub ops_split: bool,
    /// `PATIOCNC_PART=n`: stock piece shown in the 3D view (0 = main stock, 1+ = plug pieces).
    pub part: Option<usize>,
    /// `PATIOCNC_GCODE_PART=n`: stock piece shown in the G-code tab.
    pub gcode_part: Option<usize>,
    /// `PATIOCNC_PLAY=f`: initial 3D playback position (`0..=1`, or `-n` for the n-th pause).
    pub play: Option<f64>,
    /// `PATIOCNC_GCODE_LINE=n`: 1-based line in the G-code tab to jump to once generated.
    pub gcode_line: Option<usize>,
    /// `PATIOCNC_SPEED=i`: initial 3D playback speed index.
    pub speed: Option<usize>,
    /// `PATIOCNC_SHOW_TOOLS`: open the Tool library window.
    pub show_tools: bool,
    /// `PATIOCNC_TOOL_QUERY=text`: initial search query in the Tool library window.
    pub tool_query: Option<String>,
    /// `PATIOCNC_OBJ_QUERY=text`: initial search query in the Objects panel.
    pub obj_query: Option<String>,
    /// `PATIOCNC_TOOL_SEL=text|id:<id>`: select a tool by name substring or exact id.
    pub tool_sel: Option<String>,
    /// `PATIOCNC_SHOW_MACHINES`: open the Machines window.
    pub show_machines: bool,
    /// `PATIOCNC_MACH_SEL=text`: select the first machine whose name contains `text`.
    pub mach_sel: Option<String>,
    /// `PATIOCNC_TEST_POST`: open the Machines window on the Post tab with Test post open.
    pub test_post: bool,
    /// `PATIOCNC_IMPORT_MACHINE=path`: open the Import machine window for that `.patiomachine` file.
    pub import_machine: Option<String>,
    /// `PATIOCNC_SHOW_NEST`: open the Nesting tool window.
    pub show_nest: bool,
    /// `PATIOCNC_SHOW_UPDATE`: open the Check for updates window.
    pub show_update: bool,

    // --- Hooks applied after opening `arg` ---
    /// `PATIOCNC_IMPORT2=path`: import a second file (bitmap, 3D model, or drawing) after opening `arg`.
    pub import2: Option<String>,
    /// `PATIOCNC_TRACE_MODE=outline|centre`: open the `PATIOCNC_IMPORT2` bitmap straight in the trace dialog, in that mode.
    pub trace_mode: Option<String>,
    /// `PATIOCNC_RELIEF`: add a default relief operation when a relief heightmap is present.
    pub relief: bool,
    /// `PATIOCNC_DEMO_EDITS`: record three named demo edits without opening the History window.
    pub demo_edits: bool,
    /// `PATIOCNC_SHOW_COMPARE`: open the Compare with saved file window.
    pub show_compare: bool,
    /// `PATIOCNC_SELECT_ALL`: select every shape.
    pub select_all: bool,
    /// `PATIOCNC_EDIT_PART=1`: open the first Part instance in the Part editor (Design).
    pub edit_part: bool,
    /// `PATIOCNC_FEATURE=id`: select the Part shape with this id in `Operations`, picked on every instance.
    pub feature: Option<ObjectId>,
    /// `PATIOCNC_CTX_MENU=x,y`: open the canvas right-click menu at screen position `(x, y)`.
    pub ctx_menu: Option<[f32; 2]>,
    /// `PATIOCNC_SELECT=i,j,...`: select shapes by 0-based index.
    pub select: Option<Vec<usize>>,
    /// `PATIOCNC_DELETE_ASK`: trigger Delete on the selection to show its confirmation prompt.
    pub delete_ask: bool,
    /// `PATIOCNC_ROTATE`: enter interactive rotate mode for the current selection.
    pub rotate: bool,
    /// `PATIOCNC_SELECT_ONE`: select only shape 0.
    pub select_one: bool,
    /// `PATIOCNC_ALIGN`: open the Align tool window without changing selection.
    pub align: bool,
    /// `PATIOCNC_SHOW_SHORTCUTS`: open the Keyboard shortcuts window.
    pub show_shortcuts: bool,
    /// `PATIOCNC_SHOW_ABOUT`: open the About window.
    pub show_about: bool,
    /// `PATIOCNC_SHOW_USAGE`: open the Usage data window.
    pub show_usage: bool,
    /// `PATIOCNC_SHOW_PREFS`: open the Preferences window.
    pub show_prefs: bool,
    /// `PATIOCNC_SHOW_SETUP_IMPORT=file`: open the Import app setup window with that setup backup.
    pub show_setup_import: Option<String>,
    /// `PATIOCNC_SHOW_ARRAY`: open the Array tool window with all shapes selected.
    pub show_array: bool,
    /// `PATIOCNC_ARRAY_PATH=i`: set Array-along-path mode using shape `i` as the path and shape 0 selected.
    pub array_path: Option<usize>,
    /// `PATIOCNC_SHOW_CORNERS`: open the Corners tool window with all shapes selected.
    pub show_corners: bool,
    /// `PATIOCNC_SHOW_BOX[=dogbone]`: open the Box generator window (`=dogbone` enables dogbones).
    pub show_box: Option<String>,
    /// `PATIOCNC_SHOW_FINGERS`: open the Finger joints window with all shapes selected.
    pub show_fingers: bool,
    /// `PATIOCNC_SHOW_COMBINE`: open the Combine tool window with all shapes selected.
    pub show_combine: bool,
    /// `PATIOCNC_SHOW_CLEAN`: open the Clean up tool window.
    pub show_clean: bool,
    /// `PATIOCNC_SHOW_ALIGN`: open the Align tool window with all shapes selected.
    pub show_align: bool,
    /// `PATIOCNC_SHOW_RELIEFGEN`: open the Relief generator window with all shapes selected.
    pub show_reliefgen: bool,
    /// `PATIOCNC_SHOW_OFFSET`: open the Offset tool window with all shapes selected.
    pub show_offset: bool,
    /// `PATIOCNC_SHOW_FITJOINTS`: open the Fit joints window with all shapes selected.
    pub show_fitjoints: bool,
    /// `PATIOCNC_DESELECT`: clear the selection after opening any tool window above.
    pub deselect: bool,
    /// `PATIOCNC_APPLY_NOTHING=array|combine|corners`: open a tool on a no-op case and run Apply once.
    pub apply_nothing: Option<String>,
    /// `PATIOCNC_POLYGON[=ring|point]`: add sample polygons/rings/points and activate Polygon or Point mode.
    pub polygon: Option<String>,
    /// `PATIOCNC_SHOW_TEXT=text`: open the Text tool window with the given text.
    pub show_text: Option<String>,
    /// `PATIOCNC_MEASURE=x1,y1,x2,y2`: the Measure tool with a finished measurement between the two points (mm).
    pub measure: Option<[[f64; 2]; 2]>,
    /// `PATIOCNC_LINE=x1,y1,x2,y2,x3,y3`: the Line tool with three points placed and the line not ended yet (mm).
    pub line: Option<[[f64; 2]; 3]>,
    /// `PATIOCNC_PATH=x1,y1,hx1,hy1,...`: the Path tool mid-drawing (`scenes::pen`).
    pub path: Option<String>,
    /// `PATIOCNC_TEXT_FONT=label`: select a font by label in the Text tool window.
    pub text_font: Option<String>,
    /// `PATIOCNC_TEXT_SHAPE=inside|outside`: flow text along the first closed shape on that side.
    pub text_shape: Option<String>,
    /// `PATIOCNC_TEXT_DEG=deg`: start angle for text on a shape.
    pub text_deg: Option<f64>,
    /// `PATIOCNC_TEXT_IN`: face letters inward when flowing text along a shape.
    pub text_in: bool,
    /// `PATIOCNC_TEXT_PLACE`: place the text immediately and close the Text window.
    pub text_place: bool,
    /// `PATIOCNC_PLACE_TEXT=text`: place a rotated sample text onto the drawing.
    pub place_text: Option<String>,
    /// `PATIOCNC_PLACE_AT=x,y`: position in mm for `PATIOCNC_PLACE_TEXT`.
    pub place_at: Option<[f64; 2]>,
    /// `PATIOCNC_EDIT_TEXT`: reopen the just-placed text for editing.
    pub edit_text: bool,
    /// `PATIOCNC_DYN=x,y`: show the dynamic input box in Ellipse mode at screen `(x, y)`.
    pub dyn_in: Option<[f32; 2]>,
    /// `PATIOCNC_NODE_EDIT=i`: enter point-editing mode on shape `i` with points 0 and 1 selected.
    pub node_edit: Option<usize>,
    /// `PATIOCNC_TAB_EDIT`: enter manual tab placement mode.
    pub tab_edit: bool,

    // --- Start-up showcase hooks previously in `main.rs` ---
    /// `PATIOCNC_SHOW_CRASH`: display a sample crash-report banner with an *Open folder* button.
    pub show_crash: bool,
    /// `PATIOCNC_SHOW_ERR[=warning|info]`: display a sample banner message (error unless `warning`/`info`).
    pub show_err: Option<String>,
    /// `PATIOCNC_OP=n`: activate 1-based operation `n`, select its shapes, and collapse every other operation.
    pub op: Option<usize>,
    /// `PATIOCNC_COLLAPSE=1,2`: collapse 1-based operations by position.
    pub collapse: Vec<usize>,
    /// `PATIOCNC_SHOW_SETUP[=again]`: open the Setup assistant (`=again` as from the Help menu).
    pub show_setup: Option<String>,
    /// `PATIOCNC_SETUP_INCHES`: select inches inside the Setup assistant.
    pub setup_inches: bool,
    /// `PATIOCNC_SETUP_PICK=i`: pick catalogue machine `i` inside the Setup assistant.
    pub setup_pick: Option<usize>,
    /// `PATIOCNC_SETUP_STEP=n`: start the Setup assistant on step `n`.
    pub setup_step: Option<usize>,
    /// `PATIOCNC_SKIP_SETUP`: suppress the automatic first-run Setup assistant.
    pub skip_setup: bool,
    /// `PATIOCNC_SHOW_PHOTO=path`: open the Photo V-carve import dialog for `path`.
    pub show_photo: Option<String>,
    /// `PATIOCNC_SHOW_PICCHOICE=path`: open the picture-import choice dialog for `path`.
    pub show_picchoice: Option<String>,
    /// `PATIOCNC_NO_PATHS`: hide toolpath lines (in 2D/3D).
    pub no_paths: bool,
    /// `PATIOCNC_SHOW_TOUR=n`: open the Quick tour at step `n`.
    pub show_tour: Option<usize>,
    /// `PATIOCNC_SHOW_SAMPLE[=box|relief|shaped|diamond|oval|column]`: load a built-in sample project at start.
    pub show_sample: Option<String>,
    /// `PATIOCNC_AIR`: mark every operation of the loaded sample as an air cut.
    pub air: bool,
    /// `PATIOCNC_SHOW_REST[=narrow]`: build a rest-machining pocket demo (`=narrow` omits the small tool).
    pub show_rest: Option<String>,
    /// `PATIOCNC_SHOW_SURFACE[=add]`: open the Surface window, or with `=add` add surfacing to the project.
    pub show_surface: Option<String>,
}

impl Scenes {
    /// Puts the window in the step `PATIOCNC_STEP` / `PATIOCNC_OPS_SPLIT` ask for, then opens the requested panel. Also run after a
    /// scene that loads a project, since loading a sample chooses its own step.
    pub(crate) fn apply_step(&self, ui: &mut crate::app::Chrome) {
        if self.ops_split {
            ui.ops_split = true;
            ui.step = Step::Operations;
        }
        if let Some(v) = &self.step {
            ui.step = Step::parse(v);
        }
        if let Some(side) = self.panel {
            ui.reveal_panel(side);
        }
    }
    /// Reads all start-up scene hooks from the process environment.
    pub fn from_env() -> Self {
        let var = |k: &str| std::env::var(k).ok();
        let flag = |k: &str| std::env::var_os(k).is_some();
        fn parse<T: std::str::FromStr>(k: &str) -> Option<T> {
            std::env::var(k).ok()?.parse().ok()
        }
        let parse_pair_f32 = |k: &str| {
            let v = var(k)?;
            let (a, b) = v.split_once(',')?;
            Some([a.trim().parse::<f32>().ok()?, b.trim().parse::<f32>().ok()?])
        };
        let win = var("PATIOCNC_WIN").and_then(|v| {
            let (w, h) = v.split_once('x')?;
            Some([w.parse::<f32>().ok()?, h.parse::<f32>().ok()?])
        });
        let mach_tab = var("PATIOCNC_MACH_TAB").map(|v| match v.as_str() {
            "post" => MachTab::Post,
            "rack" => MachTab::Rack,
            _ => MachTab::Machine,
        });
        let op_sel = var("PATIOCNC_OP_SEL")
            .map(|v| {
                v.split(',')
                    .filter_map(|s| s.trim().parse().ok().and_then(OperationId::from_wire))
                    .collect()
            })
            .unwrap_or_default();
        let select =
            var("PATIOCNC_SELECT").map(|v| v.split(',').filter_map(|s| s.parse().ok()).collect());
        let place_at = var("PATIOCNC_PLACE_AT").and_then(|s| finite_numbers::<2>(&s));
        let collapse = var("PATIOCNC_COLLAPSE")
            .map(|v| v.split(',').filter_map(|s| s.parse().ok()).collect())
            .unwrap_or_default();
        let show_tour = var("PATIOCNC_SHOW_TOUR").map(|v| v.parse().unwrap_or(0));

        Self {
            win,
            print_version_info: flag("PATIOCNC_PRINT_VERSION_INFO"),
            lang: var("PATIOCNC_LANG"),
            units: var("PATIOCNC_UNITS").map(|u| u == "in"),
            fractions: var("PATIOCNC_FRACTIONS").map(|u| u == "1"),
            speed_unit: parse("PATIOCNC_SPEED_UNIT"),
            stale_demo: parse("PATIOCNC_STALE_DEMO"),
            debug_checks: flag("PATIOCNC_DEBUG_CHECKS"),
            check_show: parse("PATIOCNC_CHECK_SHOW"),
            op_sel,
            show_history: var("PATIOCNC_SHOW_HISTORY"),
            show_checks: flag("PATIOCNC_SHOW_CHECKS"),
            show_time: flag("PATIOCNC_SHOW_TIME"),
            tab_gcode: flag("PATIOCNC_TAB_GCODE"),
            tab_notes: flag("PATIOCNC_TAB_NOTES"),
            show_export: flag("PATIOCNC_SHOW_EXPORT"),
            export_split: var("PATIOCNC_EXPORT_SPLIT"),
            mach_tab,
            hide: var("PATIOCNC_HIDE"),
            panel: match var("PATIOCNC_PANEL").as_deref() {
                Some("left") => Some(crate::frame::Side::Left),
                Some("right") => Some(crate::frame::Side::Right),
                _ => None,
            },
            show_confirm: flag("PATIOCNC_SHOW_CONFIRM"),
            step: var("PATIOCNC_STEP"),
            ops_split: flag("PATIOCNC_OPS_SPLIT"),
            part: parse("PATIOCNC_PART"),
            gcode_part: parse("PATIOCNC_GCODE_PART"),
            play: parse("PATIOCNC_PLAY"),
            gcode_line: parse("PATIOCNC_GCODE_LINE"),
            speed: parse("PATIOCNC_SPEED"),
            show_tools: flag("PATIOCNC_SHOW_TOOLS"),
            tool_query: var("PATIOCNC_TOOL_QUERY"),
            obj_query: var("PATIOCNC_OBJ_QUERY"),
            tool_sel: var("PATIOCNC_TOOL_SEL"),
            show_machines: flag("PATIOCNC_SHOW_MACHINES"),
            mach_sel: var("PATIOCNC_MACH_SEL"),
            test_post: flag("PATIOCNC_TEST_POST"),
            import_machine: var("PATIOCNC_IMPORT_MACHINE"),
            show_nest: flag("PATIOCNC_SHOW_NEST"),
            show_update: flag("PATIOCNC_SHOW_UPDATE"),
            import2: var("PATIOCNC_IMPORT2"),
            trace_mode: var("PATIOCNC_TRACE_MODE"),
            relief: flag("PATIOCNC_RELIEF"),
            demo_edits: flag("PATIOCNC_DEMO_EDITS"),
            show_compare: flag("PATIOCNC_SHOW_COMPARE"),
            select_all: flag("PATIOCNC_SELECT_ALL"),
            edit_part: flag("PATIOCNC_EDIT_PART"),
            feature: var("PATIOCNC_FEATURE")
                .and_then(|v| v.trim().parse().ok())
                .map(ObjectId::from_wire),
            ctx_menu: parse_pair_f32("PATIOCNC_CTX_MENU"),
            select,
            delete_ask: flag("PATIOCNC_DELETE_ASK"),
            rotate: flag("PATIOCNC_ROTATE"),
            select_one: flag("PATIOCNC_SELECT_ONE"),
            align: flag("PATIOCNC_ALIGN"),
            show_shortcuts: flag("PATIOCNC_SHOW_SHORTCUTS"),
            show_about: flag("PATIOCNC_SHOW_ABOUT"),
            show_usage: flag("PATIOCNC_SHOW_USAGE"),
            show_prefs: flag("PATIOCNC_SHOW_PREFS"),
            show_setup_import: var("PATIOCNC_SHOW_SETUP_IMPORT"),
            show_array: flag("PATIOCNC_SHOW_ARRAY"),
            array_path: parse("PATIOCNC_ARRAY_PATH"),
            show_corners: flag("PATIOCNC_SHOW_CORNERS"),
            show_box: var("PATIOCNC_SHOW_BOX"),
            show_fingers: flag("PATIOCNC_SHOW_FINGERS"),
            show_combine: flag("PATIOCNC_SHOW_COMBINE"),
            show_clean: flag("PATIOCNC_SHOW_CLEAN"),
            show_align: flag("PATIOCNC_SHOW_ALIGN"),
            show_reliefgen: flag("PATIOCNC_SHOW_RELIEFGEN"),
            show_offset: flag("PATIOCNC_SHOW_OFFSET"),
            show_fitjoints: flag("PATIOCNC_SHOW_FITJOINTS"),
            deselect: flag("PATIOCNC_DESELECT"),
            apply_nothing: var("PATIOCNC_APPLY_NOTHING"),
            polygon: var("PATIOCNC_POLYGON"),
            show_text: var("PATIOCNC_SHOW_TEXT"),
            measure: var("PATIOCNC_MEASURE")
                .and_then(|s| finite_numbers::<4>(&s))
                .map(|[x1, y1, x2, y2]| [[x1, y1], [x2, y2]]),
            line: var("PATIOCNC_LINE")
                .and_then(|s| finite_numbers::<6>(&s))
                .map(|[x1, y1, x2, y2, x3, y3]| [[x1, y1], [x2, y2], [x3, y3]]),
            path: var("PATIOCNC_PATH"),
            text_font: var("PATIOCNC_TEXT_FONT"),
            text_shape: var("PATIOCNC_TEXT_SHAPE"),
            text_deg: parse("PATIOCNC_TEXT_DEG"),
            text_in: flag("PATIOCNC_TEXT_IN"),
            text_place: flag("PATIOCNC_TEXT_PLACE"),
            place_text: var("PATIOCNC_PLACE_TEXT"),
            place_at,
            edit_text: flag("PATIOCNC_EDIT_TEXT"),
            dyn_in: parse_pair_f32("PATIOCNC_DYN"),
            node_edit: parse("PATIOCNC_NODE_EDIT"),
            tab_edit: flag("PATIOCNC_TAB_EDIT"),
            show_crash: flag("PATIOCNC_SHOW_CRASH"),
            show_err: var("PATIOCNC_SHOW_ERR"),
            op: parse("PATIOCNC_OP"),
            collapse,
            show_setup: var("PATIOCNC_SHOW_SETUP"),
            setup_inches: flag("PATIOCNC_SETUP_INCHES"),
            setup_pick: parse("PATIOCNC_SETUP_PICK"),
            setup_step: parse("PATIOCNC_SETUP_STEP"),
            skip_setup: flag("PATIOCNC_SKIP_SETUP"),
            show_photo: var("PATIOCNC_SHOW_PHOTO"),
            show_picchoice: var("PATIOCNC_SHOW_PICCHOICE"),
            no_paths: flag("PATIOCNC_NO_PATHS"),
            show_tour,
            show_sample: var("PATIOCNC_SHOW_SAMPLE"),
            air: flag("PATIOCNC_AIR"),
            show_rest: var("PATIOCNC_SHOW_REST"),
            show_surface: var("PATIOCNC_SHOW_SURFACE"),
        }
    }
}

impl App {
    /// Applies scene state that takes effect after preferences and sync, before the start-up file opens.
    pub(crate) fn apply_scenes_before_open(&mut self, s: &Scenes) {
        let a = self;
        if !s.op_sel.is_empty() {
            a.ui.op_sel = s.op_sel.iter().copied().collect();
        }
        if s.show_history.is_some() {
            a.ui.win.history = true;
        }
        if s.show_checks {
            a.ui.win.checks = true;
        }
        if s.show_time {
            a.ui.win.time = true;
        }
        if s.tab_gcode {
            a.ui.show_export_tab(ExportTab::Gcode);
        } else if s.tab_notes {
            a.ui.show_export_tab(ExportTab::Notes);
        }
        if s.show_export {
            a.ui.win.export = true;
        }
        if let Some(v) = &s.export_split {
            a.ui.export_split = patiocnc_core::split::Split::from_id(v);
        }
        if let Some(tab) = s.mach_tab {
            a.libs.mach_tab = tab;
        }
        if let Some(h) = &s.hide {
            a.ui.show_left = !h.contains("left");
            a.ui.show_right = !h.contains("right");
            a.canvas.overlays.machine_area = !h.contains("machine");
            if h.contains("toolpaths") {
                a.canvas.overlays.toolpath = false;
            }
            a.ui.v3.hide_step = h.contains("step");
        }
        if s.show_confirm {
            a.doc.mark_dirty();
            a.ui.pending = Some(Action::Quit);
        }
        s.apply_step(&mut a.ui);
        if let Some(n) = s.part {
            a.ui.v3.part = n;
        }
        if let Some(n) = s.gcode_part {
            a.tp.state.gcode_part = n;
        }
        if let Some(f) = s.play {
            a.ui.v3.init_frac = Some(f);
        }
        if let Some(n) = s.gcode_line {
            a.ui.v3.goto_line = Some(n.saturating_sub(1));
            a.ui.v3.part = a.tp.state.gcode_part;
        }
        if let Some(i) = s.speed {
            a.ui.v3.speed_idx = i.min(crate::view3d::SPEEDS.len() - 1);
        }
        if s.show_tools {
            a.ui.win.tools = true;
        }
        if let Some(q) = &s.tool_query {
            a.libs.tool_query = q.clone();
        }
        if let Some(q) = &s.tool_sel {
            if let Some(id) = q.strip_prefix("id:") {
                a.libs.tool_sel = id.to_string();
            } else if let Some(t) = a
                .libs
                .tool_libs
                .current()
                .tools
                .iter()
                .find(|t| t.name.to_lowercase().contains(&q.to_lowercase()))
            {
                a.libs.tool_sel = t.id.clone();
            }
        }
        if s.show_machines {
            a.ui.win.machines = true;
        }
        if let Some(q) = &s.mach_sel {
            if let Some(m) = a
                .libs
                .machines
                .list
                .iter()
                .find(|m| m.name.to_lowercase().contains(&q.to_lowercase()))
            {
                a.libs.mach_sel = m.id.clone();
            }
        }
        if s.test_post {
            a.ui.win.machines = true;
            a.libs.mach_tab = MachTab::Post;
            a.ui.win.test_post = true;
        }
        if let Some(p) = &s.import_machine {
            a.read_mach_import(std::path::PathBuf::from(p));
        }
        if s.show_nest {
            a.open_tool_window(ToolWin::Shape(patiocnc_core::tools::nest::ID));
        }
        if s.show_update {
            a.ui.updater.open = true;
        }
    }

    /// Applies scene state that depends on the opened project (after `arg` is opened or imported).
    pub(crate) fn apply_scenes_after_open(&mut self, s: &Scenes) {
        let a = self;
        if let Some(p) = &s.import2 {
            if patiocnc_core::imports::kind(p) == Some(patiocnc_core::imports::Kind::Bitmap)
                && s.trace_mode.is_some()
            {
                a.import_picture_as(p, crate::imagechoice::Pick::Trace);
            } else if !a.dispatch_import(p) {
                a.import_file(p);
            }
        }
        if s.trace_mode.as_deref() == Some("centre") {
            a.tools.trace.opts.mode = patiocnc_core::bitmap::Mode::Centerline;
        }
        if s.relief && a.doc.data().relief.is_some() {
            a.script(None, |d| {
                let mut p = shapes::default_op_params(&d.tools[0].id);
                p.kind = patiocnc_core::opkind::OpKind::Relief;
                if let Some(t) = d.tools.iter().find(|t| t.shape == "ball") {
                    p.tool = t.id.clone();
                }
                p.tool2 = d
                    .tools
                    .iter()
                    .filter(|t| t.shape == "flat")
                    .min_by(|x, y| (x.dia - 6.0).abs().total_cmp(&(y.dia - 6.0).abs()))
                    .map(|t| t.id.clone());
                p.depth = d
                    .relief
                    .as_ref()
                    .map_or(5.0, |r| (r.zmax * r.scale).round().max(1.0));
                p.pass_depth = Some(2.0);
                let id = d.new_operation_id();
                d.ops.push(patiocnc_core::model::Operation {
                    name: String::new(),
                    id,
                    p,
                });
                d.act = Some(id);
            });
        }
        if (s.show_history.as_deref() == Some("demo") || s.demo_edits)
            && !a.doc.data().loops.is_empty()
        {
            let id0 = a.doc.data().loops[0].id;
            a.script(None, |d| {
                patiocnc_core::objects::set_name(d, &[id0], "Outer edge")
            });
            a.script(None, |d| shapes::translate(&mut d.loops[0], 12.0, 0.0));
            if let Some(&op) = a.doc.data().loops[0].ops.first() {
                a.script(None, |d| {
                    shapes::edit_operation_shapes(
                        d,
                        &[id0].into_iter().collect(),
                        op,
                        shapes::Membership::Remove,
                    )
                });
            }
        }
        if s.show_compare {
            a.ui.win.compare = true;
        }
        if s.select_all {
            a.doc
                .set_selection(a.doc.data().loops.iter().map(|l| l.id).collect());
        }
        if s.edit_part {
            if let Some(i) = a.doc.data().instances.first().map(|i| i.id) {
                a.ui.step = crate::app::Step::Design;
                a.enter_part_edit(i);
            }
        }
        if let Some(id) = s.feature {
            a.ui.step = crate::app::Step::Operations;
            a.doc.set_selection([id].into_iter().collect());
        }
        if let Some([x, y]) = s.ctx_menu {
            a.canvas.ctx_menu = Some(eframe::egui::pos2(x, y));
        }
        if let Some(idx) = &s.select {
            a.doc.set_selection(
                idx.iter()
                    .filter_map(|&i| a.doc.data().loops.get(i).map(|l| l.id))
                    .collect(),
            );
        }
        if s.delete_ask {
            a.request_delete();
        }
        if s.rotate {
            a.canvas.rotate_mode = true;
            a.canvas.rot_sel = a.doc.selection().clone();
        }
        if s.select_one {
            a.doc.set_selection(
                a.doc
                    .data()
                    .loops
                    .first()
                    .map(|l| l.id)
                    .into_iter()
                    .collect(),
            );
        }
        if s.align {
            a.open_tool_window(ToolWin::Shape(patiocnc_core::tools::align::ID));
        }
        if s.show_shortcuts {
            a.ui.win.shortcuts = true;
        }
        if s.show_about {
            a.ui.win.about = true;
        }
        if s.show_usage {
            let ctx = a.ctx.clone();
            a.ui.usage.open(&ctx);
        }
        if s.show_prefs {
            a.ui.win.prefs = true;
        }
        if let Some(f) = &s.show_setup_import {
            a.read_setup_import(std::path::PathBuf::from(f));
        }
        if s.show_array {
            a.open_tool_window(ToolWin::Array);
            a.doc
                .set_selection(a.doc.data().loops.iter().map(|l| l.id).collect());
        }
        if let Some(i) = s.array_path {
            a.tools.array.along = true;
            a.tools.array.path = a.doc.data().loops.get(i).map(|l| l.id);
            a.doc.set_selection(
                a.doc
                    .data()
                    .loops
                    .first()
                    .map(|l| l.id)
                    .into_iter()
                    .collect(),
            );
        }
        if s.show_corners {
            a.open_tool_window(ToolWin::Shape(patiocnc_core::tools::corners::ID));
            a.doc
                .set_selection(a.doc.data().loops.iter().map(|l| l.id).collect());
        }
        if let Some(v) = &s.show_box {
            use patiocnc_core::tools::boxes;
            a.open_tool_window(ToolWin::Shape(boxes::ID));
            let fctx = patiocnc_core::settings::FieldContext::default();
            let dog = patiocnc_core::settings::FieldValue::Bool(v == "dogbone");
            a.tools.host.set(boxes::ID, boxes::DOGBONE, dog, &fctx);
        }
        if s.show_fingers {
            a.open_tool_window(ToolWin::Shape(patiocnc_core::tools::fingers::ID));
            a.doc
                .set_selection(a.doc.data().loops.iter().map(|l| l.id).collect());
        }
        if s.show_combine {
            a.open_tool_window(ToolWin::Shape(patiocnc_core::tools::combine::ID));
            a.doc
                .set_selection(a.doc.data().loops.iter().map(|l| l.id).collect());
        }
        if s.show_clean {
            a.open_tool_window(ToolWin::Shape(patiocnc_core::tools::clean::ID));
        }
        if s.show_align {
            a.open_tool_window(ToolWin::Shape(patiocnc_core::tools::align::ID));
            a.doc
                .set_selection(a.doc.data().loops.iter().map(|l| l.id).collect());
        }
        if s.show_reliefgen {
            a.open_tool_window(ToolWin::Relief);
            a.doc
                .set_selection(a.doc.data().loops.iter().map(|l| l.id).collect());
        }
        for (on, id) in [
            (s.show_offset, patiocnc_core::tools::offset::ID),
            (s.show_fitjoints, patiocnc_core::tools::fit_joints::ID),
        ] {
            if on {
                a.open_tool_window(ToolWin::Shape(id));
                a.doc
                    .set_selection(a.doc.data().loops.iter().map(|l| l.id).collect());
            }
        }
        if s.deselect {
            a.doc.sel_mut().clear();
        }
        if let Some(which) = &s.apply_nothing {
            let loops = match which.as_str() {
                "combine" => {
                    a.open_tool_window(ToolWin::Shape(patiocnc_core::tools::combine::ID));
                    a.tools.host.set(
                        patiocnc_core::tools::combine::ID,
                        patiocnc_core::tools::combine::OP,
                        patiocnc_core::settings::FieldValue::Choice(
                            patiocnc_core::tools::combine::INTERSECT,
                        ),
                        &Default::default(),
                    );
                    vec![
                        shapes::new_rect([20.0, 20.0], [60.0, 60.0], 0.0, None),
                        shapes::new_rect([100.0, 20.0], [140.0, 60.0], 0.0, None),
                    ]
                }
                "corners" => {
                    a.open_tool_window(ToolWin::Shape(patiocnc_core::tools::corners::ID));
                    vec![shapes::new_circle([60.0, 60.0], 30.0, None)]
                }
                _ => {
                    a.open_tool_window(ToolWin::Array);
                    a.tools.array.cols = 1.0;
                    a.tools.array.rows = 1.0;
                    vec![shapes::new_rect([20.0, 20.0], [60.0, 60.0], 0.0, None)]
                }
            };
            a.script(None, |d| d.loops = loops);
            a.doc
                .set_selection(a.doc.data().loops.iter().map(|l| l.id).collect());
            a.canvas.preview_on = false;
            match which.as_str() {
                "combine" => {
                    a.apply_shape_tool(patiocnc_core::tools::combine::ID);
                }
                "corners" => {
                    a.apply_shape_tool(patiocnc_core::tools::corners::ID);
                }
                _ => {
                    a.run_tool("array", |a| a.array_selection());
                }
            }
        }
        if let Some(kind) = &s.polygon {
            a.canvas.shapes.poly_star = true;
            for l in [
                shapes::new_polygon(
                    [50.0, 75.0],
                    25.0,
                    std::f64::consts::FRAC_PI_2,
                    6,
                    None,
                    None,
                ),
                shapes::new_polygon(
                    [130.0, 75.0],
                    30.0,
                    std::f64::consts::FRAC_PI_2,
                    5,
                    Some(0.5),
                    None,
                ),
            ]
            .into_iter()
            .flatten()
            {
                a.add_loop(l);
            }
            if kind == "ring" {
                a.script(None, |d| {
                    d.loops.extend(shapes::bolt_circle(
                        [100.0, 60.0],
                        30.0,
                        0.0,
                        5,
                        240.0,
                        None,
                    ));
                    d.loops
                        .extend(shapes::point_grid([40.0, 30.0], [120.0, 60.0], 5, 3, None));
                });
                a.canvas.mode = Mode::Point;
                a.canvas.shapes.point_grid = true;
            } else if kind == "point" {
                a.script(None, |d| {
                    for x in [30.0, 60.0, 90.0] {
                        d.loops.push(shapes::new_point([x, 30.0], None));
                    }
                });
                a.canvas.mode = Mode::Point;
            } else {
                a.canvas.mode = Mode::Polygon;
            }
            a.doc.sel_mut().clear();
        }
        if let Some(m) = s.measure {
            a.choose_tool(Mode::Measure);
            a.canvas.measure = m.to_vec();
        }
        if let Some(pts) = s.line {
            a.choose_tool(Mode::Line);
            a.canvas.poly = pts.to_vec();
        }
        if let Some(v) = &s.path {
            a.apply_path_scene(v);
        }
        if let Some(text) = &s.show_text {
            a.canvas.mode = Mode::Text;
            a.tools.text.open = true;
            a.tools.text.pos = Some([10.0, 20.0]);
            a.tools.text.content = text.replace("\\n", "\n");
            if let Some(l) = &s.text_font {
                a.tools.text.select_font(l);
            }
            if let Some(side) = &s.text_shape {
                if let Some(p) = a
                    .doc
                    .data()
                    .loops
                    .iter()
                    .find_map(|l| crate::text::shape_path(a.doc.data(), l.id))
                {
                    a.tools.text.flow = patiocnc_core::text::Flow::Shape;
                    a.tools.text.path = p;
                    a.tools.text.outside = side == "outside";
                    a.tools.text.sections.insert("layout".into());
                    if let Some(v) = s.text_deg {
                        a.tools.text.arc_deg = v;
                    }
                    a.tools.text.arc_in = s.text_in;
                    a.tools.text.align = patiocnc_core::text::Align::Center;
                    if s.text_place {
                        crate::text::place(a);
                        a.tools.text.open = false;
                        a.canvas.mode = Mode::Select;
                    }
                }
            }
        }
        if let Some(text) = &s.place_text {
            a.tools.text.content = text.clone();
            a.tools.text.sel = a
                .tools
                .text
                .fonts
                .iter()
                .position(|f| f.label == "Hack")
                .unwrap_or(0);
            a.tools.text.pos = Some([20.0, 30.0]);
            a.tools.text.size = 15.0;
            a.tools.text.angle = 20.0;
            if let Some(pos) = s.place_at {
                a.tools.text.pos = Some(pos);
            }
            crate::text::place(a);
            if s.edit_text {
                if let Some(g) = a.doc.data().groups.last().map(|g| g.id) {
                    a.edit_text(g);
                }
            }
        }
        if let Some([x, y]) = s.dyn_in {
            a.canvas.mode = Mode::Ellipse;
            a.canvas.dyn_in = Some(crate::dynin::DynIn {
                kind: crate::dynin::Kind::Box,
                vals: vec!["2".into(), String::new(), String::new(), String::new()],
                active: 0,
                focus: true,
                diam: false,
                inch: a.ui.disp_in,
                pos: eframe::egui::pos2(x, y),
            });
        }
        if let Some(i) = s.node_edit {
            let id = a.doc.data().loops.get(i).map(|l| l.id);
            a.canvas.mode = Mode::Node;
            a.canvas.node_edit = id;
            if let Some(id) = id {
                a.doc.sel_mut().insert(id);
            }
            a.canvas.node_sel.extend([0usize, 1]);
        }
        if s.tab_edit {
            let tabbed = a.script(None, |d| {
                let loops = d.loops.clone();
                d.ops.iter_mut().find(|o| o.p.tabs).map(|o| {
                    o.p.tab_pts = Some(patiocnc_core::shapes::auto_tabs(&loops, o.id, 4));
                    o.id
                })
            });
            if let Some(id) = tabbed {
                a.canvas.tab_edit = Some(id);
            }
        }

        // Start-up showcase hooks previously run in `main.rs` right after `App::new`.
        if s.show_crash {
            let dir = crate::toolmgr::config_dir().unwrap_or_else(std::env::temp_dir);
            a.ui.crash_report = Some(dir.join("crash-demo.txt"));
        }
        if let Some(v) = &s.show_err {
            match v.as_str() {
                "warning" => a.say(crate::app::Level::Warning, "The drawing (190.5 × 202.4 mm) is larger than the stock; resize it with Width/Height in the Selection panel.".into()),
                "info" => a.say(crate::app::Level::Info, "Imported hill.stl: 120.0 × 80.0 × 25.0 mm. Scaled down to 80% to fit the stock (96.0 × 64.0 mm); change the size with Width in the Imported section.".into()),
                _ => a.say(crate::app::Level::Error, "Save failed: permission denied (os error 13).".into()),
            }
        }
        if s.tab_edit {
            let first = a.script(None, |d| {
                d.ops.first_mut().map(|o| {
                    o.p.tabs = true;
                    o.p.tab_pts = Some(vec![]);
                    o.id
                })
            });
            if let Some(id) = first {
                a.canvas.tab_edit = Some(id);
                a.doc.set_active_op(Some(id));
            }
        }
        if let Some(n) = s.op {
            if let Some(id) = a.doc.data().ops.get(n.saturating_sub(1)).map(|o| o.id) {
                a.doc.set_active_op(Some(id));
                a.doc.set_selection(
                    a.doc
                        .data()
                        .loops
                        .iter()
                        .filter(|l| l.uses_operation(id))
                        .map(|l| l.id)
                        .collect(),
                );
                a.ui.collapsed = a
                    .doc
                    .data()
                    .ops
                    .iter()
                    .map(|o| o.id)
                    .filter(|&o| o != id)
                    .collect();
            }
        }
        for &n in &s.collapse {
            if let Some(o) = a.doc.data().ops.get(n.saturating_sub(1)) {
                a.ui.collapsed.insert(o.id);
            }
        }
        if let Some(v) = &s.show_setup {
            a.ui.setup.start(v != "again");
            if s.setup_inches {
                a.ui.setup.inches = true;
                a.ui.setup.machine.inches = true;
            }
            if let Some(i) = s.setup_pick {
                a.ui.setup.pick_machine(i);
            }
            a.ui.setup.step = s.setup_step.unwrap_or(0);
        }
        if let Some(p) = &s.show_photo {
            a.import_picture_as(p, crate::imagechoice::Pick::Photo);
        }
        if let Some(p) = &s.show_picchoice {
            a.import_bitmap(p);
        }
        if s.no_paths {
            a.canvas.overlays.toolpath = false;
        }
        if let Some(step) = s.show_tour {
            a.ui.tour.start();
            a.ui.tour.step = step;
        }
        if let Some(kind) = &s.show_sample {
            a.load_sample(match kind.as_str() {
                "box" => patiocnc_core::sample::Kind::Box,
                "relief" => patiocnc_core::sample::Kind::Relief,
                "shaped" => patiocnc_core::sample::Kind::ShapedRelief,
                "diamond" => patiocnc_core::sample::Kind::DiamondSign,
                "oval" => patiocnc_core::sample::Kind::Oval,
                "column" => patiocnc_core::sample::Kind::FlutedColumn,
                _ => patiocnc_core::sample::Kind::NamePlate,
            });
            s.apply_step(&mut a.ui);
            if s.air {
                a.script(None, |d| {
                    for o in &mut d.ops {
                        o.p.air = true;
                    }
                });
            }
            if s.no_paths {
                a.canvas.overlays.toolpath = false;
            }
        }
        if let Some(kind) = &s.show_rest {
            let by = |a: &App, n: &str| {
                a.doc
                    .data()
                    .tools
                    .iter()
                    .find(|t| t.name == n)
                    .map(|t| t.id.clone())
            };
            if let (Some(big), Some(small)) =
                (by(a, "6 mm flat end mill"), by(a, "2 mm flat end mill"))
            {
                let mut p = shapes::default_op_params(&big);
                p.kind = patiocnc_core::opkind::OpKind::Pocket;
                p.depth = 4.0;
                p.rest = Some(small);
                let narrow = kind == "narrow";
                if narrow {
                    p.rest = None;
                }
                a.script(None, |d| {
                    d.stock.w = 100.0;
                    d.stock.h = 80.0;
                    d.stock.t = 10.0;
                    let id = d.new_operation_id();
                    d.ops.push(patiocnc_core::model::Operation {
                        name: String::new(),
                        id,
                        p,
                    });
                    d.act = Some(id);
                    d.loops.push(shapes::new_rect(
                        [20.0, 20.0],
                        [80.0, if narrow { 24.0 } else { 60.0 }],
                        0.0,
                        Some(id),
                    ));
                });
                s.apply_step(&mut a.ui);
            }
        }
        if let Some(v) = &s.show_surface {
            if v == "add" {
                if let Some(t) = patiocnc_core::surface::suggest_tool(&a.doc.data().tools).cloned()
                {
                    a.script(None, |d| {
                        let _ = patiocnc_core::surface::add_surfacing(
                            d,
                            &patiocnc_core::surface::defaults(&t, false),
                        );
                    });
                }
                s.apply_step(&mut a.ui);
            } else {
                a.open_tool_window(ToolWin::Surface);
            }
        }
    }
}

impl App {
    /// A scripted edit of a screenshot or demo scene: one step built by `commands::run` from `f`, which runs on a private
    /// working copy. Only these start-up hooks use it; a user action is a named core command.
    fn script<R: Default>(
        &mut self,
        label: Option<&str>,
        f: impl FnOnce(&mut patiocnc_core::model::ProjectData) -> R,
    ) -> R {
        let r = patiocnc_core::commands::scripted::run(&mut self.doc, label, f);
        self.command(r).unwrap_or_default()
    }
}

/// Exactly `N` finite numbers separated by commas (spaces around them allowed), or `None`: a scene variable with a typo, too few or
/// too many values, or a NaN or infinite one sets nothing rather than a point no one asked for.
fn finite_numbers<const N: usize>(s: &str) -> Option<[f64; N]> {
    let mut out = [0.0; N];
    let mut parts = s.split(',');
    for v in &mut out {
        *v = parts
            .next()?
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())?;
    }
    parts.next().is_none().then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn point_variables_take_exactly_their_finite_numbers() {
        assert_eq!(
            finite_numbers::<4>("1,2,3.5,-4"),
            Some([1.0, 2.0, 3.5, -4.0])
        );
        assert_eq!(finite_numbers::<2>(" 10 , 20 "), Some([10.0, 20.0]));
        for bad in [
            "1,x,2,3,4",
            "1,2,3",
            "1,2,3,4,5",
            "1,2,3,",
            "nan,1,2,3",
            "1,inf,2,3",
            "",
            "1;2;3;4",
        ] {
            assert_eq!(finite_numbers::<4>(bad), None, "{bad:?}");
        }
    }
    use std::collections::BTreeSet;
    use std::path::PathBuf;

    fn extract_patiocnc_vars(text: &str) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        let bytes = text.as_bytes();
        let mut i = 0;
        while let Some(pos) = text[i..].find("PATIOCNC_") {
            let start = i + pos;
            let mut end = start + "PATIOCNC_".len();
            while end < bytes.len()
                && (bytes[end].is_ascii_uppercase()
                    || bytes[end].is_ascii_digit()
                    || bytes[end] == b'_')
            {
                end += 1;
            }
            let name = &text[start..end];
            if name != "PATIOCNC_" && name != "PATIOCNC_SHOW_" {
                out.insert(name.to_string());
            }
            i = end;
        }
        out
    }

    #[test]
    fn default_scenes_is_inert_and_with_applies_fields() {
        let plain = App::new(None);
        assert!(!plain.ui.win.about);
        assert!(!plain.ui.win.shortcuts);

        let scenes = Scenes {
            show_about: true,
            show_shortcuts: true,
            ..Default::default()
        };
        let with = App::with(None, &scenes);
        assert!(with.ui.win.about);
        assert!(with.ui.win.shortcuts);
    }

    #[test]
    fn every_scene_switch_is_documented() {
        let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let scenes_src = std::fs::read_to_string(manifest.join("src/scenes.rs")).unwrap();
        // Only inspect non-test code of scenes.rs (before #[cfg(test)]).
        let prod_scenes = scenes_src
            .split("#[cfg(test)]")
            .next()
            .unwrap_or(&scenes_src);
        let in_scenes = extract_patiocnc_vars(prod_scenes);

        let docs_src = ["testing", "screenshots"]
            .map(|f| std::fs::read_to_string(manifest.join(format!("../docs/{f}.md"))).unwrap())
            .concat();
        let mut in_docs = extract_patiocnc_vars(&docs_src);
        // Expand the compact `PATIOCNC_SHOW_*` (`ABOUT`, `ALIGN`, ...) table row in the docs.
        if let Some(line) = docs_src.lines().find(|l| l.contains("`PATIOCNC_SHOW_*`")) {
            if let Some(a) = line.find('(') {
                if let Some(rel_b) = line[a + 1..].find(')') {
                    let b = a + 1 + rel_b;
                    for tok in line[a + 1..b].split('`').skip(1).step_by(2) {
                        let key = tok.split('=').next().unwrap_or(tok);
                        if !key.is_empty()
                            && key
                                .chars()
                                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
                        {
                            in_docs.insert(format!("PATIOCNC_SHOW_{key}"));
                        }
                    }
                }
            }
        }

        // Variables read directly by focused non-startup modules rather than `Scenes`.
        let non_startup: BTreeSet<String> = [
            "PATIOCNC_COLOURS",
            "PATIOCNC_COMPONENT_GALLERY",
            "PATIOCNC_CONFIG_DIR",
            "PATIOCNC_DROPUP",
            "PATIOCNC_EDIT_SIZE",
            "PATIOCNC_FONTS",
            "PATIOCNC_FONT_LIST",
            "PATIOCNC_FONT_SIZE",
            "PATIOCNC_HISTORY_HOVER",
            "PATIOCNC_POINTER_MM",
            "PATIOCNC_THEME",
            "PATIOCNC_T_FILE",
            "PATIOCNC_UPDATE_URL",
            "PATIOCNC_ZOOM",
        ]
        .into_iter()
        .map(String::from)
        .collect();

        let undocumented: Vec<_> = in_scenes.difference(&in_docs).cloned().collect();
        let mut expected_in_docs = in_scenes.clone();
        expected_in_docs.extend(non_startup);
        let unknown_in_docs: Vec<_> = in_docs.difference(&expected_in_docs).cloned().collect();

        assert!(
            undocumented.is_empty(),
            "PATIOCNC_* vars in gui/src/scenes.rs missing from the docs:\n{}",
            undocumented.join("\n")
        );
        assert!(
            unknown_in_docs.is_empty(),
            "PATIOCNC_* vars in the docs not accounted for by Scenes or non-startup modules:\n{}",
            unknown_in_docs.join("\n")
        );
    }
}
