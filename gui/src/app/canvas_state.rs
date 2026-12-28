//! 2D canvas state owned by `App.canvas`: camera, active mode/drag/node/tab editing, drawing tool options,
//! snap/grid toggles, view overlays, and 2D preview textures.
use crate::app::{Drag, Mode, NodeDrag};
use crate::canvas::{CurveMarks, CurveMarksKey};
use eframe::egui::Vec2;
use patiocnc_core::curve::Contour;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::ids::OperationId;
use patiocnc_core::model::LoopData;
use patiocnc_core::selection::Selection;
use patiocnc_core::shapes::Drawing;
use std::collections::BTreeSet;

/// The 2D view's overlays: what is drawn on top of the design. Grouped so that the workspace round-trip can copy them
/// as one value (`Shown` in `patiocnc_core::workspace`) instead of seven parallel `bool`s, where a transposed tuple is
/// a silent bug the compiler cannot see.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Overlays {
    pub toolpath: bool,
    pub rapids: bool,
    pub machine_area: bool,
    pub rulers: bool,
    pub axes: bool,
    pub badges: bool,
    pub clamps: bool,
    /// Mark the loose ends of open contours on the drawing. Not saved with the workspace.
    pub open_ends: bool,
    /// Mark the joints of the selected fitted set (Fit joints). Not saved with the workspace.
    pub joints: bool,
    /// Show flute patterns before their toolpath, and the ends flutes start at. Not saved with the workspace.
    pub flute: bool,
}

impl Default for Overlays {
    fn default() -> Self {
        // the same defaults as `patiocnc_core::workspace::Shown`, plus the open-end marks the workspace does not carry
        Self {
            toolpath: true,
            rapids: false,
            machine_area: true,
            rulers: true,
            axes: false,
            badges: true,
            clamps: true,
            open_ends: false,
            joints: true,
            flute: true,
        }
    }
}

impl Overlays {
    /// The saved subset, for the workspace round-trip.
    pub fn shown(self) -> patiocnc_core::workspace::Shown {
        patiocnc_core::workspace::Shown {
            toolpath: self.toolpath,
            rapids: self.rapids,
            machine_area: self.machine_area,
            rulers: self.rulers,
            axes: self.axes,
            badges: self.badges,
            clamps: self.clamps,
        }
    }

    /// Takes the saved subset back; `open_ends`, `joints` and `flute` are not part of it and are left alone.
    pub fn set_shown(&mut self, s: &patiocnc_core::workspace::Shown) {
        self.toolpath = s.toolpath;
        self.rapids = s.rapids;
        self.machine_area = s.machine_area;
        self.rulers = s.rulers;
        self.axes = s.axes;
        self.badges = s.badges;
        self.clamps = s.clamps;
    }
}

/// Grid and snapping for the 2D view: the grid spacing, whether it and object snap are on, and how close the pointer
/// must be to a snap point.
#[derive(Debug, Clone, PartialEq)]
pub struct SnapGrid {
    pub grid_on: bool,
    pub snap_on: bool,
    /// Grid spacing in mm.
    pub snap_mm: f64,
    /// Object snap: corners, midpoints, centres and crossings of the drawing (and the stock).
    pub osnap_on: bool,
    /// How close the pointer must be to a snap point, in mm (set from the zoom every frame).
    pub tol_mm: f64,
    /// Shapes the pointer must not snap to (the ones being moved or edited).
    pub skip: Vec<usize>,
    /// The shapes of the visible placed Parts, in the drawing's coordinates, as further snap targets (set every frame; the instances
    /// being moved are left out).
    pub extra: std::sync::Arc<Vec<patiocnc_core::model::LoopData>>,
}

impl Default for SnapGrid {
    fn default() -> Self {
        Self {
            grid_on: true,
            snap_on: true,
            snap_mm: 1.0,
            osnap_on: true,
            tol_mm: 0.5,
            skip: Vec::new(),
            extra: Default::default(),
        }
    }
}

/// The options of the drawing tools on the canvas (not the shapes they make): how a circle, a rectangle, a polygon and
/// a point pattern are laid out. These are set in the drawing context row.
#[derive(Debug, Clone, PartialEq)]
pub struct ShapeOptions {
    /// Ellipse tool: draw circles from the centre (size by radius or diameter) instead of ellipses by their box.
    pub circle_mode: bool,
    pub circle_diam: bool,
    pub rounded_rectangles: bool,
    /// Corner radius of the rectangle tool, in mm.
    pub rect_radius: f64,
    /// Polygon tool: number of sides (points for a star), star or plain polygon, and the star's inner radius in percent.
    pub poly_sides: f64,
    pub poly_star: bool,
    pub poly_inner: f64,
    /// Point tool: place a ring of holes (bolt circle) instead of single points, and how many.
    pub point_ring: bool,
    /// Point tool: a rectangular grid of points (columns x rows) dragged out as a box.
    pub point_grid: bool,
    pub grid_cols: f64,
    pub grid_rows: f64,
    pub point_count: f64,
    pub point_sweep: f64,
    /// Trim tool: false trims, true extends.
    pub trim_extend: bool,
}

impl ShapeOptions {
    pub fn rectangle_radius(&self) -> f64 {
        if self.rounded_rectangles {
            self.rect_radius
        } else {
            0.0
        }
    }

    /// What the Rectangle tool draws between two corners.
    pub fn rectangle(&self, a: [f64; 2], b: [f64; 2]) -> Drawing {
        let radius = self.rectangle_radius();
        Drawing::Rect { a, b, radius }
    }

    /// What the Polygon tool draws about `centre`, its first corner in the direction `angle` (radians).
    pub fn polygon(&self, centre: [f64; 2], radius: f64, angle: f64) -> Drawing {
        Drawing::Polygon {
            centre,
            radius,
            angle,
            corners: self.poly_sides.round() as u32,
            ratio: self.poly_star.then_some(self.poly_inner / 100.0),
        }
    }
}

impl Default for ShapeOptions {
    fn default() -> Self {
        Self {
            circle_mode: false,
            circle_diam: false,
            rounded_rectangles: false,
            rect_radius: 2.0,
            poly_sides: 6.0,
            poly_star: false,
            poly_inner: 50.0,
            point_ring: false,
            point_grid: false,
            grid_cols: 4.0,
            grid_rows: 3.0,
            point_count: 6.0,
            point_sweep: 360.0,
            trim_extend: false,
        }
    }
}

/// A manual holding tab: one of the operation's own (`OpParams.tab_pts`, by index), or one a Part holds (`PartDef.tabs`), which every
/// instance of the Part shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabRef {
    Own(usize),
    Part { part: ObjectId, index: usize },
}

/// What the Path tool has placed and is dragging (`canvas::tools::path`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PenInput {
    pub nodes: Vec<patiocnc_core::curve::pen::Node>,
    /// The drag that sets a node's outgoing handle, while the button is down.
    pub drag: Option<PenDrag>,
    /// The next segment is an arc (O toggles it): the next click places the point it passes through, the one after its end.
    pub arc: bool,
    /// The arc's through-point, once placed.
    pub via: Option<[f64; 2]>,
}

/// A press-drag of the Path tool: the node whose handle it sets and whether the release closes the shape (the drag began on
/// the first node).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PenDrag {
    pub node: usize,
    pub close: bool,
    /// What a closing drag changed, for [`PenInput::drop_drag`]: the first node as it was, and the closing arc's
    /// through-point.
    pub was: Option<(patiocnc_core::curve::pen::Node, Option<[f64; 2]>)>,
}

impl PenInput {
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }
    /// Drops the nodes and the drag.
    pub fn clear(&mut self) {
        self.nodes.clear();
        self.drag = None;
        self.arc = false;
        self.via = None;
    }
    /// The press on the first node closes the path: the closing segment is an arc when its through-point is placed, and the
    /// drag gives the first node its handle.
    pub fn start_closing(&mut self) {
        let was = self.nodes.first().map(|&n| (n, self.arc_via()));
        self.nodes = self.closing_nodes();
        self.arc = false;
        self.via = None;
        self.drag = Some(PenDrag {
            node: 0,
            close: true,
            was,
        });
    }
    /// Ends a drag whose button never came up here (the window lost the pointer). The node a press placed stays, with the
    /// handle it had last; a path the drag was closing is open again, as it was.
    pub fn drop_drag(&mut self) {
        let Some((node, via)) = self.drag.take().and_then(|d| d.was) else {
            return;
        };
        if let Some(first) = self.nodes.first_mut() {
            *first = node;
        }
        self.arc = via.is_some();
        self.via = via;
    }
    /// The arc's through-point, while the next segment is an arc and it is placed.
    fn arc_via(&self) -> Option<[f64; 2]> {
        self.via.filter(|_| self.arc)
    }
    /// The node a click at `p` places: a corner, or with an arc's through-point placed the arc's end.
    pub fn next_node(&self, p: [f64; 2]) -> patiocnc_core::curve::pen::Node {
        patiocnc_core::curve::pen::Node::corner(p).with_via(self.arc_via())
    }
    /// The nodes as closing would take them: with an arc's through-point placed, the closing segment is that arc (the
    /// first node's `via`).
    pub fn closing_nodes(&self) -> Vec<patiocnc_core::curve::pen::Node> {
        let mut v = self.nodes.clone();
        if let (Some(m), Some(first)) = (self.arc_via(), v.first_mut()) {
            first.via = Some(m);
        }
        v
    }
    /// Places what a click (or typed point) at `p` places: in arc mode with no through-point yet, that point (not on the
    /// last node); otherwise the next node ([`PenInput::next_node`]), unless it is on the last one. An arc placed ends arc
    /// mode: the segment after it is a line.
    pub fn place(&mut self, p: [f64; 2]) {
        // as `canvas::snap::same_point`
        let same = |a: [f64; 2]| (a[0] - p[0]).abs() < 1e-6 && (a[1] - p[1]).abs() < 1e-6;
        let last = self.nodes.last().map(|l| l.p);
        if self.arc && self.via.is_none() {
            if last.is_some_and(|l| !same(l)) {
                self.via = Some(p);
            }
            return;
        }
        if last.is_none_or(|l| !same(l)) {
            let n = self.next_node(p);
            self.nodes.push(n);
            self.arc = false;
            self.via = None;
        }
    }
}

pub struct CanvasState {
    // View & layout
    pub scale: f32,
    pub offset: Vec2,
    pub fit_pending: bool,
    /// Drawing size at the last automatic fit, before any manual zoom or pan.
    pub fitted_size: Option<Vec2>,
    /// Fit the 3D view (menu or F key while the 3D preview is open).
    pub fit3d_pending: bool,
    /// Where the 3D side of the split view was drawn last frame (None when the split is not showing).
    pub split_rect: Option<eframe::egui::Rect>,
    pub view_touched: bool,
    pub canvas_left: f32,
    /// Where the drawing's view starts on screen (`View::origin`) as the last frame drew it.
    pub view_origin: eframe::egui::Pos2,
    /// Right edge of the drawing area on screen, so panels that hang off the palette can stay inside it.
    pub canvas_right: f32,
    /// Top of the unobstructed drawing, where tool dialogs open.
    pub bars_bottom: f32,
    /// Where the notices lie over the views this frame (`crate::notices`); None when there are none.
    pub notices: Option<eframe::egui::Rect>,
    /// What the zoom card asked for this frame, applied by the drawing or the 3D view.
    pub zoom_act: Option<crate::zoomcard::Act>,

    // Interaction & mode
    pub mode: Mode,
    pub drag: Drag,
    /// The selection shows rotate handles instead of resize handles (click a selected shape again).
    pub rotate_mode: bool,
    /// Centre of rotation while in rotate mode (the selection's centre when entering it).
    pub rot_pivot: Option<[f64; 2]>,
    /// The selection the rotate mode belongs to: it ends when the selection changes.
    pub rot_sel: Selection,
    pub poly: Vec<[f64; 2]>,
    /// The Path tool: the nodes placed so far and the drag setting a handle. Never saved.
    pub pen: PenInput,
    /// The Measure tool: the first point, then the second (a finished measurement stays until the next click or Esc). Never saved.
    pub measure: Vec<[f64; 2]>,
    /// The active sheet, by id (`ObjectId::NONE`: the first): where new shapes go, and the stock the tools and the form read. It changes
    /// nothing that is cut and is no part of the undo history. Read it with `App::active_sheet`.
    pub sheet: ObjectId,
    /// The selection and document version the active sheet was last looked up for ([`App::follow_selection`](crate::app::App)).
    pub sheet_for: Option<super::sheets::Followed>,
    /// A sheet that was clicked while a number was typed, for the next frame ([`App::click_sheet`]).
    pub sheet_next: Option<patiocnc_core::ids::ObjectId>,
    /// The drawing shows this sheet, as large as it goes, in the next frame.
    pub zoom_sheet: Option<ObjectId>,
    /// Where the menu of the active sheet is open, on the screen.
    pub sheet_menu: Option<eframe::egui::Pos2>,
    /// Operation whose holding tabs are being placed on the canvas, and the tab being dragged.
    pub tab_edit: Option<OperationId>,
    pub tab_drag: Option<TabRef>,
    /// Shape whose points are being edited, the selected points, the running drag and the simplify settings.
    pub node_edit: Option<ObjectId>,
    pub node_sel: BTreeSet<usize>,
    /// The shape being edited and the contour it is edited as, worked out when the shape changes (`App::edited_curve`).
    pub edited_contour: std::cell::RefCell<Option<(LoopData, Option<std::rc::Rc<Contour>>)>>,
    /// The marks of the curve being edited, worked out once a frame (`canvas::tools::curve_nodes`).
    pub curve_marks: std::cell::RefCell<Option<(CurveMarksKey, std::rc::Rc<CurveMarks>)>>,
    /// The nodes that could not take the type they were given last, marked while the curve and the selected nodes (the other two)
    /// are still those. Never saved.
    pub refused_nodes: Option<(std::rc::Rc<Contour>, BTreeSet<usize>, Vec<usize>)>,
    /// The shape the Edit curve window was placed for, and whether it is at the right of the drawing (`editcurve`).
    pub curve_window: Option<(ObjectId, bool)>,
    pub node_drag: NodeDrag,
    /// A press on the drawing took the keyboard from a field in this frame, and the events that wait for it (`canvas::press`).
    pub took_keyboard: bool,
    pub held: Option<crate::canvas::Held>,
    pub node_tol: f64,
    /// Where Alt-click has got to in what lies under the pointer.
    pub pick_cycle: Option<patiocnc_core::pick::Cycle>,
    pub solo_op: Option<OperationId>,
    /// The preview of the tool whose dialog is open, and whether previews are wanted.
    pub ghost: crate::preview::Ghost,
    pub preview_on: bool,
    /// True while a tool preview runs on a scratch copy of the document: edits then have no side effects outside it.
    pub previewing: bool,
    /// Where the right-click menu on the selection is open (screen position).
    pub ctx_menu: Option<eframe::egui::Pos2>,
    /// Typed values for the shape being drawn (see `dynin.rs`).
    pub dyn_in: Option<crate::dynin::DynIn>,
    /// The object snap point the active gesture (or the pointer of a drawing tool) is on in this frame, for the marker. Set only by
    /// the code that used the point, so the marker never claims a snap that did not happen.
    pub snap_hit: std::cell::Cell<Option<crate::osnap::Hit>>,
    /// Where the primary button went down (drawing coordinates) and the keys held then, until it is released.
    pub press: Option<([f64; 2], eframe::egui::Modifiers)>,
    /// Setting the backdrop scale from two clicked points: the real distance typed so far (mm). Active while Some.
    pub bd_scale: Option<f64>,
    pub selection_aspect_lock: bool,
    pub selection_anchor: usize,

    // Drawing options, snapping and display toggles
    pub shapes: ShapeOptions,
    pub snap: SnapGrid,
    pub overlays: Overlays,
    pub overlay_step: crate::app::Step,
    /// Picture of the 3D model for the 2D view, and which model it is for.
    pub relief_tex: Option<(String, eframe::egui::TextureHandle)>,
    /// The backdrop as a texture (keyed by the picture it was made from).
    pub backdrop_tex: Option<(usize, eframe::egui::TextureHandle)>,
    /// The in-place group editor, when it is open (`app::part_edit`).
    pub part_edit: Option<Box<super::part_edit::PartEditCtx>>,
    pub tab_lookup: super::tab_lookup::TabLookup,
    /// The instance a Part feature was last picked on in Operations: its start marker and tabs are dragged there.
    pub feature_inst: Option<ObjectId>,
}

impl Default for CanvasState {
    fn default() -> Self {
        Self {
            scale: 2.0,
            offset: Vec2::ZERO,
            fit_pending: true,
            fitted_size: None,
            fit3d_pending: false,
            split_rect: None,
            view_touched: false,
            canvas_left: 0.0,
            view_origin: eframe::egui::Pos2::ZERO,
            canvas_right: 0.0,
            bars_bottom: 0.0,
            notices: None,
            zoom_act: None,

            mode: Mode::Select,
            drag: Drag::None,
            rotate_mode: false,
            rot_pivot: None,
            rot_sel: BTreeSet::new(),
            poly: Vec::new(),
            pen: PenInput::default(),
            measure: Vec::new(),
            sheet: ObjectId::NONE,
            sheet_for: None,
            sheet_next: None,
            zoom_sheet: None,
            sheet_menu: None,
            tab_edit: None,
            tab_drag: None,
            node_edit: None,
            node_sel: BTreeSet::new(),
            edited_contour: Default::default(),
            curve_marks: Default::default(),
            refused_nodes: None,
            curve_window: None,
            node_drag: NodeDrag::None,
            took_keyboard: false,
            held: None,
            node_tol: 0.05,
            pick_cycle: None,
            solo_op: None,
            ghost: Default::default(),
            previewing: false,
            preview_on: true,
            ctx_menu: None,
            dyn_in: None,
            snap_hit: std::cell::Cell::new(None),
            press: None,
            bd_scale: None,
            selection_aspect_lock: false,
            selection_anchor: 6,

            shapes: ShapeOptions::default(),
            snap: SnapGrid::default(),
            overlays: Overlays {
                toolpath: false,
                ..Overlays::default()
            },
            overlay_step: crate::app::Step::Design,
            relief_tex: None,
            part_edit: None,
            tab_lookup: Default::default(),
            feature_inst: None,
            backdrop_tex: None,
        }
    }
}

impl CanvasState {
    /// Lets go of the points being edited: the shape, the picked nodes and any drag of them, always together, so none of them
    /// outlives the session and lands on the next shape.
    pub fn leave_node_edit(&mut self) {
        self.node_edit = None;
        self.node_sel.clear();
        self.refused_nodes = None;
        self.node_drag = NodeDrag::None;
    }

    /// Enter a step with its machining overlays preset. Leave manual switches alone while working there.
    pub fn enter_step(&mut self, step: crate::app::Step) {
        if self.overlay_step != step {
            self.overlays.toolpath = step != crate::app::Step::Design;
            self.overlay_step = step;
        }
    }
}
