//! Shapes that are narrower than the cutter of their operation: they give no toolpath at all.
use super::{named, op_name, tool_of, Finding, Kind};
use crate::clip::{self, BoolKind, Path};
use crate::i18n::tr_nf;
use crate::model::ProjectData;
use crate::opkind::OpKind;
use crate::role::ToolRole;
use crate::shapes::S;
use crate::toolpath::note::Remedy;
use crate::toolpath::{inside_eo, Output, ShapeKind, ToolGeo};

/// The shapes of the Pocket or Inside profile `op` that its cutter fits in nowhere, a ring between two outlines among them. A cone is
/// skipped: it still cuts, shallower. A pocket's Corners tool, where it runs, also cuts the shapes that only it fits in.
pub(super) fn narrow(data: &ProjectData, out: &Output, op: usize) -> Option<Finding> {
    let p = &data.ops[op].p;
    if !matches!(p.kind, OpKind::Inside | OpKind::Pocket) {
        return None;
    }
    let corners = p.kind == OpKind::Pocket
        && (out.moves.iter()).any(|m| m.op == op && m.cut && m.role == ToolRole::Second);
    let role = if corners {
        ToolRole::Second
    } else {
        ToolRole::Main
    };
    let tool = tool_of(data, op, role)?;
    let g = ToolGeo::new(tool);
    let r = match g.shape {
        ShapeKind::Ball | ShapeKind::Arc => g.r_at(p.effective_depth(data.stock.t)),
        _ => g.r,
    };
    if g.cone || r <= 0.0 {
        return None;
    }
    let id = data.ops[op].id;
    // an outline that lies twice on the same place is cut once
    let mut seen = std::collections::HashSet::new();
    let loops: Vec<Path> = (data.loops.iter())
        .filter(|l| {
            l.uses_operation(id)
                && l.closed()
                && l.pts.len() / 2 > 2
                && !crate::shapes::is_point(l)
                && seen.insert(crate::outlines::key(&l.pts))
        })
        .map(|l| l.path())
        .collect();
    let within =
        |outline: &[Path], p: &Path| inside_eo(outline, p[0][0] as f64 / S, p[0][1] as f64 / S);
    let small = (loops.iter().enumerate()).filter(|(i, p)| {
        let others = || loops.iter().enumerate().filter(|(j, _)| j != i);
        let all: Vec<Path> = others().map(|(_, q)| q.clone()).collect();
        if within(&all, p) {
            return false;
        }
        let shape = clip::simplify_even_odd(std::slice::from_ref(p));
        let too_narrow = |shape: &[Path]| clip::offset(shape, -r * S, S * 0.01).is_empty();
        if too_narrow(&shape) {
            return true;
        }
        // less what the outlines that lie all inside it leave out
        let holes: Vec<Path> = others()
            .map(|(_, q)| q)
            .filter(|q| within(&shape, q))
            .map(|q| clip::simplify_even_odd(std::slice::from_ref(q)))
            .filter(|q| clip::boolean(BoolKind::Difference, q, &shape).is_empty())
            .flatten()
            .collect();
        !holes.is_empty() && too_narrow(&clip::boolean(BoolKind::Difference, &shape, &holes))
    });
    let n = small.count();
    if n == 0 {
        return None;
    }
    let msg = tr_nf(
        n as u64,
        "{op} leaves out {n} shape: it is narrower than the {w} mm the {tool} cuts. Use a smaller tool, or remove it.",
        "{op} leaves out {n} shapes: they are narrower than the {w} mm the {tool} cuts. Use a smaller tool, or remove them.",
        &[
            ("op", &op_name(data, op)),
            ("w", &format!("{:.2}", r * 2.0)),
            ("tool", &named(tool)),
        ],
    );
    Some(Finding {
        sheet: None,
        remedy: Some(Remedy::Tool { op: Some(op), role }),
        clamps: vec![],
        kind: Kind::TooSmall,
        op: Some(op),
        mv: None,
        at: [0.0; 3],
        count: n,
        msg,
    })
}
