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
use crate::i18n::{tr_f, tr_nf};
use crate::model::ProjectData;
use crate::opkind::OpKind;
use crate::role::ToolRole;
use crate::shapes::S;
use crate::toolpath::{NoteCode, Output};

/// A cleared side counts when it is this close (mm) to covering what the Chamfer's tool reaches.
const SLACK: f64 = 0.1;

/// How deep operation `j` cuts, mm: a Cut through operation follows the stock, whatever number it still holds.
fn depth_of(d: &ProjectData, j: usize) -> f64 {
    d.ops[j].p.effective_depth(d.stock.t)
}

/// Whether operation `j` goes through the stock (within 0.01 mm).
fn through(d: &ProjectData, j: usize) -> bool {
    !d.ops[j].p.air && d.stock.t > 0.0 && depth_of(d, j) >= d.stock.t - 0.01
}

/// The parts a profile cuts loose.
enum Freed {
    /// None of its parts is held.
    All,
    /// Its tabs hold some, or none: the outline of each part, grown by the cutter's radius, the smallest first, and whether it is
    /// held.
    Some(Vec<(Path, bool)>),
}

/// The part that point `x`, `y` is on, of `parts` with the smallest first: one can lie in the hole of another.
fn part_at(parts: &[(Path, bool)], x: f64, y: f64) -> Option<usize> {
    let on = |(c, _): &(Path, bool)| crate::toolpath::inside_eo(std::slice::from_ref(c), x, y);
    parts.iter().position(on)
}

/// How far, mm, point `at` is from the closed path `path` (scaled).
fn distance(path: &Path, at: [f64; 2]) -> f64 {
    let mm = |q: &[i64; 2]| q.map(|v| v as f64 / S);
    let ends = path.iter().zip(path.iter().cycle().skip(1));
    ends.map(|(a, b)| crate::shapes::query::seg_dist(at, mm(a), mm(b)))
        .fold(f64::INFINITY, f64::min)
}

/// The parts that operation `j`, a profile outside `region`, cuts free: it goes through the stock, and no holding tabs hold them. Tabs
/// are there when they are on, lower than the cut (else the generator skips them) and wider than nothing. One ties the two sides of
/// the cut it is on together, so a part is held when there is one in the cut round it, and in every cut round that: a part in the
/// opening of another hangs from what is left in that opening. A tab on the edge of an opening alone holds nothing. Outlines the
/// cutter cannot pass between are one part.
fn freed(d: &ProjectData, j: usize, region: &[Path]) -> Option<Freed> {
    let o = &d.ops[j];
    let p = &o.p;
    if p.kind != OpKind::Outside || region.is_empty() || !through(d, j) {
        return None;
    }
    let h = p.tab_h.unwrap_or(2.0);
    let width = p.tab_w.unwrap_or(5.0);
    if !(p.tabs && h > 0.0 && h < depth_of(d, j) - 1e-6 && width > 0.0) {
        return Some(Freed::All);
    }
    let dia = tool_of(d, j, ToolRole::Main).map_or(0.0, |t| t.dia);
    // the cuts, seen from above: round a part, or along the edge of an opening
    let cuts = clip::offset(region, (dia / 2.0).max(0.01) * S, S * 0.01);
    let tabbed: Vec<bool> = if let Some(placed) = &p.tab_pts {
        let mut tabbed = vec![false; cuts.len()];
        let mut any = false;
        for t in placed {
            let Some((at, _)) = crate::shapes::tab_resolve(&d.loops, o.id, t) else {
                continue;
            };
            any = true;
            // the generator puts it in the nearest cut, unless that is too far (`dressup::tabs::assign_manual`)
            let near = (cuts.iter().map(|c| distance(c, at)).enumerate())
                .min_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((k, _)) = near.filter(|(_, far)| *far <= dia + 1.0) {
                tabbed[k] = true;
            }
        }
        if !any {
            return Some(Freed::All);
        }
        tabbed
    } else {
        // evenly spaced: in every cut long enough for one (`dressup::tabs::resolve_intervals`)
        let length = |c: &Path| {
            let ends = c.iter().zip(c.iter().cycle().skip(1));
            ends.map(|(a, b)| ((b[0] - a[0]) as f64).hypot((b[1] - a[1]) as f64) / S)
                .sum::<f64>()
        };
        (cuts.iter().map(|c| length(c) >= 2.2 * (width + dia))).collect()
    };
    if tabbed.iter().all(|t| *t) {
        return None;
    }
    let loose: Vec<&Path> = (cuts.iter().zip(&tabbed))
        .filter_map(|(c, tabbed)| (!tabbed).then_some(c))
        .collect();
    let round =
        |c: &Path, x: f64, y: f64| crate::toolpath::inside_eo(std::slice::from_ref(c), x, y);
    let mut parts: Vec<(Path, bool)> = (cuts.iter().zip(&tabbed))
        .filter(|(c, _)| clip::area(c) > 0.0)
        .map(|(c, tabbed)| {
            let [x, y] = c[0].map(|v| v as f64 / S);
            let held = *tabbed && !(loose.iter()).any(|l| !std::ptr::eq(*l, c) && round(l, x, y));
            (c.clone(), held)
        })
        .collect();
    parts.sort_by(|a, b| clip::area(&a.0).total_cmp(&clip::area(&b.0)));
    (parts.iter().any(|(_, held)| !held)).then_some(Freed::Some(parts))
}

/// What operation `j` clears at least `depth` deep, seen from above (scaled paths): `None` when it clears nothing there.
fn cleared(d: &ProjectData, j: usize, depth: f64, region: &[Path]) -> Option<Vec<Path>> {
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

pub(super) fn sequence(d: &ProjectData, out: &Output) -> Vec<Finding> {
    let mut found = Vec::new();
    let n = d.ops.len();
    let regions: Vec<Vec<Path>> = (0..n).map(|j| region_of(d, j)).collect();
    let first_move = |op: usize| out.moves.iter().position(|m| m.op == op);
    let finding = |kind, op: usize, at: [f64; 3], msg| Finding {
        kind,
        op: Some(op),
        mv: first_move(op),
        at,
        count: 1,
        msg,
        clamps: vec![],
    };
    let freed: Vec<Option<Freed>> = (0..n).map(|j| freed(d, j, &regions[j])).collect();
    // whether shape `l` is in or along a part that `j` cuts free
    let in_freed = |j: usize, l: &crate::model::LoopData| {
        let Some(parts) = &freed[j] else {
            return false;
        };
        let first = l.path().first().map(|q| q.map(|v| v as f64 / S));
        let part = l.uses_operation(d.ops[j].id)
            || first.is_some_and(|[x, y]| crate::toolpath::inside_eo(&regions[j], x, y));
        part && match parts {
            Freed::All => true,
            Freed::Some(all) => first
                .and_then(|[x, y]| part_at(all, x, y))
                .is_some_and(|k| !all[k].1),
        }
    };
    for (j, parts) in freed.iter().enumerate() {
        if let Some(Freed::Some(parts)) = parts {
            let parts: Vec<Path> = (parts.iter().filter(|(_, held)| !held))
                .map(|(c, _)| c.clone())
                .collect();
            let [x, y] = somewhere(&parts).unwrap_or_default();
            found.push(finding(Kind::CutLoose, j, [x, y, 0.0], tr_nf(parts.len() as u64,
                "{op} cuts a part free that no holding tab holds, near {x}, {y} mm: it goes through the stock, so the part can move or be thrown when it comes loose. Place a tab on its outer edge (for a part in the opening of another part, on the edge of that opening too), or cut it a little less deep to leave a thin skin at the bottom.",
                "{op} cuts {n} parts free that no holding tab holds, one of them near {x}, {y} mm: it goes through the stock, so they can move or be thrown when they come loose. Place a tab on the outer edge of each (for a part in the opening of another part, on the edge of that opening too), or cut it a little less deep to leave a thin skin at the bottom.",
                &[("op", &op_name(d, j)), ("x", &format!("{x:.0}")), ("y", &format!("{y:.0}"))])));
        }
        if let Some(Freed::All) = parts {
            found.push(finding(Kind::CutLoose, j, [0.0; 3], tr_f("{op} cuts the part free: it goes through the stock with no holding tabs, so the part can move or be thrown when it comes loose. Turn on holding tabs, or cut it a little less deep to leave a thin skin at the bottom.", &[("op", &op_name(d, j))])));
        }
    }
    // inside before outside: nothing is cut in a part that an earlier operation has cut loose
    for c in 0..n {
        let o = &d.ops[c];
        if o.p.air || o.p.kind == OpKind::Chamfer {
            continue;
        }
        let mine = d.loops.iter().filter(|l| l.uses_operation(o.id));
        let cut_loose = (0..c)
            .filter(|&j| freed[j].is_some())
            .find(|&j| mine.clone().any(|l| in_freed(j, l)));
        if let Some(j) = cut_loose {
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
        for j in 0..c {
            if mine.iter().any(|l| in_freed(j, l)) {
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
        let loose = |j: usize| match &freed[j] {
            Some(Freed::All) => true,
            Some(Freed::Some(_)) => mine.iter().any(|l| in_freed(j, l)),
            None => false,
        };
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
