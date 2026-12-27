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
use crate::i18n::{tr, tr_f, tr_n, tr_nf};
use crate::model::ProjectData;
use crate::opkind::{OpKind, Setting};
use crate::role::ToolRole;
use crate::shapes::S;
use crate::toolpath::note::Remedy;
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

/// Why no holding tab of an operation holds anything, whatever shape it is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum NoTabs {
    Off,
    /// No height, or no width.
    Nothing,
    /// As high as the cut is deep, or higher: the generator leaves them out.
    TooHigh,
}

/// Why operation `j` has no holding tab at all that can hold; `None` when it has tabs that can.
pub(super) fn no_tabs(d: &ProjectData, j: usize) -> Option<NoTabs> {
    let p = &d.ops[j].p;
    let h = p.tab_h.unwrap_or(2.0);
    if !p.tabs {
        Some(NoTabs::Off)
    } else if h <= 0.0 || p.tab_w.unwrap_or(5.0) <= 0.0 {
        Some(NoTabs::Nothing)
    } else if h >= depth_of(d, j) - 1e-6 {
        Some(NoTabs::TooHigh)
    } else {
        None
    }
}

/// What to do about the `n` pieces that operation `j` cuts loose with no holding tab on them, and the setting it is done in.
pub(super) fn hold_them(d: &ProjectData, j: usize, n: usize) -> (String, Option<Remedy>) {
    let (text, setting) = match no_tabs(d, j) {
        Some(NoTabs::Off) if d.ops[j].p.kind == OpKind::Inside => (
            tr("Turn on holding tabs, or cut a Pocket instead.").to_string(),
            None,
        ),
        Some(NoTabs::Off) => (
            tr("Turn on holding tabs, or cut a little less deep to leave a thin skin.").to_string(),
            None,
        ),
        Some(NoTabs::Nothing) => (
            tr("Its tabs have no height or no width: make them larger.").to_string(),
            Some(Setting::TabHeight),
        ),
        Some(NoTabs::TooHigh) => (
            tr("Its tabs are left out, because they are as high as the cut is deep, or higher: make them lower.").to_string(),
            Some(Setting::TabHeight),
        ),
        // placed by hand, on other pieces
        None => (
            tr_n(n as u64, "Place a tab on it.", "Place a tab on each of them."),
            Some(Setting::TabLayout),
        ),
    };
    let remedy = setting.map(|setting| Remedy::Setting {
        op: Some(j),
        setting,
    });
    (text, remedy)
}

/// The parts an outside profile of `region` cuts out that have none of the holding tabs that operation `j` can leave, when these are
/// placed by hand: all of them without one tab that can hold.
fn unheld(d: &ProjectData, j: usize, region: &[Path]) -> Vec<Path> {
    let o = &d.ops[j];
    let r = tool_of(d, j, ToolRole::Main).map_or(0.0, |t| t.dia / 2.0) * S;
    let mut parts = left_standing(region, r);
    parts.retain(|p| clip::area(p) > 0.0);
    if no_tabs(d, j).is_some() {
        return parts;
    }
    let Some(pts) = &o.p.tab_pts else {
        return vec![];
    };
    // a tab holds the piece on whose outer edge it stands: not the frame round a part in its hole, nor one of two parts that stay
    // together because the cutter does not fit between them when it stands there
    let at: Vec<[f64; 2]> = pts
        .iter()
        .filter_map(|t| crate::shapes::tab_resolve(&d.loops, o.id, t).map(|(q, _)| q))
        .collect();
    parts.retain(|p| !at.iter().any(|q| on_outline(p, *q, 0.15)));
    parts
}

/// Whether operation `j`'s holding tabs hold the part: on, lower than the cut (else the generator skips them), wider than nothing
/// and, when placed by hand, at least one of them on every separate part.
fn tabs_hold(d: &ProjectData, j: usize, region: &[Path]) -> bool {
    no_tabs(d, j).is_none() && unheld(d, j, region).is_empty()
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

/// A point of each part of the outside profile `j` that got no tab, when it places them itself: it leaves them out where they are too
/// wide for the way round a small part.
fn without_tab(d: &ProjectData, out: &Output, j: usize, region: &[Path]) -> Vec<[f64; 2]> {
    if d.ops[j].p.tab_pts.is_some() {
        return vec![];
    }
    let dia = tool_of(d, j, ToolRole::Main).map_or(0.0, |t| t.dia);
    clip::offset(region, dia / 2.0 * S, S * 0.01)
        .iter()
        .filter(|o| clip::area(o) > 0.0)
        .filter(|o| !marked(out, j, o, dia))
        .filter_map(|o| super::separation::middle(std::slice::from_ref(o)))
        .collect()
}

/// That the tabs of operation `j` do not fit round `n` pieces, one of them at `at`.
pub(super) fn tabs_do_not_fit(d: &ProjectData, j: usize, n: usize, at: [f64; 2]) -> String {
    tr_nf(
        n as u64,
        "{op}: its holding tabs do not fit round a small piece near {x}, {y} mm, so the piece comes loose and can be thrown. Make the tabs narrower.",
        "{op}: its holding tabs do not fit round {n} small pieces, one near {x}, {y} mm, so these come loose and can be thrown. Make the tabs narrower.",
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
        sheet: None,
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
            let parts = unheld(d, j, &regions[j]);
            let n = parts.len().max(1);
            let at = super::separation::middle(&parts).or_else(|| somewhere(&regions[j]));
            let at = at.unwrap_or_default();
            let what = tr_nf(
                n as u64,
                "{op} cuts a part loose near {x}, {y} mm, with no holding tabs: it can move or be thrown.",
                "{op} cuts {n} parts loose, one near {x}, {y} mm, with no holding tabs: they can move or be thrown.",
                &[
                    ("op", &op_name(d, j)),
                    ("x", &format!("{:.1}", at[0])),
                    ("y", &format!("{:.1}", at[1])),
                ],
            );
            let (what_to_do, remedy) = hold_them(d, j, n);
            let msg = format!("{what} {what_to_do}");
            let mut f = finding(Kind::CutLoose, j, [at[0], at[1], 0.0], msg);
            (f.count, f.remedy) = (n, remedy);
            found.push(f);
            continue;
        }
        let bare = without_tab(d, out, j, &regions[j]);
        if let Some(&at) = bare.first() {
            let msg = tabs_do_not_fit(d, j, bare.len(), at);
            let mut f = finding(Kind::CutLoose, j, [at[0], at[1], 0.0], msg);
            f.count = bare.len();
            found.push(f);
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
            found.push(finding(Kind::LooseOrder, c, [0.0; 3], tr_f("{op} cuts in a part that {other} has already cut loose, so the part can move. Move {op2} before {other2}, or hold the part with tabs.", &[("op", &op_name(d, c)), ("other", &op_name(d, j)), ("op2", &op_name(d, c)), ("other2", &op_name(d, j))])));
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
                found.push(finding(Kind::ChamferOrder, c, [0.0; 3], tr_f("{op} runs after {other}, which cuts its part loose, so the part can move. Move the Chamfer before {other2}.", &[("op", &op_name(d, c)), ("other", &op_name(d, j)), ("other2", &op_name(d, j))])));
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
        let later: Vec<usize> = (c + 1..n)
            .filter(|&j| {
                cleared(d, j, depth, &regions[j])
                    .is_some_and(|cl| !clip::boolean(BoolKind::Intersect, &rest, &cl).is_empty())
            })
            .collect();
        let clean = |js: &mut dyn Iterator<Item = usize>| left(&rest, &clears(js)).is_empty();
        // a later profile that cuts the part loose clears that side after the Chamfer, which is the order it needs: no warning
        if later.first().is_some_and(|j| loose(*j)) && clean(&mut later.iter().copied()) {
            continue;
        }
        // the first operation after which the tip cuts only air, but for what a profile that cuts the part loose clears still later
        let later = later.iter().copied().find(|&j| {
            let before = |i: &usize| *i <= j || loose(*i);
            !loose(j) && clean(&mut later.iter().copied().filter(before))
        });
        let at = somewhere(&rest).map_or([0.0; 3], |q| [q[0], q[1], -depth]);
        let msg = match later {
            Some(j) => tr_f("{op} runs before {other}, which clears the side its tip runs in. Move the Chamfer after {other2}, so that the tip cuts only air.", &[("op", &op_name(d, c)), ("other", &op_name(d, j)), ("other2", &op_name(d, j))]),
            None => tr_f("{op} cuts a groove beside the edge near {x}, {y} mm: it reaches {r} mm beyond it, {d} mm deep, where nothing is cleared yet. Clear that side first with a cut of {d2} mm deep or more, or lower the overrun.", &[("op", &op_name(d, c)), ("r", &format!("{reach:.1}")), ("d", &format!("{depth:.1}")), ("x", &format!("{:.1}", at[0])), ("y", &format!("{:.1}", at[1])), ("d2", &format!("{depth:.1}"))]),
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
