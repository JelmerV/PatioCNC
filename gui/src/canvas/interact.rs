//! Active 2D canvas interaction phase: tool routing, pointer drags, selection, and cursor icons.

use crate::app::{App, Drag, Mode, NodeDrag, View};
use eframe::egui::{self, PointerButton, Rect, Response};
use patiocnc_core::ids::OperationId;
use patiocnc_core::shapes;

use super::backdrop::{backdrop_resize, bd_press};
use super::draw::{
    commit_draw, draw_anchor, draw_kind, evaluate, hover_target, line_point, measure_point,
    move_target, DrawEval,
};
use super::handles::{handle_cursor, handle_world, hit_handle, resized_bbox};
use super::nodes::{enter_node_edit, node_interaction};
use super::palette::selection_menu;
use super::snap::{resolve_point, resolve_translation, same_point, FrameInput, Resolved};
use super::tabs::tab_interaction;
use super::trim::trim_click;
use super::{clamp_at, finish_poly};

/// Read-only outputs of the interaction phase consumed by the render phase in the same frame.
pub(super) struct InteractOut {
    pub editing_tabs: Option<OperationId>,
    pub editing_nodes: Option<u64>,
    pub clamp_hot: Option<usize>,
    pub draw_eval: Option<DrawEval>,
    pub hover_target: Option<Resolved>,
    pub typed_at: Option<[f64; 2]>,
}

/// Per-frame viewport and input snapshot shared between interaction and rendering.
pub(super) struct CanvasFrame {
    pub policy: patiocnc_core::workflow::CanvasPolicy,
    pub rect: Rect,
    pub sw: f64,
    pub sh: f64,
    pub zero: (f64, f64),
    pub view: View,
    pub hover_w: Option<[f64; 2]>,
    pub input: FrameInput,
    pub tol: f64,
    pub hover_ops: Vec<OperationId>,
    pub hover_op: Option<OperationId>,
}

impl App {
    pub(super) fn canvas_interact(
        &mut self,
        ctx: &egui::Context,
        resp: &Response,
        frame: &CanvasFrame,
    ) -> InteractOut {
        let app = self;
        let policy = frame.policy;
        let rect = frame.rect;
        let zero = frame.zero;
        let view = frame.view;
        let hover_w = frame.hover_w;
        let input = &frame.input;
        let pointer_w = input.pointer;
        let keys = input.keys;
        let shift = keys.shift;
        let cycle_pick = input.mods.alt || input.mods.ctrl;
        let tol = frame.tol;
        let mut clamp_hot: Option<usize> = None;
        let prim = PointerButton::Primary;
        // tab placement only makes sense for a manual-tab operation that still exists
        let editing_tabs = app.canvas.tab_edit.filter(|id| {
            app.doc
                .data()
                .ops
                .iter()
                .any(|o| o.id == *id && o.p.tabs && o.p.tab_pts.is_some())
        });
        if editing_tabs.is_none() {
            app.canvas.tab_edit = None;
        }
        if editing_tabs.is_some() {
            app.canvas.node_edit = None;
        }
        let editing_nodes = app
            .canvas
            .node_edit
            .filter(|&id| app.doc.data().loops.iter().any(|l| l.id.get() == id));
        if editing_nodes.is_none() {
            app.canvas.node_edit = None;
            app.canvas.node_drag = NodeDrag::None;
        }
        // the Array window is waiting for a click on the shape the copies should follow
        let picking_path = app.tools.array.open && app.tools.array.picking;
        if picking_path && resp.clicked_by(prim) {
            if let Some(h) = hover_w.and_then(|w| app.pick_shape(w, tol)) {
                app.tools.array.path = Some(h);
                app.tools.array.picking = false;
            }
        }
        let interaction_mode = if editing_tabs.is_some() || editing_nodes.is_some() || picking_path
        {
            None
        } else {
            Some(app.canvas.mode)
        };
        if let Some(op_id) = editing_tabs {
            tab_interaction(ctx, app, resp, &view, op_id, hover_w, pointer_w);
        }
        if let Some(li) = editing_nodes {
            node_interaction(ctx, app, resp, &view, li, hover_w, input, tol);
        }
        // a right-click (not a right-drag, which pans) is Esc; the line tool and tab placement have their own use of it, handled where they are
        // in the Select tool a right-click on a shape opens the menu of the selection (selecting the shape first if it is not selected)
        let on_shape = if resp.clicked_by(PointerButton::Secondary)
            && app.canvas.mode == Mode::Select
            && editing_tabs.is_none()
            && editing_nodes.is_none()
            && matches!(app.canvas.drag, Drag::None)
        {
            hover_w.and_then(|w| app.pick_shape(w, tol))
        } else {
            None
        };
        if let Some(h) = on_shape {
            if !app.doc.selection().contains(&h) {
                app.doc
                    .set_selection(app.text_siblings(h).into_iter().collect());
            }
            app.canvas.ctx_menu = resp.interact_pointer_pos();
        } else if resp.clicked_by(PointerButton::Secondary)
            && editing_tabs.is_none()
            && app.canvas.mode != Mode::Line
        {
            app.canvas.ctx_menu = None;
            app.ui.esc_request = true;
        }
        selection_menu(ctx, app);
        // the tool or its options changed in the middle of a drawing drag: drop it rather than make another shape
        if let Drag::Draw { kind, .. } = app.canvas.drag {
            if interaction_mode.is_none() || draw_kind(app) != Some(kind) {
                app.canvas.drag = Drag::None;
            }
        }
        match interaction_mode {
            None => {}
            Some(Mode::Select) => {
                if resp.drag_started_by(prim) {
                    // what the press takes (box-select with Shift, or the shape, clamp, model or backdrop under it) follows the keys held
                    // when the button went down; Shift pressed later constrains the drag that was taken
                    let shift = input
                        .drag_origin(ctx, &view)
                        .map_or(shift, |p| p.keys.shift);
                    let info = app.sel_info();
                    let sel_bb = info
                        .bbox
                        .filter(|_| info.handles_apply && policy.move_shapes);
                    let locked_sel = info.locked;
                    if let (Some(ps), Some(b), false, true) = (
                        ctx.input(|i| i.pointer.press_origin()),
                        sel_bb,
                        locked_sel,
                        app.canvas.rotate_mode,
                    ) {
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
                        } else if let Some(h) = hit_handle(&view, b, ps).filter(|h| h % 2 == 0) {
                            let _ = h;
                            let orig = app
                                .doc
                                .data()
                                .loops
                                .iter()
                                .filter(|l| app.doc.selection().contains(&l.id.get()))
                                .map(|l| (l.id.get(), l.clone()))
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
                    if let (Some(ps), Some(b), false, false) = (
                        ctx.input(|i| i.pointer.press_origin()),
                        sel_bb,
                        locked_sel,
                        app.canvas.rotate_mode,
                    ) {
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
                                    .filter(|l| app.doc.selection().contains(&l.id.get()))
                                    .map(|l| (l.id.get(), l.clone()))
                                    .collect(),
                            };
                        }
                    }
                    if let (Some(w), false) = (
                        ctx.input(|i| i.pointer.press_origin()).map(|p| view.s2w(p)),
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
                                        .contains(&b.0.get())
                                        .cmp(&app.doc.selection().contains(&a.0.get()))
                                })
                            })
                            .map(|(id, _)| id.get());
                        let hit = edge
                            .or_else(|| {
                                loops
                                    .iter()
                                    .find(|l| {
                                        app.doc.selection().contains(&l.id.get())
                                            && shapes::point_in_loop(l, w)
                                    })
                                    .map(|l| l.id.get())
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
                                if let Some(b) = patiocnc_core::parts::selection_bbox(
                                    app.doc.data(),
                                    app.doc.selection(),
                                ) {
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
                                && bd_press(
                                    app,
                                    &view,
                                    w,
                                    ctx.input(|i| i.pointer.press_origin()).unwrap_or_default(),
                                    shift,
                                ) => {}
                            None => {
                                let over_model = app
                                    .doc
                                    .data()
                                    .relief
                                    .as_ref()
                                    .filter(|_| !shift && policy.move_shapes)
                                    .filter(|r| {
                                        let (mw, mh) = r.size();
                                        w[0] >= r.x
                                            && w[0] <= r.x + mw
                                            && w[1] >= r.y
                                            && w[1] <= r.y + mh
                                    })
                                    .map(|r| [r.x, r.y]);
                                app.canvas.drag = match over_model {
                                    Some(orig) => Drag::Relief { start: w, orig },
                                    None => Drag::Box { start: w },
                                };
                            }
                        }
                    }
                }
                // the start marker of a profile's shape is grabbed before anything under it
                if resp.drag_started_by(prim) && policy.start_points {
                    if let Some(id) = ctx
                        .input(|i| i.pointer.press_origin())
                        .and_then(|p| crate::startpt::hit(app, &view, p))
                    {
                        app.canvas.drag = Drag::Start { id };
                    }
                }
                // a drag follows the pointer while it moves and once more where the button comes up (which can be a new position)
                let live = resp.dragged_by(prim) || resp.drag_stopped_by(prim);
                if live {
                    if let (Drag::Start { id }, Some(cur)) = (&app.canvas.drag, pointer_w) {
                        let id = *id;
                        let inst = crate::startpt::instance_of(app, id);
                        if crate::startpt::drag_to(&mut app.doc, id, inst, cur) {
                            app.after_doc_edit();
                        }
                    }
                }
                if live {
                    if let (
                        Drag::Resize {
                            handle,
                            start_bbox,
                            grab,
                            orig,
                        },
                        Some(cur),
                    ) = (&app.canvas.drag, pointer_w)
                    {
                        // Alt already scales about the centre here, so only Ctrl (Cmd) suspends the snapping
                        let (nb, hit) = resized_bbox(app, *handle, *start_bbox, *grab, cur, keys);
                        app.canvas.snap_hit.set(hit);
                        let (sb, orig) = (*start_bbox, orig.clone());
                        let sel = app.doc.selection().clone();
                        app.edit_continuous(None, |d| {
                            let orig_map: std::collections::HashMap<
                                u64,
                                &patiocnc_core::model::LoopData,
                            > = orig.iter().map(|(id, l)| (*id, l)).collect();
                            for s in &mut d.loops {
                                if let Some(l) = orig_map.get(&s.id.get()) {
                                    *s = (*l).clone();
                                }
                            }
                            let mut refs: Vec<&mut patiocnc_core::model::LoopData> = d
                                .loops
                                .iter_mut()
                                .filter(|l| sel.contains(&l.id.get()))
                                .collect();
                            shapes::fit_to_bbox(&mut refs, sb, nb);
                        });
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
                    ) = (&app.canvas.drag, pointer_w)
                    {
                        let (pivot, a0, orig, tabs0) = (*pivot, *a0, orig.clone(), tabs0.clone());
                        let mut deg =
                            ((cur[1] - pivot[1]).atan2(cur[0] - pivot[0]) - a0).to_degrees();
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
                        app.edit_continuous(None, |d| {
                            let orig_map: std::collections::HashMap<
                                u64,
                                &patiocnc_core::model::LoopData,
                            > = orig.iter().map(|(id, l)| (*id, l)).collect();
                            for s in &mut d.loops {
                                if let Some(l) = orig_map.get(&s.id.get()) {
                                    *s = (*l).clone();
                                }
                            }
                            shapes::rotate_selection(
                                &mut d.loops,
                                &mut d.ops,
                                &sel,
                                pivot,
                                deg,
                                &tabs0,
                            );
                        });
                        app.canvas.drag = Drag::Rotate {
                            pivot,
                            a0,
                            orig,
                            tabs0,
                            total: deg,
                        };
                    }
                    if let (Drag::Backdrop { start, orig }, Some(cur)) =
                        (&app.canvas.drag, pointer_w)
                    {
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
                            app.edit_continuous(None, |d| {
                                if let Some(b) = d.backdrop.as_mut() {
                                    b.x = t[0];
                                    b.y = t[1];
                                }
                            });
                        }
                    }
                    if let (Drag::BackdropSize { anchor, sx, sy }, Some(cur)) =
                        (&app.canvas.drag, pointer_w)
                    {
                        let (anchor, sx, sy) = (*anchor, *sx, *sy);
                        if let Some(aspect) = app.doc.data().backdrop.as_ref().map(|b| b.aspect) {
                            let (x, y, w, hit) =
                                backdrop_resize(app, anchor, sx, sy, aspect, cur, keys);
                            app.canvas.snap_hit.set(hit);
                            if app.doc.data().backdrop.as_ref().is_some_and(|b| {
                                (b.w - w).abs() > 1e-9
                                    || (b.x - x).abs() > 1e-9
                                    || (b.y - y).abs() > 1e-9
                            }) {
                                app.edit_continuous(None, |d| {
                                    if let Some(b) = d.backdrop.as_mut() {
                                        b.w = w;
                                        b.x = x;
                                        b.y = y;
                                    }
                                });
                            }
                        }
                    }
                    if let (Drag::Relief { start, orig }, Some(cur)) = (&app.canvas.drag, pointer_w)
                    {
                        let r = resolve_translation(app, *orig, *start, cur, keys);
                        app.canvas.snap_hit.set(r.hit);
                        let t = r.p;
                        let moved = app.doc.data().relief.as_ref().is_some_and(|r| {
                            (r.x - t[0]).abs() > 1e-9 || (r.y - t[1]).abs() > 1e-9
                        });
                        if moved {
                            app.edit_continuous(None, |d| {
                                if let Some(r) = d.relief.as_mut() {
                                    r.x = t[0];
                                    r.y = t[1];
                                }
                            });
                        }
                    }
                    if let (Drag::Clamp { idx, start, orig }, Some(cur)) =
                        (&app.canvas.drag, pointer_w)
                    {
                        let r = resolve_translation(app, *orig, *start, cur, keys);
                        app.canvas.snap_hit.set(r.hit);
                        let (idx, t) = (*idx, r.p);
                        let moved = app.doc.data().clamps.get(idx).is_some_and(|c| {
                            (c.x - t[0]).abs() > 1e-9 || (c.y - t[1]).abs() > 1e-9
                        });
                        if moved {
                            app.edit_continuous(None, |d| {
                                if let Some(c) = d.clamps.get_mut(idx) {
                                    c.x = t[0];
                                    c.y = t[1];
                                }
                            });
                        }
                    }
                    if let (Drag::Pivot { start, orig }, Some(cur)) = (&app.canvas.drag, pointer_w)
                    {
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
                    ) = (&app.canvas.drag, pointer_w)
                    {
                        let (start, anchor, applied) = (*start, *anchor, *applied);
                        let t = move_target(app, start, anchor, applied, cur, keys);
                        let desired = [t[0] - anchor[0], t[1] - anchor[1]];
                        let step = [desired[0] - applied[0], desired[1] - applied[1]];
                        if step[0].abs() > 1e-9 || step[1].abs() > 1e-9 {
                            let sel = app.doc.selection().clone();
                            let r = patiocnc_core::commands::drag_selection(
                                &mut app.doc,
                                &sel,
                                step[0],
                                step[1],
                            );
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
                if resp.drag_stopped_by(prim) {
                    if let (Drag::Box { start }, Some(end)) = (&app.canvas.drag, pointer_w) {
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
                        let boxed: Vec<u64> = d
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
                            .map(|l| l.id.get())
                            .collect();
                        app.doc.sel_mut().extend(boxed);
                        // placed Parts: whole instances, or in Operations their features
                        let insts = if policy.features {
                            patiocnc_core::parts::features_in_box(
                                app.doc.data(),
                                r,
                                end[0] < start[0],
                            )
                        } else {
                            patiocnc_core::parts::instances_in_box(
                                app.doc.data(),
                                r,
                                end[0] < start[0],
                            )
                        };
                        app.doc.sel_mut().extend(insts);
                        app.expand_text_selection();
                    }
                    app.canvas.drag = Drag::None;
                }
                // a double click on the start marker puts the start back to automatic (and does not open the point editor)
                let start_reset = resp.double_clicked_by(prim)
                    && resp
                        .interact_pointer_pos()
                        .and_then(|p| crate::startpt::hit(app, &view, p))
                        .map(|id| {
                            if crate::startpt::reset(&mut app.doc, id) {
                                app.after_doc_edit();
                            }
                        })
                        .is_some();
                if resp.double_clicked_by(prim) && !cycle_pick && !start_reset {
                    if let Some(h) = hover_w.and_then(|w| app.pick_shape(w, tol)) {
                        // a placed Part opens in the Part editor (Design)
                        if app.doc.data().instances.iter().any(|i| i.id.get() == h) {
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
                                .find(|l| l.id.get() == h)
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
                                    app.edit_text(g);
                                }
                                None => enter_node_edit(app, h),
                            }
                        }
                    }
                }
                if resp.clicked_by(prim) && (!resp.double_clicked() || cycle_pick) {
                    if let Some(w) = hover_w {
                        let hit = if cycle_pick {
                            let hits = patiocnc_core::selection::pick_stack(app.doc.data(), w, tol);
                            let next = app
                                .canvas
                                .pick_cycle
                                .as_ref()
                                .filter(|(at, prev, _)| {
                                    (at[0] - w[0]).hypot(at[1] - w[1]) <= tol && *prev == hits
                                })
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
                                patiocnc_core::parts::pick_feature(app.doc.data(), w, tol)
                                    .filter(|(s, _)| *s == h)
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
                                            shapes::bbox_many(app.doc.data().loops.iter().filter(
                                                |l| app.doc.selection().contains(&l.id.get()),
                                            ))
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
            }
            Some(Mode::Node) => {
                // nothing is being edited yet: clicking a shape starts editing its points
                if resp.clicked_by(prim) {
                    if let Some(h) = hover_w.and_then(|w| app.pick_shape(w, tol)) {
                        enter_node_edit(app, h);
                    }
                }
                if hover_w.is_some_and(|w| app.pick_shape(w, tol).is_some()) {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
            }
            Some(Mode::Measure) => {
                if resp.clicked_by(prim) {
                    if let Some(w) = pointer_w {
                        let q = measure_point(app, w, keys).p;
                        if app.canvas.measure.len() >= 2 {
                            app.canvas.measure.clear();
                        }
                        app.canvas.measure.push(q);
                    }
                }
                ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
            }
            Some(Mode::Trim) => {
                if resp.clicked_by(prim) {
                    if let Some(w) = hover_w {
                        if trim_click(
                            &mut app.doc,
                            app.canvas.shapes.trim_extend,
                            w,
                            8.0 / app.canvas.scale as f64,
                        ) {
                            app.after_doc_edit();
                        }
                    }
                }
            }
            Some(Mode::Text) => {
                if resp.clicked_by(prim)
                    && app.tools.text.open
                    && app.tools.text.flow == patiocnc_core::text::Flow::Shape
                {
                    // along a shape the click chooses the shape to follow (the place comes from the shape, not from the click)
                    if let Some(h) = hover_w.and_then(|w| app.pick_shape(w, tol)) {
                        if let Some(p) = crate::text::shape_path(app.doc.data(), h) {
                            app.doc.set_selection([h].into_iter().collect());
                            app.tools.text.path = p;
                        }
                    }
                } else if resp.clicked_by(prim) {
                    if let Some(w) = pointer_w {
                        app.tools.text.pos = Some(resolve_point(app, w, keys.free()).p);
                        app.tools.text.open = true;
                        app.tools.text.focus = true;
                    }
                }
            }
            Some(Mode::Point | Mode::Polygon | Mode::Rect | Mode::Ellipse) => {
                match draw_kind(app) {
                    // shapes drawn by dragging: bolt circle (centre to first hole), grid of points (corner to corner), polygon, circle,
                    // rectangle, ellipse. The anchor is snapped with the keys held when the button went down; the preview and the shape
                    // made on release are the same reading of the drag (`draw::evaluate`).
                    Some(kind) => {
                        if resp.drag_started_by(prim) {
                            if let Some(press) = input.drag_origin(ctx, &view) {
                                app.canvas.drag = Drag::Draw {
                                    start: draw_anchor(app, kind, press),
                                    kind,
                                };
                            }
                        }
                        if resp.drag_stopped_by(prim) {
                            if let (Drag::Draw { start, kind }, Some(cur)) =
                                (&app.canvas.drag, pointer_w)
                            {
                                let e = evaluate(app, *kind, *start, cur, keys);
                                commit_draw(app, e);
                            }
                            app.canvas.drag = Drag::None;
                        }
                    }
                    None => {
                        if resp.clicked_by(prim) {
                            if let Some(w) = pointer_w {
                                // points stay in the tool, so a row of holes is a row of clicks
                                let p = resolve_point(app, w, keys.free()).p;
                                let mut pt = [shapes::new_point(p, None)];
                                app.stamp_layer(&mut pt);
                                app.edit(None, |d| d.loops.extend(pt));
                                app.doc.sel_mut().clear();
                            }
                        }
                    }
                }
            }
            Some(Mode::Line) => {
                if resp.clicked_by(prim) {
                    if let Some(w) = pointer_w {
                        let (r, close) = line_point(app, &view, w, keys);
                        if close {
                            finish_poly(app, true);
                        } else {
                            if app.canvas.poly.last().is_none_or(|l| !same_point(*l, r.p)) {
                                app.canvas.poly.push(r.p);
                            }
                            if resp.double_clicked() {
                                finish_poly(app, false);
                            }
                        }
                    }
                }
                if resp.clicked_by(PointerButton::Secondary) {
                    if app.canvas.poly.len() >= 2 {
                        finish_poly(app, false);
                    } else if !app.canvas.poly.is_empty() {
                        app.canvas.poly.clear();
                    } else {
                        app.ui.esc_request = true;
                    }
                }
            }
        }
        // a drawing drag that egui no longer reports (the button came up outside, the window lost the pointer) makes nothing
        if matches!(app.canvas.drag, Drag::Draw { .. })
            && !resp.dragged()
            && !resp.drag_stopped()
            && app.canvas.press.is_none()
        {
            app.canvas.drag = Drag::None;
        }
        // the drawing drag, read once for the preview, the size readout, the marker and the coordinates
        let draw_eval = match (&app.canvas.drag, pointer_w) {
            (Drag::Draw { start, kind }, Some(cur)) => {
                Some(evaluate(app, *kind, *start, cur, keys))
            }
            _ => None,
        };
        // where a placing tool would put a point now (before any click or drag): marker, coordinates, typed values
        let hover_target = if matches!(app.canvas.drag, Drag::None)
            && editing_nodes.is_none()
            && editing_tabs.is_none()
            && !picking_path
        {
            hover_w.and_then(|w| hover_target(app, &view, w, keys))
        } else {
            None
        };
        if let Some(e) = &draw_eval {
            app.canvas.snap_hit.set(e.active.hit);
        }
        if let Some(t) = &hover_target {
            app.canvas.snap_hit.set(t.hit);
        }

        // typed values: a click on the drawing drops them, a number typed over it opens the panel
        if resp.clicked() || resp.drag_started() {
            app.canvas.dyn_in = None;
        }
        let typed_at = hover_target
            .map(|t| t.p)
            .or_else(|| pointer_w.map(|p| resolve_point(app, p, keys.free()).p));
        crate::dynin::drive(ctx, app, resp.hovered(), typed_at, zero, rect);

        if app.canvas.mode == Mode::Select && editing_tabs.is_none() && editing_nodes.is_none() {
            if let Drag::Resize { handle, .. } = &app.canvas.drag {
                ctx.set_cursor_icon(handle_cursor(*handle));
            } else if matches!(
                app.canvas.drag,
                Drag::Rotate { .. }
                    | Drag::Pivot { .. }
                    | Drag::Relief { .. }
                    | Drag::Backdrop { .. }
            ) {
                ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
            } else if matches!(app.canvas.drag, Drag::BackdropSize { .. }) {
                ctx.set_cursor_icon(egui::CursorIcon::ResizeNeSw);
            } else if matches!(app.canvas.drag, Drag::Move { .. }) {
                ctx.set_cursor_icon(egui::CursorIcon::AllScroll);
            } else if let Drag::Clamp { idx, .. } = &app.canvas.drag {
                clamp_hot = Some(*idx);
                ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
            } else if matches!(app.canvas.drag, Drag::None)
                && resp.hovered()
                && policy.clamps
                && hover_w.and_then(|w| clamp_at(app, w, tol)).is_some()
            {
                clamp_hot = hover_w.and_then(|w| clamp_at(app, w, tol));
                ctx.set_cursor_icon(egui::CursorIcon::Grab);
            } else if matches!(app.canvas.drag, Drag::None) {
                let info = app.sel_info();
                let sel_bb = info
                    .bbox
                    .filter(|_| info.handles_apply && policy.move_shapes);
                let mut on_handle = false;
                if let (Some(ps), Some(b)) = (ctx.input(|i| i.pointer.latest_pos()), sel_bb) {
                    if app.canvas.rotate_mode {
                        let pivot = app
                            .canvas
                            .rot_pivot
                            .unwrap_or([(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0]);
                        if view.w2s(pivot).distance(ps) <= 10.0
                            || hit_handle(&view, b, ps).is_some_and(|h| h % 2 == 0)
                        {
                            ctx.set_cursor_icon(egui::CursorIcon::Grab);
                        }
                    } else if let Some(h) = hit_handle(&view, b, ps) {
                        ctx.set_cursor_icon(handle_cursor(h));
                        on_handle = true;
                    }
                    if app.canvas.rotate_mode
                        && (view
                            .w2s(
                                app.canvas
                                    .rot_pivot
                                    .unwrap_or([(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0]),
                            )
                            .distance(ps)
                            <= 10.0
                            || hit_handle(&view, b, ps).is_some_and(|h| h % 2 == 0))
                    {
                        on_handle = true;
                    }
                }
                // over a selected shape (its outline, or its inside): the four-way move cursor; unselected shapes keep the arrow
                if !on_handle && resp.hovered() {
                    if let Some(w) = hover_w {
                        let loops = &app.doc.data().loops;
                        let edge = loops
                            .iter()
                            .map(|l| (l.id, shapes::dist_to_loop(l, w)))
                            .filter(|(_, d)| *d <= tol)
                            .min_by(|a, b| a.1.total_cmp(&b.1))
                            .map(|(id, _)| id);
                        let hit = edge.or_else(|| {
                            loops
                                .iter()
                                .find(|l| {
                                    app.doc.selection().contains(&l.id.get())
                                        && shapes::point_in_loop(l, w)
                                })
                                .map(|l| l.id)
                        });
                        if hit.is_some_and(|h| {
                            app.doc.selection().contains(&h.get()) && !app.loop_locked(h.get())
                        }) {
                            ctx.set_cursor_icon(egui::CursorIcon::AllScroll);
                        }
                    }
                }
            }
        }
        InteractOut {
            editing_tabs,
            editing_nodes,
            clamp_hot,
            draw_eval,
            hover_target,
            typed_at,
        }
    }
}
