//! Core adapter over [`patio_verify::replay`]: builds the neutral [`ReplayContext`] from a project
//! and plays the final G-code text back independently of `toolpath` and `post`.
use crate::model::ProjectData;
use crate::verify::Dwell;

pub use patio_verify::replay::{
    replay_with_context, Info, Kind, OpTools, Replay, ReplayContext, StockFrame,
};

/// Builds a neutral [`ReplayContext`] from a project (core adapter).
pub fn context_from_project(data: &ProjectData) -> ReplayContext {
    let machine = data.machine.clone().unwrap_or_default();
    let st = &data.stock;
    let dwell = if (data.dwell_p_seconds() - 0.001).abs() < 1e-6 {
        Dwell::Milliseconds
    } else {
        Dwell::Seconds
    };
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
            xy_zero: st.zr.clone(),
            z_zero: st.zm.clone(),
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
