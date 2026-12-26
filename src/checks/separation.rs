//! Checks on what comes loose and what stays joined when parts are cut from the stock:
//! - **parts too close**: an outside profile whose cutter does not fit between two parts, which therefore stay joined;
//! - **tab cut through**: a holding tab that another cut (mostly the one round the next part) runs through, so it holds nothing;
//! - **cut loose**: the piece inside a profile that goes through the stock, cut inside its shape or on the line, with no tabs.
//!   The part an outside profile frees is in `sequence`.
use super::sequence::{
    cleared, depth_of, finding, hold_them, marked, no_tabs, on_outline, tabs_do_not_fit, through,
};
use super::{op_name, region_of, tool_of, Finding, Kind};
use crate::clip::{self, BoolKind, Path};
use crate::i18n::{tr, tr_f, tr_nf};
use crate::model::ProjectData;
use crate::opkind::OpKind;
use crate::role::ToolRole;
use crate::shapes::S;
use crate::toolpath::{inside_eo, Output, ShapeKind, TabMark, ToolGeo};

/// A loose piece narrower than this (mm) is a chip: not worth a warning.
const CHIP: f64 = 2.0;

pub(super) fn separation(d: &ProjectData, out: &Output) -> Vec<Finding> {
    let mut found = Vec::new();
    for j in 0..d.ops.len() {
        let p = &d.ops[j].p;
        if p.air || !matches!(p.kind, OpKind::Outside | OpKind::Inside | OpKind::Online) {
            continue;
        }
        let Some(r) = radius(d, j) else { continue };
        if p.kind == OpKind::Outside {
            found.extend(too_close(d, out, j, r));
        } else {
            found.extend(loose_piece(d, out, j, r));
        }
    }
    found.extend(tabs_cut(d, out));
    found
}

/// Half the width operation `j` cuts at the surface, mm.
fn radius(d: &ProjectData, j: usize) -> Option<f64> {
    let g = ToolGeo::new(tool_of(d, j, ToolRole::Main)?);
    let r = match g.shape {
        ShapeKind::Flat | ShapeKind::Bull => g.r,
        _ => g.r_at(depth_of(d, j)),
    };
    (r > 0.0).then_some(r)
}

fn mm(q: clip::Pt) -> [f64; 2] {
    q.map(|v| v as f64 / S)
}

/// The middle of the largest of `paths`, mm (inside it for the lens or band between two parts).
pub(super) fn middle(paths: &[Path]) -> Option<[f64; 2]> {
    let p = paths
        .iter()
        .max_by(|a, b| clip::area(a).total_cmp(&clip::area(b)))?;
    let n = p.len().max(1) as f64;
    let sum = p
        .iter()
        .map(|q| mm(*q))
        .fold([0.0; 2], |s, q| [s[0] + q[0], s[1] + q[1]]);
    Some([sum[0] / n, sum[1] / n])
}

/// Whether operation `j` is meant to cut its parts free: through the stock, or all but a thin skin (a tenth of it, 1 mm at most).
fn frees(d: &ProjectData, j: usize) -> bool {
    let t = d.stock.t;
    through(d, j) || !d.ops[j].p.air && t > 0.0 && depth_of(d, j) >= t - (0.1 * t).min(1.0)
}

/// Parts of the outside profile `j` that it does not cut apart: closer together than its cutter (radius `r`) is wide.
fn too_close(d: &ProjectData, out: &Output, j: usize, r: f64) -> Option<Finding> {
    if !frees(d, j) {
        return None;
    }
    let region = region_of(d, j);
    let outer = |p: &&Path| clip::area(p) > 0.0;
    let parts: Vec<&Path> = region.iter().filter(outer).collect();
    if parts.len() < 2 {
        return None;
    }
    // what it leaves standing between its cuts
    let grow = r * S;
    let around = super::sequence::left_standing(&region, grow);
    let mut around: Vec<&Path> = around.iter().filter(outer).collect();
    around.sort_by(|a, b| clip::area(a).total_cmp(&clip::area(b)));
    // the smallest that holds a part is its own: a part in the hole of another has one too when the cutter fits round it
    let home: Vec<Option<usize>> = parts
        .iter()
        .map(|p| {
            let q = mm(p[0]);
            around
                .iter()
                .position(|a| inside_eo(std::slice::from_ref(*a), q[0], q[1]))
        })
        .collect();
    let mut count = vec![0usize; around.len()];
    for h in home.iter().flatten() {
        count[*h] += 1;
    }
    let joined: usize = count.iter().filter(|n| **n > 1).sum();
    if joined == 0 || cut_apart_by_another(d, j, r, &parts) {
        return None;
    }
    // two of them, and where they meet
    let grown = |i: usize| clip::offset(&[parts[i].clone()], grow + 0.01 * S, S * 0.01);
    let (a, b) = (0..parts.len()).find_map(|b| {
        let h = home[b]?;
        (0..b)
            .filter(|a| home[*a] == Some(h))
            .find(|a| !clip::boolean(BoolKind::Intersect, &grown(*a), &grown(b)).is_empty())
            .map(|a| (a, b))
    })?;
    let at = middle(&clip::boolean(BoolKind::Intersect, &grown(a), &grown(b)))?;
    let mut f = finding(
        out,
        Kind::TooClose,
        j,
        [at[0], at[1], 0.0],
        tr_f(
            "{op}: {n} parts stay joined, first near {x}, {y} mm: there is no room for the {w} mm the tool cuts between them. Move them apart, or use a smaller tool.",
            &[
                ("op", &op_name(d, j)),
                ("n", &joined),
                ("w", &format!("{:.1}", r * 2.0)),
                ("x", &format!("{:.1}", at[0])),
                ("y", &format!("{:.1}", at[1])),
            ],
        ),
    );
    f.count = joined;
    Some(f)
}

/// Whether another outside profile that frees its parts, with a smaller tool than radius `r`, goes round all of `parts` too. When that one
/// does not fit between them either, it has a finding of its own.
fn cut_apart_by_another(d: &ProjectData, j: usize, r: f64, parts: &[&Path]) -> bool {
    let key = |p: &Path| crate::outlines::key(&p.iter().flatten().copied().collect::<Vec<_>>());
    (0..d.ops.len()).any(|i| {
        let smaller = radius(d, i).is_some_and(|v| v < r - 1e-6);
        if i == j || d.ops[i].p.kind != OpKind::Outside || !smaller || !frees(d, i) {
            return false;
        }
        let its: std::collections::HashSet<_> = region_of(d, i).iter().map(key).collect();
        parts.iter().all(|p| its.contains(&key(p)))
    })
}

/// What profile `j`, of cutter radius `r`, leaves standing inside its shapes: see [`standing_inside`].
fn left_inside(d: &ProjectData, j: usize, r: f64) -> Vec<(Vec<Path>, f64)> {
    let (id, kind) = (d.ops[j].id, d.ops[j].p.kind);
    if kind == OpKind::Inside {
        return standing_inside(kind, &region_of(d, j), &[], r);
    }
    let mut seen = std::collections::HashSet::new();
    let closed: Vec<Path> = (d.loops.iter())
        .filter(|l| {
            l.uses_operation(id)
                && l.closed()
                && l.pts.len() / 2 > 2
                && seen.insert(crate::outlines::key(&l.pts))
        })
        .map(|l| l.path())
        .collect();
    standing_inside(kind, &[], &closed, r)
}

/// Whether operation `j` cuts something loose that is worth a warning when it has no tabs: the part an outside profile frees, or a piece
/// inside the shapes of another profile that no earlier operation has cleared away.
pub(crate) fn needs_tabs(d: &ProjectData, j: usize) -> bool {
    if !through(d, j) {
        return false;
    }
    match d.ops[j].p.kind {
        OpKind::Outside => !region_of(d, j).is_empty(),
        OpKind::Inside | OpKind::Online => {
            radius(d, j).is_some_and(|r| !freed_inside(d, j, r).is_empty())
        }
        _ => false,
    }
}

/// What a profile of cutter radius `r` leaves standing inside its shapes: outer outlines and the holes in them, each set with how far
/// (mm) its outlines lie from the drawn ones. An Inside profile cuts along its `region`, one on the line along each `closed` outline.
fn standing_inside(
    kind: OpKind,
    region: &[Path],
    closed: &[Path],
    r: f64,
) -> Vec<(Vec<Path>, f64)> {
    let grow = |p: &[Path], by: f64| clip::offset(p, by * S, S * 0.01);
    if kind == OpKind::Inside {
        // an island comes free as well, where the cutter gets all the way round it
        let track = grow(region, -r);
        let islands: Vec<Path> = (track.iter().filter(|p| clip::area(p) < 0.0))
            .flat_map(|p| grow(&[p.iter().rev().copied().collect()], -r))
            .collect();
        let islands = clip::boolean(BoolKind::Difference, &islands, &grow(&track, r));
        return vec![(grow(region, -2.0 * r), 2.0 * r), (islands, 0.0)];
    }
    // On the line follows every outline, one inside another too: all they enclose, less the slots along them
    let (mut within, mut slots) = (Vec::new(), Vec::new());
    for l in closed {
        let shape = clip::simplify_even_odd(std::slice::from_ref(l));
        let (inner, outer) = (grow(&shape, -r), grow(&shape, r));
        slots.extend(clip::boolean(BoolKind::Difference, &outer, &inner));
        within.extend(inner);
    }
    vec![(clip::boolean(BoolKind::Difference, &within, &slots), r)]
}

/// The pieces that operation `j`, an Inside or On the line profile of cutter radius `r`, frees inside its shapes when no tab holds them,
/// each with how far (mm) its outline lies from the drawn one.
fn freed_inside(d: &ProjectData, j: usize, r: f64) -> Vec<(Path, f64)> {
    let left = left_inside(d, j, r);
    // what earlier operations cut away all through is no piece any more
    let gone: Vec<Path> = (0..j)
        .filter(|i| through(d, *i))
        .filter_map(|i| cleared(d, i, d.stock.t, &region_of(d, i)))
        .flatten()
        .collect();
    let all: Vec<Path> = left.iter().flat_map(|(p, _)| p).cloned().collect();
    let rest = clip::boolean(BoolKind::Difference, &all, &clip::simplify_even_odd(&gone));
    let mut pieces: Vec<(Path, f64)> = (left.into_iter())
        .flat_map(|(set, off)| set.into_iter().map(move |p| (p, off)))
        .filter(|(p, _)| clip::area(p) > 0.0)
        .collect();
    pieces.sort_by(|a, b| clip::area(&a.0).total_cmp(&clip::area(&b.0)));
    // the smallest outline round a point is that of its own piece: a piece can lie in the hole of another
    let still: std::collections::HashSet<usize> = clip::offset(&rest, -CHIP / 2.0 * S, S * 0.01)
        .iter()
        .filter_map(|p| {
            let q = mm(p[0]);
            (pieces.iter()).position(|(p, _)| inside_eo(std::slice::from_ref(p), q[0], q[1]))
        })
        .collect();
    (pieces.into_iter().enumerate())
        .filter(|(i, _)| still.contains(i))
        .map(|(_, piece)| piece)
        .collect()
}

/// The pieces that come loose inside the shapes of operation `j`, an Inside or On the line profile of cutter radius `r`.
fn loose_piece(d: &ProjectData, out: &Output, j: usize, r: f64) -> Option<Finding> {
    if !through(d, j) {
        return None;
    }
    let o = &d.ops[j];
    let loose: Vec<Path> = (freed_inside(d, j, r).into_iter())
        .filter(|(p, off)| !held(d, out, j, p, [*off, r]))
        .map(|(p, _)| p)
        .collect();
    let at = middle(&loose)?;
    let (what_to_do, remedy) = hold_them(d, j, loose.len());
    let what = if o.p.kind == OpKind::Inside {
        tr_nf(
            loose.len() as u64,
            "{op} cuts a piece loose inside its shape near {x}, {y} mm, with no holding tabs: it can tip into the tool or be thrown.",
            "{op} cuts {n} pieces loose inside its shapes, one near {x}, {y} mm, with no holding tabs: they can tip into the tool or be thrown.",
            &[
                ("op", &op_name(d, j)),
                ("x", &format!("{:.1}", at[0])),
                ("y", &format!("{:.1}", at[1])),
            ],
        )
    } else {
        tr_nf(
            loose.len() as u64,
            "{op} cuts the piece inside its line loose near {x}, {y} mm, with no holding tabs: it can tip into the tool or be thrown.",
            "{op} cuts {n} pieces inside its lines loose, one near {x}, {y} mm, with no holding tabs: they can tip into the tool or be thrown.",
            &[
                ("op", &op_name(d, j)),
                ("x", &format!("{:.1}", at[0])),
                ("y", &format!("{:.1}", at[1])),
            ],
        )
    };
    let (msg, remedy) = if no_tabs(d, j).is_none() && o.p.tab_pts.is_none() {
        (tabs_do_not_fit(d, j, loose.len(), at), None)
    } else {
        (format!("{what} {what_to_do}"), remedy)
    };
    let mut f = finding(out, Kind::CutLoose, j, [at[0], at[1], 0.0], msg);
    (f.count, f.remedy) = (loose.len(), remedy);
    Some(f)
}

/// Whether the piece with the outline `p` is nowhere wider than [`CHIP`].
fn is_chip(p: &Path) -> bool {
    clip::area(p) <= 0.0
        || clip::offset(std::slice::from_ref(p), -CHIP / 2.0 * S, S * 0.01).is_empty()
}

/// Whether operation `j`'s holding tabs hold the piece with the outline `piece`, `off` mm from the shape's outline; `r` is the cutter's
/// radius.
fn held(d: &ProjectData, out: &Output, j: usize, piece: &Path, [off, r]: [f64; 2]) -> bool {
    let o = &d.ops[j];
    if no_tabs(d, j).is_some() {
        return false;
    }
    match &o.p.tab_pts {
        Some(pts) => pts
            .iter()
            .filter_map(|t| crate::shapes::tab_resolve(&d.loops, o.id, t).map(|(q, _)| q))
            .any(|q| on_outline(piece, q, off + 0.1)),
        // on a corner the middle of the cutter is further away than its radius
        None => marked(out, j, piece, 1.5 * r + 0.1),
    }
}

/// How a holding tab is looked at: rows across the path, side by side over its width, and points along each row.
const ROWS: usize = 9;
const POINTS: usize = 9;

struct Tab {
    op: usize,
    mid: [f64; 2],
    /// The height (mm, from the stock's top) halfway up the tab: a cut below it takes at least half of the tab.
    level: f64,
    /// The points of the rows, those still standing, and the operation that cut each of the others.
    at: Vec<[f64; 2]>,
    cut: Vec<Option<usize>>,
    /// How far (mm) the points lie from the middle.
    size: f64,
}

/// The tabs placed by hand, where the middle of the cutter goes over them; the output marks only those it placed itself.
fn placed_by_hand(d: &ProjectData) -> Vec<TabMark> {
    let mut marks = Vec::new();
    for (op, o) in d.ops.iter().enumerate() {
        let on = o.p.tabs && matches!(o.p.kind, OpKind::Outside | OpKind::Inside | OpKind::Online);
        let (Some(pts), Some(r), true) = (&o.p.tab_pts, radius(d, op), on) else {
            continue;
        };
        let region = region_of(d, op);
        for (q, dir) in pts
            .iter()
            .filter_map(|t| crate::shapes::tab_resolve(&d.loops, o.id, t))
        {
            let side = |v: f64| [q[0] - dir[1] * v, q[1] + dir[0] * v];
            let near = side(0.05);
            let mid = match o.p.kind {
                OpKind::Online => q,
                kind if inside_eo(&region, near[0], near[1]) == (kind == OpKind::Inside) => side(r),
                _ => side(-r),
            };
            marks.push(TabMark { op, mid, dir });
        }
    }
    marks
}

/// The holding tabs of the operations that go through the stock, each as the points that have to stand for it to hold. Tabs that the
/// generator leaves out are none.
fn tabs(d: &ProjectData, out: &Output) -> Vec<Tab> {
    let mut tabs = Vec::new();
    let by_hand = placed_by_hand(d);
    for m in out.tab_marks.iter().chain(&by_hand) {
        let Some(r) = radius(d, m.op).filter(|_| through(d, m.op) && no_tabs(d, m.op).is_none())
        else {
            continue;
        };
        let p = &d.ops[m.op].p;
        let (h, w) = (p.tab_h.unwrap_or(2.0), p.tab_w.unwrap_or(5.0));
        // the tab stands from the bottom of the cut, but the stock may end above it
        let depth = depth_of(d, m.op);
        let level = (h - depth - d.stock.t) / 2.0;
        // across the kerf, from one wall to a little past the other: a tab needs something to hang on
        let (across, along) = ([m.dir[1], -m.dir[0]], m.dir);
        let mut at = Vec::with_capacity(ROWS * POINTS);
        for i in 0..ROWS {
            let v = w * 0.9 * (i as f64 / (ROWS - 1) as f64 - 0.5);
            for k in 0..POINTS {
                let u = (r - 0.05) * (2.0 * k as f64 / (POINTS - 1) as f64 - 1.0);
                at.push([0, 1].map(|a| m.mid[a] + along[a] * v + across[a] * u));
            }
        }
        tabs.push(Tab {
            op: m.op,
            mid: m.mid,
            level,
            cut: vec![None; at.len()],
            at,
            size: r + w / 2.0,
        });
    }
    tabs.sort_by(|a, b| a.mid[0].total_cmp(&b.mid[0]));
    tabs
}

/// The holding tabs of an operation that other cuts leave nothing of, each with the operation that cut it, and how many it has.
struct Gone {
    op: usize,
    tabs: Vec<(Tab, usize)>,
    all: usize,
}

/// Whether the tabs of operation `j` end below the stock, all of them: the cut goes further through than they are high.
fn below_the_stock(d: &ProjectData, j: usize) -> bool {
    d.ops[j].p.tab_h.unwrap_or(2.0) <= depth_of(d, j) - d.stock.t + 1e-6
}

/// The middle of every holding tab of the operations that go through the stock, with its operation and whether [`tabs_cut`] says that it
/// holds nothing.
pub(super) fn tabs_standing(d: &ProjectData, out: &Output) -> Vec<(usize, [f64; 2], bool)> {
    let gone = tabs_gone(d, out);
    let cut = |t: &Tab| {
        let mut of = gone.iter().filter(|g| g.op == t.op);
        of.any(|g| {
            let all =
                (g.tabs.first()).is_some_and(|(_, by)| *by == g.op && below_the_stock(d, *by));
            all || g.tabs.iter().any(|(cut, _)| cut.mid == t.mid)
        })
    };
    let all = tabs(d, out);
    all.iter().map(|t| (t.op, t.mid, cut(t))).collect()
}

fn tabs_cut(d: &ProjectData, out: &Output) -> Vec<Finding> {
    let gone = tabs_gone(d, out);
    let of = |g: &Gone| {
        let (first, by) = g.tabs.first()?;
        let at = [first.mid[0], first.mid[1], first.level];
        let msg = tab_message(d, g.op, *by, first, [g.tabs.len(), g.all]);
        let mut f = finding(out, Kind::TabCut, g.op, at, msg);
        f.count = g.tabs.len();
        Some(f)
    };
    gone.iter().filter_map(of).collect()
}

fn tabs_gone(d: &ProjectData, out: &Output) -> Vec<Gone> {
    let mut tabs = tabs(d, out);
    let Some(size) = tabs.iter().map(|t| t.size).reduce(f64::max) else {
        return Vec::new();
    };
    let highest = tabs.iter().map(|t| t.level).fold(f64::MIN, f64::max);
    let mut geo = std::collections::HashMap::new();
    for m in out.moves.iter().filter(|m| m.cut) {
        let z = m.from[2].min(m.to[2]);
        if z > highest + 1e-6 {
            continue;
        }
        let g = geo
            .entry((m.op, m.role))
            .or_insert_with(|| tool_of(d, m.op, m.role).map(ToolGeo::new));
        let Some(g) = g else { continue };
        let reach = g.r + size;
        let (lo, hi) = (
            m.from[0].min(m.to[0]) - reach,
            m.from[0].max(m.to[0]) + reach,
        );
        let (y0, y1) = (
            m.from[1].min(m.to[1]) - reach,
            m.from[1].max(m.to[1]) + reach,
        );
        let first = tabs.partition_point(|t| t.mid[0] < lo);
        for t in tabs[first..].iter_mut().take_while(|t| t.mid[0] <= hi) {
            // a tab exactly as high as the cut goes below the stock is run over at its own level
            if t.mid[1] < y0 || t.mid[1] > y1 || z > t.level + 1e-6 {
                continue;
            }
            let r = match g.shape {
                ShapeKind::Flat | ShapeKind::Bull => g.r,
                _ => g.r_at(t.level - z),
            };
            for (q, cut) in t.at.iter().zip(&mut t.cut) {
                if cut.is_none() && from_segment(*q, m.from, m.to) < r - 0.02 {
                    *cut = Some(m.op);
                }
            }
        }
    }
    let mut found = Vec::new();
    for j in 0..d.ops.len() {
        let (mut mine, rest): (Vec<Tab>, _) = tabs.into_iter().partition(|t| t.op == j);
        tabs = rest;
        let r = radius(d, j).unwrap_or(0.0);
        if !mine.is_empty() && d.ops[j].p.kind != OpKind::Outside {
            // a tab on a core too small to be thrown holds nothing that matters. That is only sure in a small shape on its own: one that is
            // long, or reaches the edge of the stock or another shape, can hold what lies outside it
            let dia = 2.0 * r;
            let pieces = left_inside(d, j, r).into_iter().flat_map(|(set, _)| set);
            let pieces: Vec<Path> = pieces.filter(|p| !is_chip(p)).collect();
            let outlines: Vec<Path> = (d.loops.iter())
                .filter(|l| l.uses_operation(d.ops[j].id) && l.closed())
                .map(|l| l.path())
                .collect();
            let boxed = |p: &Path| {
                let ends = |a: usize| {
                    let v = p.iter().map(|q| q[a] as f64 / S);
                    v.fold((f64::MAX, f64::MIN), |(l, h), v| (l.min(v), h.max(v)))
                };
                let ((x0, x1), (y0, y1)) = (ends(0), ends(1));
                [x0, y0, x1, y1]
            };
            let all: Vec<[f64; 4]> = (d.loops.iter())
                .filter(|l| !l.ops.is_empty() && l.pts.len() > 3)
                .map(|l| boxed(&l.path()))
                .collect();
            let small = |p: &&Path| {
                let b = boxed(p);
                let near = dia + CHIP;
                let meets = |o: &&[f64; 4]| {
                    (0..2).all(|a| o[a] < b[a + 2] + near && o[a + 2] > b[a] - near)
                };
                (b[2] - b[0]).max(b[3] - b[1]) <= 2.0 * dia + CHIP
                    && b[0].min(b[1]) > near
                    && b[2] < d.stock.w - near
                    && b[3] < d.stock.h - near
                    // itself
                    && all.iter().filter(meets).count() < 2
            };
            mine.retain(|t| {
                let near = |p: &Path| on_outline(p, t.mid, 1.5 * r + 0.1);
                let mut on = outlines.iter().filter(|p| near(p)).peekable();
                // cut away by another operation, whose cutter can part more than this one's
                t.cut.iter().flatten().any(|i| *i != j)
                    || pieces.iter().any(near)
                    || on.peek().is_none()
                    || !on.all(|p| small(&p))
            });
        }
        // the operation that cut it, for each tab of which not half of the rows still reach from wall to wall
        let all = mine.len();
        let gone: Vec<(Tab, usize)> = mine
            .into_iter()
            .filter_map(|t| {
                let rows = t.cut.chunks(POINTS);
                let whole = rows.filter(|row| row.iter().all(Option::is_none)).count();
                let by = t.cut.iter().flatten().find(|i| **i != j).or(t
                    .cut
                    .iter()
                    .flatten()
                    .next())?;
                let by = *by;
                (2 * whole < ROWS).then_some((t, by))
            })
            .collect();
        found.push(Gone {
            op: j,
            tabs: gone,
            all,
        });
    }
    found
}

/// Why the holding tabs of operation `j` do not hold, and what to do: `n` of `all` are gone, the first of them cut by operation `by`.
fn tab_message(d: &ProjectData, j: usize, by: usize, first: &Tab, [n, all]: [usize; 2]) -> String {
    let op = op_name(d, j);
    let (x, y) = (
        format!("{:.1}", first.mid[0]),
        format!("{:.1}", first.mid[1]),
    );
    let r = radius(d, j).unwrap_or(0.0);
    if by == j && below_the_stock(d, j) {
        let under = depth_of(d, j) - d.stock.t;
        return tr_f(
            "{op}: its holding tabs are below the stock and hold nothing, because it cuts {under} mm through. Make the tabs higher, or cut less deep.",
            &[("op", &op), ("under", &format!("{under:.1}"))],
        );
    }
    // the outline the tab belongs to is a radius away, that of a neighbour less than three
    let q = first.mid.map(|v| v * S);
    let near = |p: &Path| {
        let n = p.len();
        let ends = (0..n).map(|i| (p[i], p[(i + 1) % n]));
        ends.map(|(a, b)| {
            let at = |v: clip::Pt| [v[0] as f64, v[1] as f64, 0.0];
            from_segment(q, at(a), at(b)) / S
        })
        .fold(f64::MAX, f64::min)
    };
    let beside = region_of(d, j)
        .iter()
        .filter(|p| near(p) < 3.0 * r + 0.1)
        .count()
        > 1;
    if by == j && !beside {
        return tr_nf(
            n as u64,
            "{op}: {n} of its {all} holding tabs is cut through by its own cut, at {x}, {y} mm. Move the tab, or make it narrower.",
            "{op}: {n} of its {all} holding tabs are cut through by its own cut, first at {x}, {y} mm. Move the tabs, or make them fewer or narrower.",
            &[("op", &op), ("all", &all), ("x", &x), ("y", &y)],
        );
    }
    let other = if by == j {
        tr("its own cut round the next part").to_string()
    } else {
        op_name(d, by)
    };
    tr_nf(
        n as u64,
        "{op}: {n} of its {all} holding tabs is cut through by {other}, at {x}, {y} mm. Move the tab, or leave at least {room} mm between the parts.",
        "{op}: {n} of its {all} holding tabs are cut through by {other}, first at {x}, {y} mm. Move the tabs, or leave at least {room} mm between the parts.",
        &[
            ("op", &op),
            ("all", &all),
            ("other", &other),
            ("x", &x),
            ("y", &y),
            ("room", &format!("{:.1}", 4.0 * r)),
        ],
    )
}

/// How far `q` is from the segment `a`-`b`, seen from above, mm.
fn from_segment(q: [f64; 2], a: [f64; 3], b: [f64; 3]) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = dx * dx + dy * dy;
    let t = if l2 > 0.0 {
        (((q[0] - a[0]) * dx + (q[1] - a[1]) * dy) / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (q[0] - a[0] - t * dx).hypot(q[1] - a[1] - t * dy)
}
