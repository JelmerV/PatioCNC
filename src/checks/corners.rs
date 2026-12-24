//! The corner reliefs (dogbones and T-bones) an operation asks for: there the cutter leaves the shape on purpose, so
//! [`super::Kind::Overcut`] leaves them out.
use super::*;

/// How far (mm) the cutter's centre may be from the line of a relief.
const NEAR: f64 = 0.05;

/// The lines the centre of operation `op`'s main cutter follows for its reliefs, for each sharp inside corner of its shapes
/// (`regions`, by operation). A relief that would reach another part is left out, so cutting that part is still a finding.
pub(super) fn asked(data: &ProjectData, op: usize, regions: &[Vec<Path>]) -> Vec<[[f64; 2]; 2]> {
    let o = &data.ops[op];
    let kind = o.p.kind.as_str();
    let (Some(style), Some(tool)) = (
        crate::opsettings::Corners::parse(o.p.corners.as_deref()),
        tool_of(data, op, ToolRole::Main),
    ) else {
        return vec![];
    };
    if regions[op].is_empty() {
        return vec![];
    }
    // a pocket's Corners tool cuts them in its place
    if kind == "pocket"
        && tool_of(data, op, ToolRole::Second).is_some_and(|rest| crate::rest::usable(tool, rest))
    {
        return vec![];
    }
    let g = ToolGeo::new(tool);
    let r = match g.shape {
        ShapeKind::Flat | ShapeKind::Bull => g.r,
        _ => g.r_at(o.p.effective_depth(data.stock.t)),
    };
    let outside = kind == "outside";
    let mut lines = crate::toolpath::relief_lines(&regions[op], !outside, style, r);
    if outside {
        // the outlines of all the parts, each on its own
        let parts: Vec<&Path> = data
            .ops
            .iter()
            .zip(regions)
            .filter(|(o, _)| o.p.kind.as_str() == "outside")
            .flat_map(|(_, region)| region.iter().filter(|p| clip::area(p) > 0.0))
            .collect();
        let grown: Vec<(&Path, Vec<Path>)> = parts
            .into_iter()
            .filter(|_| !lines.is_empty())
            .map(|p| {
                (
                    p,
                    clip::offset(std::slice::from_ref(p), (r - TOL).max(0.0) * S, S * 0.01),
                )
            })
            .collect();
        lines.retain(|(corner, [v, q])| {
            !grown.iter().any(|(part, near)| {
                // its own part: the corner lies on it, or on a hole in it
                let own = part.iter().any(|a| {
                    (a[0] as f64 / S - corner[0]).hypot(a[1] as f64 / S - corner[1]) < 1e-3
                }) || inside_eo(std::slice::from_ref(*part), corner[0], corner[1]);
                !own && (0..=8).any(|k| {
                    let f = k as f64 / 8.0;
                    let at = [v[0] + (q[0] - v[0]) * f, v[1] + (q[1] - v[1]) * f];
                    inside_eo(near, at[0], at[1])
                })
            })
        });
    }
    lines.into_iter().map(|(_, line)| line).collect()
}

/// Whether `p` lies on one of the `lines`.
pub(super) fn holds(lines: &[[[f64; 2]; 2]], p: [f64; 3]) -> bool {
    lines.iter().any(|[a, b]| {
        let d = [b[0] - a[0], b[1] - a[1]];
        let l2 = d[0] * d[0] + d[1] * d[1];
        let f = if l2 > 0.0 {
            (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / l2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        (a[0] + d[0] * f - p[0]).hypot(a[1] + d[1] * f - p[1]) <= NEAR
    })
}
