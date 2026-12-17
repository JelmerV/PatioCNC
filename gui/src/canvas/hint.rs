//! What the active tool expects, in words: the left zone of the status bar (`panels::status`) shows it, never the drawing.
use super::*;
use patiocnc_core::i18n::tr;

/// The 2D view's hint, in precedence: the running session's or the tool's own, the keys that change a running drag, picking the
/// Array path, typing values. `None` for the navigation hint of the Select tool when Preferences hide it (a tool's own
/// instructions and the drag keys always show).
pub fn tool_hint(app: &App) -> Option<&'static str> {
    let hint = if let Some(s) = super::tools::session(app) {
        (s.hooks.hint)(app)
    } else {
        (super::tools::hooks(app.canvas.mode).hint)(app)
    };
    // while something is dragged, the keys that change the drag
    let dragging = match app.canvas.drag {
        Drag::Move { .. } => Some(tr(
            "Shift: only horizontal, vertical or 45° \u{b7} Alt or Ctrl: no snapping",
        )),
        Drag::Rotate { .. } => Some(tr("Shift: turn in steps of 15°")),
        Drag::Resize { .. } => Some(tr(
            "Shift: keep proportions \u{b7} Alt: from the centre \u{b7} Ctrl: no snapping",
        )),
        Drag::Pivot { .. } | Drag::Clamp { .. } | Drag::Relief { .. } | Drag::Backdrop { .. } => {
            Some(tr(
                "Shift: only horizontal, vertical or 45° \u{b7} Alt or Ctrl: no snapping",
            ))
        }
        Drag::BackdropSize { .. } => Some(tr(
            "The picture keeps its proportions \u{b7} Alt or Ctrl: no snapping",
        )),
        Drag::Draw { .. } => Some(super::tools::draw_hint(app)),
        _ => None,
    };
    let picking = app.tools.array.open && app.tools.array.picking;
    let hint = if app.canvas.dyn_in.is_some() {
        tr("Typing values: Enter confirms \u{b7} Tab next field \u{b7} Esc cancels")
    } else if picking {
        tr("Click the line or curve the copies should follow")
    } else {
        dragging.unwrap_or(hint)
    };
    // the navigation hint (selecting, moving, panning) can be hidden in Preferences; a tool's instructions always show
    let nav = matches!(app.canvas.mode, Mode::Select)
        && app.canvas.node_edit.is_none()
        && app.canvas.tab_edit.is_none()
        && !picking
        && app.canvas.dyn_in.is_none();
    (!(nav && dragging.is_none() && !app.ui.show_hints)).then_some(hint)
}

/// The 3D view's navigation hint; hidden with the other navigation hints.
pub fn view3d_hint(app: &App) -> Option<&'static str> {
    app.ui.show_hints.then(|| {
        tr("Drag: orbit  ·  Right-drag or Shift-drag: pan  ·  Scroll or pinch: zoom  ·  F: fit  ·  Double-click: reset")
    })
}
