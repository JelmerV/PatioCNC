//! The two halves of an inlay: the plug's cutting must stay off the pocket beside it, and the pocket must be cut for the plug.
use super::{op_name, region_of, tool_of, Finding, Kind, Zone};
use crate::i18n::tr_f;
use crate::model::{ProjectData, Tool};
use crate::opkind::OpKind;
use crate::role::ToolRole;
use crate::shapes::S;
use crate::toolpath::{Output, ToolGeo, FLOOR_RIDGE};

/// The wood (mm) that has to stay between the pocket and the plug's cut: a thinner wall breaks off, and the pocket's edge with it.
const WALL: f64 = 0.5;
/// The moves are looked at every so many mm.
const STEP: f64 = 0.5;

pub(super) fn inlay(d: &ProjectData, out: &Output) -> Vec<Finding> {
    // (in the job of a plug's own piece the pocket has no shapes: there is nothing to say there)
    let pockets: Vec<usize> = (0..d.ops.len())
        .filter(|&k| d.ops[k].p.kind == OpKind::Inlay && !region_of(d, k).is_empty())
        .collect();
    let mut found = Vec::new();
    for (k, o) in d.ops.iter().enumerate() {
        if o.p.kind != OpKind::Plug || pockets.is_empty() {
            continue;
        }
        let here = !region_of(d, k).is_empty();
        if here {
            found.extend(pockets.iter().filter_map(|&p| reach(d, out, k, p)));
        }
        if here || crate::pieces::is_piece_op(o) {
            found.extend(mismatch(d, k, &pockets));
        }
    }
    found
}

/// The first move of plug `k` that takes the wood beside the finished pocket `p`, or from inside it.
fn reach(d: &ProjectData, out: &Output, k: usize, p: usize) -> Option<Finding> {
    let region = region_of(d, p);
    let mut found: Option<Finding> = None;
    for role in [ToolRole::Main, ToolRole::Second] {
        let Some(tool) = tool_of(d, k, role) else {
            continue;
        };
        let geo = ToolGeo::new(tool);
        let mine = |m: &&crate::toolpath::Move| m.op == k && m.cut && m.role == role;
        let deepest = out
            .moves
            .iter()
            .filter(mine)
            .map(|m| m.from[2].min(m.to[2]))
            .fold(0.0, f64::min);
        if deepest > -0.01 {
            continue;
        }
        // every line the tool follows, it follows at its deepest too
        let r = geo.r_at(-deepest) + WALL;
        let near = Zone::new(crate::clip::offset(&region, r * S, 0.01 * S));
        for (i, m) in out.moves.iter().enumerate().filter(|(_, m)| mine(m)) {
            if m.from[2].min(m.to[2]) > deepest + 0.01 {
                continue;
            }
            let n = ((m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]) / STEP).ceil();
            let at = |j: usize, a: usize| m.from[a] + (m.to[a] - m.from[a]) * j as f64 / n.max(1.0);
            if !(0..=n as usize).any(|j| near.contains(at(j, 0), at(j, 1))) {
                continue;
            }
            found.get_or_insert_with(|| Finding {
                kind: Kind::PlugReach,
                op: Some(k),
                mv: Some(i),
                at: m.to,
                count: 0,
                clamps: vec![],
                msg: tr_f(
                    "{plug} cuts away the wood beside {pocket}: they are too close together for its tools. Choose a thinner end mill, move the plug away, or cut it from a separate piece.",
                    &[("plug", &op_name(d, k)), ("pocket", &op_name(d, p))],
                ),
            }).count += 1;
        }
    }
    found
}

/// How deep an inlay's V-bit goes: the operation's depth, no deeper than the bit is wide enough for.
fn depth(d: &ProjectData, k: usize, bit: &Tool) -> f64 {
    d.ops[k].p.depth.min(ToolGeo::new(bit).z_full)
}

/// Plug `k` when none of the job's pockets is cut for it: with the same V-bit, and deep enough that the walls meet before the plug
/// stands on the floor. (A pocket deeper than the plug asks for only has more room under it.)
fn mismatch(d: &ProjectData, k: usize, pockets: &[usize]) -> Option<Finding> {
    let bit = tool_of(d, k, ToolRole::Main)?;
    let same_bit = |p: usize| {
        tool_of(d, p, ToolRole::Main)
            .is_none_or(|b| (b.angle - bit.angle).abs() < 0.01 && (b.tip - bit.tip).abs() < 0.005)
    };
    // the room that has to stay under it for the ridges on the pocket's floor, or what the operation asks when that is less
    let fit = d.ops[k].p.fit.unwrap_or(0.3).max(0.0);
    let deepest = depth(d, k, bit) - (fit - FLOOR_RIDGE).max(0.0);
    let deep =
        |p: usize| tool_of(d, p, ToolRole::Main).is_none_or(|b| depth(d, p, b) >= deepest - 1e-6);
    if pockets.iter().any(|&p| same_bit(p) && deep(p)) {
        return None;
    }
    // the pocket it was made with: the Inlay button puts the plug after it
    let p = *pockets.iter().rfind(|&&p| p < k).unwrap_or(&pockets[0]);
    let values = [
        ("plug", &op_name(d, k) as &dyn std::fmt::Display),
        ("pocket", &op_name(d, p)),
    ];
    Some(Finding {
        kind: Kind::PlugMismatch,
        op: Some(k),
        mv: None,
        at: [0.0; 3],
        count: 1,
        clamps: vec![],
        msg: if same_bit(p) {
            tr_f(
                "{plug} is set deeper than {pocket}: the plug will stand on the pocket's floor before its walls meet, with a gap all round. Give both the same depth.",
                &values,
            )
        } else {
            tr_f(
                "{plug} and {pocket} are cut with V-bits of another angle or tip: their walls will not meet. Give both the same V-bit.",
                &values,
            )
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Units;
    use crate::shapes;

    /// The Inlay button on a rectangle.
    fn job() -> ProjectData {
        let mut f = shapes::blank_project();
        let d = &mut f.data;
        (d.stock.w, d.stock.h, d.stock.t) = (120.0, 50.0, 12.0);
        d.loops
            .push(shapes::new_rect([20.0, 15.0], [50.0, 35.0], 0.0, None));
        crate::ids::normalize(d);
        let sel = d.loops.iter().map(|l| l.id).collect();
        assert!(shapes::add_operation(d, &sel, OpKind::Inlay).is_none());
        f.data
    }

    fn found(d: &ProjectData) -> Vec<(Kind, Option<usize>)> {
        crate::pieces::generate_parts(d, Units::Metric)
            .unwrap()
            .iter()
            .flat_map(|part| {
                let own = part.piece.as_ref().map(|p| p.data.clone());
                super::super::run(&own.unwrap_or_else(|| crate::pieces::split(d).0), &part.out)
            })
            .filter(|f| matches!(f.kind, Kind::PlugReach | Kind::PlugMismatch))
            .map(|f| (f.kind, f.op))
            .collect()
    }

    /// The plug is 10 mm from the pocket, and a 60 degree V-bit's seat runs 0.58 mm beyond it: an 8 mm end mill leaves a wall of 1.4 mm, a
    /// 9 mm one 0.42 mm, and a 12 mm one cuts the pocket's edge away.
    #[test]
    fn a_plug_that_is_cut_through_its_pocket_is_said() {
        let mut d = job();
        assert_eq!(found(&d), []);
        let mill = d.ops[1].p.tool2.clone().unwrap();
        for (dia, want) in [
            (8.0, vec![]),
            (9.0, vec![(Kind::PlugReach, Some(1))]),
            (12.0, vec![(Kind::PlugReach, Some(1))]),
        ] {
            d.tools.iter_mut().find(|t| t.id == mill).unwrap().dia = dia;
            assert_eq!(found(&d), want, "{dia} mm");
        }
        // on a piece of its own it cannot
        let piece = crate::pieces::default_piece(&d.stock);
        let (pocket, plug) = (d.ops[0].id, d.ops[1].id);
        shapes::put_plug_on_piece(&mut d, pocket, plug, Some(piece));
        assert_eq!(found(&d), []);
    }

    #[test]
    fn a_plug_cut_for_another_pocket_is_said() {
        let no = [(Kind::PlugMismatch, Some(1))];
        for piece in [false, true] {
            let mut d = job();
            if piece {
                let pc = crate::pieces::default_piece(&d.stock);
                let (pocket, plug) = (d.ops[0].id, d.ops[1].id);
                shapes::put_plug_on_piece(&mut d, pocket, plug, Some(pc));
            }
            // a deeper pocket leaves more room, a shallower one stops the plug on its floor
            d.ops[0].p.depth = 3.5;
            assert_eq!(found(&d), []);
            d.ops[0].p.depth = 2.0;
            assert_eq!(found(&d), no);
            // two inlays, each with its own depth: every plug has its pocket
            let mut two = d.clone();
            two.ops[0].p.depth = 3.0;
            let mut other = two.ops[0].clone();
            other.id = two.new_operation_id();
            other.p.depth = 2.0;
            two.loops[0].add_operation(other.id);
            two.ops.push(other);
            assert_eq!(found(&two), []);
            // another bit
            d.ops[0].p.depth = 3.0;
            let mut bit = tool_of(&d, 0, ToolRole::Main).unwrap().clone();
            (bit.id, bit.angle) = ("other".into(), 90.0);
            d.tools.push(bit);
            d.ops[0].p.tool = "other".into();
            assert_eq!(found(&d), no);
        }
    }
}
