//! Application state shared by the panels and the canvas.
use eframe::egui::{Pos2, Vec2};
use patiocnc_core::ids::ObjectId;
use patiocnc_core::shapes;
use patiocnc_core::{Output, ProjectData, Units};
pub mod actions;
pub mod blocked;
mod curve_edit;
pub mod doc_memos;
pub use doc_memos::DocMemos;
pub use patiocnc_core::document::{Changed, Document};
pub mod toolpaths;
pub use toolpaths::Toolpaths;
pub mod libraries;
pub use libraries::Libraries;
mod tile_fill;
pub mod tool_windows;
pub use tool_windows::ToolWindows;
pub mod canvas_state;
pub use canvas_state::{CanvasState, Overlays, PenDrag, TabRef};
pub mod chrome;
pub use chrome::Chrome;
mod edit;
pub mod file_work;
mod files;
pub use files::NONE_TICKED;
mod generate;
mod groups;
mod import;
pub mod part_edit;
mod picking;
pub mod session;
mod sheets;
pub mod tab_lookup;
pub use patiocnc_core::history::Scope;

#[derive(PartialEq, Clone, Copy, Debug)]
pub enum Mode {
    Select,
    Node,
    Line,
    Path,
    Rect,
    Ellipse,
    Polygon,
    Point,
    Text,
    Trim,
    Measure,
}

/// The tabs of the Job summary. `Export` is *Summary*, under the key it always had.
#[derive(PartialEq, Clone, Copy, Debug)]
pub enum ExportTab {
    Export,
    Gcode,
    Notes,
}

impl ExportTab {
    pub fn as_str(self) -> &'static str {
        match self {
            ExportTab::Export => "export",
            ExportTab::Gcode => "gcode",
            ExportTab::Notes => "notes",
        }
    }
    /// Reads `as_str`'s names; anything else is the `Export` tab.
    pub fn parse(s: &str) -> ExportTab {
        match s {
            "gcode" => ExportTab::Gcode,
            "notes" => ExportTab::Notes,
            _ => ExportTab::Export,
        }
    }
}
pub use patiocnc_core::workflow::Step;

/// Screen <-> world (mm, Y up) mapping.
#[derive(Clone, Copy)]
pub struct View {
    pub scale: f32,
    pub offset: Vec2,
    pub origin: Pos2,
}

impl View {
    pub fn w2s(&self, p: [f64; 2]) -> Pos2 {
        Pos2::new(
            self.origin.x + self.offset.x + p[0] as f32 * self.scale,
            self.origin.y + self.offset.y - p[1] as f32 * self.scale,
        )
    }
    pub fn s2w(&self, s: Pos2) -> [f64; 2] {
        [
            ((s.x - self.origin.x - self.offset.x) / self.scale) as f64,
            ((self.origin.y + self.offset.y - s.y) / self.scale) as f64,
        ]
    }
}

/// Things that can discard the current project and therefore need an unsaved-changes check.
#[derive(Clone, Debug)]
pub enum Action {
    New,
    Open(String),
    Sample(patiocnc_core::sample::Kind),
    Recover(std::path::PathBuf),
    Quit,
}

/// A drag while editing points.
pub enum NodeDrag {
    None,
    /// Moving the selected points; `base` is where the grabbed point was, `applied` the shift made so far.
    Move {
        start: [f64; 2],
        base: [f64; 2],
        applied: [f64; 2],
    },
    Box {
        start: [f64; 2],
    },
    /// Moving the selected nodes of a curve: `node` is the grabbed one and `base` where it was, `from` the contour when the
    /// drag began (each frame is made from it, so the preview is the contour that commits; so in the three below).
    Curve {
        start: [f64; 2],
        node: usize,
        base: [f64; 2],
        from: patiocnc_core::curve::Contour,
    },
    /// Moving handle `h` of cubic segment `seg` of a curve: `base` is where the handle was.
    CurveHandle {
        start: [f64; 2],
        base: [f64; 2],
        seg: usize,
        h: patiocnc_core::curve::Handle,
        from: patiocnc_core::curve::Contour,
    },
    /// Pulling handles out of `node` of a curve, which shows none: handle `h` follows the pointer.
    CurvePull {
        start: [f64; 2],
        node: usize,
        h: patiocnc_core::curve::Handle,
        from: patiocnc_core::curve::Contour,
    },
    /// Bending segment `seg` of a curve by its point `base`, which is at the parameter `t`.
    CurveBend {
        start: [f64; 2],
        base: [f64; 2],
        seg: usize,
        t: f64,
        from: patiocnc_core::curve::Contour,
    },
}

pub enum Drag {
    None,
    Box {
        start: [f64; 2],
    },
    Move {
        start: [f64; 2],
        anchor: [f64; 2],
        applied: [f64; 2],
    },
    /// Drawing a shape by dragging: `start` is the anchor, resolved (snapped) when the button went down; `kind` the shape the
    /// drag started as (a change of tool mid-drag cancels it instead of turning it into another shape).
    Draw {
        start: [f64; 2],
        kind: DrawKind,
    },
    /// Resizing the selection by one of its eight handles (0 = top-left, clockwise).
    Resize {
        handle: usize,
        start_bbox: [f64; 4],
        grab: [f64; 2],
        orig: Vec<(ObjectId, patiocnc_core::model::LoopData)>,
        /// The project when the drag began, when groups are resized too.
        groups: Option<std::sync::Arc<ProjectData>>,
    },
    /// Turning the selection about `pivot`: `a0` is the pointer's angle (radians) when the drag started.
    Rotate {
        pivot: [f64; 2],
        a0: f64,
        orig: patiocnc_core::commands::modify::TurnStart,
        total: f64,
    },
    /// Dragging the centre of rotation: where the pointer and the centre were at the start.
    Pivot {
        start: [f64; 2],
        orig: [f64; 2],
    },
    /// Sliding the start marker of shape `id` along its outline.
    Start {
        id: ObjectId,
    },
    /// Moving clamp `idx` as it lies on `sheet`: where the pointer and the clamp's lower-left corner were at the start.
    Clamp {
        sheet: ObjectId,
        idx: usize,
        start: [f64; 2],
        orig: [f64; 2],
    },
    /// Moving the imported 3D model: where the pointer and the model's lower-left corner were at the start.
    Relief {
        start: [f64; 2],
        orig: [f64; 2],
    },
    /// Moving the backdrop picture.
    Backdrop {
        start: [f64; 2],
        orig: [f64; 2],
    },
    /// Resizing the backdrop from a corner (the opposite corner stays); signs say where the dragged corner is relative to it.
    BackdropSize {
        anchor: [f64; 2],
        sx: f64,
        sy: f64,
    },
}

/// The shapes drawn by dragging, each with its own reading of the drag (see `canvas::draw::evaluate`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DrawKind {
    /// A grid of drill points between two corners.
    PointGrid,
    /// Drill points on a circle: the drag goes from the centre to the first hole.
    BoltCircle,
    /// A polygon or star: from the centre to the first outer corner.
    Polygon,
    /// A circle from its centre (the Ellipse tool in circle mode).
    Circle,
    Rect,
    Ellipse,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DlgKind {
    Open,
    SaveAs,
    Import,
    Model,
    Bitmap,
    ExportDrawing,
    ExportGcode,
    SetupSheet,
    LibExport,
    LibImport,
    MachExport,
    MachImport,
    SetupExport,
    SetupImport,
    UsageBundle,
    DirProject,
    DirImport,
    DirGcode,
}

pub struct Dlg {
    pub kind: DlgKind,
    job: crate::jobs::Job<Result<Option<std::path::PathBuf>, String>>,
    /// The project it was opened in (`FileWork::project`).
    project: u64,
    /// A question for a file name that a later save did without: what waits for that save does not wait for the answer.
    spare: bool,
}

/// What is cut from one sheet (`patiocnc_core::sheets::SheetOutput`): a project in the sheet's own coordinates, and its toolpath.
#[derive(Clone)]
pub struct SheetPart {
    /// The sheet's place in `sheets::all` of the project the toolpath was made from.
    pub index: usize,
    /// Its id, `ObjectId::NONE` for the first sheet.
    pub id: patiocnc_core::ids::ObjectId,
    pub data: std::sync::Arc<ProjectData>,
    pub output: std::sync::Arc<Output>,
}

/// Frozen toolpath and project snapshot captured when pressing Export or Setup sheet so edits made
/// while the file dialog is open never alter what gets written.
#[derive(Clone)]
pub struct ExportSnapshot {
    /// The programs to write, in sheet order; there is always one.
    pub parts: Vec<SheetPart>,
    /// What the sheets are called that are cut and were left out in the export window.
    pub left_out: Vec<String>,
    pub data: std::sync::Arc<patiocnc_core::model::ProjectData>,
    pub units: Units,
    pub split: patiocnc_core::split::Split,
    pub name: String,
}

/// Outcome of a completed background G-code export job.
pub struct ExportDone {
    pub names: Vec<String>,
    /// As in [`ExportSnapshot`].
    pub left_out: Vec<String>,
    pub split: bool,
    /// The generator's warnings about the files of a split that the program on screen does not have, each with the name of its file.
    pub warnings: Vec<String>,
    /// The size of the files written, and how long writing them took (for the usage recorder).
    pub bytes: u64,
    pub write: std::time::Duration,
}

/// How serious a banner message is: an error (something failed), a warning (something is wrong and can be fixed) or news.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Level {
    Error,
    Warning,
    Info,
}

/// The tools that work on the selection. Only one tool is active at a time: starting another closes the first.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ToolWin {
    /// A registered shape tool (`patiocnc_core::tools::REGISTRY`), drawn by `toolhost`.
    Shape(patiocnc_core::tools::ToolId),
    TileFill,
    Array,
    Surface,
    Relief,
}

/// What has to happen for a banner sentence to be dropped.
#[derive(Clone, Debug, PartialEq)]
pub enum NoteUntil {
    /// these shapes, loose or in a group, fit the stock together
    Fits(patiocnc_core::selection::Selection),
    /// none of these shapes is an open contour any more
    Closed(patiocnc_core::selection::Selection),
    /// the group is no longer a placed text (converted to outlines) or is gone
    NotText(i64),
    /// another selection is made: what was imported is no longer in hand
    Selected(patiocnc_core::selection::Selection),
    /// none of these rectangles is held to a smaller corner radius than this one (mm)
    Radius(patiocnc_core::selection::Selection, f64),
}

pub struct App {
    /// The egui context used to wake the window when background jobs finish (`main` sets the window's).
    pub ctx: eframe::egui::Context,
    /// The open project document (path, project, history, selection, save state, edit version).
    pub doc: Document,
    /// GUI memos keyed by the document's edit version and selection.
    pub memos: DocMemos,
    /// Toolpath outputs per sheet, background generation/check/export jobs, and check results.
    pub tp: Toolpaths,
    /// Tool libraries, machines, and their stores.
    pub libs: Libraries,
    /// Floating tool windows (the registered shape tools, Combine, Align, Text, Trace, Array, Nest, Corners, Fingers, Clean, Surface, Relief, Box, 3D import, Picture).
    pub tools: ToolWindows,
    /// 2D canvas camera, active drawing/editing mode, snapping, display toggles, and preview textures.
    pub canvas: CanvasState,
    /// Window chrome: preferences, theme, panels, 3D view state, banners, display units, and open dialogs.
    pub ui: Chrome,
    /// Start-up and screenshot scene hooks (`Scenes::default()` in `App::new`, `Scenes::from_env()` in `main`).
    pub scenes: crate::scenes::Scenes,
}

impl App {
    /// Creates a clean `App` with no start-up scene hooks (`main` uses [`App::with`]).
    #[cfg(test)]
    pub fn new(arg: Option<String>) -> Self {
        Self::with(arg, &crate::scenes::Scenes::default())
    }

    /// Creates an `App` with explicit start-up scene hooks (`main` passes `Scenes::from_env()`; tests use `App::new`).
    pub fn with(arg: Option<String>, scenes: &crate::scenes::Scenes) -> Self {
        // texts that follow a shape set themselves again in their font: the core finds the computer's fonts through this
        patiocnc_core::text::set_font_resolver(crate::text::system_font);
        let mut a = App {
            ctx: eframe::egui::Context::default(),
            doc: Document::default(),
            memos: DocMemos::default(),
            tp: Toolpaths::new(),
            libs: Libraries::load(),
            tools: ToolWindows::default(),
            canvas: CanvasState::default(),
            ui: Chrome::new(),
            scenes: scenes.clone(),
        };
        a.apply_prefs();
        // a new project uses the current library's cutters
        let mut f = shapes::blank_project();
        f.data.tools.clear();
        a.doc = Document::new(f, String::new());
        a.sync_tools();
        a.sync_machine();
        // what the machine list's load found (an old machine list not read, a folder left out) is also a banner, not only a line in the
        // machine manager
        if !a.libs.mach_msg.is_empty() {
            let m = a.libs.mach_msg.clone();
            a.say(Level::Warning, m);
        }
        a.doc.clear_dirty();
        a.apply_scenes_before_open(scenes);
        if let Some(p) = arg {
            a.open_argument(&p);
        }
        a.apply_scenes_after_open(scenes);
        a
    }
}

pub fn fmt_time(min: f64) -> String {
    let s = (min * 60.0).round() as u64;
    // with units, so that "1:09:08" is never mistaken for minutes and seconds
    let (h, m, sec) = (s / 3600, (s / 60) % 60, s % 60);
    if h > 0 {
        format!("{h} h {m:02} min {sec:02} s")
    } else if m > 0 {
        format!("{m} min {sec:02} s")
    } else {
        format!("{sec} s")
    }
}

#[cfg(test)]
mod offset_tests {
    use super::*;

    fn app_with_shapes() -> App {
        let mut a = App::new(None);
        a.edit(None, |d| {
            d.loops.clear();
        });
        a.edit(None, |d| {
            d.loops.push(shapes::new_rect(
                [0.0, 0.0],
                [20.0, 10.0],
                0.0,
                patiocnc_core::ids::OperationId::from_wire(1),
            ));
        });
        a.edit(None, |d| {
            d.loops.push(shapes::new_circle(
                [50.0, 5.0],
                4.0,
                patiocnc_core::ids::OperationId::from_wire(1),
            ));
        });
        a.edit(None, |d| {
            d.loops.push(
                shapes::new_poly(
                    &[[0.0, 30.0], [10.0, 30.0], [10.0, 40.0]],
                    false,
                    patiocnc_core::ids::OperationId::from_wire(1),
                )
                .unwrap(),
            );
        });
        a.edit(None, |d| {
            patiocnc_core::ids::normalize(d);
        });
        a
    }

    #[test]
    fn an_operation_that_loses_its_last_shape_stays_empty_and_undo_brings_the_shape_back() {
        let mut a = App::new(None);
        a.set_up(|d| {
            d.loops = vec![
                shapes::new_rect(
                    [0.0, 0.0],
                    [20.0, 10.0],
                    0.0,
                    patiocnc_core::ids::OperationId::from_wire(1),
                ),
                shapes::new_circle(
                    [50.0, 5.0],
                    4.0,
                    patiocnc_core::ids::OperationId::from_wire(1),
                ),
            ];
            d.ops = vec![patiocnc_core::model::Operation {
                name: String::new(),
                id: patiocnc_core::ids::OperationId::from_wire(1).unwrap(),
                p: shapes::default_op_params(""),
            }];
            d.oid = 1;
        });
        a.ui.note = None;
        let first = a.doc.data().loops[0].id;
        let second = a.doc.data().loops[1].id;
        a.doc.set_selection([first].into_iter().collect());
        a.delete_selection();
        assert_eq!(
            a.doc.data().ops.len(),
            1,
            "one shape is left: the operation stays"
        );
        assert!(a.ui.note.is_none());
        a.doc.set_selection([second].into_iter().collect());
        a.delete_selection();
        assert_eq!(
            a.doc.data().ops.len(),
            1,
            "no shape is left: the operation stays, with its settings"
        );
        assert!(a
            .ui
            .note
            .as_deref()
            .is_some_and(|n| n.contains("keeps its settings")));
        a.do_undo();
        assert_eq!(a.doc.data().ops.len(), 1);
        assert_eq!(a.doc.data().loops.len(), 1);
        assert!(a.ui.empty_ops.is_empty(), "it has a shape again");
    }

    #[test]
    fn keep_originals_adds_the_results_and_selects_them() {
        let mut a = app_with_shapes();
        a.doc
            .set_selection(a.doc.data().loops.iter().map(|l| l.id).collect());
        let note = a.offset_selection(2.0, true).unwrap();
        assert!(note.contains("open shape"));
        assert_eq!(a.doc.data().loops.len(), 5);
        let expected: Vec<ObjectId> = a.doc.data().loops[3..5].iter().map(|l| l.id).collect();
        assert_eq!(
            a.doc.selection().iter().copied().collect::<Vec<_>>(),
            expected
        );
        a.do_undo();
        assert_eq!(a.doc.data().loops.len(), 3);
    }

    #[test]
    fn offsets_take_the_place_of_their_shape_and_leave_vanishing_ones_alone() {
        let mut a = app_with_shapes();
        let (id0, id1) = (a.doc.data().loops[0].id, a.doc.data().loops[1].id);
        let ops = a.doc.data().loops[0].ops.clone();
        a.doc.set_selection([id0, id1].into_iter().collect());
        // neither the circle (r = 4) nor the rectangle (10 high) can shrink by 5.5: both stay as they were
        let note = a.offset_selection(-5.5, false).unwrap();
        assert!(note.contains("too small"), "{note}");
        assert_eq!(a.doc.data().loops.len(), 3);
        assert!(a.doc.data().loops[0].rc.is_some(), "untouched original");
        // Shrinking by 1 succeeds. The result is the same shape, with its operations.
        a.doc.set_selection([id0].into_iter().collect());
        assert!(a.offset_selection(-1.0, false).is_none());
        let loops = &a.doc.data().loops;
        assert_eq!(loops.len(), 3);
        assert_eq!(a.doc.selection(), &[id0].into_iter().collect());
        let result = loops
            .iter()
            .find(|l| a.doc.selection().contains(&l.id))
            .unwrap();
        assert_eq!(result.ops, ops);
        let b = shapes::bbox(result).unwrap();
        assert!((b[0] - 1.0).abs() < 0.02 && (b[2] - 19.0).abs() < 0.02);
        a.do_undo();
        assert!(a.doc.data().loops[0].rc.is_some(), "as it was");
    }
}

#[cfg(test)]
mod combine_app_tests {
    use super::*;

    #[test]
    fn combining_replaces_the_selection_undoes_and_remaps_tabs() {
        let mut a = App::new(None);
        a.edit(None, |d| {
            d.loops.clear();
        });
        a.edit(None, |d| {
            d.loops.push(shapes::new_rect(
                [0.0, 0.0],
                [10.0, 10.0],
                0.0,
                patiocnc_core::ids::OperationId::from_wire(1),
            ));
        });
        a.edit(None, |d| {
            d.loops.push(shapes::new_rect(
                [5.0, 0.0],
                [15.0, 10.0],
                0.0,
                patiocnc_core::ids::OperationId::from_wire(1),
            ));
        });
        a.edit(None, |d| {
            d.loops.push(shapes::new_circle(
                [50.0, 5.0],
                4.0,
                patiocnc_core::ids::OperationId::from_wire(1),
            ));
        });
        a.edit(None, |d| {
            d.loops.push(
                shapes::new_poly(
                    &[[0.0, 30.0], [10.0, 30.0], [10.0, 40.0]],
                    false,
                    patiocnc_core::ids::OperationId::from_wire(1),
                )
                .unwrap(),
            );
        });
        a.edit(None, |d| {
            patiocnc_core::ids::normalize(d);
        });
        let ids: Vec<ObjectId> = a.doc.data().loops.iter().map(|l| l.id).collect();
        a.doc
            .set_selection([ids[0], ids[1], ids[3]].into_iter().collect());
        use patiocnc_core::settings::FieldValue;
        use patiocnc_core::tools::combine;
        let union = [(combine::OP, FieldValue::Choice(combine::UNION))];
        let note = a.try_tool(combine::ID, &union).unwrap();
        assert!(note.contains("open shape"), "{note}");
        // the circle and the open path stay (indices 0, 1 after the removals), the union is last
        assert_eq!(a.doc.data().loops.len(), 3);
        let combined = a.doc.data().loops[2].id;
        assert_eq!(
            a.doc.selection().iter().copied().collect::<Vec<_>>(),
            vec![combined]
        );
        let b = shapes::bbox(&a.doc.data().loops[2]).unwrap();
        assert!((b[2] - b[0] - 15.0).abs() < 0.01);
        a.do_undo();
        assert_eq!(a.doc.data().loops.len(), 4);
        // a single closed shape or an empty result changes nothing
        a.doc.set_selection([ids[0]].into_iter().collect());
        assert!(a.try_tool(combine::ID, &union).is_some());
        a.doc.set_selection([ids[0], ids[2]].into_iter().collect());
        let intersect = [(combine::OP, FieldValue::Choice(combine::INTERSECT))];
        assert!(a
            .try_tool(combine::ID, &intersect)
            .unwrap()
            .contains("overlap"));
        assert_eq!(a.doc.data().loops.len(), 4);
    }
}

#[cfg(test)]
mod history_tests {
    use super::*;

    #[test]
    fn clamps_are_undoable_project_changes() {
        let mut a = App::new(None);
        a.edit(None, |d| {
            d.clamps.push(patiocnc_core::model::Clamp {
                x: 1.0,
                y: 2.0,
                w: 3.0,
                h: 4.0,
                height: 5.0,
            });
        });
        assert!(a.doc.history().can_undo(Scope::All));
        assert!(!a.doc.history().can_undo(Scope::Drawing));
        a.do_undo();
        assert!(a.doc.data().clamps.is_empty());
        a.do_redo();
        assert_eq!(a.doc.data().clamps.len(), 1);
    }

    #[test]
    fn toolbar_undo_only_touches_the_drawing_and_the_menu_reaches_the_rest() {
        let mut a = App::new(None);
        a.edit(None, |d| {
            d.loops.clear();
        });
        let w0 = a.doc.data().stock.w;
        // 1: draw a shape, 2: change the stock, 3: draw another shape
        a.edit(None, |d| {
            d.loops.push(shapes::new_circle(
                [20.0, 20.0],
                4.0,
                patiocnc_core::ids::OperationId::from_wire(1),
            ));
        });
        a.edit(None, |d| {
            d.stock.w = w0 + 50.0;
        });
        a.edit(None, |d| {
            d.loops.push(shapes::new_circle(
                [60.0, 20.0],
                4.0,
                patiocnc_core::ids::OperationId::from_wire(1),
            ));
        });

        assert!(a.doc.history().can_undo(Scope::Drawing) && a.doc.history().can_undo(Scope::All));
        // the toolbar steps back over the stock change without touching it
        a.do_undo_drawing();
        assert_eq!(a.doc.data().loops.len(), 1);
        assert_eq!(a.doc.data().stock.w, w0 + 50.0);
        a.do_undo_drawing();
        assert_eq!(a.doc.data().loops.len(), 0);
        assert_eq!(a.doc.data().stock.w, w0 + 50.0);
        assert!(!a.doc.history().can_undo(Scope::Drawing));
        // the menu still has the stock change to undo; the drawing stays as it is now
        assert!(a.doc.history().can_undo(Scope::All));
        a.do_undo();
        assert_eq!(a.doc.data().stock.w, w0);
        assert_eq!(a.doc.data().loops.len(), 0);
        assert!(!a.doc.history().can_undo(Scope::All));
        // the menu redo goes forward through everything, in order
        a.do_redo();
        assert_eq!(a.doc.data().stock.w, w0 + 50.0);
        a.do_redo();
        a.do_redo();
        assert_eq!(a.doc.data().loops.len(), 2);
        assert!(!a.doc.history().can_redo(Scope::All));

        // the menu undo alone walks back through all three edits
        a.do_undo();
        a.do_undo();
        a.do_undo();
        assert_eq!((a.doc.data().loops.len(), a.doc.data().stock.w), (0, w0));
    }

    /// Compound drawing-and-operation steps (`Kind::Both`) undo and redo atomically under both scopes: the toolbar takes back both
    /// halves together instead of splitting the step and leaving a stale operation or orphaned tab behind.
    #[test]
    fn the_toolbar_takes_back_a_step_that_changed_both_atomically() {
        let mut a = App::new(None);
        a.set_up(|d| d.loops = vec![shapes::new_rect([10.0, 10.0], [30.0, 30.0], 0.0, None)]);
        let w0 = a.doc.data().stock.w;
        let id = a.doc.data().loops[0].id;
        a.edit(None, |d| d.stock.w = w0 + 20.0); // pure project step
        a.doc.set_selection([id].into_iter().collect());
        let sel = a.doc.selection().clone();
        a.edit(None, |d| {
            shapes::add_operation(d, &sel, patiocnc_core::opkind::OpKind::Outside);
        }); // the shape joins the operation: drawing and project change together
            // the toolbar takes back the compound step atomically (shape link AND operation together), leaving the earlier stock step alone
        a.do_undo_drawing();
        assert_eq!(
            a.doc.data().stock.w,
            w0 + 20.0,
            "the earlier pure-project stock step stays"
        );
        assert_eq!(
            a.doc.data().ops.len(),
            0,
            "the compound step's operation goes back with its drawing link"
        );
        assert_eq!(
            a.doc.data().loops[0].first_operation(),
            None,
            "the shape is out of the operation"
        );
        assert!(
            !a.doc.history().can_undo(Scope::Drawing),
            "only the pure-project step remains, which the toolbar skips"
        );
        // redo brings both halves back together
        a.do_redo_drawing();
        assert_eq!(a.doc.data().ops.len(), 1);
        assert_eq!(
            a.doc.data().loops[0].first_operation(),
            Some(a.doc.data().ops[0].id)
        );
        // undoing everything from the menu reaches the initial state cleanly with no residual split entry
        while a.doc.history().can_undo(Scope::All) {
            a.do_undo();
        }
        assert_eq!((a.doc.data().stock.w, a.doc.data().ops.len()), (w0, 0));
        assert!(!a.doc.history().can_undo(Scope::All));
    }

    #[test]
    fn redo_after_the_operation_was_removed_leaves_no_shape_in_a_missing_operation() {
        let mut d = patiocnc_core::shapes::blank_project().data;
        d.loops.clear();
        d.loops.push(shapes::new_rect(
            [10.0, 10.0],
            [30.0, 30.0],
            0.0,
            patiocnc_core::ids::OperationId::from_wire(7),
        ));
        d.hidden_ops = vec![patiocnc_core::ids::OperationId::from_wire(7).unwrap()];
        d.act = patiocnc_core::ids::OperationId::from_wire(7);
        shapes::repair_refs(&mut d);
        assert_eq!(
            (d.loops[0].first_operation(), d.hidden_ops.len(), d.act),
            (None, 0, None)
        );
    }

    #[test]
    fn notes_edits_can_be_undone_from_the_menu_but_not_the_toolbar() {
        let mut a = App::new(None);
        a.edit(None, |d| {
            d.notes = "clamp at the left".into();
        });
        assert!(!a.doc.history().can_undo(Scope::Drawing));
        a.do_undo();
        assert_eq!(a.doc.data().notes, "");
        a.do_redo();
        assert_eq!(a.doc.data().notes, "clamp at the left");
    }

    #[test]
    fn a_new_drawing_edit_keeps_the_project_redo() {
        let mut a = App::new(None);
        a.edit(None, |d| {
            d.loops.clear();
        });
        let w0 = a.doc.data().stock.w;
        a.edit(None, |d| {
            d.stock.w = w0 + 10.0;
        });
        a.do_undo();
        assert!(a.doc.history().can_redo(Scope::All));
        a.edit(None, |d| {
            d.loops.push(shapes::new_circle(
                [20.0, 20.0],
                4.0,
                patiocnc_core::ids::OperationId::from_wire(1),
            ));
        });
        // the stock redo survives for the menu; the toolbar redo has nothing
        assert!(a.doc.history().can_redo(Scope::All) && !a.doc.history().can_redo(Scope::Drawing));
        a.do_redo();
        assert_eq!(a.doc.data().stock.w, w0 + 10.0);
        assert_eq!(a.doc.data().loops.len(), 1);
        // an edit that changes nothing leaves no step behind
        let n = a.doc.history().undo_len();
        a.edit(None, |d| d.stock.w += 0.0);
        assert_eq!(a.doc.history().undo_len(), n);
    }
}

#[cfg(test)]
mod gen_tests {
    use super::*;

    /// A project with something to cut: a rectangle in a profile operation.
    fn app_with_job() -> App {
        let mut a = App::new(None);
        a.edit(None, |d| {
            let tool = d.tools[0].id.clone();
            let mut p = shapes::default_op_params(&tool);
            p.kind = patiocnc_core::opkind::OpKind::Outside;
            p.depth = 3.0;
            d.ops.push(patiocnc_core::model::Operation {
                name: String::new(),
                id: patiocnc_core::ids::OperationId::from_wire(1).unwrap(),
                p,
            });
            d.loops.push(shapes::new_rect(
                [10.0, 10.0],
                [60.0, 40.0],
                0.0,
                patiocnc_core::ids::OperationId::from_wire(1),
            ));
        });
        a.after_doc_edit();
        a
    }

    /// What the main loop does every frame, until the toolpath matches the drawing.
    fn settle(a: &mut App) {
        for _ in 0..2000 {
            a.poll_generation();
            if a.tp.state.gen_pending {
                a.start_generation();
            }
            if !a.gen_stale() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        panic!("the toolpath never settled");
    }

    #[test]
    fn while_a_new_toolpath_is_on_its_way_only_the_edited_operations_are_out_of_date() {
        let mut a = app_with_job();
        // a second operation on a second shape
        let tool = a.doc.data().tools[0].id.clone();
        let mut p = shapes::default_op_params(&tool);
        p.kind = patiocnc_core::opkind::OpKind::Pocket;
        a.edit(None, |d| {
            d.ops.push(patiocnc_core::model::Operation {
                name: String::new(),
                id: patiocnc_core::ids::OperationId::from_wire(2).unwrap(),
                p,
            });
        });
        a.edit(None, |d| {
            d.loops.push(shapes::new_rect(
                [80.0, 10.0],
                [120.0, 40.0],
                0.0,
                patiocnc_core::ids::OperationId::from_wire(2),
            ));
        });
        a.edit(None, |d| {
            patiocnc_core::ids::normalize(d);
        });
        a.after_doc_edit();
        settle(&mut a);
        assert!(a.stale_ops().is_none(), "the toolpath on screen is current");
        a.edit(None, |d| {
            d.ops[1].p.depth += 1.0;
        });
        a.after_doc_edit();
        assert_eq!(
            a.stale_ops(),
            Some([1].into()),
            "only the pocket is updating"
        );
        settle(&mut a);
        assert!(a.stale_ops().is_none());
        assert_eq!(
            a.tp.state.out_from.as_ref().map(|d| d.ops[1].p.depth),
            Some(a.doc.data().ops[1].p.depth),
            "made from the project as it is"
        );
    }

    #[test]
    fn an_operation_keeps_its_settings_when_its_last_shape_is_deleted() {
        let mut a = app_with_job();
        a.edit(None, |d| {
            d.ops[0].p.depth = 7.5;
        });
        let first = a.doc.data().loops[0].id;
        a.doc.set_selection([first].into_iter().collect());
        a.delete_selection();
        assert_eq!(a.doc.data().ops.len(), 1, "the operation stays");
        assert_eq!(a.doc.data().ops[0].p.depth, 7.5);
        assert!(
            a.ui.note
                .as_deref()
                .is_some_and(|n| n.contains("keeps its settings")),
            "{:?}",
            a.ui.note
        );
        a.ui.note = None;
        a.after_doc_edit();
        assert!(
            a.ui.note.is_none(),
            "it is mentioned once, not on every change"
        );
        // draw the shape again and put it back into the operation
        a.edit(None, |d| {
            d.loops
                .push(shapes::new_rect([20.0, 20.0], [70.0, 50.0], 0.0, None));
        });
        a.edit(None, |d| {
            patiocnc_core::ids::normalize(d);
        });
        let redrawn = a.doc.data().loops[0].id;
        let id = a.doc.data().ops[0].id;
        assert_eq!(
            a.edit(None, |d| shapes::assign_to_op(
                &mut d.loops,
                &[redrawn].into_iter().collect(),
                Some(id)
            )),
            1
        );
        a.after_doc_edit();
        settle(&mut a);
        assert!(
            a.tp.state
                .output
                .as_ref()
                .unwrap()
                .moves
                .iter()
                .any(|m| m.cut),
            "the operation cuts again"
        );
        assert_eq!(a.doc.data().ops[0].p.depth, 7.5);
        // and an operation emptied again is mentioned again
        a.doc.set_selection([redrawn].into_iter().collect());
        a.delete_selection();
        assert!(a.ui.note.is_some());
    }

    use patiocnc_core::sheets::{plug_stock, PlugPlace};

    fn put_plug(
        a: &mut App,
        pocket: patiocnc_core::ids::OperationId,
        plug: patiocnc_core::ids::OperationId,
        to: PlugPlace,
    ) {
        let r = patiocnc_core::commands::project::put_plug_on_sheet(&mut a.doc, pocket, plug, &to);
        assert!(r.is_ok());
    }

    #[test]
    fn a_plug_on_a_sheet_of_its_own_gives_two_files_and_one_sheet_gives_one() {
        let mut a = app_with_job();
        let shape = a.doc.data().loops[0].id;
        a.edit(None, |d| {
            shapes::add_inlay(d, &[shape].into_iter().collect());
        });
        a.after_doc_edit();
        settle(&mut a);
        assert!(a.tp.state.others.is_empty());
        assert_eq!(
            a.gcode_files(std::path::Path::new("/x/job.nc")).len(),
            1,
            "one sheet, one file"
        );
        let (pocket, plug) = {
            let o = &a.doc.data().ops;
            (o[o.len() - 2].id, o[o.len() - 1].id)
        };
        let board = plug_stock(&a.doc.data().stock);
        put_plug(&mut a, pocket, plug, PlugPlace::New(board));
        a.after_doc_edit();
        settle(&mut a);
        assert_eq!(a.tp.state.others.len(), 1);
        let files = a.gcode_files(std::path::Path::new("/x/job.nc"));
        // paths, not their text: on Windows the joined name is `/x\job-sheet-1.nc`
        let paths: Vec<&std::path::Path> = files.iter().map(|(p, _)| p.as_path()).collect();
        assert_eq!(
            paths,
            [
                std::path::Path::new("/x/job-sheet-1.nc"),
                std::path::Path::new("/x/job-sheet-2-plug.nc")
            ]
        );
        assert!(
            files[1].1.contains("(Sheet 2 Plug: "),
            "the file says which sheet it is for"
        );
        // and back beside the pocket: one sheet, one file again
        put_plug(&mut a, pocket, plug, PlugPlace::BesidePocket);
        a.after_doc_edit();
        settle(&mut a);
        assert!(a.tp.state.others.is_empty());
    }

    #[test]
    fn a_plugs_sheet_is_checked_on_its_own() {
        let mut a = app_with_job();
        let shape = a.doc.data().loops[0].id;
        a.edit(None, |d| {
            shapes::add_inlay(d, &[shape].into_iter().collect());
        });
        let (pocket, plug) = {
            let o = &a.doc.data().ops;
            (o[o.len() - 2].id, o[o.len() - 1].id)
        };
        // a sheet thinner than the plug is deep: the plug cuts into the table, the first sheet is fine
        let mut board = plug_stock(&a.doc.data().stock);
        board.t = 1.0;
        put_plug(&mut a, pocket, plug, PlugPlace::New(board));
        a.after_doc_edit();
        settle(&mut a);
        for _ in 0..3000 {
            if !a.poll_checks() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(
            a.tp.state
                .checks
                .rows()
                .any(|(p, f)| p == 1 && f.kind == patiocnc_core::checks::Kind::Spoilboard),
            "{:?}",
            a.tp.state
                .checks
                .findings()
                .map(|f| f.kind)
                .collect::<Vec<_>>()
        );
        assert!(
            a.tp.state.checks.rows().all(|(p, _)| p == 1),
            "the first sheet has nothing to report"
        );
        assert_eq!(a.tp.state.checks.sheet(0), Some("Plug"));
    }

    #[test]
    fn the_time_by_operation_adds_up_to_the_status_bar_total_with_two_sheets() {
        let mut a = app_with_job();
        let shape = a.doc.data().loops[0].id;
        a.edit(None, |d| {
            shapes::add_inlay(d, &[shape].into_iter().collect());
        });
        let (pocket, plug) = {
            let o = &a.doc.data().ops;
            (o[o.len() - 2].id, o[o.len() - 1].id)
        };
        let board = plug_stock(&a.doc.data().stock);
        put_plug(&mut a, pocket, plug, PlugPlace::New(board));
        a.after_doc_edit();
        settle(&mut a);
        assert!(!a.tp.state.others.is_empty(), "the plug has its own sheet");
        let t = crate::timeui::total_timing(&mut a.tp, &a.doc).expect("there is an output");
        let o = a.tp.state.output.as_ref().unwrap();
        let total = o.time_min
            + a.tp
                .state
                .others
                .iter()
                .map(|p| p.output.time_min)
                .sum::<f64>();
        let sum = t.ops.iter().map(|x| x.total()).sum::<f64>() + t.waits;
        assert!((sum - total).abs() < 1e-9, "{sum} against {total}");
        // the plug is cut from the second sheet: its operation has time even though the first program has none of it
        let plug_idx = a
            .doc
            .data()
            .ops
            .iter()
            .position(|op| op.id == plug)
            .unwrap();
        assert!(t.ops[plug_idx].cut > 0.0, "{:?}", t.ops);
        assert!(
            o.timing(a.doc.data().ops.len())
                .ops
                .get(plug_idx)
                .is_none_or(|x| x.cut == 0.0),
            "the first program does not cut the plug"
        );
    }

    #[test]
    fn a_clamp_of_one_sheet_is_hit_on_that_sheet_only() {
        let mut a = app_with_job();
        let shape = a.doc.data().loops[0].id;
        a.edit(None, |d| {
            shapes::add_inlay(d, &[shape].into_iter().collect());
        });
        let (pocket, plug) = {
            let o = &a.doc.data().ops;
            (o[o.len() - 2].id, o[o.len() - 1].id)
        };
        let board = plug_stock(&a.doc.data().stock);
        put_plug(&mut a, pocket, plug, PlugPlace::New(board));
        // the plug's sheet has a clamp of its own, at the corner of the plug's outline (10, 10); the first has one out of the way
        let clamp = |x: f64| patiocnc_core::model::Clamp {
            x,
            y: 8.0,
            w: 6.0,
            h: 6.0,
            height: 20.0,
        };
        a.edit(None, |d| {
            d.clamps.push(clamp(-100.0));
            d.sheets[0].clamps = Some(vec![clamp(8.0)]);
        });
        a.after_doc_edit();
        settle(&mut a);
        for _ in 0..3000 {
            if !a.poll_checks() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let hits: Vec<usize> =
            a.tp.state
                .checks
                .rows()
                .filter(|(_, f)| f.kind == patiocnc_core::checks::Kind::Clamp)
                .map(|(p, _)| p)
                .collect();
        assert_eq!(
            hits,
            [1],
            "only that sheet runs into it: {:?}",
            a.tp.state
                .checks
                .findings()
                .map(|f| f.kind)
                .collect::<Vec<_>>()
        );
        let marked: Vec<_> = a.tp.state.clamp_hits.iter().map(|c| c.sheet).collect();
        assert_eq!(marked, [a.doc.data().sheets[0].id], "not the first one's");
    }

    #[test]
    fn the_worker_gives_the_same_toolpath_as_generating_here() {
        let mut a = app_with_job();
        settle(&mut a);
        let bg = a.tp.state.output.as_ref().unwrap().lines.clone();
        a.regenerate();
        assert_eq!(bg, a.tp.state.output.as_ref().unwrap().lines);
        assert!(!bg.is_empty());
    }

    #[test]
    fn a_newer_change_cancels_the_running_generation_and_starts_at_once() {
        let mut a = app_with_job();
        a.start_generation();
        assert!(a.tp.jobs.gen_job.is_some());
        let first_cancel =
            a.tp.jobs
                .gen_cancel
                .clone()
                .expect("running worker has a cancel flag");
        assert!(!first_cancel.is_cancelled());
        // a change while it runs: cancel the old worker and start the newer request at once
        a.edit(None, |d| {
            d.ops[0].p.depth = 5.0;
        });
        a.after_doc_edit();
        a.start_generation();
        assert!(
            first_cancel.is_cancelled(),
            "the outdated worker's cancel flag was set"
        );
        assert!(
            !a.tp.state.gen_pending,
            "the newer request started at once instead of waiting"
        );
        assert!(a.tp.jobs.gen_job.is_some());
        assert!(
            a.tp.jobs
                .gen_cancel
                .as_ref()
                .is_some_and(|c| !c.is_cancelled()),
            "the new worker has a fresh cancel flag"
        );
        settle(&mut a);
        let deepest =
            a.tp.state
                .output
                .as_ref()
                .unwrap()
                .moves
                .iter()
                .map(|m| m.to[2])
                .fold(0.0_f64, f64::min);
        assert!(
            (deepest + 5.0).abs() < 1e-6,
            "the toolpath is for the latest depth: {deepest}"
        );
    }

    #[test]
    fn saving_and_exporting_never_use_an_old_toolpath() {
        let mut a = app_with_job();
        settle(&mut a);
        // change the drawing and, before the main loop gets to it, ask for the current toolpath (what save and export do)
        a.edit(None, |d| {
            d.ops[0].p.depth = 7.0;
        });
        a.after_doc_edit();
        a.start_generation();
        a.edit(None, |d| {
            d.ops[0].p.depth = 8.0;
        });
        a.after_doc_edit();
        a.finish_generation();
        assert!(!a.gen_stale());
        let deepest =
            a.tp.state
                .output
                .as_ref()
                .unwrap()
                .moves
                .iter()
                .map(|m| m.to[2])
                .fold(0.0_f64, f64::min);
        assert!((deepest + 8.0).abs() < 1e-6, "{deepest}");
    }

    #[test]
    fn opening_another_project_drops_the_old_toolpath() {
        let mut a = app_with_job();
        a.start_generation();
        let old_cancel =
            a.tp.jobs
                .gen_cancel
                .clone()
                .expect("running worker has a cancel flag");
        a.doc.replace(shapes::blank_project(), String::new());
        a.reset_after_load();
        assert!(
            old_cancel.is_cancelled(),
            "opening another project cancels the old worker"
        );
        assert!(
            a.tp.jobs.gen_job.is_none() && a.tp.state.output.is_none(),
            "nothing of the old project is kept or picked up later"
        );
        settle(&mut a);
        assert!(
            a.tp.state
                .output
                .as_ref()
                .is_none_or(|o| o.moves.is_empty()),
            "the blank project has nothing to cut"
        );
    }

    #[test]
    fn a_worker_that_dies_is_reported_not_waited_for() {
        let mut a = app_with_job();
        a.tp.state.gen_pending = false;
        a.tp.jobs.gen_job = Some(crate::jobs::Job::lost());
        assert!(!a.poll_generation());
        assert!(a.tp.jobs.gen_job.is_none() && a.tp.state.output.is_none());
        assert!(a
            .tp
            .state
            .gen_error
            .as_deref()
            .is_some_and(|e| e.contains("internal error")));
    }
}

impl App {
    /// The speed unit shown for tools: the one chosen for the current view of the lengths (name, mm/min per unit).
    pub fn tool_speed(&self) -> (&'static str, f64) {
        self.ui.tool_speed()
    }
    /// The setting `tool_speed` reads, for the "Speeds in" box to change.
    pub fn tool_speed_slot(&mut self) -> &mut usize {
        self.ui.tool_speed_slot()
    }
}

impl App {
    /// Frames the stock in the views on screen (the drawing, the 3D preview, or both side by side).
    pub fn fit_view(&mut self) {
        if self.ui.shows_3d() {
            self.canvas.fit3d_pending = true;
        }
        if !self.ui.only_3d() {
            self.canvas.fit_pending = true;
        }
    }

    /// True when the pointer is over the 3D side of the split view: zoom and fit keys then belong to it, not to the drawing.
    pub fn pointer_in_3d(&self, ctx: &eframe::egui::Context) -> bool {
        self.canvas
            .split_rect
            .is_some_and(|r| ctx.pointer_hover_pos().is_some_and(|p| r.contains(p)))
    }
}

#[cfg(test)]
mod shared_geometry_tests;
#[cfg(test)]
mod tests;
