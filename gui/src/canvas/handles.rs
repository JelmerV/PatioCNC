//! Resize and rotate handles of the selection, and the selection bar.
use super::*;
use patiocnc_core::i18n::tr;

/// In rotate mode: a small field above the selection to turn it by a typed angle (counter-clockwise is positive).
/// While a corner is being dragged it shows the angle turned so far.
pub(super) fn rotate_popup(ctx: &egui::Context, app: &mut App, rect: Rect) {
    if !app.canvas.rotate_mode || app.canvas.mode != Mode::Select || app.doc.selection().is_empty()
    {
        return;
    }
    let info = app.sel_info();
    if info.locked {
        return;
    }
    let Some(b) = info.bbox else { return };
    let view = View {
        scale: app.canvas.scale,
        offset: app.canvas.offset,
        origin: rect.min,
    };
    let top = view.w2s([(b[0] + b[2]) / 2.0, b[3]]);
    let live = if let Drag::Rotate { total, .. } = &app.canvas.drag {
        Some(*total)
    } else {
        None
    };
    let mut v = live.unwrap_or(0.0);
    let mut delta: Option<f64> = None;
    let mut typed = false;
    let pos = Pos2::new(
        (top.x - 62.0).clamp(
            rect.min.x + RULER + 4.0,
            (rect.max.x - 130.0).max(rect.min.x + RULER + 4.0),
        ),
        (top.y - 52.0).max(rect.min.y + RULER + 4.0),
    );
    egui::Area::new(egui::Id::unique("rotate_popup")).order(egui::Order::Middle).fixed_pos(pos).show(ctx, |ui| {
        crate::theme::components::floating_bar(ui).inner_margin(egui::Margin::symmetric(8, 4)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.label(tr("Rotate"));
                ui.add_space(4.0); // as far from its field as the labels in the selection bar
                let r = crate::widgets::num_kind(ui, [54.0, 24.0], &mut v, -360.0, 360.0, 0.5, 1, "", crate::widgets::NumberKind::Angle)
                    .on_hover_text(tr("Turn the selection by this many degrees about the centre mark (counter-clockwise is positive). Drag a corner handle to turn it with the mouse; hold Shift to turn in steps of 15°."));
                if r.changed() && live.is_none() && v != 0.0 { delta = Some(v); typed = !r.dragged(); }
                ui.weak("°");
            });
        });
    });
    if let Some(deg) = delta {
        let pivot = app
            .canvas
            .rot_pivot
            .unwrap_or([(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0]);
        let sel = app.doc.selection().clone();
        app.edit_continuous(None, |d| {
            let tabs0 = shapes::tab_positions(&d.loops, &d.ops, &sel);
            shapes::rotate_selection(&mut d.loops, &mut d.ops, &sel, pivot, deg, &tabs0);
        });
        app.canvas.rot_pivot = Some(pivot);
        // a typed angle finishes the turn (Enter), like a dialog's OK: back to the normal handles. Dragging the number keeps going.
        if typed {
            app.canvas.rotate_mode = false;
            app.canvas.rot_pivot = None;
        }
    }
}

// ------------------------------------------------------------------- resize handles

/// World position of handle `h` on bounding box `b = [x0, y0, x1, y1]`
/// (0 top-left, 1 top, 2 top-right, 3 right, 4 bottom-right, 5 bottom, 6 bottom-left, 7 left).
pub(super) fn handle_world(b: [f64; 4], h: usize) -> [f64; 2] {
    let (cx, cy) = ((b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0);
    match h {
        0 => [b[0], b[3]],
        1 => [cx, b[3]],
        2 => [b[2], b[3]],
        3 => [b[2], cy],
        4 => [b[2], b[1]],
        5 => [cx, b[1]],
        6 => [b[0], b[1]],
        _ => [b[0], cy],
    }
}

/// Handles are drawn 4 px outside the selection box so they don't cover the shapes.
pub(super) fn handle_screen(view: &View, b: [f64; 4], h: usize) -> Pos2 {
    let p = view.w2s(handle_world(b, h));
    let dx = match h {
        0 | 6 | 7 => -4.0,
        2..=4 => 4.0,
        _ => 0.0,
    };
    let dy = match h {
        0..=2 => -4.0,
        4..=6 => 4.0,
        _ => 0.0,
    };
    p + Vec2::new(dx, dy)
}

pub(super) fn hit_handle(view: &View, b: [f64; 4], pos: Pos2) -> Option<usize> {
    (0..8).find(|&h| handle_screen(view, b, h).distance(pos) <= 9.0)
}

pub(super) fn handle_cursor(h: usize) -> egui::CursorIcon {
    match h {
        0 | 4 => egui::CursorIcon::ResizeNwSe,
        2 | 6 => egui::CursorIcon::ResizeNeSw,
        1 | 5 => egui::CursorIcon::ResizeVertical,
        _ => egui::CursorIcon::ResizeHorizontal,
    }
}

/// New bounding box while dragging handle `handle`. Shift keeps the aspect ratio (corners),
/// Alt scales symmetrically about the centre; the moving edge snaps to the grid unless `free` (Ctrl or Cmd held).
#[allow(clippy::too_many_arguments)] // the drag state and the three modifier keys
#[cfg(test)]
pub(super) fn resized_bbox_keys(
    app: &App,
    handle: usize,
    sb: [f64; 4],
    grab: [f64; 2],
    cur: [f64; 2],
    shift: bool,
    alt: bool,
    free: bool,
) -> [f64; 4] {
    resize_box(app, handle, sb, grab, cur, shift, alt, free).0
}

/// The resize of the selection with the keys of the frame (`Policy::CentreBox`: Alt resizes from the centre and keeps snapping, Ctrl
/// suspends it), and the object snap point the dragged handle ends on, if it really ends on it (a constrained handle that missed the
/// point it was snapped towards claims nothing).
pub(super) fn resized_bbox(
    app: &App,
    handle: usize,
    sb: [f64; 4],
    grab: [f64; 2],
    cur: [f64; 2],
    keys: snap::Keys,
) -> ([f64; 4], Option<crate::osnap::Hit>) {
    resize_box(
        app,
        handle,
        sb,
        grab,
        cur,
        keys.shift,
        keys.alt,
        keys.bypass(snap::Policy::CentreBox),
    )
}

#[allow(clippy::too_many_arguments)] // the drag state and the three modifier keys
fn resize_box(
    app: &App,
    handle: usize,
    sb: [f64; 4],
    grab: [f64; 2],
    cur: [f64; 2],
    shift: bool,
    alt: bool,
    free: bool,
) -> ([f64; 4], Option<crate::osnap::Hit>) {
    let (mx0, mx1) = (matches!(handle, 0 | 6 | 7), matches!(handle, 2..=4));
    let (my0, my1) = (matches!(handle, 4..=6), matches!(handle, 0..=2));
    let p = [cur[0] + grab[0], cur[1] + grab[1]];
    let r = snap::resolve_point(app, p, free);
    let p = r.p;
    let (cx, cy) = ((sb[0] + sb[2]) / 2.0, (sb[1] + sb[3]) / 2.0);
    let (ow, oh) = (sb[2] - sb[0], sb[3] - sb[1]);
    let mut n = sb;
    if mx0 {
        n[0] = p[0];
    }
    if mx1 {
        n[2] = p[0];
    }
    if my0 {
        n[1] = p[1];
    }
    if my1 {
        n[3] = p[1];
    }
    if alt {
        if mx0 || mx1 {
            let h = (p[0] - cx).abs();
            n[0] = cx - h;
            n[2] = cx + h;
        }
        if my0 || my1 {
            let h = (p[1] - cy).abs();
            n[1] = cy - h;
            n[3] = cy + h;
        }
    }
    if shift && matches!(handle, 0 | 2 | 4 | 6) && ow > 1e-9 && oh > 1e-9 {
        let s = ((n[2] - n[0]) / ow).abs().max(((n[3] - n[1]) / oh).abs());
        let (nw, nh) = (ow * s, oh * s);
        if alt {
            n = [cx - nw / 2.0, cy - nh / 2.0, cx + nw / 2.0, cy + nh / 2.0];
        } else {
            let fx = if mx0 { sb[2] } else { sb[0] };
            let fy = if my0 { sb[3] } else { sb[1] };
            n[0] = if mx0 { fx - nw } else { fx };
            n[2] = if mx0 { fx } else { fx + nw };
            n[1] = if my0 { fy - nh } else { fy };
            n[3] = if my0 { fy } else { fy + nh };
        }
    }
    // a degenerate axis (a straight horizontal or vertical line) can't be scaled
    if ow <= 1e-6 {
        n[0] = sb[0];
        n[2] = sb[2];
    }
    if oh <= 1e-6 {
        n[1] = sb[1];
        n[3] = sb[3];
    }
    // never flip or collapse
    if ow > 1e-6 && n[2] - n[0] < 0.01 {
        let m = (n[0] + n[2]) / 2.0;
        n[0] = m - 0.005;
        n[2] = m + 0.005;
    }
    if oh > 1e-6 && n[3] - n[1] < 0.01 {
        let m = (n[1] + n[3]) / 2.0;
        n[1] = m - 0.005;
        n[3] = m + 0.005;
    }
    let hit = r
        .hit
        .filter(|h| snap::same_point(handle_world(n, handle), h.p));
    (n, hit)
}

/// The X/Y/W/H fields of the selection bar: wider than the 66 of a stock length field and closer to their labels and to each other, so
/// that a long inch value (`1 63/64`, `10.1875`) reads at its full size; the smaller gaps give back part of the extra width.
const SEL_FIELD: [f32; 2] = [74.0, 26.0];
const SEL_LABEL_GAP: f32 = 2.0;
const SEL_FIELD_GAP: f32 = 6.0;

/// Position and size of the selected shapes, as a small bar over the canvas.
pub(super) fn selection_bar(ctx: &egui::Context, app: &mut App, rect: Rect) {
    if app.doc.selection().is_empty() || app.canvas.mode != Mode::Select {
        return;
    }
    let mut info = app.sel_info();
    if info.valid_sel_count != app.doc.selection().len() {
        // every id that still exists stays: shapes, placed instances and the features of Parts
        let live = patiocnc_core::ids::all_ids(app.doc.data());
        app.doc
            .sel_mut()
            .retain(|id| live.contains(&patiocnc_core::ids::ObjectId::from_wire(*id)));
        if app.doc.selection().is_empty() {
            return;
        }
        info = app.sel_info();
    }
    let n = app.doc.selection().len();
    let Some(b) = info.bbox else { return };
    let locked = info.locked;
    // the widgets draw from the project and say what they would change; the change is one continuous edit below
    let d = app.doc.data();
    // X and Y are relative to the XY zero, like the rulers and the pointer readout
    let (zx, zy) = d.stock.work_zero_xy();
    let anchor = app.canvas.selection_anchor;
    let point = patiocnc_core::selection::anchor_position(b, anchor);
    let (mut x, mut y, mut w, mut h) = (point[0] - zx, point[1] - zy, b[2] - b[0], b[3] - b[1]);
    let mut geom = false;
    let mut navigate = None;
    let mut new_name: Option<(Vec<u64>, String)> = None;
    let mut action = None;
    let _ = n;
    let _bar = egui::Area::new(egui::Id::unique("selbar")).order(egui::Order::Middle).fixed_pos(rect.min + Vec2::new(10.0, 66.0 + app.canvas.palette_extra)).show(ctx, |ui| {
        crate::theme::components::floating_bar(ui).inner_margin(egui::Margin::symmetric(8, 5)).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                crate::widgets::anchor_picker(ui, &mut app.canvas.selection_anchor);
                let field = |ui: &mut Ui, label: &str, v: &mut f64, lo: f64, hi: f64| -> bool {
                    ui.label(label);
                    ui.add_space(SEL_LABEL_GAP); // close to its field: the fields are wide enough to read while the row stays compact
                    crate::widgets::why_ui(ui.add_enabled_ui(!locked, |ui| crate::widgets::len(ui, SEL_FIELD, v, lo, hi, 0.25, 2, "").changed()), locked.then(|| tr("The selection is locked: unlock it in the object list, its layer or its imported drawing"))).inner
                };
                geom |= field(ui, "X", &mut x, -100000.0, 100000.0);
                ui.add_space(SEL_FIELD_GAP);
                geom |= field(ui, "Y", &mut y, -100000.0, 100000.0);
                ui.add_space(SEL_FIELD_GAP);
                let wc = field(ui, "W", &mut w, 0.01, 100000.0);
                if wc && app.canvas.selection_aspect_lock && b[2] - b[0] > 1e-9 { h = w * (b[3] - b[1]) / (b[2] - b[0]); }
                geom |= wc;
                ui.add_space(SEL_FIELD_GAP);
                let hc = field(ui, "H", &mut h, 0.01, 100000.0);
                if hc && app.canvas.selection_aspect_lock && b[3] - b[1] > 1e-9 { w = h * (b[2] - b[0]) / (b[3] - b[1]); }
                geom |= hc;
                if crate::icons::small_toggle_button(ui, Icon::Lock, app.canvas.selection_aspect_lock, if app.canvas.selection_aspect_lock { tr("Unlock aspect ratio: change width and height independently") } else { tr("Lock aspect ratio: changing width or height keeps the selection's proportions") }).clicked() { app.canvas.selection_aspect_lock = !app.canvas.selection_aspect_lock; }
                ui.weak(crate::widgets::len_unit(ui));
            });
            // one object selected: its name, typed here or in the object list
            if let Some((unit, fallback)) = &info.single_unit {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.weak(tr("Name"));
                    let mut name = unit.first().and_then(|&id| d.loops.iter().find(|l| l.id.get() == id)).map(|l| l.name.clone()).unwrap_or_default();
                    let r = crate::theme::components::field(ui, egui::TextEdit::singleline(&mut name).hint_text(fallback.as_str()).desired_width(180.0))
                        .on_hover_text(tr("A name for this object, such as Outer edge or Mounting holes: the object list and the history use it"));
                    if r.changed() { new_name = Some((unit.clone(), name)); }
                });
            }
            let usage=crate::usedby::row(ui,d,app.doc.selection());action=usage.action;navigate=usage.navigate;
        });
    });
    app.canvas.bars_bottom = app.canvas.bars_bottom.max(_bar.response.rect.bottom());
    if let Some(id) = navigate {
        app.ui.show_operations();
        app.ui.collapsed.remove(&id);
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique("op_scroll_target"), id));
    }
    if locked {
        geom = false;
    }
    if geom || new_name.is_some() || action.is_some() {
        let sel = app.doc.selection().clone();
        app.edit_continuous(None, |d| {
            if geom {
                let mut refs: Vec<&mut patiocnc_core::model::LoopData> = d
                    .loops
                    .iter_mut()
                    .filter(|l| sel.contains(&l.id.get()))
                    .collect();
                shapes::fit_to_bbox(
                    &mut refs,
                    b,
                    patiocnc_core::selection::bbox_from_anchor(
                        [x + zx, y + zy],
                        [w.max(0.01), h.max(0.01)],
                        anchor,
                    ),
                );
            }
            if let Some((unit, name)) = &new_name {
                patiocnc_core::objects::set_name(d, unit, name);
            }
            if let Some(a) = action {
                crate::usedby::apply(d, &sel, a);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::draw::move_target;

    fn app() -> App {
        let mut a = App::new(None);
        a.canvas.snap.snap_on = true;
        a.canvas.snap.snap_mm = 1.0;
        a
    }
    fn close(a: [f64; 4], b: [f64; 4]) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6)
    }

    #[test]
    fn a_dragged_selection_snaps_its_key_points_to_other_shapes() {
        let mut a = app();
        a.canvas.snap.snap_on = false;
        a.canvas.snap.tol_mm = 1.0;
        a.edit(None, |d| {
            d.loops = vec![
                shapes::new_rect([100.0, 100.0], [140.0, 120.0], 0.0, None),
                shapes::new_rect([10.0, 10.0], [30.0, 20.0], 0.0, None), // the one being moved
            ]
        });
        a.edit(None, |d| {
            d.loops[0].id = patiocnc_core::ids::ObjectId::from_wire(1);
        });
        a.edit(None, |d| {
            d.loops[1].id = patiocnc_core::ids::ObjectId::from_wire(2);
        });
        a.doc.set_selection([2u64].into_iter().collect());
        a.canvas.snap.skip = vec![1];
        // drag so that its upper-right corner (30,20) lands 0.4 mm from the other's lower-left corner (100,100)
        let t = move_target(
            &a,
            [0.0, 0.0],
            [10.0, 10.0],
            [0.0, 0.0],
            [70.3, 80.4],
            snap::Keys::default(),
        );
        // the box (20 x 10) must end with its upper right on (100,100): lower left at (80,90)
        assert!(
            (t[0] - 80.0).abs() < 1e-9 && (t[1] - 90.0).abs() < 1e-9,
            "{t:?}"
        );
        assert_eq!(
            a.canvas.snap_hit.get().map(|h| h.kind),
            Some(crate::osnap::Kind::Corner)
        );
        // far from everything: plain drag
        let t = move_target(
            &a,
            [0.0, 0.0],
            [10.0, 10.0],
            [0.0, 0.0],
            [40.0, 30.0],
            snap::Keys::default(),
        );
        assert!(
            (t[0] - 50.0).abs() < 1e-9 && (t[1] - 40.0).abs() < 1e-9,
            "{t:?}"
        );
        assert!(a.canvas.snap_hit.get().is_none());
    }

    #[test]
    fn shift_constrains_a_move_and_alt_or_ctrl_suspends_snapping() {
        let mut a = app();
        a.canvas.snap.tol_mm = 1.0;
        a.edit(None, |d| {
            d.loops = vec![
                shapes::new_rect([100.0, 100.0], [140.0, 120.0], 0.0, None),
                shapes::new_rect([10.0, 10.0], [30.0, 20.0], 0.0, None),
            ]
        });
        let moving = a.doc.data().loops[1].id;
        a.doc.set_selection([moving.get()].into_iter().collect());
        a.canvas.snap.skip = vec![1];
        let shift = snap::Keys {
            shift: true,
            ..Default::default()
        };
        let free = snap::Keys {
            alt: true,
            ..Default::default()
        };
        // mostly sideways: only X changes, and X still follows the 1 mm grid
        let t = move_target(&a, [0.0, 0.0], [10.0, 10.0], [0.0, 0.0], [40.3, 7.0], shift);
        assert!(
            (t[0] - 50.0).abs() < 1e-9 && (t[1] - 10.0).abs() < 1e-9,
            "{t:?}"
        );
        // mostly up
        let t = move_target(
            &a,
            [0.0, 0.0],
            [10.0, 10.0],
            [0.0, 0.0],
            [-3.0, 25.6],
            shift,
        );
        assert!(
            (t[0] - 10.0).abs() < 1e-9 && (t[1] - 36.0).abs() < 1e-9,
            "{t:?}"
        );
        // a diagonal: both move by the same amount
        let t = move_target(
            &a,
            [0.0, 0.0],
            [10.0, 10.0],
            [0.0, 0.0],
            [20.0, 18.0],
            shift,
        );
        assert!(
            (t[0] - t[1]).abs() < 1e-9 && (t[0] - 29.0).abs() < 1e-9,
            "{t:?}"
        );
        // the same drag that snapped corner to corner above (70.3, 80.4) moves exactly with the pointer when snapping is held off
        let t = move_target(&a, [0.0, 0.0], [10.0, 10.0], [0.0, 0.0], [70.3, 80.4], free);
        assert!(
            (t[0] - 80.3).abs() < 1e-9 && (t[1] - 90.4).abs() < 1e-9,
            "{t:?}"
        );
        assert!(a.canvas.snap_hit.get().is_none());
        // both: a straight line, off the grid
        let t = move_target(
            &a,
            [0.0, 0.0],
            [10.0, 10.0],
            [0.0, 0.0],
            [40.3, 7.0],
            snap::Keys {
                shift: true,
                ctrl: true,
                ..Default::default()
            },
        );
        assert!(
            (t[0] - 50.3).abs() < 1e-9 && (t[1] - 10.0).abs() < 1e-9,
            "{t:?}"
        );
    }

    #[test]
    fn ctrl_resizes_off_the_grid() {
        let n = resized_bbox_keys(
            &app(),
            3,
            [0.0, 0.0, 100.0, 50.0],
            [0.0, 0.0],
            [130.4, 0.0],
            false,
            false,
            true,
        );
        assert!(close(n, [0.0, 0.0, 130.4, 50.0]), "{n:?}");
    }

    #[test]
    fn a_resize_claims_the_snap_point_only_when_the_handle_reaches_it() {
        let mut a = app();
        a.canvas.snap.osnap_on = true;
        a.canvas.snap.tol_mm = 1.0;
        a.edit(None, |d| {
            d.loops = vec![shapes::new_point([150.3, -19.7], None)]
        });
        // a free corner lands on the drill point: the marker is true
        let (n, hit) = resized_bbox(
            &a,
            4,
            [0.0, 0.0, 100.0, 50.0],
            [0.0, 0.0],
            [150.0, -20.0],
            snap::Keys::default(),
        );
        assert!(
            close(n, [0.0, -19.7, 150.3, 50.0]) && hit.is_some(),
            "{n:?}"
        );
        // Shift keeps the proportions: the corner misses the point, so no marker
        let (_, hit) = resized_bbox(
            &a,
            4,
            [0.0, 0.0, 100.0, 50.0],
            [0.0, 0.0],
            [150.0, -20.0],
            snap::Keys {
                shift: true,
                ..Default::default()
            },
        );
        assert!(hit.is_none());
        // an edge handle uses only one coordinate of the point
        let (_, hit) = resized_bbox(
            &a,
            3,
            [0.0, 0.0, 100.0, 50.0],
            [0.0, 0.0],
            [150.0, -20.0],
            snap::Keys::default(),
        );
        assert!(hit.is_none());
        // Alt resizes from the centre and keeps snapping; Ctrl (also with Alt) suspends it
        let (_, hit) = resized_bbox(
            &a,
            4,
            [0.0, 0.0, 100.0, 50.0],
            [0.0, 0.0],
            [150.0, -20.0],
            snap::Keys {
                alt: true,
                ..Default::default()
            },
        );
        assert!(hit.is_some());
        let (n, hit) = resized_bbox(
            &a,
            4,
            [0.0, 0.0, 100.0, 50.0],
            [0.0, 0.0],
            [150.0, -20.0],
            snap::Keys {
                alt: true,
                ctrl: true,
                ..Default::default()
            },
        );
        assert!(
            hit.is_none() && close(n, [-50.0, -20.0, 150.0, 70.0]),
            "{n:?}"
        );
    }

    #[test]
    fn drag_corner_free() {
        let n = resized_bbox_keys(
            &app(),
            4,
            [0.0, 0.0, 100.0, 50.0],
            [0.0, 0.0],
            [150.2, -19.9],
            false,
            false,
            false,
        );
        assert!(close(n, [0.0, -20.0, 150.0, 50.0]), "{n:?}"); // bottom-right: the bottom edge moves down
    }

    #[test]
    fn drag_corner_proportional() {
        let n = resized_bbox_keys(
            &app(),
            4,
            [0.0, 0.0, 100.0, 50.0],
            [0.0, 0.0],
            [150.0, -30.0],
            true,
            false,
            false,
        );
        assert!(close(n, [0.0, -30.0, 160.0, 50.0]), "{n:?}"); // ratio 2:1 kept, larger scale wins
        let n = resized_bbox_keys(
            &app(),
            0,
            [0.0, 0.0, 100.0, 50.0],
            [0.0, 0.0],
            [-50.0, 100.0],
            true,
            false,
            false,
        );
        assert!(close(n, [-100.0, 0.0, 100.0, 100.0]), "{n:?}"); // top-left moves, bottom-right fixed
    }

    #[test]
    fn drag_from_centre() {
        let n = resized_bbox_keys(
            &app(),
            4,
            [0.0, 0.0, 100.0, 50.0],
            [0.0, 0.0],
            [150.0, 70.0],
            false,
            true,
            false,
        );
        assert!(close(n, [-50.0, -20.0, 150.0, 70.0]), "{n:?}");
    }

    #[test]
    fn edge_handles_move_one_axis_and_never_flip() {
        let n = resized_bbox_keys(
            &app(),
            3,
            [0.0, 0.0, 100.0, 50.0],
            [0.0, 0.0],
            [130.0, 999.0],
            false,
            false,
            false,
        );
        assert!(close(n, [0.0, 0.0, 130.0, 50.0]), "{n:?}");
        let n = resized_bbox_keys(
            &app(),
            7,
            [0.0, 0.0, 100.0, 50.0],
            [0.0, 0.0],
            [120.0, 0.0],
            false,
            false,
            false,
        );
        assert!(n[2] - n[0] >= 0.0099 && n[0] < n[2], "{n:?}");
    }

    #[test]
    fn grab_offset_prevents_jump_and_degenerate_axes_stay() {
        // handle sits 4 px outside the box: pressing 3 mm beyond the edge must not shift it
        let n = resized_bbox_keys(
            &app(),
            3,
            [0.0, 0.0, 100.0, 50.0],
            [-3.0, 0.0],
            [103.0, 0.0],
            false,
            false,
            false,
        );
        assert!(close(n, [0.0, 0.0, 100.0, 50.0]), "{n:?}");
        let n = resized_bbox_keys(
            &app(),
            4,
            [0.0, 10.0, 100.0, 10.0],
            [0.0, 0.0],
            [150.0, 40.0],
            false,
            false,
            false,
        );
        assert!(close(n, [0.0, 10.0, 150.0, 10.0]), "{n:?}"); // a horizontal line keeps its height
    }
}

#[cfg(test)]
mod aspect_field_tests {
    use super::*;
    #[test]
    fn locked_width_and_height_fields_preserve_the_selection_ratio() {
        for (label, anchor) in [("W", 0), ("H", 0), ("W", 4), ("H", 4), ("W", 8), ("H", 8)] {
            let ctx = egui::Context::default();
            let mut a = App::new(None);
            a.edit(None, |d| {
                d.loops = vec![shapes::new_rect([10.0, 20.0], [50.0, 40.0], 0.0, None)];
            });
            let first = a.doc.data().loops[0].id;
            a.doc.set_selection([first.get()].into_iter().collect());
            a.canvas.selection_aspect_lock = true;
            a.canvas.selection_anchor = anchor;
            let mut point = None;
            for n in 0..6 {
                let events = if n >= 4 {
                    vec![
                        egui::Event::PointerMoved(point.unwrap()),
                        egui::Event::PointerButton {
                            pos: point.unwrap(),
                            button: PointerButton::Primary,
                            pressed: n == 4,
                            modifiers: Modifiers::NONE,
                        },
                    ]
                } else {
                    vec![]
                };
                let out = crate::headless::run_pass(
                    &ctx,
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            Pos2::ZERO,
                            Vec2::new(1000.0, 800.0),
                        )),
                        time: Some(n as f64 * 0.1),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        selection_bar(
                            ctx,
                            &mut a,
                            Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 800.0)),
                        );
                    },
                );
                for shape in out.shapes {
                    if let egui::Shape::Text(t) = shape.shape {
                        if t.galley.text() == label {
                            // the label, the bar's 4 px item spacing and SEL_LABEL_GAP, then near the right of the field: its up arrow
                            point = Some(
                                t.pos
                                    + Vec2::new(
                                        t.galley.size().x + 4.0 + SEL_LABEL_GAP + SEL_FIELD[0]
                                            - 8.0,
                                        4.0,
                                    ),
                            );
                        }
                    }
                }
            }
            let b = shapes::bbox(&a.doc.data().loops[0]).unwrap();
            assert_eq!(
                patiocnc_core::selection::anchor_position(b, anchor),
                patiocnc_core::selection::anchor_position([10.0, 20.0, 50.0, 40.0], anchor)
            );
            assert!(
                (b[2] - b[0]) > 40.0,
                "{label}: arrow must resize the shape: {b:?}"
            );
            assert!(((b[2] - b[0]) / (b[3] - b[1]) - 2.0).abs() < 0.001, "{b:?}");
        }
    }
}

#[cfg(test)]
mod numeric_cancel_tests {
    use super::*;
    #[test]
    fn selection_bar_escape_keeps_selection_and_restores_geometry() {
        let ctx = egui::Context::default();
        let mut app = App::new(None);
        app.edit(None, |d| {
            d.loops = vec![shapes::new_rect([20.0, 20.0], [80.0, 60.0], 0.0, None)]
        });
        let first = app.doc.data().loops[0].id;
        app.doc.sel_mut().insert(first.get());
        let mut point = None;
        let mut time = 0.0;
        let mut frame = |events| {
            time += 0.1;
            let out = crate::headless::run_pass(
                &ctx,
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 800.0))),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    crate::canvas::handle_keys(ctx, &mut app);
                    selection_bar(
                        ctx,
                        &mut app,
                        Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 800.0)),
                    );
                },
            );
            for s in out.shapes {
                if let egui::Shape::Text(t) = s.shape {
                    if t.galley.text() == "X" {
                        point = Some(t.pos + Vec2::new(40.0, 8.0));
                    }
                }
            }
            point
        };
        for _ in 0..4 {
            frame(vec![]);
        }
        let p = frame(vec![]).unwrap();
        for pressed in [true, false] {
            frame(vec![
                egui::Event::PointerMoved(p),
                egui::Event::PointerButton {
                    pos: p,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]);
        }
        for _ in 0..3 {
            frame(vec![]);
        }
        frame(vec![egui::Event::Text("(80-2*6)/3".into())]);
        for key in [egui::Key::ArrowUp, egui::Key::Escape] {
            frame(vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }]);
        }
        assert_eq!(app.doc.selection().len(), 1);
        assert_eq!(
            shapes::bbox(&app.doc.data().loops[0]).unwrap(),
            [20.0, 20.0, 80.0, 60.0]
        );
    }
}
