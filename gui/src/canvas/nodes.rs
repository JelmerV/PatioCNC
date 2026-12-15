//! Point editing: moving, adding and removing the points of a shape.
use super::*;
use patiocnc_core::ids::ObjectId;

// ------------------------------------------------------------------- point editing

/// Switches tool. Leaves point editing; the node tool starts on the selected shape when there is exactly one.
pub(super) fn set_mode(app: &mut App, m: Mode) {
    // one tool at a time: another tool closes the windows of the selection tools, and leaving Text closes its window.
    // Select is how the shapes for those tools are picked, so it leaves them open.
    let tile_edit = app.tools.tile_fill.open
        && app.tools.tile_fill.edit_tile
        && matches!(
            m,
            Mode::Node | Mode::Line | Mode::Rect | Mode::Ellipse | Mode::Polygon
        );
    if m != Mode::Select
        && !tile_edit
        && !(m == Mode::Node && app.tools.tile_fill.keeps_node_tool())
    {
        app.close_tool_windows();
    }
    if m != Mode::Text {
        app.close_text_window();
    }
    app.canvas.mode = m;
    app.canvas.poly.clear();
    app.canvas.tab_edit = None;
    app.canvas.node_edit = None;
    app.canvas.node_drag = NodeDrag::None;
    // the drawing tools start from a clean slate: nothing stays selected behind the new shape
    if matches!(
        m,
        Mode::Line
            | Mode::Rect
            | Mode::Ellipse
            | Mode::Polygon
            | Mode::Point
            | Mode::Text
            | Mode::Trim
            | Mode::Measure
    ) {
        app.doc.sel_mut().clear();
    }
    // the text window opens with the tool, so a position can be typed without clicking first
    if m == Mode::Text {
        app.tools.text.open = true;
    }
    if m == Mode::Node && app.doc.selection().len() == 1 {
        if let Some(&id) = app.doc.selection().iter().next() {
            enter_node_edit(app, id);
        }
    }
}

pub(super) fn enter_node_edit(app: &mut App, id: ObjectId) {
    let Some(l) = app.doc.data().loops.iter().find(|l| l.id == id) else {
        return;
    };
    if shapes::is_point(l) {
        return;
    }
    let linked = patiocnc_core::why::reshape(app.doc.data(), l);
    if app.loop_locked(id) || linked.is_some() {
        app.canvas.mode = Mode::Select;
        app.canvas.node_edit = None;
        if let Some(why) = linked {
            app.say(crate::app::Level::Info, patiocnc_core::i18n::tr(why).into());
        }
        return;
    } // locked drawings and linked results can't be reshaped
    app.canvas.mode = Mode::Node;
    app.canvas.poly.clear();
    app.canvas.node_edit = Some(id);
    app.canvas.node_sel.clear();
    app.canvas.node_drag = NodeDrag::None;
    app.canvas.tab_edit = None;
    app.doc.sel_mut().clear();
    app.doc.sel_mut().insert(id);
}

/// Index of the point under the pointer, if any (8 px reach).
pub(super) fn node_at(app: &App, pts: &[[f64; 2]], w: [f64; 2]) -> Option<usize> {
    let s = app.canvas.scale as f64;
    pts.iter()
        .enumerate()
        .map(|(i, p)| (i, (p[0] - w[0]).hypot(p[1] - w[1]) * s))
        .filter(|(_, d)| *d <= 8.0)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

pub(super) fn node_keys(ctx: &egui::Context, app: &mut App) {
    let Some(id) = app.canvas.node_edit else {
        return;
    };
    let Some(li) = patiocnc_core::ids::positions(app.doc.data(), &Selection::from([id]))
        .first()
        .copied()
    else {
        return;
    };
    let (esc, del, up, down, left, right, shift) = ctx.input(|i| {
        let free = !i.modifiers.command && !i.modifiers.alt;
        (
            i.key_pressed(Key::Escape),
            free && (i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace)),
            i.key_pressed(Key::ArrowUp),
            i.key_pressed(Key::ArrowDown),
            i.key_pressed(Key::ArrowLeft),
            i.key_pressed(Key::ArrowRight),
            i.modifiers.shift,
        )
    });
    if esc {
        if app.canvas.node_sel.is_empty() {
            app.canvas.node_edit = None;
        } else {
            app.canvas.node_sel.clear();
        }
        return;
    }
    // other tool shortcuts leave point editing
    let tool = ctx.input(|i| {
        let free = !i.modifiers.command && !i.modifiers.alt;
        [
            (Key::V, Mode::Select),
            (Key::L, Mode::Line),
            (Key::R, Mode::Rect),
            (Key::E, Mode::Ellipse),
            (Key::P, Mode::Polygon),
            (Key::D, Mode::Point),
            (Key::T, Mode::Text),
            (Key::X, Mode::Trim),
            (Key::M, Mode::Measure),
        ]
        .into_iter()
        .find(|(k, _)| free && i.key_pressed(*k))
        .map(|(_, m)| m)
    });
    if let Some(m) = tool {
        set_mode(app, m);
        return;
    }
    if del && !app.canvas.node_sel.is_empty() {
        let mut probe = app.doc.data().loops[li].clone();
        if shapes::delete_points(&mut probe, &app.canvas.node_sel) {
            let ids = Selection::from([probe.id]);
            let r = patiocnc_core::commands::edit_shapes(&mut app.doc, None, &ids, false, |l| {
                *l = probe.clone()
            });
            app.command(r);
            app.canvas.node_sel.clear();
        }
    }
    let step = if app.canvas.snap.snap_on {
        app.canvas.snap.snap_mm
    } else {
        1.0
    } * if shift { 10.0 } else { 1.0 };
    let (dx, dy) = (
        (right as i32 - left as i32) as f64 * step,
        (up as i32 - down as i32) as f64 * step,
    );
    if (dx != 0.0 || dy != 0.0) && !app.canvas.node_sel.is_empty() {
        let nodes = app.canvas.node_sel.clone();
        let ids = Selection::from([app.doc.data().loops[li].id]);
        let r = patiocnc_core::commands::edit_shapes(&mut app.doc, None, &ids, false, |l| {
            shapes::move_points(l, &nodes, dx, dy)
        });
        app.command(r);
    }
}

#[allow(clippy::too_many_arguments)] // Canvas interaction helper taking per-frame pointer and view state
pub(super) fn node_interaction(
    ctx: &egui::Context,
    app: &mut App,
    resp: &egui::Response,
    view: &View,
    id: ObjectId,
    hover_w: Option<[f64; 2]>,
    input: &snap::FrameInput,
    tol: f64,
) {
    let prim = PointerButton::Primary;
    let (keys, pointer_w) = (input.keys, input.pointer);
    let shift = keys.shift;
    let Some(l) = app.doc.data().loops.iter().find(|l| l.id == id) else {
        return;
    };
    let pts = shapes::points(l);
    app.canvas.node_sel.retain(|&i| i < pts.len());

    if resp.drag_started_by(prim) {
        if let Some(press) = input.drag_origin(ctx, view) {
            let w = press.w;
            match node_at(app, &pts, w) {
                Some(k) => {
                    if !app.canvas.node_sel.contains(&k) {
                        if !press.keys.shift {
                            app.canvas.node_sel.clear();
                        }
                        app.canvas.node_sel.insert(k);
                    }
                    app.canvas.node_drag = NodeDrag::Move {
                        start: w,
                        base: pts[k],
                        applied: [0.0, 0.0],
                    };
                }
                None => app.canvas.node_drag = NodeDrag::Box { start: w },
            }
        }
    }
    // the point follows the pointer while it moves and once more where the button comes up
    if resp.dragged_by(prim) || resp.drag_stopped_by(prim) {
        if let (
            NodeDrag::Move {
                start,
                base,
                applied,
            },
            Some(cur),
        ) = (&app.canvas.node_drag, pointer_w)
        {
            let (start, base, applied) = (*start, *base, *applied);
            // Shift: along the horizontal, the vertical or a diagonal through where the point was; Alt or Ctrl: no snapping.
            // The picked point is the reference; the other selected points keep their offsets to it.
            let r = snap::resolve_translation(app, base, start, cur, keys);
            app.canvas.snap_hit.set(r.hit);
            let t = r.p;
            let desired = [t[0] - base[0], t[1] - base[1]];
            let step = [desired[0] - applied[0], desired[1] - applied[1]];
            if step[0].abs() > 1e-9 || step[1].abs() > 1e-9 {
                let nodes = app.canvas.node_sel.clone();
                let ids = std::collections::BTreeSet::from([id]);
                let r = patiocnc_core::commands::edit_shapes(&mut app.doc, None, &ids, true, |l| {
                    shapes::move_points(l, &nodes, step[0], step[1]);
                });
                app.command(r);
                app.canvas.node_drag = NodeDrag::Move {
                    start,
                    base,
                    applied: desired,
                };
            }
            ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        }
    }
    if resp.drag_stopped_by(prim) {
        if let (NodeDrag::Box { start }, Some(end)) = (&app.canvas.node_drag, pointer_w) {
            let r = [
                start[0].min(end[0]),
                start[1].min(end[1]),
                start[0].max(end[0]),
                start[1].max(end[1]),
            ];
            if !shift {
                app.canvas.node_sel.clear();
            }
            for (i, p) in pts.iter().enumerate() {
                if p[0] >= r[0] && p[0] <= r[2] && p[1] >= r[1] && p[1] <= r[3] {
                    app.canvas.node_sel.insert(i);
                }
            }
        }
        app.canvas.node_drag = NodeDrag::None;
    }
    if resp.clicked_by(prim) {
        if let Some(w) = hover_w {
            if let Some(k) = node_at(app, &pts, w) {
                if shift {
                    if !app.canvas.node_sel.remove(&k) {
                        app.canvas.node_sel.insert(k);
                    }
                } else {
                    app.canvas.node_sel.clear();
                    app.canvas.node_sel.insert(k);
                }
            } else {
                let Some(mut l) = app.doc.data().loops.iter().find(|l| l.id == id).cloned() else {
                    return;
                };
                if let Some(k) = shapes::insert_point(&mut l, w, tol) {
                    let ids = std::collections::BTreeSet::from([id]);
                    let r = patiocnc_core::commands::edit_shapes(
                        &mut app.doc,
                        None,
                        &ids,
                        false,
                        |s| *s = l.clone(),
                    );
                    app.command(r);
                    app.canvas.node_sel.clear();
                    app.canvas.node_sel.insert(k);
                } else if let Some(h) = app.pick_shape(w, tol).filter(|&h| h != id) {
                    enter_node_edit(app, h); // clicking another shape edits that one instead
                } else if !shift {
                    app.canvas.node_sel.clear();
                }
            }
        }
    }
    if matches!(app.canvas.node_drag, NodeDrag::None) {
        if let Some(w) = hover_w {
            if node_at(app, &pts, w).is_some() {
                ctx.set_cursor_icon(egui::CursorIcon::Grab);
            } else if let Some(l) = app.doc.data().loops.iter().find(|l| l.id == id) {
                if l.pts.len() >= 4 && shapes::dist_to_loop(l, w) <= tol {
                    ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
                }
            }
        }
    }
}

#[cfg(test)]
mod tool_window_tests {
    use super::*;
    use crate::app::ToolWin;

    fn open_count(a: &App) -> usize {
        [
            a.tools.host.is_open(patiocnc_core::tools::align::ID),
            a.tools.host.is_open(patiocnc_core::tools::combine::ID),
            a.tools.array.open,
            a.tools.host.is_open(patiocnc_core::tools::offset::ID),
            a.tools.host.is_open(patiocnc_core::tools::corners::ID),
            a.tools.host.is_open(patiocnc_core::tools::clean::ID),
        ]
        .iter()
        .filter(|o| **o)
        .count()
    }

    #[test]
    fn opening_a_tool_window_closes_the_others() {
        let mut a = App::new(None);
        a.open_tool_window(ToolWin::Shape(patiocnc_core::tools::combine::ID));
        a.open_tool_window(ToolWin::Array);
        assert!(
            a.tools.array.open
                && !a.tools.host.is_open(patiocnc_core::tools::combine::ID)
                && open_count(&a) == 1
        );
        a.open_tool_window(ToolWin::Shape(patiocnc_core::tools::clean::ID));
        assert!(a.tools.host.is_open(patiocnc_core::tools::clean::ID) && open_count(&a) == 1);
    }

    #[test]
    fn a_drawing_tool_closes_the_selection_tool_windows_but_select_does_not() {
        let mut a = App::new(None);
        a.open_tool_window(ToolWin::Shape(patiocnc_core::tools::offset::ID));
        set_mode(&mut a, Mode::Select);
        assert!(
            a.tools.host.is_open(patiocnc_core::tools::offset::ID),
            "Select is how the shapes are picked"
        );
        set_mode(&mut a, Mode::Rect);
        assert_eq!(open_count(&a), 0);
        assert_eq!(a.canvas.mode, Mode::Rect);
    }

    #[test]
    fn text_and_the_selection_tools_exclude_each_other() {
        let mut a = App::new(None);
        set_mode(&mut a, Mode::Text);
        assert!(a.tools.text.open && a.canvas.mode == Mode::Text);
        a.open_tool_window(ToolWin::Shape(patiocnc_core::tools::combine::ID));
        assert!(
            !a.tools.text.open
                && a.canvas.mode == Mode::Select
                && a.tools.host.is_open(patiocnc_core::tools::combine::ID)
        );
        set_mode(&mut a, Mode::Text);
        assert!(a.tools.text.open && !a.tools.host.is_open(patiocnc_core::tools::combine::ID));
        set_mode(&mut a, Mode::Line);
        assert!(!a.tools.text.open);
        // leaving Text for Select closes the Text window as well
        set_mode(&mut a, Mode::Text);
        set_mode(&mut a, Mode::Select);
        assert!(!a.tools.text.open);
    }

    #[test]
    fn the_toolbar_buttons_toggle_one_window_at_a_time() {
        let mut a = App::new(None);
        a.toggle_tool_window(ToolWin::Shape(patiocnc_core::tools::corners::ID));
        a.toggle_tool_window(ToolWin::Shape(patiocnc_core::tools::offset::ID));
        assert!(
            a.tools.host.is_open(patiocnc_core::tools::offset::ID)
                && !a.tools.host.is_open(patiocnc_core::tools::corners::ID)
                && open_count(&a) == 1
        );
        a.toggle_tool_window(ToolWin::Shape(patiocnc_core::tools::offset::ID));
        assert_eq!(open_count(&a), 0);
    }

    #[test]
    fn any_other_way_of_opening_a_second_window_leaves_only_the_newest() {
        let mut a = App::new(None);
        a.tools.host.open = Some(patiocnc_core::tools::offset::ID);
        a.one_tool_window();
        // a window opened by a path that does not know the rule
        a.tools.array.open = true;
        a.one_tool_window();
        assert!(
            a.tools.array.open
                && !a.tools.host.is_open(patiocnc_core::tools::offset::ID)
                && open_count(&a) == 1
        );
        a.tools.host.open = Some(patiocnc_core::tools::corners::ID);
        a.one_tool_window();
        assert!(a.tools.host.is_open(patiocnc_core::tools::corners::ID) && open_count(&a) == 1);
    }
}
