//! Select / move: a press picks what it takes (the start marker of a profile, the selection's resize or rotate handles, the
//! shape under it, a clamp, the backdrop or the 3D model, else a selection box), the drag moves or resizes it and the release
//! selects what the box holds. A click selects (Shift adds or removes, Ctrl or Alt cycles overlapping shapes, a selected shape
//! swaps resize and rotate handles), a double click opens the shape in the editor it belongs to (Edit points, the Text window, the
//! Part editor) or puts a start marker back to automatic.
//!
//! What stays with the canvas: the right-click menu of the selection and the Esc steps (a drag, the rotate handles, the selection,
//! the Part editor) are the canvas's own, for every tool (`canvas::interact`, `canvas::handle_keys`), and so is the arrow nudge.
use super::{CanvasEvent, Hooks, ToolFrame};
use crate::app::{App, Drag, Mode};
use crate::canvas::backdrop::{backdrop_resize, bd_press};
use crate::canvas::clamp_at;
use crate::canvas::draw::move_target;
use crate::canvas::handles::{handle_cursor, handle_world, hit_handle, resized_bbox};
use crate::canvas::nodes::enter_node_edit;
use crate::canvas::snap::resolve_translation;
use eframe::egui;
use patiocnc_core::i18n::tr;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::shapes;

pub(super) const HOOKS: Hooks = Hooks {
    event,
    key: |_, _| {},
    // Select picks shapes, not places
    hover: |_, _, _, _| None,
    cursor,
    // the Esc steps of a selection are the canvas's (`canvas::handle_keys`)
    cancel: |_| false,
    // the turn's readout is drawn with the selection's handles (`render`)
    preview: |_, _, _, _, _| None,
    paint: |_, _, _, _| {},
    hint: |app| {
        if app.selected_text().is_some() {
            tr("Double-click: edit the text \u{b7} drag to move \u{b7} Right-drag: pan")
        } else {
            tr("Box →: enclosed · Box ←: touched · Shift-click: add/remove · Right-drag: pan")
        }
    },
};

fn event(app: &mut App, f: &ToolFrame, e: CanvasEvent) {
    // Ctrl (the physical key) or Alt with a click cycles the shapes under the pointer
    let cycle_pick = f.mods.alt || f.mods.ctrl;
    match e {
        CanvasEvent::DragStart => press(app, f),
        // a drag follows the pointer while it moves and once more where the button comes up (which can be a new position)
        CanvasEvent::Drag => follow(app, f),
        CanvasEvent::DragEnd => select_box(app, f),
        CanvasEvent::Click { double } => {
            if double {
                double_click(app, f, cycle_pick);
            }
            if !double || cycle_pick {
                click(app, f, cycle_pick);
            }
        }
        // the selection's menu, or Esc (`canvas::interact`)
        CanvasEvent::SecondaryClick => {}
    }
}

/// What the press takes (box-select with Shift, or the shape, clamp, model or backdrop under it) follows the keys held when the
/// button went down.
fn press(app: &mut App, f: &ToolFrame) {
    let (view, policy, tol) = (*f.view, f.policy, f.tol);
    // Shift pressed later constrains the drag that was taken
    let shift = f.press.map_or(f.keys.shift, |p| p.keys.shift);
    let info = app.sel_info();
    let sel_bb = info
        .bbox
        .filter(|_| info.handles_apply && policy.move_shapes);
    let locked_sel = info.locked;
    if let (Some(ps), Some(b), false, true) =
        (f.press_at, sel_bb, locked_sel, app.canvas.rotate_mode)
    {
        let pivot = app
            .canvas
            .rot_pivot
            .unwrap_or([(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0]);
        let w = view.s2w(ps);
        if view.w2s(pivot).distance(ps) <= 10.0 {
            app.canvas.drag = Drag::Pivot {
                start: w,
                orig: pivot,
            };
        } else if hit_handle(&view, b, ps).is_some_and(|h| h % 2 == 0) {
            let orig = app
                .doc
                .data()
                .loops
                .iter()
                .filter(|l| app.doc.selection().contains(&l.id))
                .map(|l| (l.id, l.clone()))
                .collect();
            app.canvas.drag = Drag::Rotate {
                pivot,
                a0: (w[1] - pivot[1]).atan2(w[0] - pivot[0]),
                orig,
                tabs0: shapes::tab_positions(
                    &app.doc.data().loops,
                    &app.doc.data().ops,
                    app.doc.selection(),
                ),
                total: 0.0,
            };
        }
    }
    if let (Some(ps), Some(b), false, false) =
        (f.press_at, sel_bb, locked_sel, app.canvas.rotate_mode)
    {
        if let Some(h) = hit_handle(&view, b, ps) {
            let w = view.s2w(ps);
            let hw = handle_world(b, h);
            app.canvas.drag = Drag::Resize {
                handle: h,
                start_bbox: b,
                grab: [hw[0] - w[0], hw[1] - w[1]],
                orig: app
                    .doc
                    .data()
                    .loops
                    .iter()
                    .filter(|l| app.doc.selection().contains(&l.id))
                    .map(|l| (l.id, l.clone()))
                    .collect(),
            };
        }
    }
    if let (Some(w), false) = (
        f.press_at.map(|p| view.s2w(p)),
        matches!(
            app.canvas.drag,
            Drag::Resize { .. } | Drag::Rotate { .. } | Drag::Pivot { .. }
        ),
    ) {
        let loops = &app.doc.data().loops;
        let edge = loops
            .iter()
            .map(|l| (l.id, shapes::dist_to_loop(l, w)))
            .filter(|(_, d)| *d <= tol)
            .min_by(|a, b| {
                a.1.total_cmp(&b.1).then_with(|| {
                    app.doc
                        .selection()
                        .contains(&b.0)
                        .cmp(&app.doc.selection().contains(&a.0))
                })
            })
            .map(|(id, _)| id);
        let hit = edge
            .or_else(|| {
                loops
                    .iter()
                    .find(|l| app.doc.selection().contains(&l.id) && shapes::point_in_loop(l, w))
                    .map(|l| l.id)
            })
            .or_else(|| app.pick_shape(w, tol));
        match hit {
            Some(h) => {
                if !app.doc.selection().contains(&h) {
                    let sib = app.text_siblings(h);
                    if !shift {
                        app.doc.sel_mut().clear();
                    }
                    app.doc.sel_mut().extend(sib);
                }
                if let Some(b) =
                    patiocnc_core::parts::selection_bbox(app.doc.data(), app.doc.selection())
                {
                    // a locked drawing is selected but stays where it is
                    // pick-safe (Operations without Arrange): the press selects and moves nothing
                    app.canvas.drag = if app.sel_locked() || !policy.move_shapes {
                        Drag::None
                    } else {
                        Drag::Move {
                            start: w,
                            anchor: [b[0], b[1]],
                            applied: [0.0, 0.0],
                        }
                    };
                }
            }
            // empty space over the 3D model drags the model (Shift box-selects instead)
            None if !shift && policy.clamps && clamp_at(app, w, tol).is_some() => {
                let idx = clamp_at(app, w, tol).unwrap_or(0);
                let cl = &app.doc.data().clamps[idx];
                app.canvas.drag = Drag::Clamp {
                    idx,
                    start: w,
                    orig: [cl.x, cl.y],
                };
            }
            None if policy.move_shapes
                && bd_press(app, &view, w, f.press_at.unwrap_or_default(), shift) => {}
            None => {
                let over_model = app
                    .doc
                    .data()
                    .relief
                    .as_ref()
                    .filter(|_| !shift && policy.move_shapes)
                    .filter(|r| {
                        let (mw, mh) = r.size();
                        w[0] >= r.x && w[0] <= r.x + mw && w[1] >= r.y && w[1] <= r.y + mh
                    })
                    .map(|r| [r.x, r.y]);
                app.canvas.drag = match over_model {
                    Some(orig) => Drag::Relief { start: w, orig },
                    None => Drag::Box { start: w },
                };
            }
        }
    }
    // the start marker of a profile's shape is grabbed before anything under it
    if policy.start_points {
        if let Some(id) = f.press_at.and_then(|p| crate::startpt::hit(app, &view, p)) {
            app.canvas.drag = Drag::Start { id };
        }
    }
}

/// The drag that the press took follows the pointer.
fn follow(app: &mut App, f: &ToolFrame) {
    let keys = f.keys;
    if let (Drag::Start { id }, Some(cur)) = (&app.canvas.drag, f.pointer) {
        let id = *id;
        let inst = crate::startpt::instance_of(app, id);
        if crate::startpt::drag_to(&mut app.doc, id, inst, cur) {
            app.after_doc_edit();
        }
    }
    if let (
        Drag::Resize {
            handle,
            start_bbox,
            grab,
            orig,
        },
        Some(cur),
    ) = (&app.canvas.drag, f.pointer)
    {
        // Alt already scales about the centre here, so only Ctrl (Cmd) suspends the snapping
        let (nb, hit) = resized_bbox(app, *handle, *start_bbox, *grab, cur, keys);
        app.canvas.snap_hit.set(hit);
        let (sb, orig) = (*start_bbox, orig.clone());
        let sel = app.doc.selection().clone();
        let r = patiocnc_core::commands::modify::resize_drag(&mut app.doc, &sel, &orig, sb, nb);
        app.command(r);
    }
    if let (
        Drag::Rotate {
            pivot,
            a0,
            orig,
            tabs0,
            ..
        },
        Some(cur),
    ) = (&app.canvas.drag, f.pointer)
    {
        let (pivot, a0, orig, tabs0) = (*pivot, *a0, orig.clone(), tabs0.clone());
        let mut deg = ((cur[1] - pivot[1]).atan2(cur[0] - pivot[0]) - a0).to_degrees();
        // keep the turn within -180..180 so it does not jump at the half turn
        while deg > 180.0 {
            deg -= 360.0;
        }
        while deg < -180.0 {
            deg += 360.0;
        }
        if keys.constrain() {
            deg = patiocnc_core::alignment::snap_angle(deg, 15.0);
        }
        let sel = app.doc.selection().clone();
        let r = patiocnc_core::commands::modify::rotate_drag(
            &mut app.doc,
            &sel,
            &orig,
            pivot,
            deg,
            &tabs0,
        );
        app.command(r);
        app.canvas.drag = Drag::Rotate {
            pivot,
            a0,
            orig,
            tabs0,
            total: deg,
        };
    }
    if let (Drag::Backdrop { start, orig }, Some(cur)) = (&app.canvas.drag, f.pointer) {
        let r = resolve_translation(app, *orig, *start, cur, keys);
        app.canvas.snap_hit.set(r.hit);
        let t = r.p;
        if app
            .doc
            .data()
            .backdrop
            .as_ref()
            .is_some_and(|b| (b.x - t[0]).abs() > 1e-9 || (b.y - t[1]).abs() > 1e-9)
        {
            let r = patiocnc_core::commands::edit_backdrop(&mut app.doc, None, true, |b| {
                b.x = t[0];
                b.y = t[1];
            });
            app.command(r);
        }
    }
    if let (Drag::BackdropSize { anchor, sx, sy }, Some(cur)) = (&app.canvas.drag, f.pointer) {
        let (anchor, sx, sy) = (*anchor, *sx, *sy);
        if let Some(aspect) = app.doc.data().backdrop.as_ref().map(|b| b.aspect) {
            let (x, y, w, hit) = backdrop_resize(app, anchor, sx, sy, aspect, cur, keys);
            app.canvas.snap_hit.set(hit);
            if app.doc.data().backdrop.as_ref().is_some_and(|b| {
                (b.w - w).abs() > 1e-9 || (b.x - x).abs() > 1e-9 || (b.y - y).abs() > 1e-9
            }) {
                let r = patiocnc_core::commands::edit_backdrop(&mut app.doc, None, true, |b| {
                    b.w = w;
                    b.x = x;
                    b.y = y;
                });
                app.command(r);
            }
        }
    }
    if let (Drag::Relief { start, orig }, Some(cur)) = (&app.canvas.drag, f.pointer) {
        let r = resolve_translation(app, *orig, *start, cur, keys);
        app.canvas.snap_hit.set(r.hit);
        let t = r.p;
        let moved = app
            .doc
            .data()
            .relief
            .as_ref()
            .is_some_and(|r| (r.x - t[0]).abs() > 1e-9 || (r.y - t[1]).abs() > 1e-9);
        if moved {
            let r = patiocnc_core::commands::edit_relief(&mut app.doc, None, true, |r| {
                r.x = t[0];
                r.y = t[1];
            });
            app.command(r);
        }
    }
    if let (Drag::Clamp { idx, start, orig }, Some(cur)) = (&app.canvas.drag, f.pointer) {
        let r = resolve_translation(app, *orig, *start, cur, keys);
        app.canvas.snap_hit.set(r.hit);
        let (idx, t) = (*idx, r.p);
        let moved = app
            .doc
            .data()
            .clamps
            .get(idx)
            .is_some_and(|c| (c.x - t[0]).abs() > 1e-9 || (c.y - t[1]).abs() > 1e-9);
        if moved {
            let r = patiocnc_core::commands::edit_clamps(&mut app.doc, None, true, |cs| {
                if let Some(c) = cs.get_mut(idx) {
                    c.x = t[0];
                    c.y = t[1];
                }
            });
            app.command(r);
        }
    }
    if let (Drag::Pivot { start, orig }, Some(cur)) = (&app.canvas.drag, f.pointer) {
        let r = resolve_translation(app, *orig, *start, cur, keys);
        app.canvas.snap_hit.set(r.hit);
        app.canvas.rot_pivot = Some(r.p);
    }
    if let (
        Drag::Move {
            start,
            anchor,
            applied,
        },
        Some(cur),
    ) = (&app.canvas.drag, f.pointer)
    {
        let (start, anchor, applied) = (*start, *anchor, *applied);
        let t = move_target(app, start, anchor, applied, cur, keys);
        let desired = [t[0] - anchor[0], t[1] - anchor[1]];
        let step = [desired[0] - applied[0], desired[1] - applied[1]];
        if step[0].abs() > 1e-9 || step[1].abs() > 1e-9 {
            let sel = app.doc.selection().clone();
            let r = patiocnc_core::commands::drag_selection(&mut app.doc, &sel, step[0], step[1]);
            app.command(r);
            if let Some(p) = app.canvas.rot_pivot.as_mut() {
                p[0] += step[0];
                p[1] += step[1];
            }
            app.canvas.drag = Drag::Move {
                start,
                anchor,
                applied: desired,
            };
        }
    }
}

/// The release: the shapes in the box are selected (Shift adds them), and the drag ends.
fn select_box(app: &mut App, f: &ToolFrame) {
    let (policy, shift) = (f.policy, f.keys.shift);
    if let (Drag::Box { start }, Some(end)) = (&app.canvas.drag, f.pointer) {
        let r = [
            start[0].min(end[0]),
            start[1].min(end[1]),
            start[0].max(end[0]),
            start[1].max(end[1]),
        ];
        if !shift {
            app.doc.sel_mut().clear();
        }
        let d = app.doc.data();
        let boxed: Vec<ObjectId> = d
            .loops
            .iter()
            .filter(|l| {
                (if end[0] < start[0] {
                    shapes::touches_box(l, r)
                } else {
                    shapes::inside_box(l, r)
                }) && !d.shape_hidden(l)
                    && !d.shape_locked(l)
            })
            .map(|l| l.id)
            .collect();
        app.doc.sel_mut().extend(boxed);
        // placed Parts: whole instances, or in Operations their features
        let insts = if policy.features {
            patiocnc_core::parts::features_in_box(app.doc.data(), r, end[0] < start[0])
        } else {
            patiocnc_core::parts::instances_in_box(app.doc.data(), r, end[0] < start[0])
        };
        app.doc.sel_mut().extend(insts);
        app.expand_text_selection();
    }
    app.canvas.drag = Drag::None;
}

/// A double click.
fn double_click(app: &mut App, f: &ToolFrame, cycle_pick: bool) {
    let (view, policy, tol) = (*f.view, f.policy, f.tol);
    // a double click on the start marker puts the start back to automatic (and does not open the point editor)
    let start_reset = f
        .interact_at
        .and_then(|p| crate::startpt::hit(app, &view, p))
        .map(|id| {
            if crate::startpt::reset(&mut app.doc, id) {
                app.after_doc_edit();
            }
        })
        .is_some();
    if !cycle_pick && !start_reset {
        if let Some(h) = f.hover.and_then(|w| app.pick_shape(w, tol)) {
            // a placed Part opens in the Part editor (Design)
            if app.doc.data().instances.iter().any(|i| i.id == h) {
                if policy.move_shapes {
                    app.enter_part_edit(h);
                }
            } else if patiocnc_core::parts::part_of_shape(app.doc.data(), h).is_some() {
                // a Part's feature in Operations: its shape is edited in the Part editor (Design)
            } else {
                // placed text opens in the Text window; everything else in the node editor
                let text = app
                    .doc
                    .data()
                    .loops
                    .iter()
                    .find(|l| l.id == h)
                    .and_then(|l| l.grp)
                    .filter(|g| {
                        app.doc
                            .data()
                            .groups
                            .iter()
                            .any(|x| x.id == *g && x.text.is_some())
                    });
                match text {
                    Some(g) => {
                        app.doc
                            .set_selection(app.text_siblings(h).into_iter().collect());
                        app.ui.step = patiocnc_core::workflow::Step::Design;
                        app.canvas.rotate_mode = false;
                        app.edit_text(g);
                    }
                    None => enter_node_edit(app, h),
                }
            }
        }
    }
}

/// A click: picks the shape or the toolpath under the pointer.
fn click(app: &mut App, f: &ToolFrame, cycle_pick: bool) {
    let (policy, tol, shift) = (f.policy, f.tol, f.keys.shift);
    // in Operations a click on a toolpath takes its operation
    if !cycle_pick && f.hover.is_some_and(|w| app.pick_toolpath(w, tol, shift)) {
        app.canvas.pick_cycle = None;
        return;
    }
    if let Some(w) = f.hover {
        let hit = if cycle_pick {
            let hits = patiocnc_core::selection::pick_stack(app.doc.data(), w, tol);
            let next = app
                .canvas
                .pick_cycle
                .as_ref()
                .filter(|(at, prev, _)| (at[0] - w[0]).hypot(at[1] - w[1]) <= tol && *prev == hits)
                .map_or(0, |(_, _, n)| (n + 1) % hits.len().max(1));
            let hit = hits.get(next).copied();
            if hits.len() > 1 {
                app.ui.note = Some(patiocnc_core::i18n::tr_f(
                    "Selected overlapping object {n} of {total}",
                    &[("n", &(next + 1)), ("total", &hits.len())],
                ));
            }
            app.canvas.pick_cycle = Some((w, hits, next));
            hit
        } else {
            app.canvas.pick_cycle = None;
            app.pick_shape(w, tol)
        };
        // a feature remembers the instance it was clicked on (its start marker and tabs are shown there)
        if let Some(h) = hit.filter(|_| policy.features) {
            if let Some((_, i)) =
                patiocnc_core::parts::pick_feature(app.doc.data(), w, tol).filter(|(s, _)| *s == h)
            {
                app.canvas.feature_inst = Some(i);
            }
        }
        match hit {
            Some(h) => {
                if shift {
                    let sib = app.text_siblings(h);
                    if app.doc.selection().contains(&h) {
                        for i in sib {
                            app.doc.sel_mut().remove(&i);
                        }
                    } else {
                        app.doc.sel_mut().extend(sib);
                    }
                } else if app.doc.selection().contains(&h) && !cycle_pick {
                    // clicking a selected shape again swaps the resize handles for rotate handles and back
                    // resize handles are for real shapes only: never for a locked drawing, and a selection of
                    // only drill points has none (a point keeps its size)
                    let handles = app.sel_info().handles_apply;
                    if handles && !app.sel_locked() {
                        app.canvas.rotate_mode = !app.canvas.rotate_mode;
                        app.canvas.rot_pivot = if app.canvas.rotate_mode {
                            shapes::bbox_many(
                                app.doc
                                    .data()
                                    .loops
                                    .iter()
                                    .filter(|l| app.doc.selection().contains(&l.id)),
                            )
                            .map(|b| [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0])
                        } else {
                            None
                        };
                    }
                } else {
                    app.doc
                        .set_selection(app.text_siblings(h).into_iter().collect());
                }
            }
            None => {
                if !shift {
                    app.doc.sel_mut().clear();
                }
            }
        }
    }
}

/// The clamp the pointer is on or drags, which the drawing highlights.
pub(in crate::canvas) fn clamp_hot(app: &App, f: &ToolFrame) -> Option<usize> {
    match app.canvas.drag {
        Drag::Clamp { idx, .. } => Some(idx),
        Drag::None if f.policy.clamps => f.hover.and_then(|w| clamp_at(app, w, f.tol)),
        _ => None,
    }
}

/// The pointer: what a drag does while it runs; otherwise what a press would take.
fn cursor(app: &App, f: &ToolFrame) -> Option<egui::CursorIcon> {
    // a double click that opened Edit points leaves the pointer to it from the next frame
    if app.canvas.mode != Mode::Select {
        return None;
    }
    match &app.canvas.drag {
        Drag::Resize { handle, .. } => return Some(handle_cursor(*handle)),
        Drag::Rotate { .. }
        | Drag::Pivot { .. }
        | Drag::Relief { .. }
        | Drag::Backdrop { .. }
        | Drag::Clamp { .. } => return Some(egui::CursorIcon::Grabbing),
        Drag::BackdropSize { .. } => return Some(egui::CursorIcon::ResizeNeSw),
        Drag::Move { .. } => return Some(egui::CursorIcon::AllScroll),
        Drag::None => {}
        _ => return None,
    }
    if clamp_hot(app, f).is_some() {
        return Some(egui::CursorIcon::Grab);
    }
    let info = app.sel_info_now();
    let sel_bb = info
        .bbox
        .filter(|_| info.handles_apply && f.policy.move_shapes);
    if let (Some(ps), Some(b)) = (f.latest_at, sel_bb) {
        if app.canvas.rotate_mode {
            let pivot = app
                .canvas
                .rot_pivot
                .unwrap_or([(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0]);
            if f.view.w2s(pivot).distance(ps) <= 10.0
                || hit_handle(f.view, b, ps).is_some_and(|h| h % 2 == 0)
            {
                return Some(egui::CursorIcon::Grab);
            }
        } else if let Some(h) = hit_handle(f.view, b, ps) {
            return Some(handle_cursor(h));
        }
    }
    // over a selected shape (its outline, or its inside): the four-way move cursor; unselected shapes keep the arrow
    let w = f.hover?;
    let loops = &app.doc.data().loops;
    let edge = loops
        .iter()
        .map(|l| (l.id, shapes::dist_to_loop(l, w)))
        .filter(|(_, d)| *d <= f.tol)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(id, _)| id);
    let hit = edge.or_else(|| {
        loops
            .iter()
            .find(|l| app.doc.selection().contains(&l.id) && shapes::point_in_loop(l, w))
            .map(|l| l.id)
    });
    hit.filter(|h| app.doc.selection().contains(h) && !app.loop_locked(*h))
        .map(|_| egui::CursorIcon::AllScroll)
}
