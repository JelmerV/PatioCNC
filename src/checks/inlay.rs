//! The two halves of an inlay: the plug's cutting must stay off the pocket beside it, and the pocket must be cut for the plug.
use super::{op_name, region_of, tool_of, Finding, Kind, Zone};
use crate::clip::Path;
use crate::i18n::tr_f;
use crate::model::ProjectData;
use crate::opkind::OpKind;
use crate::role::ToolRole;
use crate::shapes::S;
use crate::toolpath::{Output, ToolGeo, FLOOR_RIDGE};

/// The wood (mm) that has to stay between the pocket and the plug's cut: a thinner wall breaks off, and the pocket's edge with it.
const WALL: f64 = 0.5;
/// The moves are looked at every so many mm.
const STEP: f64 = 0.5;

/// Two outlines are each other's mirror image when their areas and lengths differ by no more than this part.
const ALIKE: f64 = 1e-3;

/// An operation's region with what is asked of it more than once.
struct Shape {
    op: usize,
    region: Vec<Path>,
    /// x0, y0, x1, y1 (mm)
    bounds: [f64; 4],
    area: f64,
    length: f64,
}

impl Shape {
    fn new(d: &ProjectData, op: usize) -> Option<Self> {
        let region = region_of(d, op);
        let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        let mut length = 0.0;
        for path in &region {
            for (i, p) in path.iter().enumerate() {
                let q = path[(i + 1) % path.len()];
                length += ((q[0] - p[0]) as f64).hypot((q[1] - p[1]) as f64) / S;
                grow(&mut b, p[0] as f64 / S, p[1] as f64 / S);
            }
        }
        (!region.is_empty()).then(|| Shape {
            op,
            bounds: b,
            area: region
                .iter()
                .map(|p| crate::clip::area(p))
                .sum::<f64>()
                .abs()
                / (S * S),
            length,
            region,
        })
    }

    /// The same shape, also when it is mirrored or turned.
    fn alike(&self, o: &Shape) -> bool {
        let near = |a: f64, b: f64| (a - b).abs() <= ALIKE * a.max(b);
        near(self.area, o.area) && near(self.length, o.length)
    }

    /// Whether every outline of it is one of `o` too: some of the plugs of an operation can be on another sheet.
    fn is_of(&self, o: &Shape) -> bool {
        let size = |path: &Path| {
            let sides = (0..path.len()).map(|i| (path[i], path[(i + 1) % path.len()]));
            let length = sides.map(|(p, q)| ((q[0] - p[0]) as f64).hypot((q[1] - p[1]) as f64));
            (crate::clip::area(path).abs(), length.sum::<f64>())
        };
        let near = |a: f64, b: f64| (a - b).abs() <= ALIKE * a.max(b);
        let all: Vec<(f64, f64)> = o.region.iter().map(size).collect();
        (self.region.iter().map(size))
            .all(|(a, l)| all.iter().any(|(b, m)| near(a, *b) && near(l, *m)))
    }
}

fn grow(b: &mut [f64; 4], x: f64, y: f64) {
    *b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
}

pub(super) fn inlay(d: &ProjectData, out: &Output) -> Vec<Finding> {
    if !d.ops.iter().any(|o| o.p.kind == OpKind::Plug) {
        return vec![];
    }
    // (on another sheet than the plug the pocket has no shapes: see `on_two_sheets`)
    let pockets: Vec<Shape> = (0..d.ops.len())
        .filter(|&k| d.ops[k].p.kind == OpKind::Inlay)
        .filter_map(|k| Shape::new(d, k))
        .collect();
    let mut found = Vec::new();
    for (k, o) in d.ops.iter().enumerate() {
        if o.p.kind != OpKind::Plug || pockets.is_empty() {
            continue;
        }
        if let Some(plug) = Shape::new(d, k) {
            found.extend(reach(d, out, k, &pockets));
            let own: Vec<usize> = pockets
                .iter()
                .filter(|p| p.alike(&plug))
                .map(|p| p.op)
                .collect();
            found.extend(mismatch(d, k, &own));
        }
    }
    found
}

/// The plugs on a sheet that has no pocket of their shape, held to the pockets of their shape on the other sheets. `job`: what is cut
/// from that sheet.
pub(super) fn on_two_sheets(whole: &ProjectData, _: usize, job: &ProjectData) -> Vec<Finding> {
    let of = |d: &ProjectData, kind: OpKind| -> Vec<Shape> {
        (0..d.ops.len())
            .filter(|&k| d.ops[k].p.kind == kind)
            .filter_map(|k| Shape::new(d, k))
            .collect()
    };
    let mut plugs = of(job, OpKind::Plug);
    if plugs.is_empty() {
        return vec![];
    }
    let here = of(job, OpKind::Inlay);
    plugs.retain(|plug| !here.iter().any(|p| plug.is_of(p)));
    let cut = crate::expand::cutting(whole);
    let pockets = of(cut.as_ref(), OpKind::Inlay);
    (plugs.iter())
        .filter_map(|plug| {
            let own = pockets.iter().filter(|p| plug.is_of(p));
            mismatch(job, plug.op, &own.map(|p| p.op).collect::<Vec<_>>())
        })
        .collect()
}

/// For every pocket the first move of plug `k` that takes the wood beside it, or from inside it.
fn reach(d: &ProjectData, out: &Output, k: usize, pockets: &[Shape]) -> Vec<Finding> {
    // per tool its moves in the wood, their box, and how far from its line it leaves no wall
    let mut cuts = Vec::new();
    for role in [ToolRole::Main, ToolRole::Second] {
        let Some(tool) = tool_of(d, k, role) else {
            continue;
        };
        let low = |m: &crate::toolpath::Move| m.from[2].min(m.to[2]);
        let mut moves: Vec<_> = out
            .moves
            .iter()
            .enumerate()
            .filter(|(_, m)| m.op == k && m.cut && m.role == role && low(m) < -0.01)
            .collect();
        let deepest = moves.iter().map(|(_, m)| low(m)).fold(0.0, f64::min);
        if role == ToolRole::Main {
            // the V-bit is widest at its deepest, and follows the plug's outside there. The end mill is as wide at every depth, and
            // may clear a hole deeper than it cuts the plug out
            moves.retain(|(_, m)| low(m) <= deepest + 0.01);
        }
        let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        for (_, m) in &moves {
            grow(&mut b, m.from[0], m.from[1]);
            grow(&mut b, m.to[0], m.to[1]);
        }
        cuts.push((moves, b, ToolGeo::new(tool).r_at(-deepest) + WALL));
    }
    let mut all = Vec::new();
    for p in pockets {
        let mut found: Option<Finding> = None;
        for (moves, b, r) in &cuts {
            let c = &p.bounds;
            if b[0] > c[2] + r || b[2] < c[0] - r || b[1] > c[3] + r || b[3] < c[1] - r {
                continue;
            }
            let near = Zone::new(crate::clip::offset(&p.region, r * S, 0.01 * S));
            for &(i, m) in moves {
                let n = ((m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]) / STEP).ceil();
                let at =
                    |j: usize, a: usize| m.from[a] + (m.to[a] - m.from[a]) * j as f64 / n.max(1.0);
                if !(0..=n as usize).any(|j| near.contains(at(j, 0), at(j, 1))) {
                    continue;
                }
                found.get_or_insert_with(|| Finding { sheet: None, remedy: None,
                    kind: Kind::PlugReach,
                    op: Some(k),
                    mv: Some(i),
                    at: m.to,
                    count: 0,
                    clamps: vec![],
                    msg: tr_f(
                        "{plug} cuts away the wood beside {pocket}: they are too close together. Move the plug away, cut it from a sheet of its own, or use a thinner end mill.",
                        &[("plug", &op_name(d, k)), ("pocket", &op_name(d, p.op))],
                    ),
                }).count += 1;
            }
        }
        all.extend(found);
    }
    all
}

/// How deep an inlay's V-bit goes: the operation's depth, no deeper than the bit is wide enough for.
fn depth(d: &ProjectData, k: usize, bit: &ToolGeo) -> f64 {
    d.ops[k].p.depth.min(bit.z_full)
}

/// Plug `k` when none of `pockets` (those that can be its own) is cut for it: with a V-bit of the same slope, and deep enough that the
/// walls meet before the plug stands on the floor. A pocket deeper than the plug asks for only has more room under it, and another tip
/// radius is worked into each half's own path.
fn mismatch(d: &ProjectData, k: usize, pockets: &[usize]) -> Option<Finding> {
    let geo = |op: usize| tool_of(d, op, ToolRole::Main).map(ToolGeo::new);
    let bit = geo(k)?;
    let same_slope = |p: usize| geo(p).is_none_or(|b| (b.tn - bit.tn).abs() < 1e-3);
    // the room that has to stay under it for the ridges on the pocket's floor, or what the operation asks when that is less
    let fit = d.ops[k].p.fit.unwrap_or(0.3).max(0.0);
    let deepest = depth(d, k, &bit) - (fit - FLOOR_RIDGE).max(0.0);
    let deep = |p: usize| geo(p).is_none_or(|b| depth(d, p, &b) >= deepest - 1e-6);
    if pockets.iter().any(|&p| same_slope(p) && deep(p)) {
        return None;
    }
    // the Inlay button puts the plug after its pocket
    let p = *pockets.iter().rfind(|&&p| p < k).or(pockets.first())?;
    let values = [
        ("plug", &op_name(d, k) as &dyn std::fmt::Display),
        ("pocket", &op_name(d, p)),
    ];
    Some(Finding {
        sheet: None,
        // walls of another angle need the same V-bit; the depth is right
        remedy: (!same_slope(p)).then_some(crate::toolpath::note::Remedy::Tool {
            op: Some(k),
            role: crate::role::ToolRole::Main,
        }),
        kind: Kind::PlugMismatch,
        op: Some(k),
        mv: None,
        at: [0.0; 3],
        count: 1,
        clamps: vec![],
        msg: if same_slope(p) {
            tr_f(
                "{plug} is cut deeper than {pocket}: the plug can stand on the pocket's floor with a gap all round. Give both the same depth and V-bit.",
                &values,
            )
        } else {
            tr_f(
                "{plug} and {pocket} are cut with V-bits of different angles: their walls do not meet. Give both the same V-bit.",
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
    use crate::sheets::PlugPlace;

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

    /// The plug on a sheet of its own.
    fn apart(d: &mut ProjectData) {
        let (pocket, plug) = (d.ops[0].id, d.ops[1].id);
        shapes::put_plug_on_sheet(d, pocket, plug, &PlugPlace::OwnBoard).unwrap();
    }

    fn found(d: &ProjectData) -> Vec<(Kind, Option<usize>)> {
        crate::sheets::generate(d, Units::Metric)
            .unwrap()
            .iter()
            .flat_map(|s| super::super::run_sheet(d, s.index, &s.data, &s.out))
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
        // on a sheet of its own it cannot
        apart(&mut d);
        assert_eq!(found(&d), []);
    }

    #[test]
    fn a_plug_cut_for_another_pocket_is_said() {
        let no = [(Kind::PlugMismatch, Some(1))];
        for board in [false, true] {
            let mut d = job();
            if board {
                apart(&mut d);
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

    /// One operation cuts the plugs of two pockets, each on a sheet of its own: both are held to their pockets.
    #[test]
    fn a_plug_apart_from_the_others_of_its_operation_is_held_to_its_pocket() {
        let mut f = shapes::blank_project();
        let d = &mut f.data;
        (d.stock.w, d.stock.h, d.stock.t) = (300.0, 90.0, 12.0);
        for (a, b) in [([20.0, 20.0], [60.0, 50.0]), ([80.0, 20.0], [105.0, 60.0])] {
            d.loops.push(shapes::new_rect(a, b, 0.0, None));
        }
        crate::ids::normalize(d);
        let sel = d.loops.iter().map(|l| l.id).collect();
        assert!(shapes::add_operation(d, &sel, OpKind::Inlay).is_none());
        apart(d);
        let mut third = d.sheets[0].clone();
        (third.id, third.y) = (crate::ids::ObjectId::NONE, 500.0);
        d.sheets.push(third);
        crate::ids::normalize(d);
        let plug = d.ops[1].id;
        let one = d
            .loops
            .iter_mut()
            .rfind(|l| l.uses_operation(plug))
            .unwrap();
        shapes::translate(one, 0.0, 500.0);
        assert_eq!(found(d), []);
        d.ops[0].p.depth = 2.0;
        assert_eq!(found(d), [(Kind::PlugMismatch, Some(1)); 2]);
    }

    /// The end mill clears a hole of the plug to another depth than it cuts the plug out: both count.
    #[test]
    fn a_pocket_inside_the_hole_of_a_plug_is_said() {
        let mut f = shapes::blank_project();
        let d = &mut f.data;
        (d.stock.w, d.stock.h, d.stock.t) = (260.0, 90.0, 12.0);
        for (a, b) in [([20.0, 20.0], [80.0, 60.0]), ([28.0, 28.0], [72.0, 52.0])] {
            d.loops.push(shapes::new_rect(a, b, 0.0, None));
        }
        crate::ids::normalize(d);
        let sel = d.loops.iter().map(|l| l.id).collect();
        assert!(shapes::add_operation(d, &sel, OpKind::Inlay).is_none());
        assert_eq!(found(d), []);
        // a second pocket in the middle of the plug's hole
        let plug = d.ops[1].id;
        let k = d.ops.iter().position(|o| o.id == plug).unwrap();
        let b = Shape::new(d, k).unwrap().bounds;
        let c = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
        let mut other = d.ops[0].clone();
        other.id = d.new_operation_id();
        let mut l = shapes::new_rect(
            [c[0] - 5.0, c[1] - 5.0],
            [c[0] + 5.0, c[1] + 5.0],
            0.0,
            None,
        );
        l.add_operation(other.id);
        d.loops.push(l);
        d.ops.insert(0, other);
        crate::ids::normalize(d);
        assert_eq!(found(d), [(Kind::PlugReach, Some(2))]);
    }

    /// Two inlays of other sizes and depths: each plug is held to its own pocket, wherever it stands in the list.
    #[test]
    fn a_plug_is_held_to_the_pocket_of_its_own_shape() {
        let mut f = shapes::blank_project();
        let d = &mut f.data;
        (d.stock.w, d.stock.h, d.stock.t) = (200.0, 120.0, 12.0);
        for (a, b) in [([20.0, 15.0], [50.0, 35.0]), ([20.0, 70.0], [60.0, 90.0])] {
            d.loops.push(shapes::new_rect(a, b, 0.0, None));
            crate::ids::normalize(d);
            let sel = [d.loops.last().unwrap().id].into_iter().collect();
            assert!(shapes::add_operation(d, &sel, OpKind::Inlay).is_none());
        }
        // pocket, pocket, plug, plug
        d.ops.swap(1, 2);
        assert_eq!(found(d), []);
        d.ops[0].p.depth = 2.0;
        assert_eq!(found(d), [(Kind::PlugMismatch, Some(2))]);
        let msg = &super::super::run(d, &crate::generate(d, Units::Metric).unwrap())
            .into_iter()
            .find(|f| f.kind == Kind::PlugMismatch)
            .unwrap()
            .msg;
        assert!(msg.contains(&op_name(d, 0)), "{msg}");
        // without its own pocket there is nothing to hold it to
        let own = d.ops[0].id;
        d.loops.retain(|l| !l.uses_operation(own));
        assert_eq!(found(d), []);
    }

    /// Each half's path is worked out for its own tip, so the walls meet all the same.
    #[test]
    fn another_tip_radius_is_no_mismatch() {
        let mut d = job();
        let mut bit = tool_of(&d, 0, ToolRole::Main).unwrap().clone();
        (bit.id, bit.tip) = ("other".into(), 0.1);
        d.tools.push(bit);
        d.ops[0].p.tool = "other".into();
        assert_eq!(found(&d), []);
    }

    /// `d` with everything in a group, in another group, turned and mirrored.
    fn grouped(d: &ProjectData, turn: f64, mirror: bool) -> ProjectData {
        let mut f = shapes::blank_project();
        f.data = d.clone();
        for place in [Some((turn, mirror)), None] {
            let mut doc = crate::document::Document::new(f.clone(), String::new());
            let d = doc.data();
            let all = d.loops.iter().map(|l| l.id);
            let all = all.chain(d.instances.iter().map(|i| i.id)).collect();
            crate::commands::groups::group(&mut doc, &all).unwrap();
            f.data = doc.data().clone();
            if let Some((turn, mirror)) = place {
                (f.data.instances[0].rot_deg, f.data.instances[0].mirror) = (turn, mirror);
                // a group holds two objects or more: one that nothing cuts
                let other = shapes::new_rect([0.0, 0.0], [2.0, 2.0], 0.0, None);
                f.data.loops.push(other);
            }
        }
        assert!(f.data.loops.is_empty() && f.data.parts.len() == 2);
        // the plug's own sheet goes to where the plug lies now
        let cut = crate::expand::cutting(&f.data);
        let b = Shape::new(cut.as_ref(), 1).unwrap().bounds;
        for sheet in &mut f.data.sheets {
            (sheet.x, sheet.y) = (b[0].floor() - 5.0, b[1].floor() - 5.0);
        }
        f.data
    }

    /// In turned and mirrored groups the same is said as on the drawing: too close, cut for another pocket, or nothing.
    #[test]
    fn an_inlay_in_a_group_is_looked_at_like_one_on_the_drawing() {
        let good = job();
        let (mut near, mut shallow) = (good.clone(), good.clone());
        let mill = near.ops[1].p.tool2.clone().unwrap();
        near.tools.iter_mut().find(|t| t.id == mill).unwrap().dia = 12.0;
        shallow.ops[0].p.depth = 2.0;
        let mut own = shallow.clone();
        apart(&mut own);
        for (d, want) in [
            (good, vec![]),
            (near, vec![(Kind::PlugReach, Some(1))]),
            (shallow, vec![(Kind::PlugMismatch, Some(1))]),
            (own, vec![(Kind::PlugMismatch, Some(1))]),
        ] {
            assert_eq!(found(&d), want);
            for (turn, mirror) in [(0.0, false), (33.0, false), (90.0, true), (201.7, true)] {
                let g = grouped(&d, turn, mirror);
                assert_eq!(found(&g), want, "turned {turn}, mirrored {mirror}");
            }
        }
    }
}
