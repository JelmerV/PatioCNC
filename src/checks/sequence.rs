//! Checks on the order of the operations and on what a Chamfer's tip runs in (CAM plan, Chamfer decisions C1 and C2):
//! - **cut loose**: a profile outside a part that goes through the stock with no holding tabs (and no skin left at the bottom)
//!   frees the part, which can then move or be thrown: always worth a warning;
//! - **loose order**: any other operation that cuts in (or along) a part after the profile that cut it loose;
//! - **chamfer order**: a Chamfer that runs after the profile that cuts its part loose (the same shape, or the outline that
//!   contains it), or before the operation that clears the side its tip runs in. A profile that holds the part with tabs or a
//!   skin may come first: clearing first and chamfering after is the order the maintainer recommends. Before a profile that cuts
//!   the part loose the Chamfer has to run first, and that profile has its own warning;
//! - **chamfer reach**: the side of the edge a Chamfer's tool reaches into, `reach` wide and `depth` deep (from the strategy's
//!   `ChamferReach` note), is not cleared that deep by any operation: the overrun would cut a groove into the stock, a
//!   neighbouring part or a pocket's floor.
//!
//! The clearing an operation does is read from its kind, shapes, depth and tool: an outside profile clears a band its tool's
//! width outside its shapes, an inside one the band inside them, a pocket and a bore their whole shape.
use super::{op_name, region_of, tool_of, Finding, Kind};
use crate::clip::{self, BoolKind, Path};
use crate::i18n::tr_f;
use crate::model::ProjectData;
use crate::opkind::OpKind;
use crate::role::ToolRole;
use crate::shapes::S;
use crate::toolpath::{NoteCode, Output};

/// A cleared side counts when it is this close (mm) to covering what the Chamfer's tool reaches.
const SLACK: f64 = 0.1;

/// How deep operation `j` cuts, mm: a Cut through operation follows the stock, whatever number it still holds.
pub(super) fn depth_of(d: &ProjectData, j: usize) -> f64 {
    d.ops[j].p.effective_depth(d.stock.t)
}

/// Whether operation `j` goes through the stock (within 0.01 mm).
pub(super) fn through(d: &ProjectData, j: usize) -> bool {
    !d.ops[j].p.air && d.stock.t > 0.0 && depth_of(d, j) >= d.stock.t - 0.01
}

/// What an outside profile of `region` leaves standing, a cutter of radius `r` going round it: the parts, and the wood between two of them
/// that the cutter does not get at. A tenth of a millimetre of wood holds nothing. (`r` in clipper units; the outlines come out 0.05 mm
/// larger, so that the points of the parts lie inside them.)
pub(super) fn left_standing(region: &[Path], r: f64) -> Vec<Path> {
    let tip = 0.05 * S;
    let grown = clip::offset(region, r, S * 0.01);
    let bare = clip::offset(&grown, -r - tip, S * 0.01);
    clip::offset(&bare, 2.0 * tip, S * 0.01)
}

/// Whether operation `j`'s holding tabs hold the part: on, lower than the cut (else the generator skips them), wider than nothing
/// and, when placed by hand, at least one of them on every separate part.
fn tabs_hold(d: &ProjectData, j: usize, region: &[Path]) -> bool {
    let o = &d.ops[j];
    let p = &o.p;
    let h = p.tab_h.unwrap_or(2.0);
    let placed = p.tab_pts.as_ref().is_none_or(|pts| {
        let at: Vec<[f64; 2]> = pts
            .iter()
            .filter_map(|t| crate::shapes::tab_resolve(&d.loops, o.id, t).map(|(q, _)| q))
            .collect();
        // a tab holds the piece on whose outer edge it stands: not the frame round a part in its hole, nor one of two parts that stay
        // together because the cutter does not fit between them when it stands there
        let r = tool_of(d, j, ToolRole::Main).map_or(0.0, |t| t.dia / 2.0) * S;
        let left = left_standing(region, r);
        let mut pieces = left.iter().filter(|p| clip::area(p) > 0.0);
        !at.is_empty() && pieces.all(|p| at.iter().any(|q| on_outline(p, *q, 0.15)))
    });
    p.tabs && h > 0.0 && h < depth_of(d, j) - 1e-6 && p.tab_w.unwrap_or(5.0) > 0.0 && placed
}

/// Whether shape `l` lies in a part that the outside profile `j` cuts loose. The profile's tabs can hold some of its parts and not others.
fn in_a_loose_part(d: &ProjectData, j: usize, region: &[Path], l: &crate::model::LoopData) -> bool {
    let own = l.uses_operation(d.ops[j].id);
    let Some(q) = l.path().first().map(|q| q.map(|v| v as f64 / S)) else {
        return false;
    };
    if !own && !crate::toolpath::inside_eo(region, q[0], q[1]) {
        return false;
    }
    // the innermost part round it, with those the cutter leaves wood between: they hold each other
    let r = tool_of(d, j, ToolRole::Main).map_or(0.0, |t| t.dia / 2.0) * S;
    let left = left_standing(region, r);
    let home = |q: [f64; 2]| {
        (0..left.len())
            .filter(|&i| {
                clip::area(&left[i]) > 0.0
                    && crate::toolpath::inside_eo(std::slice::from_ref(&left[i]), q[0], q[1])
            })
            .min_by(|&a, &b| clip::area(&left[a]).total_cmp(&clip::area(&left[b])))
    };
    let Some(at) = home(q) else { return own };
    let together: Vec<Path> = (region.iter())
        .filter(|p| clip::area(p) > 0.0 && home(p[0].map(|v| v as f64 / S)) == Some(at))
        .cloned()
        .collect();
    !tabs_hold(d, j, &together)
}

/// A point of a part of the outside profile `j` that got no tab, when it places them itself: it leaves them out where they are too wide
/// for the way round a small part.
fn without_tab(d: &ProjectData, out: &Output, j: usize, region: &[Path]) -> Option<[f64; 2]> {
    if d.ops[j].p.tab_pts.is_some() {
        return None;
    }
    let dia = tool_of(d, j, ToolRole::Main).map_or(0.0, |t| t.dia);
    clip::offset(region, dia / 2.0 * S, S * 0.01)
        .iter()
        .filter(|o| clip::area(o) > 0.0)
        .find(|o| !marked(out, j, o, dia))
        .and_then(|o| super::separation::middle(std::slice::from_ref(o)))
}

/// That the tabs of operation `j` do not fit round the piece at `at`.
pub(super) fn tabs_do_not_fit(d: &ProjectData, j: usize, at: [f64; 2]) -> String {
    tr_f(
        "{op}: its holding tabs do not fit round a small piece near {x}, {y} mm and are left out there, so the piece comes loose and can tip into the tool or be thrown. Make the tabs narrower.",
        &[
            ("op", &op_name(d, j)),
            ("x", &format!("{:.1}", at[0])),
            ("y", &format!("{:.1}", at[1])),
        ],
    )
}

/// Whether operation `j` has a holding tab of its own making within `reach` mm of the outline (or makes no cut at all to put one in).
pub(super) fn marked(out: &Output, j: usize, outline: &Path, reach: f64) -> bool {
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for q in outline {
        for k in 0..2 {
            lo[k] = lo[k].min(q[k] as f64 / S - reach);
            hi[k] = hi[k].max(q[k] as f64 / S + reach);
        }
    }
    let near = |q: [f64; 2]| (0..2).all(|k| q[k] >= lo[k] && q[k] <= hi[k]);
    (out.tab_marks.iter()).any(|m| m.op == j && near(m.mid) && on_outline(outline, m.mid, reach))
        || !out.moves.iter().any(|m| m.op == j)
}

/// Whether `q` (mm) lies on the outline, within `reach` mm.
pub(super) fn on_outline(outline: &Path, q: [f64; 2], reach: f64) -> bool {
    let mm = |p: &clip::Pt| [p[0] as f64 / S, p[1] as f64 / S];
    outline
        .iter()
        .zip(outline.iter().cycle().skip(1))
        .any(|(a, b)| {
            let (a, b) = (mm(a), mm(b));
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let l2 = dx * dx + dy * dy;
            let t = if l2 > 0.0 {
                (((q[0] - a[0]) * dx + (q[1] - a[1]) * dy) / l2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            (q[0] - a[0] - t * dx).hypot(q[1] - a[1] - t * dy) <= reach
        })
}

/// What operation `j` clears at least `depth` deep, seen from above (scaled paths): `None` when it clears nothing there.
pub(super) fn cleared(d: &ProjectData, j: usize, depth: f64, region: &[Path]) -> Option<Vec<Path>> {
    let p = &d.ops[j].p;
    if p.air || depth_of(d, j) < depth - 0.01 || region.is_empty() {
        return None;
    }
    let kerf = || tool_of(d, j, ToolRole::Main).map_or(0.0, |t| t.dia) * S;
    Some(match p.kind {
        OpKind::Pocket | OpKind::Bore => region.to_vec(),
        OpKind::Outside => clip::boolean(
            BoolKind::Difference,
            &clip::offset(region, kerf(), S * 0.01),
            region,
        ),
        OpKind::Inside => clip::boolean(
            BoolKind::Difference,
            region,
            &clip::offset(region, -kerf(), S * 0.01),
        ),
        _ => return None,
    })
}

/// The part of `band` that `clear` leaves (with [`SLACK`]), when more than a sliver of it.
fn left(band: &[Path], clear: &[Path]) -> Vec<Path> {
    let grown = clip::offset(clear, SLACK * S, S * 0.01);
    let rest = clip::boolean(BoolKind::Difference, band, &grown);
    clip::offset(&rest, -0.05 * S, S * 0.01)
}

/// The stock seen from above, from the drawing's origin to its width and height (scaled path).
fn stock_rect(d: &ProjectData) -> Path {
    let (w, h) = (
        (d.stock.w * S).round() as i64,
        (d.stock.h * S).round() as i64,
    );
    vec![[0, 0], [w, 0], [w, h], [0, h]]
}

/// A point of `paths`, mm.
fn somewhere(paths: &[Path]) -> Option<[f64; 2]> {
    let q = paths.first()?.first()?;
    Some([q[0] as f64 / S, q[1] as f64 / S])
}

/// A finding about operation `op` as a whole, at its first move.
pub(super) fn finding(out: &Output, kind: Kind, op: usize, at: [f64; 3], msg: String) -> Finding {
    Finding {
        remedy: None,
        kind,
        op: Some(op),
        mv: out.moves.iter().position(|m| m.op == op),
        at,
        count: 1,
        msg,
        clamps: vec![],
    }
}

pub(super) fn sequence(d: &ProjectData, out: &Output) -> Vec<Finding> {
    let mut found = Vec::new();
    let n = d.ops.len();
    let regions: Vec<Vec<Path>> = (0..n).map(|j| region_of(d, j)).collect();
    let finding = |kind, op: usize, at: [f64; 3], msg| finding(out, kind, op, at, msg);
    for j in 0..n {
        if d.ops[j].p.kind != OpKind::Outside || regions[j].is_empty() || !through(d, j) {
            continue;
        }
        if !tabs_hold(d, j, &regions[j]) {
            found.push(finding(Kind::CutLoose, j, [0.0; 3], tr_f("{op} cuts the part free: it goes through the stock with no holding tabs, so the part can move or be thrown when it comes loose. Turn on holding tabs, or cut it a little less deep to leave a thin skin at the bottom.", &[("op", &op_name(d, j))])));
        } else if let Some(at) = without_tab(d, out, j, &regions[j]) {
            let msg = tabs_do_not_fit(d, j, at);
            found.push(finding(Kind::CutLoose, j, [at[0], at[1], 0.0], msg));
        }
    }
    // inside before outside: nothing is cut in a part that an earlier operation has cut loose
    for c in 0..n {
        let o = &d.ops[c];
        if o.p.air || o.p.kind == OpKind::Chamfer {
            continue;
        }
        let freed = (0..c).find(|&j| {
            d.ops[j].p.kind == OpKind::Outside
                && through(d, j)
                && !tabs_hold(d, j, &regions[j])
                && (d.loops.iter().filter(|l| l.uses_operation(o.id)))
                    .any(|l| in_a_loose_part(d, j, &regions[j], l))
        });
        if let Some(j) = freed {
            found.push(finding(Kind::LooseOrder, c, [0.0; 3], tr_f("{op} cuts in a part that {other} has already cut loose: the part is no longer held and can move. Move {op2} before {other2}, or turn on holding tabs.", &[("op", &op_name(d, c)), ("other", &op_name(d, j)), ("op2", &op_name(d, c)), ("other2", &op_name(d, j))])));
        }
    }
    for c in 0..n {
        let p = &d.ops[c].p;
        if p.kind != OpKind::Chamfer || p.air || regions[c].is_empty() {
            continue;
        }
        let id = d.ops[c].id;
        let mine: Vec<&crate::model::LoopData> =
            d.loops.iter().filter(|l| l.uses_operation(id)).collect();
        // C2: never after the profile that cuts its part loose
        let loose = |j: usize| {
            d.ops[j].p.kind == OpKind::Outside
                && through(d, j)
                && !tabs_hold(d, j, &regions[j])
                && !regions[j].is_empty()
        };
        for j in 0..c {
            if !loose(j) {
                continue;
            }
            let frees = mine.iter().any(|l| in_a_loose_part(d, j, &regions[j], l));
            if frees {
                found.push(finding(Kind::ChamferOrder, c, [0.0; 3], tr_f("{op} runs after {other}, which cuts its part loose: the part is no longer held when it is chamfered. Move the Chamfer before {other2}.", &[("op", &op_name(d, c)), ("other", &op_name(d, j)), ("other2", &op_name(d, j))])));
                break;
            }
        }
        // C1: the side the tool reaches into is cleared first, as deep as the tip goes
        let Some(note) = out
            .notes
            .iter()
            .find(|n| n.op == Some(c) && n.code == NoteCode::ChamferReach)
        else {
            continue;
        };
        let value = |name: &str| {
            note.context()
                .values
                .iter()
                .find(|v| v.name == name)
                .map(|v| v.value)
        };
        let (Some(depth), Some(reach)) = (value("depth"), value("reach")) else {
            continue;
        };
        let inside = crate::opkind::chamfer_inside(p);
        let r = &regions[c];
        let band = if inside {
            clip::boolean(
                BoolKind::Difference,
                r,
                &clip::offset(r, -reach * S, S * 0.01),
            )
        } else {
            clip::boolean(
                BoolKind::Difference,
                &clip::offset(r, reach * S, S * 0.01),
                r,
            )
        };
        // only the stock can be grooved: an edge on the stock's own edge (a board cut to size) reaches into air there
        let band = if d.stock.w > 0.0 && d.stock.h > 0.0 {
            clip::boolean(BoolKind::Intersect, &band, &[stock_rect(d)])
        } else {
            band
        };
        let clears = |js: &mut dyn Iterator<Item = usize>| -> Vec<Path> {
            js.filter_map(|j| cleared(d, j, depth, &regions[j]))
                .flatten()
                .collect()
        };
        let before = clears(&mut (0..c));
        let rest = left(&band, &clip::simplify_even_odd(&before));
        if rest.is_empty() {
            continue;
        }
        let later = (c + 1..n).find(|&j| {
            cleared(d, j, depth, &regions[j])
                .is_some_and(|cl| !clip::boolean(BoolKind::Intersect, &rest, &cl).is_empty())
        });
        // a later profile that cuts the part loose clears that side after the Chamfer, which is the order it needs: no warning
        if later.is_some_and(|j| loose(j) && left(&rest, &clears(&mut (c + 1..n))).is_empty()) {
            continue;
        }
        let at = somewhere(&rest).map_or([0.0; 3], |q| [q[0], q[1], -depth]);
        let msg = match later {
            Some(j) => tr_f("{op} runs before {other}, which clears the side its tip runs in: move the Chamfer after {other2}, so its overrun cuts only air.", &[("op", &op_name(d, c)), ("other", &op_name(d, j)), ("other2", &op_name(d, j))]),
            None => tr_f("{op} reaches {r} mm beyond the edge and goes {d} mm deep, into material no operation before it removes, first near {x}, {y} mm: it cuts a groove there. Clear that side first (a profile, pocket or bore at least {d2} mm deep), or lower the overrun.", &[("op", &op_name(d, c)), ("r", &format!("{reach:.1}")), ("d", &format!("{depth:.1}")), ("x", &format!("{:.1}", at[0])), ("y", &format!("{:.1}", at[1])), ("d2", &format!("{depth:.1}"))]),
        };
        let kind = if later.is_some() {
            Kind::ChamferOrder
        } else {
            Kind::ChamferReach
        };
        found.push(finding(kind, c, at, msg));
    }
    found
}
