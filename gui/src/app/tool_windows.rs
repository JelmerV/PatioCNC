//! Tool-window state owned by `App.tools`: one struct per tool window, plus the active-window tracker and per-tool warning note.
use crate::app::ToolWin;
use patiocnc_core::shapes;

/// Offset dialog state: open, distance (mm), direction, and whether the original shapes stay.
pub struct OffsetTool {
    pub open: bool,
    pub mm: f64,
    pub inward: bool,
    pub keep: bool,
}

impl Default for OffsetTool {
    fn default() -> Self {
        Self {
            open: false,
            mm: 1.0,
            inward: false,
            keep: true,
        }
    }
}

/// Combine dialog state: open, boolean op, whether the originals stay, and whether the last shape is the base.
pub struct CombineTool {
    pub open: bool,
    pub op: shapes::BoolOp,
    pub keep: bool,
    pub swap: bool,
}

impl Default for CombineTool {
    fn default() -> Self {
        Self {
            open: false,
            op: shapes::BoolOp::Union,
            keep: false,
            swap: false,
        }
    }
}

/// Align popover state: open flag and the palette button rect it anchors under.
#[derive(Default)]
pub struct AlignTool {
    pub open: bool,
    pub btn: Option<eframe::egui::Rect>,
}

/// All floating tool dialogs and generators owned by `App`.
#[derive(Default)]
pub struct ToolWindows {
    pub offset: OffsetTool,
    pub tile_fill: crate::tile_fill::TileFillTool,
    pub combine: CombineTool,
    pub align: AlignTool,
    pub clean: crate::cleanup::CleanTool,
    pub text: crate::text::TextTool,
    pub trace: crate::trace::TraceTool,
    /// The question asked when a picture is imported: trace it, use it as a backdrop, or both.
    pub pic: crate::imagechoice::ImageChoice,
    /// Where the shapes of the next trace go (the lower-left corner of the traced area), when it is traced on top of a backdrop.
    pub place_origin: Option<[f64; 2]>,
    pub model3d: crate::model3d::ModelTool,
    pub picrelief: crate::picrelief::PicRelief,
    pub array: crate::array::ArrayTool,
    pub nest: crate::nest::NestTool,
    pub corners: crate::corners::CornerTool,
    pub fingers: crate::fingers::FingerTool,
    pub surface: crate::surface::SurfaceTool,
    pub reliefgen: crate::reliefgen::ReliefTool,
    pub boxgen: crate::boxgen::BoxTool,
    /// The selection tool windows that were open at the end of the last frame (see `one_tool_window`).
    pub seen: Vec<ToolWin>,
    /// What the last Apply of a selection tool had to say when it changed nothing: shown in the tool's own window, not in the banner.
    pub note: Option<(&'static str, String)>,
}

impl ToolWindows {
    /// Closes the windows of the tools that work on the selection.
    pub fn close_selection(&mut self) {
        self.align.open = false;
        self.combine.open = false;
        self.array.open = false;
        self.nest.open = false;
        self.offset.open = false;
        self.tile_fill.open = false;
        self.corners.open = false;
        self.clean.open = false;
        self.fingers.open = false;
        self.boxgen.open = false;
        self.surface.open = false;
        self.reliefgen.open = false;
        self.surface.spec = None;
    }

    /// Closes the Text window and clears any active text edit.
    pub fn close_text(&mut self) {
        if !self.text.open && self.text.edit.is_none() {
            return;
        }
        self.text.open = false;
        self.text.edit = None;
        self.text.angle = 0.0;
        self.text.rest = [1.0, 0.0, 0.0, 1.0];
    }

    pub fn is_open(&self, w: ToolWin) -> bool {
        match w {
            ToolWin::Align => self.align.open,
            ToolWin::Offset => self.offset.open,
            ToolWin::TileFill => self.tile_fill.open,
            ToolWin::Array => self.array.open,
            ToolWin::Nest => self.nest.open,
            ToolWin::Corners => self.corners.open,
            ToolWin::Combine => self.combine.open,
            ToolWin::Clean => self.clean.open,
            ToolWin::Fingers => self.fingers.open,
            ToolWin::Box => self.boxgen.open,
            ToolWin::Surface => self.surface.open,
            ToolWin::Relief => self.reliefgen.open,
        }
    }

    /// Clears the stored tool note if it belongs to `key`.
    pub fn clear_note(&mut self, key: &str) {
        if self.note.as_ref().is_some_and(|(k, _)| *k == key) {
            self.note = None;
        }
    }

    /// Returns the stored tool note if it belongs to `key`.
    pub fn note_for(&self, key: &str) -> Option<&String> {
        self.note
            .as_ref()
            .filter(|(k, _)| *k == key)
            .map(|(_, m)| m)
    }
}
