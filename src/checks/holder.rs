//! The tool holder against the stock: the tool goes deeper than it sticks out of its holder, beside material that still stands.
use super::{named, op_name, tool_of, Finding, Kind};
use crate::i18n::tr_f;
use crate::model::ProjectData;
use crate::moves::Move;
use crate::role::ToolRole;
use crate::sim::Sim;

/// The tool holder as far as it is known: its radius and how far the tool tip sticks out below it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Holder {
    pub r: f64,
    pub stick: f64,
}

/// The holder of the tool that plays `role` in an operation, when both the machine's holder diameter and the tool's stick-out are
/// known.
pub fn holder_of(d: &ProjectData, op: usize, role: ToolRole) -> Option<Holder> {
    let m = d.machine.as_ref().filter(|m| m.holder_on)?;
    let dia = m.holder.filter(|v| *v > 0.0)?;
    let stick = tool_of(d, op, role)?.stick;
    if stick > 0.0 {
        Some(Holder {
            r: dia / 2.0,
            stick,
        })
    } else {
        None
    }
}

/// Looks along the moves, coarsely: the holder is wide and the wall it meets seldom ends within a quarter of its radius.
#[derive(Default)]
pub(super) struct Watch {
    /// Where it looked last: the move's operation and the tool's tip.
    last: Option<(usize, [f64; 3])>,
    /// The operations with a finding already, each with the tool it names.
    done: Vec<(usize, ToolRole)>,
}

impl Watch {
    /// The first time in an operation that the holder touches the stock during move `i`, before that move has cut. `r` is the
    /// cutter's radius.
    pub(super) fn look(
        &mut self,
        d: &ProjectData,
        sim: &Sim,
        moves: &[Move],
        i: usize,
        holder: Holder,
        r: f64,
    ) -> Option<Finding> {
        let m = &moves[i];
        let under = |z: f64| z + holder.stick;
        if under(m.from[2].min(m.to[2])) >= 0.0
            || holder.r <= r
            || self.done.contains(&(m.op, m.role))
        {
            return None;
        }
        let far = holder.r / 4.0;
        let len = (0..3)
            .map(|a| (m.to[a] - m.from[a]).powi(2))
            .sum::<f64>()
            .sqrt();
        let n = (len / far.min(1.0)).ceil().max(1.0);
        for k in 0..=n as usize {
            let f = k as f64 / n;
            let p = [0, 1, 2].map(|a| m.from[a] + (m.to[a] - m.from[a]) * f);
            let seen = self.last.is_some_and(|(op, q)| {
                op == m.op && (p[0] - q[0]).hypot(p[1] - q[1]) < far && p[2] > q[2] - 0.25
            });
            if under(p[2]) >= 0.0 || seen {
                continue;
            }
            self.last = Some((m.op, p));
            let ring = r + sim.cell * 1.5 + 0.05;
            let into = sim.above_in_ring(p[0], p[1], ring, holder.r, under(p[2]));
            if into <= 0.05 {
                continue;
            }
            self.done.push((m.op, m.role));
            // the first touch is shallow: what the tool needs is the deepest the operation takes it
            let same = moves.iter().filter(|n| (n.op, n.role) == (m.op, m.role));
            let deep = same.map(|n| -n.to[2]).fold(-p[2], f64::max);
            return Some(Finding { sheet: None, remedy: None,
                kind: Kind::HolderStock,
                op: Some(m.op),
                mv: Some(i),
                at: p,
                count: 1,
                clamps: vec![],
                msg: tr_f(
                    "{op}: the holder of the {tool} hits the stock near {x}, {y} mm: the tool cuts {d} mm deep but sticks out only {stick} mm. Let it stick out more than {d} mm, or cut less deep.",
                    &[
                        ("op", &op_name(d, m.op)),
                        ("tool", &tool_of(d, m.op, m.role).map_or("", named)),
                        ("x", &format!("{:.1}", p[0])),
                        ("y", &format!("{:.1}", p[1])),
                        ("d", &format!("{deep:.1}")),
                        ("stick", &format!("{:.1}", holder.stick)),
                    ],
                ),
            });
        }
        None
    }
}
