//! Tool-window state owned by `App.tools`: the registered shape tools' host, one struct per tool that keeps a window of its
//! own, the active-window tracker and the per-tool warning note.
//!
//! The tools that keep their own window are registered in [`WINDOWS`] (Ext 4b): opening, closing, the one-window rule and
//! drawing read that table, so such a window needs no branch elsewhere. Each entry says why it is not a registered shape tool
//! (`patiocnc_core::tools`). Windows that are not tools are left out on purpose: Text and Edit points are canvas modes
//! (placing and typing text, picking points; their canvas tools are editing plan step 4c), the import questions and previews
//! (trace, picture, 3D model, Photo V-carve) are importers (step 6), and the managers, preferences, export and file dialogs
//! change no shapes.
use crate::app::{App, Level, ToolWin};
use eframe::egui;

/// All floating tool dialogs and generators owned by `App`.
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
        self.close_windows();
    }

    /// Closes the tools with a window of their own.
    pub fn close_windows(&mut self) {
        for w in WINDOWS {
            (w.close)(self);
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

    /// Whether any tool is open: the tool host's, or one of [`WINDOWS`].
    pub fn any_open(&self) -> bool {
        self.host.open.is_some() || WINDOWS.iter().any(|w| (w.is_open)(self))
    }

    pub fn is_open(&self, w: ToolWin) -> bool {
        match w {
            ToolWin::Shape(id) => self.host.is_open(id),
            _ => window(w).is_some_and(|x| (x.is_open)(self)),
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

/// A tool that keeps a window of its own, and how the app opens, closes and draws it.
pub struct Window {
    pub id: ToolWin,
    pub is_open: fn(&ToolWindows) -> bool,
    /// Opens it (the other tool windows are closed first, by `App::open_tool_window`).
    pub open: fn(&mut App),
    pub close: fn(&mut ToolWindows),
    /// Draws it every frame; while it is closed it lets go of its preview and its note.
    pub draw: fn(&egui::Context, &mut App),
}

/// The tools with a window of their own, and why each keeps it.
pub static WINDOWS: &[Window] = &[
    // Tile Fill picks its boundary and its master tile in the drawing and edits a linked feature it keeps up to date: a canvas
    // tool (step 4c) and a generator (step 5), not a form over the selected shapes.
    Window {
        id: ToolWin::TileFill,
        is_open: |t| t.tile_fill.open,
        open: |a| a.open_tile_fill(),
        close: |t| t.tile_fill.open = false,
        draw: |ctx, a| a.tile_fill_dialog(ctx),
    },
    // Array and copy picks its path in the drawing (Pick path) and edits a live array (Update, Flatten, Remove), an object of
    // its own rather than the selected shapes: it waits for canvas tools (step 4c).
    Window {
        id: ToolWin::Array,
        is_open: |t| t.array.open,
        open: |a| {
            a.array_load();
            a.tools.array.open = true;
        },
        close: |t| t.array.open = false,
        draw: crate::array::dialog,
    },
    // Surface makes a machining operation (and may make the stock the machine's size): its settings are an operation's, the
    // operation card forms' (model plan step 7d), not shapes.
    Window {
        id: ToolWin::Surface,
        is_open: |t| t.surface.open,
        open: |a| a.tools.surface.open = true,
        close: |t| {
            t.surface.open = false;
            t.surface.spec = None;
        },
        draw: |ctx, a| a.surface_window(ctx),
    },
    // Relief from shapes writes the project's height map, not shapes, and builds that raster once, on OK, with no preview: a
    // generator (step 5).
    Window {
        id: ToolWin::Relief,
        is_open: |t| t.reliefgen.open,
        open: |a| a.tools.reliefgen.open = true,
        close: |t| t.reliefgen.open = false,
        draw: |ctx, a| a.relief_window(ctx),
    },
];

/// The entry of window `w`; `None` for a registered shape tool.
pub fn window(w: ToolWin) -> Option<&'static Window> {
    WINDOWS.iter().find(|x| x.id == w)
}

impl App {
    /// Draws every tool window of [`WINDOWS`].
    pub fn draw_tool_windows(&mut self, ctx: &egui::Context) {
        for w in WINDOWS {
            (w.draw)(ctx, self);
        }
    }

    /// The Surface window, and its OK.
    fn surface_window(&mut self, ctx: &egui::Context) {
        let anchor = crate::csd::anchor(self);
        let sheet = self.active_sheet();
        let asked = crate::surface::dialog(
            ctx,
            &mut self.tools,
            &self.doc,
            sheet,
            &mut self.ui.win.tools,
            anchor,
        );
        if let Some((spec, fill)) = asked {
            if self.run_tool("surface", |a| a.add_surface(&spec, fill)) {
                self.tools.surface.open = false;
                self.tools.surface.spec = None;
            }
        }
    }

    /// The Relief from shapes window, and its OK.
    fn relief_window(&mut self, ctx: &egui::Context) {
        self.poll_relief_rebuild();
        let anchor = crate::csd::anchor(self);
        // where the shapes lie is asked only while the window needs it
        let ask = self.tools.reliefgen.open && patiocnc_core::sheets::several(self.doc.data());
        let boards = ask.then(|| self.boards());
        let on = (self.active_sheet(), boards.as_deref());
        if let Some(p) = crate::reliefgen::dialog(ctx, &mut self.tools, &self.doc, on, anchor) {
            if self.tools.reliefgen.editing {
                self.rebuild_relief(Some(p));
                self.tools.reliefgen.open = false;
                return;
            }
            match self.make_relief(&p) {
                Ok(note) => {
                    self.tools.note = None;
                    self.say(Level::Info, note);
                    self.tools.reliefgen.open = false;
                }
                Err(e) => self.tools.note = Some(("relief", e)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every tool window that is not a registered shape tool has one entry, and opening it through the table opens it alone.
    #[test]
    fn every_own_window_is_registered_once() {
        for w in [
            ToolWin::TileFill,
            ToolWin::Array,
            ToolWin::Surface,
            ToolWin::Relief,
        ] {
            assert_eq!(WINDOWS.iter().filter(|x| x.id == w).count(), 1, "{w:?}");
        }
        assert!(WINDOWS.iter().all(|x| !matches!(x.id, ToolWin::Shape(_))));
        let mut a = App::new(None);
        for w in WINDOWS {
            a.open_tool_window(w.id);
            assert!(a.tool_window_open(w.id), "{:?}", w.id);
            let open = WINDOWS.iter().filter(|x| (x.is_open)(&a.tools)).count();
            assert_eq!(open, 1, "{:?}", w.id);
        }
        a.tools.close_selection();
        assert!(WINDOWS.iter().all(|x| !(x.is_open)(&a.tools)));
    }
}
