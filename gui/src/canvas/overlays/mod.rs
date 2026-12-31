//! Canvas overlays (editing plan step 4d): what is drawn over the design to inform, never to edit: the grid and the machine
//! area, clamps and the clamps the toolpath runs into, operation badges, holding tabs, flute patterns, the toolpath and its cues, Design's
//! check markers, the joints Fit joints finds, loose ends and Clean up's Simplify dots, guides, the snap marker, the axes and the rulers.
//!
//! [`OVERLAYS`] lists every overlay in paint order with its stable id, the [`Layer`] of the canvas's own painting it goes
//! in, the steps that show it, its visibility predicate, the View menu switch that turns it on and off, if it has one, and
//! its paint function. `render::paint` paints the canvas's own layers (the stock, the shapes, the selection, what the tool
//! is making) and calls [`paint`] for each layer at its fixed place; within a layer the registry's order is the paint order.
//!
//! An overlay reads an immutable [`OverlayFrame`]: the app, the frame's view and pointer, what the interaction phase worked
//! out and what was prepared before painting (`RenderPrep`: memos that need `&mut App`). It makes no edit, starts no
//! generation, changes no selection and does no expensive work per frame: what it needs is cached (the toolpath mesh) or
//! prepared once per document version (the drawing checks, the loose ends). Hit-testing stays with the canvas tools.
use super::interact::{CanvasFrame, InteractOut};
use super::render::RenderPrep;
use crate::app::actions::ActionId;
use crate::app::App;
use eframe::egui::{self, Pos2, Response, Ui};
use patiocnc_core::i18n::n_;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::workflow::{Step, STEPS};

mod badges;
mod checks;
mod clamps;
mod cleanup;
mod flute;
mod hover;
mod joints;
mod marks;
mod sheet;
mod snap;
mod tabs;
mod toolpath;

/// The slots of the canvas's own painting that overlays go in, in paint order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Layer {
    /// Under everything: the grid, the machine's work area and the sheets on them.
    Table,
    /// On the sheets, under the relief, the work zero and the shapes: the labels of the sheets, clamps.
    Stock,
    /// Over the shapes, under array copies, tool previews and the selection: what the lists point at, operation badges.
    Shapes,
    /// Over the selection and the point-editing marks, under what the tool is making: tabs, the toolpath, markers.
    Marks,
    /// Over what the tool is making, under the tool's own marks and the pointer's readout: loose ends, guides, snap.
    Guides,
    /// The frame of the view, over everything: the axes and the rulers.
    Frame,
}

/// What an overlay reads in a frame. Nothing in it can be written.
pub(crate) struct OverlayFrame<'a> {
    pub app: &'a App,
    pub ui: &'a Ui,
    pub painter: &'a egui::Painter,
    /// The canvas's response (whether the pointer is over the drawing).
    pub resp: &'a Response,
    pub frame: &'a CanvasFrame,
    pub inter: &'a InteractOut,
    pub prep: &'a RenderPrep,
    /// The shapes whose rows the pointer is over in the object list.
    pub listed: &'a [ObjectId],
}

impl OverlayFrame<'_> {
    /// A point of the drawing (mm) on the screen.
    pub fn to_s(&self, p: [f64; 2]) -> Pos2 {
        self.frame.view.w2s(p)
    }
}

/// The View menu's switch of an overlay. The action list builds the toggle action from it (`overlay_act!`), so its label,
/// palette words and check box are not written twice.
pub(crate) struct Switch {
    pub action: ActionId,
    /// The menu label (an `n_` key, translated where it is shown).
    pub label: &'static str,
    /// The command palette's search words.
    pub words: &'static str,
    pub on: fn(&App) -> bool,
    pub set: fn(&mut App, bool),
}

/// One overlay.
pub(crate) struct Overlay {
    /// Stable id: never shown, never translated (the tests and their paint trace name overlays by it).
    #[cfg_attr(not(test), allow(dead_code))]
    pub id: &'static str,
    pub layer: Layer,
    /// The steps that show it.
    pub steps: &'static [Step],
    /// Whether it is drawn now (in a step that shows it). Usually its switch; it can say more (Clean up's window shows the
    /// loose ends with the switch off).
    pub visible: fn(&App) -> bool,
    pub switch: Option<Switch>,
    pub paint: fn(&OverlayFrame),
}

impl Overlay {
    /// Its switch; a compile-time error for an overlay without one (the action list calls it in a `static`).
    pub const fn switch(&self) -> &Switch {
        match &self.switch {
            Some(s) => s,
            None => panic!("this overlay has no switch"),
        }
    }

    /// Turns it on or off with its switch (its toggle action).
    pub fn flip(&self, app: &mut App) {
        let s = self.switch();
        (s.set)(app, !(s.on)(app));
    }

    /// Whether it is drawn in this frame.
    pub fn shown(&self, app: &App) -> bool {
        self.steps.contains(&app.ui.step) && (self.visible)(app)
    }
}

/// Every step.
const ANY: &[Step] = &STEPS;

/// A switch of `app.canvas.overlays`, the View menu's toggle `$action`.
macro_rules! shown {
    ($action:ident, $label:expr, $words:expr, $field:ident) => {
        Some(Switch {
            action: ActionId::$action,
            label: $label,
            words: $words,
            on: |a| a.canvas.overlays.$field,
            set: |a, v| a.canvas.overlays.$field = v,
        })
    };
}

/// The grid.
pub(crate) const GRID: Overlay = Overlay {
    id: "grid",
    layer: Layer::Table,
    steps: ANY,
    visible: |a| a.canvas.snap.grid_on,
    switch: Some(Switch {
        action: ActionId::ShowGrid,
        label: n_("Grid"),
        words: "show hide view toggle",
        on: |a| a.canvas.snap.grid_on,
        set: |a, v| a.canvas.snap.grid_on = v,
    }),
    paint: sheet::grid,
};

/// The machine's work area, dashed, with its name and size.
pub(crate) const MACHINE_AREA: Overlay = Overlay {
    id: "machine_area",
    layer: Layer::Table,
    steps: ANY,
    visible: |a| a.canvas.overlays.machine_area,
    switch: shown!(
        ShowMachineArea,
        n_("Machine work area"),
        "show hide view toggle bed",
        machine_area
    ),
    paint: sheet::machine_area,
};

/// The sheets.
pub(crate) const SHEETS: Overlay = Overlay {
    id: "sheets",
    layer: Layer::Table,
    steps: ANY,
    visible: |_| true,
    switch: None,
    paint: sheet::sheets,
};

/// With several sheets: the label above each, the outline of the active one, and the ones that what is dragged will be on.
pub(crate) const SHEET_LABELS: Overlay = Overlay {
    id: "sheet_labels",
    layer: Layer::Stock,
    steps: ANY,
    visible: |a| patiocnc_core::sheets::several(a.doc.data()),
    switch: None,
    paint: sheet::labels,
};

/// What is not cut because it lies on none of several sheets.
pub(crate) const WAITING: Overlay = Overlay {
    id: "waiting_parts",
    layer: Layer::Marks,
    steps: ANY,
    visible: |a| patiocnc_core::sheets::several(a.doc.data()),
    switch: None,
    paint: sheet::waiting,
};

/// Clamps, and the clamps the toolpath runs into.
pub(crate) const CLAMPS: Overlay = Overlay {
    id: "clamps",
    layer: Layer::Stock,
    steps: ANY,
    visible: |a| a.canvas.overlays.clamps,
    switch: shown!(
        ShowClamps,
        n_("Clamps"),
        "show hide view toggle hold-down",
        clamps
    ),
    paint: clamps::paint,
};

/// Where an undo in the History window would put shapes back.
pub(crate) const HISTORY_GHOSTS: Overlay = Overlay {
    id: "history_ghosts",
    layer: Layer::Shapes,
    steps: ANY,
    visible: |_| true,
    switch: None,
    paint: hover::history_ghosts,
};

/// The hidden shapes whose rows the pointer is over in the object list.
pub(crate) const LISTED_HIDDEN: Overlay = Overlay {
    id: "listed_hidden",
    layer: Layer::Shapes,
    steps: ANY,
    visible: |_| true,
    switch: None,
    paint: hover::listed_hidden,
};

/// The operation numbers on the shapes they cut (none on a huge drawing).
pub(crate) const BADGES: Overlay = Overlay {
    id: "badges",
    layer: Layer::Shapes,
    steps: ANY,
    visible: |a| a.canvas.overlays.badges && a.doc.data().loops.len() <= badges::MAX_SHAPES,
    switch: shown!(
        ShowBadges,
        n_("Operation badges on shapes"),
        "show hide view toggle",
        badges
    ),
    paint: badges::paint,
};

/// Holding tabs, and while tabs are placed the one under the pointer and where a new one would go.
pub(crate) const TABS: Overlay = Overlay {
    id: "tabs",
    layer: Layer::Marks,
    steps: ANY,
    visible: |a| a.canvas.overlays.toolpath || a.canvas.tab_edit.is_some(),
    switch: None,
    paint: tabs::paint,
};

/// The line a flute's pattern weaves while no toolpath shows it, and the end of each path its depth is read from. The toolpath has no
/// part in it, so it stays when the toolpaths are hidden.
pub(crate) const FLUTE: Overlay = Overlay {
    id: "flute_paths",
    layer: Layer::Marks,
    steps: &[Step::Design, Step::Operations],
    visible: |a| a.canvas.overlays.flute,
    switch: shown!(
        ShowFlutePaths,
        n_("Stroke carving paths"),
        "show hide view toggle side offset weave taper flip",
        flute
    ),
    paint: flute::paint,
};

/// The toolpath, the rapid moves when they are on, of every sheet.
pub(crate) const TOOLPATH: Overlay = Overlay {
    id: "toolpath",
    layer: Layer::Marks,
    steps: ANY,
    visible: |a| a.canvas.overlays.toolpath,
    switch: shown!(
        ShowToolpaths,
        n_("Toolpaths"),
        "show hide view toggle",
        toolpath
    ),
    paint: toolpath::paint,
};

/// The cut direction and start cues of the toolpath.
pub(crate) const CUT_CUES: Overlay = Overlay {
    id: "cut_cues",
    layer: Layer::Marks,
    steps: ANY,
    visible: |a| a.canvas.overlays.toolpath && a.ui.prefs.show_cut_cues.unwrap_or(true),
    switch: Some(Switch {
        action: ActionId::ShowCutCues,
        label: n_("Cut direction and start markers"),
        words: "show hide view toggle arrows",
        on: |a| a.ui.prefs.show_cut_cues.unwrap_or(true),
        set: |a, v| a.ui.prefs.show_cut_cues = Some(v),
    }),
    paint: marks::cut_cues,
};

/// The badge that says which operations' toolpaths are being worked out again.
pub(crate) const UPDATING: Overlay = Overlay {
    id: "updating_badge",
    layer: Layer::Marks,
    steps: ANY,
    visible: |a| a.canvas.overlays.toolpath,
    switch: None,
    paint: toolpath::updating,
};

/// Design's drawing warnings, a sign at the first shape concerned.
pub(crate) const CHECKS: Overlay = Overlay {
    id: "check_markers",
    layer: Layer::Marks,
    steps: &[Step::Design],
    visible: |_| true,
    switch: None,
    paint: checks::paint,
};

/// The joints of the selected fitted set, or of the shapes the Fit joints tool is fitting: coloured by kind, dimmed when
/// left as drawn, red with a sign when they cannot be fitted; hovering one tells its measure and what it joins.
pub(crate) const JOINTS: Overlay = Overlay {
    id: "joints",
    layer: Layer::Marks,
    steps: &[Step::Design],
    visible: |a| a.canvas.overlays.joints,
    switch: shown!(
        ShowJoints,
        n_("Joints of fitted shapes"),
        "show hide view toggle fit joints slots fingers",
        joints
    ),
    paint: joints::paint,
};

/// The start point of the selected cut, over the handles and the cues.
pub(crate) const START_POINT: Overlay = Overlay {
    id: "start_point",
    layer: Layer::Marks,
    steps: ANY,
    visible: |_| true,
    switch: None,
    paint: marks::start_point,
};

/// The loose ends of open contours (also while the Clean up window is open).
pub(crate) const LOOSE_ENDS: Overlay = Overlay {
    id: "loose_ends",
    layer: Layer::Guides,
    steps: ANY,
    visible: |a| a.canvas.overlays.open_ends || cleanup::cleaning(a),
    switch: shown!(
        ShowOpenEnds,
        n_("Loose ends of open contours"),
        "show hide view toggle",
        open_ends
    ),
    paint: cleanup::loose_ends,
};

/// Clean up's Simplify preview: the points that would go and the ones that stay.
pub(crate) const SIMPLIFY_DOTS: Overlay = Overlay {
    id: "simplify_dots",
    layer: Layer::Guides,
    steps: ANY,
    visible: cleanup::simplifying,
    switch: None,
    paint: cleanup::simplify_dots,
};

/// The alignment guides and equal spacing of a move.
pub(crate) const ALIGNMENT: Overlay = Overlay {
    id: "alignment_guides",
    layer: Layer::Guides,
    steps: ANY,
    visible: |a| a.ui.prefs.alignment_guides.unwrap_or(true),
    switch: Some(Switch {
        action: ActionId::ShowGuides,
        label: n_("Alignment guides and spacing"),
        words: "show hide view toggle snap",
        on: |a| a.ui.prefs.alignment_guides.unwrap_or(true),
        set: |a, v| a.ui.prefs.alignment_guides = Some(v),
    }),
    paint: marks::alignment,
};

/// The object snap point used this frame.
pub(crate) const SNAP: Overlay = Overlay {
    id: "snap_marker",
    layer: Layer::Guides,
    steps: ANY,
    visible: |_| true,
    switch: None,
    paint: snap::paint,
};

/// The X and Y axes through the work zero.
pub(crate) const AXES: Overlay = Overlay {
    id: "axes",
    layer: Layer::Frame,
    steps: ANY,
    visible: |a| a.canvas.overlays.axes,
    switch: shown!(ShowAxes, n_("Axes"), "show hide view toggle", axes),
    paint: marks::axes,
};

/// The rulers along the top and the left.
pub(crate) const RULERS: Overlay = Overlay {
    id: "rulers",
    layer: Layer::Frame,
    steps: ANY,
    visible: |a| a.canvas.overlays.rulers,
    switch: shown!(ShowRulers, n_("Rulers"), "show hide view toggle", rulers),
    paint: marks::rulers,
};

/// Every overlay, in paint order: by layer, and within a layer the order it is drawn in (tested).
pub(crate) static OVERLAYS: &[Overlay] = &[
    GRID,
    MACHINE_AREA,
    SHEETS,
    SHEET_LABELS,
    CLAMPS,
    HISTORY_GHOSTS,
    LISTED_HIDDEN,
    BADGES,
    WAITING,
    TABS,
    FLUTE,
    TOOLPATH,
    CUT_CUES,
    UPDATING,
    CHECKS,
    JOINTS,
    START_POINT,
    LOOSE_ENDS,
    SIMPLIFY_DOTS,
    ALIGNMENT,
    SNAP,
    AXES,
    RULERS,
];

/// The overlay `id`.
#[cfg(test)]
pub(crate) fn of(id: &str) -> Option<&'static Overlay> {
    OVERLAYS.iter().find(|o| o.id == id)
}

/// Paints the overlays of `layer` that are shown now, in registry order.
pub(super) fn paint(layer: Layer, f: &OverlayFrame) {
    for o in OVERLAYS
        .iter()
        .filter(|o| o.layer == layer && o.shown(f.app))
    {
        #[cfg(test)]
        trace::push(o.id);
        (o.paint)(f);
    }
}

/// The ids of the overlays painted on this thread since the last [`trace::take`] (tests read the paint order).
#[cfg(test)]
pub(crate) mod trace {
    use std::cell::RefCell;
    thread_local! {
        static PAINTED: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
    }
    pub(super) fn push(id: &'static str) {
        PAINTED.with(|p| p.borrow_mut().push(id));
    }
    pub(crate) fn take() -> Vec<&'static str> {
        PAINTED.with(|p| std::mem::take(&mut *p.borrow_mut()))
    }
}

#[cfg(test)]
mod tests;
