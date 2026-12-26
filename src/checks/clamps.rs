//! Clamps that are in the way of the tool or of its holder: of the moves, and of the return to the work zero that ends the program.
use super::{holder_of, named, op_name, tool_of, Finding, Kind, Part};
use crate::i18n::{tr, tr_f};
use crate::model::ProjectData;
use crate::moves::Move;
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

/// What to say when the move `m`, or the return after it, meets one clamp that is `height` mm high.
pub(super) fn one(
    data: &ProjectData,
    m: &Move,
    returning: bool,
    part: Part,
    height: f64,
) -> (Kind, String) {
    let stick = holder_of(data, m.op, m.role).map_or(0.0, |h| h.stick);
    let args: [(&str, &dyn std::fmt::Display); 4] = [
        ("op", &op_name(data, m.op)),
        ("tool", &tool_of(data, m.op, m.role).map_or("", named)),
        ("stick", &format!("{stick:.0}")),
        ("height", &format!("{height:.0}")),
    ];
    match (part, returning) {
        (Part::Cutter, false) => (Kind::Clamp, tr_f("{op} runs into a clamp. Move the clamp or the shapes.", &args)),
        (Part::Cutter, true) => (Kind::Clamp, tr("The tool runs into a clamp on its way back to the work zero at the end. Move the clamp, or raise the parking height.").into()),
        (Part::Holder, false) => (Kind::Holder, tr_f("{op}: the holder of the {tool} runs into a clamp {height} mm high, with {stick} mm of the tool below it. Move the clamp, or let the tool stick out further.", &args)),
        (Part::Holder, true) => (Kind::Holder, tr_f("The holder of the {tool} runs into a clamp {height} mm high on its way back to the work zero at the end, with {stick} mm of the tool below it. Move the clamp, or raise the parking height.", &args)),
    }
}

/// Says of an operation, or of the return after it, that runs into more than one clamp how many there are.
pub(super) fn several(data: &ProjectData, out: &Output, f: &mut Finding) {
    let returning = f.mv.is_none();
    let m = f.mv.map_or(out.moves.last(), |i| out.moves.get(i));
    let (Some(op), Some(m)) = (f.op, m) else {
        return;
    };
    let args: [(&str, &dyn std::fmt::Display); 3] = [
        ("op", &op_name(data, op)),
        ("n", &f.clamps.len()),
        ("tool", &tool_of(data, op, m.role).map_or("", named)),
    ];
    f.msg = match (f.kind, returning) {
        (Kind::Holder, false) => tr_f("{op}: the holder of the {tool} runs into {n} clamps. Move the clamps, or let the tool stick out further.", &args),
        (Kind::Holder, true) => tr_f("The holder of the {tool} runs into {n} clamps on its way back to the work zero at the end. Move the clamps, or raise the parking height.", &args),
        (_, false) => tr_f("{op} runs into {n} clamps. Move the clamps or the shapes.", &args),
        (_, true) => tr_f("The tool runs into {n} clamps on its way back to the work zero at the end. Move the clamps, or raise the parking height.", &args),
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
