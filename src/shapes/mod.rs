//! Shape construction and editing helpers used by the GUI. Everything here is UI-free so it
//! can be unit-tested. Coordinates in the API are millimetres (`[f64; 2]`); the stored
//! loop points are integers in 1/1000 mm.

use crate::model::LoopData;

mod construct;
mod edit;
mod fillet;
pub use fillet::{fillet_radius, round_corners, round_corners_at};
pub mod linked;
mod linked_offset;
mod ops;
mod query;
pub mod tile_fill;

pub use construct::{
    blank_project, bolt_circle, drag_corners, drawn_circle, fit_circle, is_circle, is_point,
    is_rect, new_circle, new_ellipse, new_point, new_poly, new_polygon, new_rect, point_grid,
    rounded_rect, seed_tools,
};
pub use edit::{
    combine, delete_points, fit_to_bbox, insert_point, make_polygon, min_points,
    mirror_copy_selection, mirror_selection, mirror_x, mirror_y, move_points, offset_loop,
    offset_loop_with_join, rotate_about, rotate_selection, scale_about, set_corner_radius,
    simplify, translate, BoolOp, CornerKind,
};
pub use linked_offset::{LinkedOffset, LinkedOffsetError, OffsetSide};
pub use ops::{
    add_inlay, add_operation, assign_to_op, auto_tab_points, auto_tabs, copy_text_group,
    default_op_params, delete_shapes, edit_operation_shapes, link_new_operation, new_op_params,
    photo_tool, put_plug_on_piece, remove_operation, reorder_operation, reorder_target,
    repair_refs, retain_operation_geometry, tab_anchor, tab_positions, tab_resolve, tabs_copy,
    tabs_drop, tool_missing, with_fresh_ids, GroupCopies, Membership,
};
pub use query::{
    bbox, bbox_many, corner_count, dist_to_loop, fraction_at, has_corners, inside_box, iter_points,
    nearest_on_loop, pick, pick_where, point_at_fraction, point_in_loop, points, touches_box,
};

pub const S: f64 = 1000.0;
const OFFSET_ARC_TOLERANCE: f64 = S * 0.01;

pub(super) fn to_i(v: f64) -> i64 {
    (v * S).round() as i64
}

pub(super) fn loop_from(
    pts: &[[f64; 2]],
    closed: bool,
    op: Option<crate::ids::OperationId>,
) -> LoopData {
    LoopData {
        c: closed as u8,
        ops: op.into_iter().collect(),
        rc: None,
        cr: None,
        el: None,
        pt: None,
        grp: None,
        ug: None,
        lay: None,
        fj: None,
        pts: pts.iter().flat_map(|p| [to_i(p[0]), to_i(p[1])]).collect(),
        ..Default::default()
    }
}
