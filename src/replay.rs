//! Core adapter over [`patio_verify::replay`]: builds the neutral [`ReplayContext`] from a project
//! and plays the final G-code text back independently of `toolpath` and `post`.
use crate::model::ProjectData;

pub use patio_verify::replay::{
    replay_with_context, Info, Kind, OpTools, Replay, ReplayContext, StockFrame, XyZero, ZZero,
};

/// Builds a neutral [`ReplayContext`] from a project (core adapter).
pub fn context_from_project(data: &ProjectData) -> ReplayContext {
    let machine = data.machine.clone().unwrap_or_default();
    let st = &data.stock;
    let dwell = data.dwell_unit();
    let op_tools = data
        .ops
        .iter()
        .map(|o| {
            let name = |id: &str| {
                data.tools
                    .iter()
                    .find(|t| t.id == id)
                    .map(|t| t.name.clone())
                    .unwrap_or_default()
            };
            let roles = o.p.roles();
            OpTools {
                main: name(roles.main),
                second: roles.second.id().map(name),
                detail: roles.detail.map(name),
            }
        })
        .collect();
    ReplayContext {
        stock: StockFrame {
            width_mm: st.w,
            height_mm: st.h,
            thickness_mm: st.t,
            // exhaustive: a new choice in the project must be given its place here, not fall back silently
            xy_zero: match st.xy_zero() {
                crate::modes::XyZero::LowerLeft => XyZero::LowerLeft,
                crate::modes::XyZero::LowerRight => XyZero::LowerRight,
                crate::modes::XyZero::UpperLeft => XyZero::UpperLeft,
                crate::modes::XyZero::UpperRight => XyZero::UpperRight,
                crate::modes::XyZero::Center => XyZero::Center,
            },
            z_zero: match st.z_zero() {
                crate::modes::ZZero::Top => ZZero::Top,
                crate::modes::ZZero::Height => ZZero::Height,
            },
            z_height_mm: st.zh,
        },
        rapid_mm_min: machine.rapid,
        tsc: machine.tsc,
        rates: machine.rates(),
        motion: machine.motion(),
        dwell,
        op_tools,
    }
}

/// Plays `lines` (the generator's G-code for `data`, in mm or inches, numbered or not).
pub fn replay(lines: &[String], data: &ProjectData) -> Replay {
    replay_with_context(lines, &context_from_project(data))
}
