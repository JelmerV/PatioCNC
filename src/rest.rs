//! Rest machining: what a big cutter leaves in a pocket, and the area a smaller cutter has to visit to clear it.
//! A round cutter of radius `rb` reaches every point of the pocket that a disc of that radius can touch while staying inside, which is
//! the pocket "opened" by the disc (shrunk by `rb`, grown back by `rb`). What it cannot reach is the pocket minus that: the corners, and
//! any part narrower than the cutter.
use crate::clip::{self, BoolKind, Path};
use crate::model::Tool;

const S: f64 = 1000.0;
/// Leftovers narrower than this (mm, twice) are rounding noise along the walls, not material.
const SLIVER: f64 = 0.1;

fn off(p: &[Path], d_mm: f64) -> Vec<Path> {
    clip::offset(p, d_mm * S, S * 0.01)
}

/// The material a cutter of radius `rb` (mm) leaves in `region`, as closed paths.
pub fn leftover(region: &[Path], rb: f64) -> Vec<Path> {
    if region.is_empty() {
        return vec![];
    }
    let reached = off(&off(region, -rb), rb);
    let left = if reached.is_empty() {
        region.to_vec()
    } else {
        clip::boolean(BoolKind::Difference, region, &reached)
    };
    // drop slivers: shrink and grow back, which removes everything narrower than twice SLIVER
    let shrunk = off(&left, -SLIVER);
    if shrunk.is_empty() {
        return vec![];
    }
    off(&shrunk, SLIVER)
}

/// Whether `rest` can clean up after `main`: both are flat end mills, it is the smaller one, and it has the values a cut needs.
pub fn usable(main: &Tool, rest: &Tool) -> bool {
    main.shape == "flat"
        && rest.shape == "flat"
        && rest.dia < main.dia - 1e-9
        && [rest.dia, rest.so, rest.feed, rest.plunge, rest.pd]
            .iter()
            .all(|v| *v > 0.0)
}

/// The area for the smaller cutter of radius `rs` (mm): the leftover, grown by the cutter's diameter and cut to the pocket, so a pocket
/// of it with that cutter covers the leftover. `also`: places (a point and a radius, mm) the cutter has to visit besides, for its corner
/// reliefs. Empty when there is nothing to clear.
pub fn cleanup_region(region: &[Path], rb: f64, rs: f64, also: &[([f64; 2], f64)]) -> Vec<Path> {
    let mut l = leftover(region, rb);
    for (p, r) in also {
        let at = p.map(|v| (v * S).round() as i64);
        let disc = clip::stroke(&[vec![at, [at[0] + 1, at[1]]]], r * S, S * 0.01);
        l = clip::boolean(BoolKind::Union, &l, &disc);
    }
    if l.is_empty() {
        return vec![];
    }
    // a disc of radius rs that touches the leftover reaches 2 rs from it, so the pocket for the small cutter must hold all of that
    let grown = off(&l, 2.0 * rs);
    clip::boolean(BoolKind::Intersect, region, &grown)
}

pub fn area_mm2(p: &[Path]) -> f64 {
    p.iter().map(|q| clip::area(q)).sum::<f64>() / (S * S)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::role::ToolRole;

    fn rect(w: f64, h: f64) -> Vec<Path> {
        vec![vec![
            [0, 0],
            [(w * S) as i64, 0],
            [(w * S) as i64, (h * S) as i64],
            [0, (h * S) as i64],
        ]]
    }

    #[test]
    fn a_square_pocket_leaves_the_corners() {
        let r = rect(40.0, 30.0);
        let l = leftover(&r, 3.0);
        // four corners, each (1 - pi/4) r^2 of material
        let want = 4.0 * (1.0 - std::f64::consts::FRAC_PI_4) * 9.0;
        let got = area_mm2(&l);
        assert!((got - want).abs() < 0.5, "{got} vs {want}");
        assert_eq!(l.len(), 4);
    }

    #[test]
    fn a_cutter_as_small_as_the_pocket_features_leaves_almost_nothing() {
        assert!(area_mm2(&leftover(&rect(40.0, 30.0), 0.1)) < 0.01);
    }

    #[test]
    fn a_slot_narrower_than_the_cutter_is_all_left() {
        let r = rect(40.0, 4.0);
        let l = leftover(&r, 3.0);
        assert!((area_mm2(&l) - 160.0).abs() < 1.0, "{}", area_mm2(&l));
    }

    #[test]
    fn the_cleanup_region_stays_inside_the_pocket_and_covers_the_corners() {
        let r = rect(40.0, 30.0);
        let c = cleanup_region(&r, 3.0, 1.0, &[]);
        assert!(!c.is_empty());
        let a = area_mm2(&c);
        assert!(a < area_mm2(&r) / 4.0, "{a}");
        // inside the pocket
        let out = clip::boolean(BoolKind::Difference, &c, &r);
        assert!(area_mm2(&out) < 1e-6);
        // it holds every corner leftover
        let l = leftover(&r, 3.0);
        let miss = clip::boolean(BoolKind::Difference, &l, &c);
        assert!(area_mm2(&miss) < 0.01, "{}", area_mm2(&miss));
    }

    fn pocket_project(rest: bool) -> crate::model::ProjectData {
        let mut f = crate::shapes::blank_project();
        f.data.machine = Some(crate::model::Machine::default());
        f.data.tools = crate::setup::starter_tools(Default::default());
        let by = |n: &str| {
            f.data
                .tools
                .iter()
                .find(|t| t.name == n)
                .unwrap()
                .id
                .clone()
        };
        let (big, small) = (by("6 mm flat end mill"), by("2 mm flat end mill"));
        f.data.stock.w = 100.0;
        f.data.stock.h = 80.0;
        f.data.stock.t = 10.0;
        let mut p = crate::shapes::default_op_params(&big);
        p.kind = crate::opkind::OpKind::Pocket;
        p.depth = 4.0;
        if rest {
            p.rest = Some(small);
        }
        f.data.ops.push(crate::model::Operation {
            name: String::new(),
            id: crate::ids::OperationId::from_wire(1).unwrap(),
            p,
        });
        f.data.oid = 1;
        f.data.act = crate::ids::OperationId::from_wire(1);
        f.data.loops.push(crate::shapes::new_rect(
            [20.0, 20.0],
            [80.0, 60.0],
            0.0,
            crate::ids::OperationId::from_wire(1),
        ));
        crate::ids::normalize(&mut f.data);
        f.data
    }

    #[test]
    fn the_small_tool_comes_in_after_the_big_one_and_stays_in_the_corners() {
        use crate::{generate, Units};
        let plain = generate(&pocket_project(false), Units::Metric).unwrap();
        let both = generate(&pocket_project(true), Units::Metric).unwrap();
        assert_eq!(
            plain
                .lines
                .iter()
                .filter(|l| l.starts_with("(Tool:"))
                .count(),
            1
        );
        let tools: Vec<&String> = both
            .lines
            .iter()
            .filter(|l| l.starts_with("(Tool:"))
            .collect();
        assert_eq!(tools.len(), 2, "{tools:?} {:?}", both.notes);
        assert!(tools[1].contains("2 mm"), "{tools:?}");
        // a tool change stop sits between them, and the cleanup is short next to the main pocket
        assert!(both.lines.iter().any(|l| l.starts_with("M0")));
        let extra = both.cut_len_mm - plain.cut_len_mm;
        assert!(
            extra > 0.0 && extra < plain.cut_len_mm / 2.0,
            "{extra} of {}",
            plain.cut_len_mm
        );
        // the cleanup never leaves the pocket (tool centre at least a radius inside the walls) and reaches the corners
        let at = both
            .lines
            .iter()
            .position(|l| l.contains("corners and narrow parts"))
            .unwrap();
        let (mut minx, mut maxx, mut miny, mut maxy) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
        for l in both.lines[at..].iter().filter(|l| l.starts_with("G1")) {
            for w in l.split_whitespace() {
                let v = |p: &str| w.strip_prefix(p).and_then(|x| x.parse::<f64>().ok());
                if let Some(x) = v("X") {
                    minx = minx.min(x);
                    maxx = maxx.max(x);
                }
                if let Some(y) = v("Y") {
                    miny = miny.min(y);
                    maxy = maxy.max(y);
                }
            }
        }
        assert!(
            minx >= 21.0 - 1e-6
                && maxx <= 79.0 + 1e-6
                && miny >= 21.0 - 1e-6
                && maxy <= 59.0 + 1e-6,
            "{minx} {maxx} {miny} {maxy}"
        );
        assert!(
            minx < 22.0 && maxx > 78.0 && miny < 22.0 && maxy > 58.0,
            "{minx} {maxx} {miny} {maxy}"
        );
    }

    /// How far (mm) from the point `p` the cuts of a tool in `role` with radius `r` stay; 0 or less: they reach it.
    fn clear_of(o: &crate::toolpath::Output, role: ToolRole, r: f64, p: [f64; 2]) -> f64 {
        (o.moves.iter())
            .filter(|m| m.role == role && m.cut && m.to[2] < -3.9)
            .map(|m| {
                let d = [m.to[0] - m.from[0], m.to[1] - m.from[1]];
                let l2 = d[0] * d[0] + d[1] * d[1];
                let t = ((p[0] - m.from[0]) * d[0] + (p[1] - m.from[1]) * d[1]) / l2.max(1e-12);
                let t = t.clamp(0.0, 1.0);
                (m.from[0] + d[0] * t - p[0]).hypot(m.from[1] + d[1] * t - p[1]) - r
            })
            .fold(f64::MAX, f64::min)
    }

    const SQUARE: [[f64; 2]; 4] = [[20.0, 20.0], [80.0, 20.0], [80.0, 60.0], [20.0, 60.0]];

    /// With a Corners tool the big tool clears the pocket without reliefs, and the small one cuts them to its own size.
    #[test]
    fn the_cleanup_tool_cuts_the_reliefs() {
        use crate::{generate, Units};
        for style in ["dogbone", "tbone", "tbone-short"] {
            for leave in [None, Some(0.3)] {
                let mut d = pocket_project(true);
                (d.ops[0].p.corners, d.ops[0].p.w_leave) = (Some(style.into()), leave);
                let o = generate(&d, Units::Metric).unwrap();
                let what = format!("{style} {leave:?}: {:?}", o.notes);
                for c in SQUARE {
                    // the 6 mm tool stays in its round corner, the 2 mm one touches the corner point and goes no further
                    let big = clear_of(&o, ToolRole::Main, 3.0, c);
                    let want = 3.0 * (std::f64::consts::SQRT_2 - 1.0);
                    assert!((big - want).abs() < 0.02, "{big} {what}");
                    let small = clear_of(&o, ToolRole::Second, 1.0, c);
                    assert!(small.abs() < 0.02, "{small} {what}");
                }
                // nothing but the reliefs of the small tool leaves the pocket
                let far = |to: [f64; 3], r: f64| {
                    let [x, y, _] = to;
                    [20.0 - x + r, x + r - 80.0, 20.0 - y + r, y + r - 60.0]
                        .into_iter()
                        .fold(f64::MIN, f64::max)
                };
                for m in o.moves.iter().filter(|m| m.cut) {
                    let (r, most) = match m.role {
                        ToolRole::Main => (3.0, 0.0),
                        _ => (1.0, if style == "dogbone" { 0.3 } else { 1.0 }),
                    };
                    assert!(far(m.to, r) <= most + 0.01, "{} {what}", far(m.to, r));
                }
            }
        }
    }

    /// A Corners tool that cannot be used leaves the reliefs to the main tool.
    #[test]
    fn without_a_usable_cleanup_tool_the_main_tool_cuts_the_reliefs() {
        use crate::{generate, Units};
        let mut d = pocket_project(false);
        d.ops[0].p.corners = Some("dogbone".into());
        let alone = generate(&d, Units::Metric).unwrap();
        // the pocket's own tool is no smaller than itself
        d.ops[0].p.rest = Some(d.ops[0].p.tool.clone());
        let same = generate(&d, Units::Metric).unwrap();
        for o in [&alone, &same] {
            for c in SQUARE {
                assert!(clear_of(o, ToolRole::Main, 3.0, c).abs() < 0.02);
            }
        }
    }

    /// Wide corners, of which the big tool leaves next to nothing, get the small tool's relief; corners that are only in the cleanup
    /// area, where it ends in the open pocket, and those too sharp get none.
    #[test]
    fn only_the_corners_of_the_shape_get_the_small_relief() {
        use crate::{generate, Units};
        let around = |n: usize| -> Vec<[f64; 2]> {
            (0..n)
                .map(|i| (i as f64 * std::f64::consts::TAU / n as f64).sin_cos())
                .map(|(s, c)| [50.0 + 18.0 * c, 40.0 + 18.0 * s])
                .collect()
        };
        // corners of 60, 90, 120 and 135 degrees
        for n in [3, 4, 6, 8] {
            let pts = around(n);
            let mut d = pocket_project(true);
            d.ops[0].p.corners = Some("dogbone".into());
            let op = crate::ids::OperationId::from_wire(1);
            d.loops = vec![crate::shapes::new_poly(&pts, true, op).unwrap()];
            let o = generate(&d, Units::Metric).unwrap();
            for c in &pts {
                let small = clear_of(&o, ToolRole::Second, 1.0, *c);
                assert!(small.abs() < 0.03, "{n} corners: {small} {:?}", o.notes);
            }
            // away from the corners the small tool stays a radius off the walls
            let walls = crate::toolpath::relief_lines(
                &[pts
                    .iter()
                    .map(|p| p.map(|v| (v * S).round() as i64))
                    .collect()],
                true,
                crate::opsettings::Corners::Dogbone,
                1.0,
            );
            for m in (o.moves.iter()).filter(|m| m.cut && m.role == ToolRole::Second) {
                let p = [m.to[0], m.to[1]];
                let off = (0..n)
                    .map(|i| {
                        let (a, b) = (pts[i], pts[(i + 1) % n]);
                        let l = (b[0] - a[0]).hypot(b[1] - a[1]);
                        ((b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])) / l
                    })
                    .fold(f64::MAX, f64::min);
                let relief = |(_, [_, end]): &([f64; 2], [[f64; 2]; 2])| {
                    (end[0] - p[0]).hypot(end[1] - p[1]) < 0.03
                };
                assert!(
                    off > 0.98 || walls.iter().any(relief),
                    "{n} corners: {off} at {p:?}"
                );
            }
        }
        // a corner of 27 degrees gets no relief, and a note
        let mut d = pocket_project(true);
        d.ops[0].p.corners = Some("dogbone".into());
        let op = crate::ids::OperationId::from_wire(1);
        let wedge = [[20.0, 20.0], [80.0, 20.0], [20.0, 50.0]];
        d.loops = vec![crate::shapes::new_poly(&wedge, true, op).unwrap()];
        let o = generate(&d, Units::Metric).unwrap();
        assert!(clear_of(&o, ToolRole::Second, 1.0, wedge[1]) > 1.0);
        let n = (o.notes.iter()).filter(|n| n.contains("no corner relief"));
        assert_eq!(n.count(), 1, "{:?}", o.notes);
    }

    /// A pocket the Corners tool cuts whole gets that tool's reliefs.
    #[test]
    fn a_pocket_cut_whole_by_the_corners_tool_gets_its_reliefs() {
        use crate::{generate, Units};
        let mut d = pocket_project(true);
        d.ops[0].p.corners = Some("dogbone".into());
        let op = crate::ids::OperationId::from_wire(1);
        d.loops = vec![crate::shapes::new_rect([20.0, 20.0], [80.0, 24.0], 0.0, op)];
        let o = generate(&d, Units::Metric).unwrap();
        for c in [[20.0, 20.0], [80.0, 20.0], [80.0, 24.0], [20.0, 24.0]] {
            let small = clear_of(&o, ToolRole::Second, 1.0, c);
            assert!(small.abs() < 0.02, "{small}");
        }
    }

    #[test]
    fn a_bigger_cleanup_tool_is_refused_with_a_note() {
        use crate::{generate, Units};
        let mut d = pocket_project(true);
        d.ops[0].p.rest = Some(
            d.tools
                .iter()
                .find(|t| t.name == "8 mm flat end mill")
                .unwrap()
                .id
                .clone(),
        );
        let o = generate(&d, Units::Metric).unwrap();
        assert!(
            o.notes.iter().any(|n| n.contains("must be smaller")),
            "{:?}",
            o.notes
        );
        assert_eq!(
            o.lines.iter().filter(|l| l.starts_with("(Tool:")).count(),
            1
        );
    }

    #[test]
    fn the_checker_and_the_simulation_know_the_cleanup_tool() {
        use crate::{generate, Units};
        let d = pocket_project(true);
        let o = generate(&d, Units::Metric).unwrap();
        // the corner passes are made by the second tool, which is the 2 mm one
        assert!(o.moves.iter().any(|m| m.role == ToolRole::Second && m.cut));
        assert!((crate::checks::tool_of(&d, 0, ToolRole::Second).unwrap().dia - 2.0).abs() < 1e-9);
        let f = crate::checks::run(&d, &o);
        assert!(
            !f.iter().any(|f| f.kind == crate::checks::Kind::Overcut),
            "{:?}",
            f.iter().map(|f| &f.msg).collect::<Vec<_>>()
        );
        // reading the program back agrees about which moves are the second tool's
        let r = crate::replay::replay(&o.lines, &d);
        assert!(r.moves.iter().any(|m| m.role == ToolRole::Second && m.cut));
    }

    #[test]
    fn a_pocket_narrower_than_its_tool_says_so_and_names_a_tool_that_fits() {
        use crate::{generate, Units};
        let mut d = pocket_project(false);
        d.loops = vec![crate::shapes::new_rect(
            [20.0, 20.0],
            [80.0, 24.0],
            0.0,
            crate::ids::OperationId::from_wire(1),
        )]; // 4 mm wide
        let e = generate(&d, Units::Metric).unwrap_err();
        assert!(
            e.starts_with(
                "No toolpath. Operation 1: nothing is cut, because the 6 mm flat end mill"
            ),
            "{e}"
        );
        assert!(
            e.contains("is at most 4 mm wide.") && e.contains("Use your 3 mm flat end mill"),
            "{e}"
        );
        assert!(!e.contains("attach closed shapes"), "{e}");
        // nothing at all attached: the general advice stays
        d.loops.clear();
        let e = generate(&d, Units::Metric).unwrap_err();
        assert!(!e.is_empty());
    }

    #[test]
    fn open_lines_in_a_pocket_are_named() {
        use crate::{generate, Units};
        let mut d = pocket_project(false);
        d.loops = vec![crate::shapes::new_poly(
            &[[20.0, 20.0], [80.0, 20.0], [80.0, 40.0]],
            false,
            crate::ids::OperationId::from_wire(1),
        )
        .unwrap()];
        let e = generate(&d, Units::Metric).unwrap_err();
        assert!(
            e.contains("Operation 1: nothing is cut, because Pocket needs closed shapes"),
            "{e}"
        );
    }

    #[test]
    fn a_pocket_too_narrow_for_the_main_tool_is_cut_by_the_corners_tool() {
        use crate::{generate, Units};
        let mut d = pocket_project(true);
        d.loops = vec![crate::shapes::new_rect(
            [20.0, 20.0],
            [80.0, 24.0],
            0.0,
            crate::ids::OperationId::from_wire(1),
        )]; // 4 mm wide: the 6 mm cannot enter, the 2 mm can
        let o = generate(&d, Units::Metric).unwrap();
        let tools: Vec<&String> = o.lines.iter().filter(|l| l.starts_with("(Tool:")).collect();
        assert_eq!(tools.len(), 1, "{tools:?}");
        assert!(tools[0].contains("2 mm"), "{tools:?}");
        assert!(o.moves.iter().any(|m| m.cut && m.role == ToolRole::Second));
        let n: Vec<&crate::toolpath::Note> = o
            .notes
            .iter()
            .filter(|n| n.code == crate::toolpath::NoteCode::PocketRestWholePocket)
            .collect();
        assert_eq!(n.len(), 1, "{:?}", o.notes);
        assert!(
            n[0].contains("(at most 4 mm wide)") && n[0].contains("2 mm flat end mill"),
            "{}",
            n[0]
        );
        // the chosen main tool is not used, which is worth a warning
        assert_eq!(n[0].level, crate::toolpath::NoteLevel::Warning);
        // the whole 4 mm slot is cleared: the tool centre runs along it, 1 mm from the walls
        let ys: Vec<f64> = o
            .lines
            .iter()
            .filter(|l| l.starts_with("G1"))
            .flat_map(|l| {
                l.split_whitespace()
                    .filter_map(|w| w.strip_prefix('Y').and_then(|v| v.parse::<f64>().ok()))
                    .collect::<Vec<_>>()
            })
            .collect();
        assert!(
            ys.iter().all(|y| *y >= 21.0 - 1e-6 && *y <= 23.0 + 1e-6),
            "{ys:?}"
        );
        // too wide for the Corners tool as well: the specific message, no toolpath
        d.loops = vec![crate::shapes::new_rect(
            [20.0, 20.0],
            [80.0, 21.0],
            0.0,
            crate::ids::OperationId::from_wire(1),
        )];
        let e = generate(&d, Units::Metric).unwrap_err();
        assert!(e.contains("No toolpath") && e.contains("too narrow"), "{e}");
    }
}
