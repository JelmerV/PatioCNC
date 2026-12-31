//! Shape construction and editing helpers used by the GUI. Everything here is UI-free so it
//! can be unit-tested. Coordinates in the API are millimetres (`[f64; 2]`); the stored
//! loop points are integers in 1/1000 mm.

use crate::model::{LoopData, Points};

mod construct;
mod drawn;
mod edit;
mod fillet;
pub use fillet::{fillet_radius, round_corners, round_corners_at};
pub(crate) mod keep;
mod lift;
pub mod linked;
mod linked_offset;
pub(crate) mod numbers;
mod offset;
mod ops;
mod plug;
mod query;
pub mod tile_fill;
mod values;

pub use construct::{
    blank_project, bolt_circle, box_is_square, circle_shape, drag_corners, drawn_circle,
    fit_circle, is_circle, is_point, new_circle, new_ellipse, new_point, new_poly, new_polygon,
    new_rect, point_grid, rounded_rect, seed_tools,
};
pub use drawn::{corner_radius, drawn_as, is_rect, is_round, Drawing, DrawnAs};
pub(crate) use drawn::{line_nodes, set_line_nodes};
pub use edit::{
    combine, delete_points, fit_to_bbox, insert_point, make_polygon, min_points, mirror_copy_axis,
    mirror_copy_selection, mirror_copy_selection_at, mirror_selection, mirror_selection_about,
    mirror_x, mirror_y, move_points, rotate_about, rotate_selection, scale_about,
    set_corner_radius, simplify, translate, BoolOp, CornerKind,
};
pub use lift::LiftError;
pub(crate) use lift::{rect_along, twice_area};
pub use linked_offset::{LinkedOffset, LinkedOffsetError, OffsetSide};
pub use numbers::{keep_up, nodes_after, Seen};
pub use offset::{offset_loop, offset_loop_with_join};
pub(crate) use ops::keep_new_tabs;
pub use ops::{
    add_inlay, add_operation, as_copy, assign_to_op, auto_tab_points, auto_tabs, copy_text_group,
    default_op_params, delete_shapes, edit_operation_shapes, link_new_operation, new_op_params,
    photo_tool, remove_operation, reorder_operation, reorder_target, repair_refs,
    retain_operation_geometry, tab_anchor, tab_positions, tab_resolve, tabs_copy, tabs_drop,
    tool_missing, with_fresh_ids, Membership,
};
pub use plug::put_plug_on_piece;
pub(crate) use query::within_reach;
pub use query::{
    bbox, bbox_many, corner_count, dist_to_loop, fraction_at, has_corners, inside_box, iter_points,
    nearest_on_loop, pick, pick_distance, pick_where, point_at_fraction, point_in_loop, points,
    touches_box,
};
pub use values::{drawn_values, radius_held, DrawnKind, DrawnValues, OfAll};

pub const S: f64 = 1000.0;

pub(crate) use query::seg_dist;
const OFFSET_ARC_TOLERANCE: f64 = S * 0.01;
/// The tolerance (mm) of the polylines a design edit makes from a curved shape (native curves CV4a): an offset's round
/// joins and thinning, and the arcs of a fillet, each get half of what the µm grid leaves of the kernel share of the
/// default job accuracy (0.005 mm), the same split an operation's walls use (`toolpath::geom::Kernel`). With the derived
/// points the edit starts from (the source share, 0.005 mm, 0.0057 with its grid rounding), the drawing stays within
/// about 0.0107 mm of the curve (0.0057 + 2 × 0.00215 + 0.0007). The polyline it makes is then cut as a polyline,
/// outside the job accuracy's budget.
pub const CURVE_EDIT_TOL_MM: f64 = (0.005 - crate::curve::QUANT_ERR_MM) / 2.0;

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
        lay: None,
        fj: None,
        pts: Points::new(pts.iter().flat_map(|p| [to_i(p[0]), to_i(p[1])]).collect()),
        ..Default::default()
    }
}
