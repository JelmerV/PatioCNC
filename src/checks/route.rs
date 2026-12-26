//! Split programs have their own start, cutting order, tool changes and return to work zero.
use super::*;

/// What one file of a split runs into that the whole job does not (`whole`: [`obstructions`] of it): the person was never told, so the
/// export stops. What the whole job runs into as well is in the Checks list and the export window, and stops a split as little as it
/// stops one file.
pub fn split_obstruction(data: &ProjectData, whole: &[String], out: &Output) -> Option<String> {
    let found = obstructions(data, out);
    found.into_iter().find(|msg| !whole.contains(msg))
}

/// The machine limits and clamps in the way of a program, each message once: its actual route, without replaying stock removal.
pub fn obstructions(data: &ProjectData, out: &Output) -> Vec<String> {
    let mut found: Vec<String> = limits(data, out)
        .into_iter()
        .filter(|f| matches!(f.kind, Kind::OutOfArea | Kind::ZTravel))
        .map(|f| f.msg)
        .collect();
    if data.clamps.is_empty() {
        return found;
    }
    let radii: Vec<_> = Sim::slot_tools(data)
        .map(|t| t.map_or(0.0, |g| g.r))
        .collect();
    for (i, m) in out.moves.iter().enumerate() {
        clamps(
            data,
            out,
            i,
            radii.get(m.slot()).copied().unwrap_or_default(),
            holder_of(data, m.op, m.role),
            |_, _, _, msg, _| {
                if !found.contains(&msg) {
                    found.push(msg);
                }
            },
        );
    }
    found
}

pub(super) fn clamps(
    data: &ProjectData,
    out: &Output,
    i: usize,
    r: f64,
    holder: Option<Holder>,
    mut hit: impl FnMut(Kind, Option<usize>, [f64; 3], String, usize),
) {
    let m = &out.moves[i];
    // A vertical lift cannot add a collision at the already checked endpoint.
    // Test the horizontal return at its actual height, never a diagonal to the park.
    let returning = (i + 1 == out.moves.len())
        .then(|| park(data, out))
        .flatten()
        .map(|to| ([m.to[0], m.to[1], to[2]], to, None));
    for (from, to, mv) in std::iter::once((m.from, m.to, Some(i))).chain(returning) {
        let label = || {
            if mv.is_some() {
                op_name(data, m.op)
            } else {
                tr("Return to X0 Y0").to_string()
            }
        };
        for (ci, c) in data.clamps.iter().enumerate() {
            let Some(part) = clamp_contact_seg(c, from, to, r, holder) else {
                continue;
            };
            let point = clamp_first_contact(c, from, to, r, holder);
            let op = label();
            let (x, y) = (format!("{:.0}", c.x), format!("{:.0}", c.y));
            let (kind, msg) = match part {
                    Part::Cutter => (Kind::Clamp, tr_f("{op} runs into a clamp at {x}, {y} mm.", &[("op", &op), ("x", &x), ("y", &y)])),
                    Part::Holder => (Kind::Holder, tr_f(
                        "{op}: the tool holder runs into a clamp at {x}, {y} mm ({stick} mm of the tool shows below it, the clamp stands {height} mm above the stock).",
                        &[("op", &op), ("x", &x), ("y", &y), ("stick", &format!("{:.0}", holder.map_or(0.0, |h| h.stick))), ("height", &format!("{:.0}", c.height))],
                    )),
                };
            hit(kind, mv, point, msg, ci);
        }
    }
}
