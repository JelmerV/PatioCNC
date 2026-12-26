//! What the active tool expects, in words: the left zone of the status bar (`panels::status`) shows it, never the drawing.
use super::*;
use patiocnc_core::i18n::{n_, tr};

/// Whether a 2D tool is chosen or in the middle of something (a drawing tool, a session, a drag or typed values): its instructions
/// stay in the status bar even while the pointer is over the 3D half of the split view.
pub fn tool_running(app: &App) -> bool {
    app.canvas.mode != crate::app::Mode::Select
        || super::tools::session(app).is_some()
        || app.canvas.dyn_in.is_some()
        || !matches!(app.canvas.drag, crate::app::Drag::None)
}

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

/// Every hint the views can show, in English (each also where it is shown). The status bar sizes its left zone for the longest in the
/// current language, font and size, so the bar does not change height or zones from one tool to the next; the test below checks
/// that what the tools say is in this list.
pub const HINTS: &[&str] = &[
    n_("Box →: enclosed · Box ←: touched · Shift-click: add/remove · Right-drag: pan"),
    n_("Double-click: edit the text \u{b7} drag to move \u{b7} Right-drag: pan"),
    n_("Click a shape to edit its points"),
    n_("Drag a point \u{b7} click an edge to add one \u{b7} Del removes"),
    n_("Drag a node, handle or segment \u{b7} click a segment to add a node \u{b7} Del removes"),
    n_("Alt: this handle alone \u{b7} Shift: only horizontal, vertical or 45° \u{b7} Ctrl: no snapping"),
    n_("Alt or Ctrl: no snapping"),
    n_("Click points \u{b7} Shift: horizontal, vertical or 45° \u{b7} Alt or Ctrl: no snapping \u{b7} Enter ends \u{b7} C closes \u{b7} Esc cancels"),
    n_("Click: corner \u{b7} Drag: curve \u{b7} O: arc \u{b7} Shift: horizontal, vertical or 45° \u{b7} Alt or Ctrl: no snapping \u{b7} Enter ends \u{b7} C closes \u{b7} Esc cancels"),
    n_("Arc: click a point it passes through \u{b7} O: back to a line \u{b7} Shift: horizontal, vertical or 45° \u{b7} Esc cancels"),
    n_("Arc: click its end, or drag to give the end a handle \u{b7} O: back to a line \u{b7} C closes with the arc \u{b7} Esc cancels"),
    n_("Drag to draw \u{b7} Shift: square \u{b7} Alt: from centre \u{b7} Ctrl: no snapping"),
    n_("Drag from the centre \u{b7} Shift: horizontal, vertical or 45° \u{b7} Alt or Ctrl: no snapping \u{b7} or type centre X, Y and size"),
    n_("Drag a bounding box \u{b7} Shift: circle \u{b7} Alt: from centre \u{b7} Ctrl: no snapping"),
    n_("Drag from corner to corner \u{b7} Shift: square \u{b7} Alt or Ctrl: no snapping"),
    n_("Drag from the centre to the first hole \u{b7} Shift: horizontal, vertical or 45° \u{b7} Alt or Ctrl: no snapping"),
    n_("Click to place a drill point \u{b7} Alt or Ctrl: no snapping \u{b7} Grid and Bolt circle above"),
    n_("Drag from the centre to a corner \u{b7} Shift: horizontal, vertical or 45° \u{b7} Alt or Ctrl: no snapping \u{b7} sides above"),
    n_("Type the text, then click where it starts \u{b7} Alt or Ctrl: no snapping"),
    n_("Click near an open end to run it on to the next shape"),
    n_("Click the part to remove, up to the nearest crossings"),
    n_("Click two points \u{b7} Shift locks to X or Y \u{b7} Alt or Ctrl: no snapping \u{b7} Esc clears"),
    n_("Click an outline to add a tab \u{b7} right-click removes one"),
    n_("Shift: only horizontal, vertical or 45° \u{b7} Alt or Ctrl: no snapping"),
    n_("Shift: turn in steps of 15°"),
    n_("Shift: keep proportions \u{b7} Alt: from the centre \u{b7} Ctrl: no snapping"),
    n_("The picture keeps its proportions \u{b7} Alt or Ctrl: no snapping"),
    n_("Typing values: Enter confirms \u{b7} Tab next field \u{b7} Esc cancels"),
    n_("Click the line or curve the copies should follow"),
    n_("Drag: orbit  ·  Right-drag or Shift-drag: pan  ·  Scroll or pinch: zoom  ·  F: fit  ·  Double-click: reset"),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::NodeDrag;

    /// What every tool and session says, with each of the options that change its words, is one of [`HINTS`].
    #[test]
    fn every_hint_a_tool_gives_is_listed() {
        let mut a = App::new(None);
        let english = |h: &str| HINTS.iter().any(|e| tr(e) == h);
        let mut seen = vec![];
        for t in super::super::tools::TOOLS {
            a.canvas.mode = t.mode;
            for opt in 0..5 {
                let s = &mut a.canvas.shapes;
                (s.circle_mode, s.point_grid, s.point_ring, s.trim_extend) =
                    (opt == 1, opt == 2, opt == 3, opt == 4);
                seen.push((t.hooks.hint)(&a));
                seen.push(draw_hint_of(&a));
            }
        }
        for s in super::super::tools::SESSIONS {
            seen.push((s.hooks.hint)(&a));
        }
        seen.push(view3d_hint(&a).unwrap_or_default());
        // editing the nodes of a curve, and the drags with words of their own
        a.add_loop(shapes::new_rect([0.0, 0.0], [40.0, 30.0], 0.0, None));
        a.canvas.node_edit = a.doc.data().loops.last().map(|l| l.id);
        let from = (*a
            .edited_curve()
            .expect("a rectangle is edited as a curve")
            .1)
            .clone();
        let (start, h) = ([0.0; 2], patiocnc_core::curve::Handle::Start);
        seen.push(tool_hint(&a).unwrap_or_default());
        a.canvas.node_drag = NodeDrag::CurveHandle {
            start,
            base: start,
            seg: 0,
            h,
            from: from.clone(),
        };
        seen.push(tool_hint(&a).unwrap_or_default());
        a.canvas.node_drag = NodeDrag::CurvePull {
            start,
            node: 0,
            h,
            from,
        };
        seen.push(tool_hint(&a).unwrap_or_default());
        assert_eq!(seen[seen.len() - 1], tr("Alt or Ctrl: no snapping"));
        for h in seen {
            assert!(english(h), "\"{h}\" is not in canvas::hint::HINTS");
        }
    }

    fn draw_hint_of(a: &App) -> &'static str {
        super::super::tools::draw_hint(a)
    }
}
