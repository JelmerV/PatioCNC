//! What a new Chamfer operation starts with (`new_op_params`).
use crate::model::{OpParams, ProjectData};
use crate::opkind::OpKind;

/// A cone tool, the widest angle there is (a 90° V-bit cuts the usual 45° chamfer); a 1 mm chamfer on the outside with its overrun
/// automatic when the last operation was not a Chamfer; nothing that belongs to a profile or a pocket.
pub(super) fn fresh(d: &ProjectData, p: &mut OpParams, base_kind: OpKind) {
    let kind = OpKind::Chamfer;
    if !d.tools.iter().any(|t| t.id == p.tool && kind.tool_fits(t)) {
        if let Some(t) = d
            .tools
            .iter()
            .filter(|t| kind.tool_fits(t))
            .max_by(|a, b| a.angle.total_cmp(&b.angle))
        {
            p.tool = t.id.clone();
        }
    }
    if base_kind != OpKind::Chamfer {
        p.depth = 1.0;
        p.pass_depth = None;
        p.side = None;
        p.overrun = None;
    }
    p.tabs = false;
    p.lead = None;
    p.tool2 = None;
    p.rest = None;
    p.flat = None;
    p.helix = false;
    p.w_leave = None;
    p.corners = None;
}

#[cfg(test)]
mod tests {
    use crate::opkind::OpKind;
    use crate::shapes::{blank_project, new_op_params, tool_missing};

    /// After a through profile, a new Chamfer takes the widest V-bit, 1 mm wide on the outside with an automatic overrun, and
    /// drops the profile's tabs and lead-in; with no V-bit it cannot be made.
    #[test]
    fn a_new_chamfer_takes_the_widest_v_bit_and_a_one_mm_width() {
        let mut d = blank_project().data;
        let mut p = crate::shapes::default_op_params(&d.tools[0].id);
        p.depth = 12.0;
        p.tabs = true;
        p.lead = Some(3.0);
        d.ops.push(crate::model::Operation {
            name: String::new(),
            id: crate::ids::OperationId::from_wire(1).unwrap(),
            p,
        });
        let c = new_op_params(&d, &Default::default(), OpKind::Chamfer);
        let tool = d.tools.iter().find(|t| t.id == c.tool).unwrap();
        assert_eq!(tool.shape, "vbit");
        let widest = d
            .tools
            .iter()
            .filter(|t| OpKind::Chamfer.tool_fits(t))
            .map(|t| t.angle)
            .fold(0.0, f64::max);
        assert_eq!(tool.angle, widest);
        assert_eq!(
            (c.kind, c.depth, c.tabs, c.lead),
            (OpKind::Chamfer, 1.0, false, None)
        );
        assert!(c.side.is_none() && c.overrun.is_none());
        assert!(tool_missing(&d, OpKind::Chamfer).is_none());
        d.tools.retain(|t| !OpKind::Chamfer.tool_fits(t));
        assert!(tool_missing(&d, OpKind::Chamfer).is_some());
    }
}
