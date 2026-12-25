//! Resize and rotate handles of the selection.
use super::*;
use patiocnc_core::i18n::tr;
#[cfg(test)]
use patiocnc_core::ids::ObjectId;

/// Show the live turn in the context row, or accept a typed angle about the pivot.
pub(super) fn rotate_field(ui: &mut Ui, app: &mut App) {
    if !app.canvas.rotate_mode || app.canvas.mode != Mode::Select || app.doc.selection().is_empty()
    {
        return;
    }
    let info = app.sel_info();
    if info.fixed.is_some() {
        return;
    }
    let Some(b) = info.bbox else { return };
    let live = if let Drag::Rotate { total, .. } = &app.canvas.drag {
        Some(*total)
    } else {
        None
    };
    let mut v = live.unwrap_or(0.0);
    let mut delta: Option<f64> = None;
    let mut typed = false;
    ui.spacing_mut().item_spacing.x = 4.0;
    ui.label(tr("Rotate"));
    ui.add_space(4.0);
    let r = crate::widgets::num_kind(ui, [54.0, 24.0], &mut v, -360.0, 360.0, 0.5, 1, "", crate::widgets::NumberKind::Angle)
                    .on_hover_text(tr("Turn the selection by this many degrees about the centre mark (counter-clockwise is positive). Drag a corner handle to turn it with the mouse; hold Shift to turn in steps of 15°."));
    if r.changed() && live.is_none() && v != 0.0 {
        delta = Some(v);
        typed = !r.dragged();
    }
    ui.weak("°");
    if let Some(deg) = delta {
        let pivot = app
            .canvas
            .rot_pivot
            .unwrap_or([(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0]);
        let sel = app.doc.selection().clone();
        let r = patiocnc_core::commands::modify::rotate_frame(&mut app.doc, &sel, pivot, deg);
        app.command(r);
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
        a.doc
            .set_selection([ObjectId::from_wire(2)].into_iter().collect());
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
        a.doc.set_selection([moving].into_iter().collect());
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
mod field_tests {
    use super::*;
    use patiocnc_core::{parts, selection::Selection};

    /// The angle field is there for what it turns as a whole, and not when a shape of a group would stay behind.
    #[test]
    fn the_angle_field_is_not_offered_for_a_shape_of_a_group() {
        let mut app = App::new(None);
        app.edit(None, |d| {
            let rect = |x: f64| shapes::new_rect([x, 20.0], [x + 40.0, 40.0], 0.0, None);
            d.loops = vec![rect(20.0), rect(100.0)];
            patiocnc_core::ids::normalize(d);
        });
        let ids: Vec<ObjectId> = app.doc.data().loops.iter().map(|l| l.id).collect();
        let inst = app
            .edit(None, |d| {
                parts::make_part(d, &Selection::from([ids[1]]), "")
            })
            .expect("a group");
        for (other, offered) in [(inst, true), (ids[1], false)] {
            app.doc.set_selection(Selection::from([ids[0], other]));
            app.canvas.rotate_mode = true;
            let mut width = 0.0;
            let ctx = egui::Context::default();
            let _ = crate::headless::run_ui(&ctx, Default::default(), |ui| {
                width = ui
                    .horizontal(|ui| rotate_field(ui, &mut app))
                    .response
                    .rect
                    .width();
            });
            assert_eq!(width > 0.0, offered, "{width}");
        }
    }
}
