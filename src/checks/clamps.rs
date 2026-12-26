//! Clamps that are in the way of the tool or of its holder: of the moves, and of the return to the work zero that ends the program.
use super::{holder_of, named, numbers, op_name, tool_of, Finding, Kind};
use crate::i18n::tr_f;
use crate::model::ProjectData;
use crate::toolpath::Output;

/// End of the return to work zero, in stock coordinates. The post can park at
/// a work Z in ProgramEnd, or the emitter can insert a separate rapid just
/// before it. Otherwise the return stays at the last operation's lift.
pub(super) fn park(data: &ProjectData, out: &Output) -> Option<[f64; 3]> {
    use crate::program::Event;
    let (Event::ProgramEnd { park: Some(target) }, before) = out.program.events.split_last()?
    else {
        return None;
    };
    let last = out.moves.last()?.to;
    let (ox, oy) = data.stock.work_zero_xy();
    let z = target.z().or_else(|| match before.last()? {
        Event::Rapid { to } => to.z(),
        _ => None,
    });
    Some([
        ox + target.x()?,
        oy + target.y()?,
        z.map_or(last[2], |z| z - data.stock.top_z()),
    ])
}

/// Says which clamps an operation runs into, or the return after it, and what helps: once all of them are known.
pub(super) fn say(data: &ProjectData, out: &Output, f: &mut Finding) {
    let returning = f.mv.is_none();
    let m = f.mv.map_or(out.moves.last(), |i| out.moves.get(i));
    let (Some(op), Some(m)) = (f.op, m) else {
        return;
    };
    f.clamps.sort_unstable();
    let height = (f.clamps.first()).map_or(0.0, |c| data.clamps[*c].height);
    let stick = holder_of(data, op, m.role).map_or(0.0, |h| h.stick);
    let args: [(&str, &dyn std::fmt::Display); 5] = [
        ("op", &op_name(data, op)),
        ("tool", &tool_of(data, op, m.role).map_or("", named)),
        ("clamps", &numbers(&f.clamps)),
        ("height", &format!("{height:.0}")),
        ("stick", &format!("{stick:.0}")),
    ];
    f.msg = match (f.kind, returning, f.clamps.len() > 1) {
        (Kind::Holder, false, false) => tr_f("{op}: the holder of the {tool} runs into clamp {clamps} ({height} mm high), with {stick} mm of the tool below it. Move the clamp, or let the tool stick out further.", &args),
        (Kind::Holder, true, false) => tr_f("The holder of the {tool} runs into clamp {clamps} ({height} mm high) on its way back to the work zero at the end, with {stick} mm of the tool below it. Move the clamp, or raise the parking height.", &args),
        (Kind::Holder, false, true) => tr_f("{op}: the holder of the {tool} runs into clamps {clamps}. Move the clamps, or let the tool stick out further.", &args),
        (Kind::Holder, true, true) => tr_f("The holder of the {tool} runs into clamps {clamps} on its way back to the work zero at the end. Move the clamps, or raise the parking height.", &args),
        (_, false, false) => tr_f("{op} runs into clamp {clamps}. Move the clamp or the shapes.", &args),
        (_, true, false) => tr_f("The tool runs into clamp {clamps} on its way back to the work zero at the end. Move the clamp, or raise the parking height.", &args),
        (_, false, true) => tr_f("{op} runs into clamps {clamps}. Move the clamps or the shapes.", &args),
        (_, true, true) => tr_f("The tool runs into clamps {clamps} on its way back to the work zero at the end. Move the clamps, or raise the parking height.", &args),
    };
}

/// Aggregates clamp-hitting findings into `(clamp_index, operation_indices)` pairs.
pub fn clamp_hits(findings: &[(usize, Finding)]) -> Vec<(usize, Vec<usize>)> {
    let mut hits: Vec<(usize, Vec<usize>)> = vec![];
    for x in findings
        .iter()
        .filter(|(_, x)| x.kind.about_clamps())
        .map(|(_, x)| x)
    {
        for &c in &x.clamps {
            match hits.iter_mut().find(|h| h.0 == c) {
                Some(h) => h.1.extend(x.op),
                None => hits.push((c, x.op.into_iter().collect())),
            }
        }
    }
    hits
}
