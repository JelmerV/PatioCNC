//! Split programs have their own start, cutting order, tool changes and return to work zero.
use super::*;

/// What one file of a split runs into that the whole job does not (`whole`: [`obstructions`] of it): the person was never asked about
/// it, so the export stops. What the whole job runs into as well is in the Checks list and in the question before the export, and
/// stops a split as little as it stops one file.
pub fn split_obstruction(data: &ProjectData, whole: &[Finding], out: &Output) -> Option<String> {
    let known = |f: &Finding| {
        whole.iter().any(|w| {
            let back = f.mv.is_none();
            w.kind == f.kind
                && w.clamps == f.clamps
                // the Z travel is of the program, and the return at its end of whatever operation is the last
                && (f.kind == Kind::ZTravel
                    || w.mv.is_none() == back && (back || w.op == f.op))
        })
    };
    let found = obstructions(data, out);
    found.into_iter().find(|f| !known(f)).map(|f| f.msg)
}

/// The machine limits and clamps in the way of a program: its actual route, without replaying stock removal. Every operation, and the
/// return at the end, has a finding of its own for each clamp.
pub fn obstructions(data: &ProjectData, out: &Output) -> Vec<Finding> {
    let mut found: Vec<Finding> = limits(data, out)
        .into_iter()
        .filter(|f| matches!(f.kind, Kind::OutOfArea | Kind::ZTravel))
        .collect();
    if data.clamps.is_empty() {
        return found;
    }
    let radii: Vec<_> = Sim::slot_tools(data)
        .map(|t| t.map_or(0.0, |g| g.r))
        .collect();
    for (i, m) in out.moves.iter().enumerate() {
        let r = radii.get(m.slot()).copied().unwrap_or_default();
        let holder = holder_of(data, m.op, m.role);
        clamps::hits(data, out, i, r, holder, |kind, mv, at, clamp| {
            let mut f = Finding {
                sheet: None,
                remedy: None,
                clamps: vec![clamp],
                kind,
                op: Some(m.op),
                mv,
                at,
                count: 1,
                msg: String::new(),
            };
            let same = |g: &Finding| {
                (g.kind, g.op, g.mv.is_none()) == (kind, f.op, mv.is_none()) && g.clamps == f.clamps
            };
            if !found.iter().any(same) {
                clamps::say(data, out, &mut f);
                found.push(f);
            }
        });
    }
    found
}
