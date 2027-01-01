//! The Text tool: its window opens with the tool, and a click on the drawing sets where the text starts. When the text runs
//! along a shape, the click picks the shape to follow instead (the place then comes from the shape).
use super::{CanvasEvent, Hooks, ToolFrame};
use crate::app::App;
use crate::canvas::snap::resolve_point;
use patiocnc_core::i18n::tr;
use patiocnc_core::text::Flow;

pub(super) const HOOKS: Hooks = Hooks {
    event,
    key: |_, _| {},
    hover: |app, _, raw, keys| (!along_shape(app)).then(|| resolve_point(app, raw, keys.free())),
    cursor: |_, _| None,
    cancel: |_| false,
    preview: |_, _, _, _, _| None,
    paint: |_, _, _, _| {},
    hint: |_| tr("Type the text, then click where it starts \u{b7} Alt or Ctrl: no snapping"),
};

/// The window is open and its text follows a shape: a click picks the shape, not a place.
fn along_shape(app: &App) -> bool {
    app.tools.text.open && app.tools.text.flow == Flow::Shape
}

fn event(app: &mut App, f: &ToolFrame, e: CanvasEvent) {
    if !matches!(e, CanvasEvent::Click { .. }) {
        return;
    }
    if along_shape(app) {
        // a text that is placed stays where it is: it can follow only a shape beside it
        let hit = f.hover.and_then(|w| match app.tools.text.edit {
            Some(_) => app.pick_loose(w, f.tol).map(|id| (id, id)),
            None => app.pick_path(w, f.tol).map(|h| (h.shape, h.id(false))),
        });
        if let Some((h, select)) = hit {
            if let Some(p) = crate::text::shape_path(app, h) {
                app.doc.set_selection([select].into_iter().collect());
                app.tools.text.path = p;
                app.tools.text.path_src = Some(h);
            }
        }
    } else if let Some(w) = f.pointer {
        app.tools.text.pos = Some(resolve_point(app, w, f.keys.free()).p);
        app.tools.text.placed_on = None;
        app.tools.text.open = true;
        app.tools.text.focus = true;
    }
}
