//! Tool state owned by `App.tools`: the host of the registered shape tools, one struct per tool with state of its own, the tracker of
//! the open tool and the per-tool warning note.
//!
//! Every tool is a task in the inspector (`toolhost::panel`): one place, the same header, Apply and Close. Most are registered shape
//! tools (`patiocnc_core::tools`). A tool that cannot be one is an entry in [`OWN_TOOLS`] that says why and draws its own fields;
//! opening, closing, the one-tool rule and the panel read that table, so such a tool needs no branch elsewhere.
//!
//! What is not a tool is left out on purpose: Text and Edit points are canvas modes (placing and typing text, picking points; their
//! canvas tools are editing plan step 4c), the import questions and previews (trace, picture, 3D model, Photo V-carve) are importers
//! (step 6), and the managers, preferences, export and file dialogs change no shapes.
use crate::app::{App, ToolWin};
use eframe::egui;
use patiocnc_core::i18n::tr;
use patiocnc_core::tools::Finish;

/// The state of every tool and importer owned by `App`.
#[derive(Default)]
pub struct ToolWindows {
    /// The registered shape tools (`toolhost`), tasks in the inspector: Combine, Align, Fillet and chamfer, Offset, Clean up, Nest, Finger
    /// joint, Box and every tool `patiocnc_core::tools::REGISTRY` adds.
    pub host: crate::toolhost::ToolHost,
    pub tile_fill: crate::tile_fill::TileFillTool,
    pub text: crate::text::TextTool,
    pub trace: crate::trace::TraceTool,
    /// The question asked when a picture is imported: trace it, use it as a backdrop, or both.
    pub pic: crate::imagechoice::ImageChoice,
    /// Where the shapes of the next trace go (the lower-left corner of the traced area), when it is traced on top of a backdrop.
    pub place_origin: Option<[f64; 2]>,
    pub model3d: crate::model3d::ModelTool,
    pub picrelief: crate::picrelief::PicRelief,
    pub array: crate::array::ArrayTool,
    pub surface: crate::surface::SurfaceTool,
    pub reliefgen: crate::reliefgen::ReliefTool,
    /// The selection tools that were open at the end of the last frame (see `one_tool_window`).
    pub seen: Vec<ToolWin>,
    /// What the last Apply of a selection tool had to say when it changed nothing: shown with the tool, not in the banner.
    pub note: Option<(&'static str, String)>,
}

impl ToolWindows {
    /// Closes the tools that work on the selection.
    pub fn close_selection(&mut self) {
        self.host.close();
        self.close_own();
    }

    /// Closes the tools of [`OWN_TOOLS`].
    pub fn close_own(&mut self) {
        for t in OWN_TOOLS {
            (t.close)(self);
        }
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

    /// Whether any tool is open: a registered one, or one of [`OWN_TOOLS`].
    pub fn any_open(&self) -> bool {
        self.host.open.is_some() || OWN_TOOLS.iter().any(|t| (t.is_open)(self))
    }

    pub fn is_open(&self, w: ToolWin) -> bool {
        match w {
            ToolWin::Shape(id) => self.host.is_open(id),
            _ => own_tool(w).is_some_and(|t| (t.is_open)(self)),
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

/// A tool that is not a registered shape tool: how the app opens, closes and follows it, and what its panel holds.
pub struct OwnTool {
    pub id: ToolWin,
    /// The name its note and its preview go by.
    pub key: &'static str,
    pub is_open: fn(&ToolWindows) -> bool,
    /// Opens it (the other tools are closed first, by `App::open_tool_window`).
    pub open: fn(&mut App),
    /// It was asked for while it was open: what it takes over from the selection. What was typed stays.
    pub again: fn(&mut App),
    pub close: fn(&mut ToolWindows),
    /// Every frame, open or not, whether its panel is on screen or put away: its values and its preview follow the document, and while it
    /// is closed it lets go of its preview and its note.
    pub follow: fn(&egui::Context, &mut App),
    /// Its name, in the language in use.
    pub title: fn(&App) -> &'static str,
    /// Its help, a paragraph each, to be translated.
    pub help: fn(&App) -> &'static [&'static str],
    /// What scrolls: the line that says what it works on, and its fields.
    pub form: fn(&mut egui::Ui, &mut App),
    /// Why Apply is greyed out.
    pub why: fn(&App) -> Option<String>,
    /// What it warns of before Apply, if it does; what the last Apply had to say comes after it.
    pub warns: fn(&App) -> Option<String>,
    /// Whether it shows its result in the drawing beforehand: only then there is a Preview switch.
    pub preview: bool,
    pub finish: Finish,
    /// What Apply does. A [`Finish::Once`] tool closes itself once it did its work.
    pub apply: fn(&mut App),
}

/// The tools that are not registered shape tools, and why each is not.
pub static OWN_TOOLS: &[OwnTool] = &[
    // Tile Fill picks its boundary and its master tile in the drawing and edits a linked feature it keeps up to date: a canvas
    // tool (step 4c) and a generator (step 5), not a form over the selected shapes.
    OwnTool {
        id: ToolWin::TileFill,
        key: super::tile_fill::TOOL,
        is_open: |t| t.tile_fill.open,
        open: |a| a.open_tile_fill(),
        again: |a| a.tile_fill_again(),
        close: |t| t.tile_fill.open = false,
        follow: |_, a| a.follow_tile_fill(),
        title: |a| a.tools.tile_fill.title(),
        help: |a| a.tools.tile_fill.help(),
        form: |ui, a| a.tile_fill_form(ui),
        why: |a| a.tools.tile_fill.why(),
        warns: |a| a.tile_fill_warns(),
        preview: true,
        finish: Finish::Once,
        apply: |a| a.apply_tile_fill(),
    },
    // Array and copy picks its path in the drawing (Pick path) and edits a live array (Apply, Flatten, Remove), an object of
    // its own rather than the selected shapes: it waits for canvas tools (step 4c).
    OwnTool {
        id: ToolWin::Array,
        key: "array",
        is_open: |t| t.array.open,
        open: |a| {
            a.array_load();
            a.tools.array.open = true;
        },
        again: |a| a.array_load(),
        close: |t| {
            t.array.open = false;
            t.array.picking = false;
        },
        follow: |_, a| a.follow_array(),
        title: |_| tr("Array and copy"),
        help: |_| crate::array::HELP,
        form: |ui, a| a.array_form(ui),
        why: |a| crate::array::why(a),
        warns: |a| crate::array::warns(a),
        preview: true,
        finish: Finish::Repeat,
        apply: |a| a.apply_array(),
    },
    // Surface makes a machining operation (and may make the stock the machine's size): its settings are an operation's, the
    // operation card forms' (model plan step 7d), not shapes.
    OwnTool {
        id: ToolWin::Surface,
        key: "surface",
        is_open: |t| t.surface.open,
        open: |a| a.tools.surface.open = true,
        again: |_| {},
        close: |t| {
            t.surface.open = false;
            t.surface.spec = None;
        },
        follow: |_, a| a.follow_surface(),
        title: |_| tr("Surface"),
        help: |_| crate::surface::HELP,
        form: |ui, a| a.surface_form(ui),
        why: |a| crate::surface::why(a),
        warns: |_| None,
        preview: false,
        finish: Finish::Once,
        apply: |a| a.apply_surface(),
    },
    // Relief from shapes writes the project's height map, not shapes, and builds that raster once, on Apply, with no preview: a
    // generator (step 5).
    OwnTool {
        id: ToolWin::Relief,
        key: "relief",
        is_open: |t| t.reliefgen.open,
        open: |a| a.tools.reliefgen.open = true,
        again: |_| {},
        close: |t| t.reliefgen.open = false,
        follow: |ctx, a| a.follow_relief(ctx),
        title: |_| tr("Relief from shapes"),
        help: |_| crate::reliefgen::HELP,
        form: |ui, a| a.relief_form(ui),
        why: |a| crate::reliefgen::why(a),
        warns: |_| None,
        preview: false,
        finish: Finish::Once,
        apply: |a| a.apply_relief(),
    },
];

/// The entry of tool `w`; `None` for a registered shape tool.
pub fn own_tool(w: ToolWin) -> Option<&'static OwnTool> {
    OWN_TOOLS.iter().find(|x| x.id == w)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every tool that is not a registered shape tool has one entry, and opening it through the table opens it alone.
    #[test]
    fn every_own_tool_is_registered_once() {
        for w in [
            ToolWin::TileFill,
            ToolWin::Array,
            ToolWin::Surface,
            ToolWin::Relief,
        ] {
            assert_eq!(OWN_TOOLS.iter().filter(|x| x.id == w).count(), 1, "{w:?}");
        }
        assert!(OWN_TOOLS.iter().all(|x| !matches!(x.id, ToolWin::Shape(_))));
        let mut a = App::new(None);
        for w in OWN_TOOLS {
            a.open_tool_window(w.id);
            assert!(a.tool_window_open(w.id), "{:?}", w.id);
            let open = OWN_TOOLS.iter().filter(|x| (x.is_open)(&a.tools)).count();
            assert_eq!(open, 1, "{:?}", w.id);
        }
        a.tools.close_selection();
        assert!(OWN_TOOLS.iter().all(|x| !(x.is_open)(&a.tools)));
    }
}
