//! What is left of the stock when every cut is done: a part that no wood joins to the rest any more. `sequence` and `separation` judge
//! the settings and can name the cause; this looks at the wood itself, so it also finds the tab that a neighbour cut away, that stands
//! on waste, or that is thinner than the wood left under it.
use super::{op_name, region_of, separation, sequence, tool_of, Finding, Kind};
use crate::clip::Path;
use crate::i18n::tr_nf;
use crate::model::{LoopData, ProjectData};
use crate::opkind::{OpKind, Setting};
use crate::role::ToolRole;
use crate::shapes::S;
use crate::sim::{GridLimits, Sim};
use crate::toolpath::note::Remedy;
use crate::toolpath::Output;

/// Wood up to this thick (mm) at the bottom of a cut holds nothing.
const SKIN: f64 = 0.1;
/// Pieces narrower than this (mm) are chips.
const CHIP: f64 = 2.0;
/// The most grid points of the finer grid, and the most of them that all the cuts together may visit.
const FINE_CELLS: usize = 12_000_000;
const FINE_WORK: f64 = 4e8;
/// The points that are cut away, and the numbers of the areas they make: from `KERF` up. The pieces of wood are numbered from 1.
const CUT: u32 = u32::MAX;
const KERF: u32 = 1 << 31;

/// The pieces of `out` that come loose without a finding of the other checks that says so. `sim` has all the moves behind it.
pub(super) fn loose(d: &ProjectData, out: &Output, sim: &Sim) -> Vec<Finding> {
    let n_ops = d.ops.len();
    let bottom = -d.stock.t + SKIN;
    let through = |m: &crate::moves::Move| m.cut && m.from[2].min(m.to[2]) < bottom;
    let radius = |m: &crate::moves::Move| sim.tool_radius(m.slot());
    let narrow = (out.moves.iter().filter(|m| through(m)))
        .map(radius)
        .fold(f64::MAX, f64::min);
    if d.stock.t <= 0.0 || narrow == f64::MAX {
        return vec![];
    }
    let cuts: Vec<_> = out.moves.iter().filter(|m| through(m)).cloned().collect();
    // on a coarse grid the wood on both sides of a cut could touch, first where two cuts just meet: then the cuts that go through are
    // made once more on a finer one
    let fine;
    let sim = if sim.cell > narrow / 4.0 {
        let lim = GridLimits {
            cells: FINE_CELLS,
            side: usize::MAX,
            finest: narrow / 4.0,
            work: FINE_WORK,
        };
        let mut s = Sim::for_moves(d, &cuts, &vec![false; n_ops], lim);
        s.advance(&cuts, cuts.len());
        fine = s;
        &fine
    } else {
        sim
    };
    if narrow < 1.5 * sim.cell {
        return vec![];
    }
    let (nx, ny) = (sim.nx, sim.ny);
    // the points that are left (0) or `CUT` away, and the wood that holds on to the edge of the stock (1)
    let held = |sim: &Sim| -> Vec<u32> {
        let left = |z: &f32| u32::from(f64::from(*z) < bottom) * CUT;
        let mut of: Vec<u32> = sim.z.iter().map(left).collect();
        let edge = (0..nx).flat_map(|x| [x, (ny - 1) * nx + x]);
        let edge = edge.chain((0..ny).flat_map(|y| [y * nx, y * nx + nx - 1]));
        flood(&mut of, nx, edge, 0, 1);
        of
    };
    // the piece of each point, from 2 up for those that hold on to nothing
    let mut of = held(sim);
    let pieces = loose_wood(&mut of, nx);
    if pieces.is_empty() {
        return vec![];
    }
    // the pieces that open lines free: without the cuts along those they hold on to the edge. No outline says what such a piece is, and
    // the other checks do not look at open lines
    let along: Vec<bool> = along_lines(d, sim, &cuts);
    let mut by_lines = vec![false; pieces.len()];
    // what the outlines cut out by themselves, once their tabs are gone
    let mut drawn = None;
    if along.contains(&true) {
        let mut others: Vec<_> = (cuts.iter().zip(&along))
            .filter(|(_, line)| !**line)
            .map(|(m, _)| m.clone())
            .collect();
        let mut without = sim.uncut();
        without.skip = vec![false; n_ops];
        without.advance(&others, others.len());
        let joined = held(&without);
        for (by, piece) in by_lines.iter_mut().zip(&pieces) {
            *by = joined[piece[0] as usize] == 1;
        }
        if by_lines.contains(&true) {
            // where a tab lifts the cutter, its own path as deep as the rest
            others.extend(over_tabs(d, out, &without, &others, bottom));
            without.advance(&others, others.len());
            let mut of = held(&without);
            let pieces = loose_wood(&mut of, nx);
            let round = rounds(&mut of, nx, pieces.iter());
            drawn = Some(Drawn { of, round });
        }
    }
    // else only what a profile cuts out is a part, and what stands in a pocket: the scraps between parts are not
    let regions: Vec<_> = (0..n_ops)
        .filter(|j| {
            let p = &d.ops[*j].p;
            matches!(p.kind, OpKind::Outside | OpKind::Online) && !p.air
        })
        .map(|j| region_of(d, j))
        .collect();
    // a pocket that goes through: its shapes, and the area it clears
    let pockets: Vec<_> = (0..n_ops)
        .filter(|j| d.ops[*j].p.kind == OpKind::Pocket && sequence::through(d, *j))
        .map(|j| {
            let its = d.loops.iter().filter(|l| l.uses_operation(d.ops[j].id));
            let its: Vec<_> = its.filter(|l| l.closed()).map(|l| [l.path()]).collect();
            (its, region_of(d, j))
        })
        .collect();
    let mut wanted = vec![false; nx * ny];
    for r in &regions {
        inked(sim, r, |i| wanted[i] = true);
    }
    for (its, area) in &pockets {
        let mut clears = vec![false; nx * ny];
        inked(sim, area, |i| clears[i] = true);
        for shape in its {
            inked(sim, shape, |i| wanted[i] |= !clears[i]);
        }
    }
    let half = ((CHIP / sim.cell / 2.0).ceil() as usize).max(1);
    // the pieces that are parts, with a place in each, and of those that lines free what the outlines cut out in them
    let mut parts: Vec<(u32, [f64; 2])> = Vec::new();
    let mut in_them: Vec<Option<Vec<u32>>> = Vec::new();
    for (k, piece) in pieces.iter().enumerate() {
        let id = k as u32 + 2;
        // a point of a part with wood all round it, in a grid of its own: the piece can have scrap round the part
        let thick = |i: usize| {
            let (x, y) = (i % nx, i / nx);
            x >= half
                && y >= half
                && x + half < nx
                && y + half < ny
                && (y - half..=y + half).all(|v| {
                    of[v * nx + x - half..=v * nx + x + half]
                        .iter()
                        .all(|o| *o == id)
                })
        };
        let place = |i: usize| {
            [
                sim.ox + (i % nx) as f64 * sim.cell,
                sim.oy + (i / nx) as f64 * sim.cell,
            ]
        };
        let mut inner = (piece.iter().map(|i| *i as usize)).filter(|i| {
            (i % nx).is_multiple_of(half) && (i / nx).is_multiple_of(half) && thick(*i)
        });
        if by_lines[k] {
            let inner: Vec<usize> = inner.collect();
            if let (Some(at), Some(drawn)) = (inner.first(), &drawn) {
                parts.push((id, place(*at)));
                in_them.push(Some(drawn.rounds(&inner)));
            }
        } else if let Some(i) = inner.find(|i| wanted[*i]) {
            parts.push((id, place(i)));
            in_them.push(None);
        }
    }
    if parts.is_empty() {
        return vec![];
    }
    let mut part_of: Vec<Option<usize>> = vec![None; pieces.len() + 2];
    for (k, (id, _)) in parts.iter().enumerate() {
        part_of[*id as usize] = Some(k);
    }
    let firsts = parts.iter().map(|p| &pieces[p.0 as usize - 2]);
    let round = rounds(&mut of, nx, firsts);
    let index = |p: [f64; 2]| {
        let x = ((p[0] - sim.ox) / sim.cell).round();
        let y = ((p[1] - sim.oy) / sim.cell).round();
        let on = x >= 0.0 && y >= 0.0 && x < nx as f64 && y < ny as f64;
        on.then(|| y as usize * nx + x as usize)
    };
    // whether a cut through `p` is round part `k`, not in a hole of it
    let outside = |p: [f64; 2], k: usize| index(p).is_none_or(|i| of[i] == round[k]);
    // the parts whose wood is `reach` from a place
    let beside = |p: [f64; 2], reach: f64| {
        let part_of = &part_of;
        let of = &of;
        (0..16).filter_map(move |dir| {
            let (sin, cos) = (std::f64::consts::TAU * f64::from(dir) / 16.0).sin_cos();
            let x = (p[0] + reach * cos - sim.ox) / sim.cell;
            let y = (p[1] + reach * sin - sim.oy) / sim.cell;
            if x < 0.0 || y < 0.0 || x.round() >= nx as f64 || y.round() >= ny as f64 {
                return None;
            }
            let id = of[y.round() as usize * nx + x.round() as usize];
            part_of.get(id as usize).copied().flatten()
        })
    };
    // the operations that cut round each part all through, the last one first. One that cuts in a hole of it only frees what was there;
    // when no other one is known they all count
    let mut by: Vec<Vec<usize>> = vec![Vec::new(); parts.len()];
    let mut in_hole = by.clone();
    // of a part that lines free: the operations whose open lines go round it, and whether no outline draws it, which would go round
    // some of the wood in it that the outlines cut out by themselves
    let mut lined = by.clone();
    let mut undrawn: Vec<bool> = in_them.iter().map(Option::is_some).collect();
    for (m, line) in cuts.iter().zip(&along).rev() {
        let reach = radius(m) + 1.5 * sim.cell;
        let l = (m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]);
        let n = (l / reach).ceil().max(1.0) as usize;
        for s in 0..=n {
            let p = [0, 1].map(|a| m.from[a] + (m.to[a] - m.from[a]) * s as f64 / n as f64);
            for k in beside(p, reach) {
                let ops = if outside(p, k) { &mut by } else { &mut in_hole };
                if !ops[k].contains(&m.op) {
                    ops[k].push(m.op);
                }
                let (Some(rounds), true) = (&in_them[k], outside(p, k)) else {
                    continue;
                };
                if *line {
                    if !lined[k].contains(&m.op) {
                        lined[k].push(m.op);
                    }
                } else if let (Some(drawn), Some(i)) = (&drawn, index(p)) {
                    undrawn[k] &= !rounds.contains(&drawn.of[i]);
                }
            }
        }
    }
    for (ops, other) in by.iter_mut().zip(in_hole) {
        if ops.is_empty() {
            *ops = other;
        }
    }
    // a part that lines free and that no outline draws is up to the operations with the lines, not to an outline it also touches
    for ((ops, undrawn), lined) in by.iter_mut().zip(&undrawn).zip(lined) {
        if *undrawn && !lined.is_empty() {
            *ops = lined;
        }
    }
    // where several cut round a part, the one that frees it is the one without which it holds on; the others only pass by
    let several = by.iter().filter(|ops| ops.len() > 1).flatten();
    let several: std::collections::BTreeSet<usize> = several.copied().collect();
    let mut frees: Vec<Vec<usize>> = vec![Vec::new(); parts.len()];
    for op in several {
        let mut without = sim.uncut();
        without.skip = (0..n_ops).map(|j| j == op).collect();
        without.advance(&cuts, cuts.len());
        let without = held(&without);
        for (k, (id, _)) in parts.iter().enumerate() {
            let point = pieces[*id as usize - 2][0] as usize;
            if by[k].contains(&op) && without[point] == 1 {
                frees[k].push(op);
            }
        }
    }
    for (ops, frees) in by.iter_mut().zip(&frees) {
        if !frees.is_empty() {
            ops.retain(|op| frees.contains(op));
        }
    }
    // of a part that an outline draws the operation that can give it a tab comes first
    let only_lines: Vec<bool> = (0..n_ops)
        .map(|j| is_line(d, j) && !d.loops.iter().any(|l| own(d, j, l) && l.closed()))
        .collect();
    (by.iter_mut()).for_each(|ops| ops.sort_by_key(|op| only_lines[*op]));
    // what the other checks have said already: of the parts with no tab at all, and of the tabs that are cut away. Nobody else looks at
    // what only open lines draw
    let mut said = Vec::new();
    let mut standing = Vec::new();
    if undrawn.contains(&false) {
        said = sequence::sequence(d, out);
        said.extend(separation::separation(d, out));
        standing = separation::tabs_standing(d, out);
    }
    let says = |kind, op| said.iter().any(|f| f.kind == kind && f.op == Some(op));
    // whether each of the tabs beside a part is cut away, with its operation
    let mut tabs: Vec<Vec<(usize, bool)>> = vec![Vec::new(); parts.len()];
    for (op, mid, cut) in standing {
        let r = tool_of(d, op, ToolRole::Main).map_or(0.0, |t| t.dia / 2.0) + 1.5 * sim.cell;
        // in a corner the wood is further from the middle of the cutter
        let mut on: Vec<usize> = beside(mid, r).chain(beside(mid, 1.5 * r)).collect();
        on.sort_unstable();
        on.dedup();
        on.iter().for_each(|k| tabs[*k].push((op, cut)));
    }
    let told = |k: usize, op: usize| {
        if undrawn[k] {
            return false;
        }
        let mut own = tabs[k].iter().filter(|t| t.0 == op).peekable();
        match own.peek() {
            None => says(Kind::CutLoose, op),
            Some(_) => own.all(|t| t.1) && says(Kind::TabCut, op),
        }
    };
    // (the operation, and whether its open lines are why there are no tabs)
    type Loose = ((usize, bool), Vec<[f64; 2]>);
    let mut loose: Vec<Loose> = Vec::new();
    for (k, ((_, at), ops)) in parts.iter().zip(&by).enumerate() {
        let Some(&op) = ops.first() else { continue };
        if ops.iter().any(|o| told(k, *o)) {
            continue;
        }
        let why = (op, undrawn[k] || only_lines[op]);
        match loose.iter_mut().find(|l| l.0 == why) {
            Some(l) => l.1.push(*at),
            None => loose.push((why, vec![*at])),
        }
    }
    let say = |((op, bare), at): Loose| {
        let args: [(&str, &dyn std::fmt::Display); 3] = [
            ("op", &op_name(d, op)),
            ("x", &format!("{:.1}", at[0][0])),
            ("y", &format!("{:.1}", at[0][1])),
        ];
        let n = at.len() as u64;
        let msg = if bare {
            tr_nf(n,
                "{op} leaves nothing to hold the part near {x}, {y} mm: it can tip into the tool or be thrown. Open lines get no holding tabs: cut a little less deep to leave a thin skin, or join the lines into a closed outline.",
                "{op} leaves nothing to hold {n} parts, one near {x}, {y} mm: they can tip into the tool or be thrown. Open lines get no holding tabs: cut a little less deep to leave a thin skin, or join the lines into closed outlines.",
                &args,
            )
        } else if sequence::no_tabs(d, op).is_none() && d.ops[op].p.kind.is_profile() {
            tr_nf(n,
                "{op} leaves nothing to hold the part near {x}, {y} mm: it can tip into the tool or be thrown. Its holding tabs are missing, cut away, on waste or too low. Move them, make them higher, or cut a little less deep.",
                "{op} leaves nothing to hold {n} parts, one near {x}, {y} mm: they can tip into the tool or be thrown. Their holding tabs are missing, cut away, on waste or too low. Move them, make them higher, or cut a little less deep.",
                &args,
            )
        } else {
            tr_nf(n,
                "{op} leaves nothing to hold the part near {x}, {y} mm: it can tip into the tool or be thrown. Cut a little less deep to leave a thin skin.",
                "{op} leaves nothing to hold {n} parts, one near {x}, {y} mm: they can tip into the tool or be thrown. Cut a little less deep to leave a thin skin.",
                &args,
            )
        };
        let at = [at[0][0], at[0][1], 0.0];
        let mut f = sequence::finding(out, Kind::CutLoose, op, at, msg);
        f.count = n as usize;
        f.remedy = bare.then_some(Remedy::Setting {
            op: Some(op),
            setting: Setting::Depth,
        });
        f
    };
    loose.into_iter().map(say).collect()
}

/// Whether operation `j` cuts open lines as they are drawn.
fn is_line(d: &ProjectData, j: usize) -> bool {
    d.ops[j].p.kind == OpKind::Online && !d.ops[j].p.air
}

/// Whether operation `j` cuts the line or outline `l`.
fn own(d: &ProjectData, j: usize, l: &LoopData) -> bool {
    l.uses_operation(d.ops[j].id) && !crate::shapes::is_point(l)
}

/// What the closed outlines cut out by themselves: the wood that is loose without the cuts along open lines and without tabs.
struct Drawn {
    /// Of each grid point the loose piece (from 2 up), or the area cut away round some of these.
    of: Vec<u32>,
    /// The area cut away round each of the pieces.
    round: Vec<u32>,
}

impl Drawn {
    /// The areas cut away round the pieces that have some of `points`.
    fn rounds(&self, points: &[usize]) -> Vec<u32> {
        let mut ids: Vec<u32> = points.iter().map(|i| self.of[*i]).collect();
        ids.sort_unstable();
        ids.dedup();
        ids.iter()
            .filter_map(|id| self.round.get((*id as usize).checked_sub(2)?))
            .copied()
            .collect()
    }
}

/// The moves of `out` along closed outlines that `sim` has no cut through the stock for, which is where a tab lifts the cutter, made as
/// deep as that operation goes. `cuts` are the moves that `sim` has.
fn over_tabs(
    d: &ProjectData,
    out: &Output,
    sim: &Sim,
    cuts: &[crate::moves::Move],
    bottom: f64,
) -> Vec<crate::moves::Move> {
    let mut deep: Vec<Option<f64>> = vec![None; d.ops.len()];
    for m in cuts {
        let z = m.from[2].min(m.to[2]);
        let to = &mut deep[m.op];
        *to = Some(to.map_or(z, |to| to.min(z)));
    }
    for (j, deep) in deep.iter_mut().enumerate() {
        if !d.ops[j].p.kind.is_profile() || sequence::no_tabs(d, j).is_some() {
            *deep = None;
        }
    }
    let stands = |m: &crate::moves::Move| {
        let n = (m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]) / sim.cell;
        let n = n.ceil().clamp(1.0, 1e6) as usize;
        (0..=n).any(|k| {
            let at = [[sim.ox, sim.nx as f64], [sim.oy, sim.ny as f64]];
            let [x, y] = [0, 1].map(|a| {
                let v = m.from[a] + (m.to[a] - m.from[a]) * k as f64 / n as f64;
                let i = ((v - at[a][0]) / sim.cell).round();
                (i >= 0.0 && i < at[a][1]).then_some(i as usize)
            });
            (x.zip(y)).is_some_and(|(x, y)| f64::from(sim.z[y * sim.nx + x]) >= bottom)
        })
    };
    let mut over: Vec<_> = (out.moves.iter().filter(|m| m.cut))
        .filter_map(|m| Some((m, deep[m.op]?)))
        .filter(|(m, _)| m.from[2].min(m.to[2]) >= bottom && stands(m))
        .map(|(m, z)| {
            let mut m = m.clone();
            (m.from[2], m.to[2]) = (z, z);
            m
        })
        .collect();
    let mut line = along_lines(d, sim, &over).into_iter();
    over.retain(|_| line.next() == Some(false));
    over
}

/// Numbers the pieces of wood that are not joined to the edge of the stock from 2 up, and gives the points of each.
fn loose_wood(of: &mut [u32], nx: usize) -> Vec<Vec<u32>> {
    let mut pieces: Vec<Vec<u32>> = Vec::new();
    for i in 0..of.len() {
        let piece = flood(of, nx, [i], 0, pieces.len() as u32 + 2);
        if !piece.is_empty() {
            pieces.push(piece);
        }
    }
    pieces
}

/// Numbers the area cut away round each of the pieces from `KERF` up, and gives these numbers. The first point of a piece is in its lowest
/// row, so the one below it is not in a hole of it.
fn rounds<'a>(of: &mut [u32], nx: usize, pieces: impl Iterator<Item = &'a Vec<u32>>) -> Vec<u32> {
    let mut round: Vec<u32> = Vec::new();
    for piece in pieces {
        let below = piece.iter().min().copied().unwrap_or_default() as usize - nx;
        flood(of, nx, [below], CUT, KERF + round.len() as u32);
        round.push(of[below]);
    }
    round
}

/// Which of the cuts run along an open line: those of a profile on the line that lie on one, and not all along on a closed outline of that
/// operation. An outline is cut by its own moves, so a line that goes on past the edge of one counts as a line. To within a grid point
/// or so, which is little beside the cutter.
fn along_lines(d: &ProjectData, sim: &Sim, cuts: &[crate::moves::Move]) -> Vec<bool> {
    const CLOSED: u8 = 1;
    const OPEN: u8 = 2;
    // the grid points along a line, no step longer than half a cell; `None` beside the grid
    let along = |a: [f64; 2], b: [f64; 2]| {
        let n = ((b[0] - a[0]).hypot(b[1] - a[1]) / sim.cell * 2.0).ceil();
        let n = n.clamp(1.0, 1e6) as usize;
        (0..=n).map(move |k| {
            let t = k as f64 / n as f64;
            let x = ((a[0] + (b[0] - a[0]) * t - sim.ox) / sim.cell).round();
            let y = ((a[1] + (b[1] - a[1]) * t - sim.oy) / sim.cell).round();
            let on = x >= 0.0 && y >= 0.0 && x < sim.nx as f64 && y < sim.ny as f64;
            on.then_some((x as usize, y as usize))
        })
    };
    let mut line = vec![false; cuts.len()];
    for j in (0..d.ops.len()).filter(|j| is_line(d, *j)) {
        let its: Vec<&LoopData> = d.loops.iter().filter(|l| own(d, j, l)).collect();
        if its.iter().all(|l| l.closed()) {
            continue;
        }
        let of_it = || (0..cuts.len()).filter(|i| cuts[*i].op == j);
        if !its.iter().any(|l| l.closed()) {
            of_it().for_each(|i| line[i] = true);
            continue;
        }
        let mut lies = vec![0u8; sim.nx * sim.ny];
        for l in its {
            let (pts, closed) = (l.path(), l.closed());
            let kind = if closed { CLOSED } else { OPEN };
            let mm = |p: &crate::clip::Pt| p.map(|v| v as f64 / S);
            let ends = pts.iter().zip(pts.iter().cycle().skip(1));
            for (a, b) in ends.take(pts.len().saturating_sub(usize::from(!closed))) {
                for (x, y) in along(mm(a), mm(b)).flatten() {
                    for v in y.saturating_sub(1)..=(y + 1).min(sim.ny - 1) {
                        for u in x.saturating_sub(1)..=(x + 1).min(sim.nx - 1) {
                            lies[v * sim.nx + u] |= kind;
                        }
                    }
                }
            }
        }
        for i in of_it() {
            let m = &cuts[i];
            let on = along([m.from[0], m.from[1]], [m.to[0], m.to[1]]).flatten();
            let on = on.fold(CLOSED | OPEN, |on, (x, y)| on & lies[y * sim.nx + x]);
            line[i] = on == OPEN;
        }
    }
    line
}

/// Numbers `id` the points of `of` (rows of `nx`) that are `was` and joined to those of `from`, and gives them. The wood joins across
/// corners too, so what is cut away does not: two areas never cross.
fn flood(
    of: &mut [u32],
    nx: usize,
    from: impl IntoIterator<Item = usize>,
    was: u32,
    id: u32,
) -> Vec<u32> {
    let ny = of.len() / nx;
    let mut all: Vec<u32> = Vec::new();
    for i in from {
        if of[i] == was {
            of[i] = id;
            all.push(i as u32);
        }
    }
    let mut k = 0;
    while let Some(&i) = all.get(k) {
        k += 1;
        let (x, y) = (i as usize % nx, i as usize / nx);
        for v in y.saturating_sub(1)..=(y + 1).min(ny - 1) {
            for u in x.saturating_sub(1)..=(x + 1).min(nx - 1) {
                let j = v * nx + u;
                if of[j] == was && (was != CUT || u == x || v == y) {
                    of[j] = id;
                    all.push(j as u32);
                }
            }
        }
    }
    all
}

/// Calls `ink` for every grid point inside `paths` (even-odd), row by row, so that large areas cost no more than their points.
fn inked(sim: &Sim, paths: &[Path], mut ink: impl FnMut(usize)) {
    let row = |y: f64| (y / S - sim.oy) / sim.cell;
    let mut crossings: Vec<Vec<f64>> = vec![Vec::new(); sim.ny];
    for p in paths {
        for (a, b) in p.iter().zip(p.iter().cycle().skip(1)) {
            let (a, b) = if a[1] < b[1] { (a, b) } else { (b, a) };
            let (from, to) = (row(a[1] as f64), row(b[1] as f64));
            // a point on the lower end counts, one on the upper end not: that is the lower end of the next edge
            let rows = from.ceil().max(0.0) as usize..(to.ceil().max(0.0) as usize).min(sim.ny);
            for y in rows {
                let t = (y as f64 - from) / (to - from);
                let x = a[0] as f64 + t * (b[0] - a[0]) as f64;
                crossings[y].push((x / S - sim.ox) / sim.cell);
            }
        }
    }
    for (y, xs) in crossings.iter_mut().enumerate() {
        xs.sort_by(f64::total_cmp);
        for pair in xs.as_chunks::<2>().0 {
            let ends = pair.map(|x| (x.ceil().max(0.0) as usize).min(sim.nx));
            (ends[0]..ends[1]).for_each(|x| ink(y * sim.nx + x));
        }
    }
}
