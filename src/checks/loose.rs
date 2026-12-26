//! What is left of the stock when every cut is done: a part that no wood joins to the rest any more. `sequence` and `separation` judge
//! the settings and can name the cause; this looks at the wood itself, so it also finds the tab that a neighbour cut away, that stands
//! on waste, or that is thinner than the wood left under it.
use super::{op_name, region_of, separation, sequence, tool_of, Finding, Kind};
use crate::clip::Path;
use crate::i18n::tr_nf;
use crate::model::ProjectData;
use crate::opkind::OpKind;
use crate::role::ToolRole;
use crate::shapes::S;
use crate::sim::{GridLimits, Sim};
use crate::toolpath::Output;

/// Wood up to this thick (mm) at the bottom of a cut holds nothing.
const SKIN: f64 = 0.1;
/// Pieces narrower than this (mm) are chips.
const CHIP: f64 = 2.0;
/// The most grid points of the finer grid, and the most of them that all the cuts together may visit.
const FINE_CELLS: usize = 12_000_000;
const FINE_WORK: f64 = 4e8;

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
    // on a coarse grid the wood on both sides of a cut could touch, first where two cuts just meet: then the cuts that go through are
    // made once more on a finer one
    let fine;
    let sim = if sim.cell > narrow / 4.0 {
        let cuts: Vec<_> = out.moves.iter().filter(|m| through(m)).cloned().collect();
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
    let mut of: Vec<u32> = (0..nx * ny)
        .map(|i| u32::from(f64::from(sim.at(i % nx, i / nx)) < bottom) * u32::MAX)
        .collect();
    // the piece of each point: 1 holds on to the edge of the stock, `u32::MAX` is cut away
    let mut fill = |from: Vec<usize>, id: u32| -> Vec<u32> {
        let mut all: Vec<u32> = Vec::new();
        for i in from {
            if of[i] == 0 {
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
                    if of[j] == 0 {
                        of[j] = id;
                        all.push(j as u32);
                    }
                }
            }
        }
        all
    };
    let edge = (0..nx).flat_map(|x| [x, (ny - 1) * nx + x]);
    let edge = edge.chain((0..ny).flat_map(|y| [y * nx, y * nx + nx - 1]));
    fill(edge.collect(), 1);
    let mut pieces: Vec<Vec<u32>> = Vec::new();
    for i in 0..nx * ny {
        let piece = fill(vec![i], pieces.len() as u32 + 2);
        if !piece.is_empty() {
            pieces.push(piece);
        }
    }
    if pieces.is_empty() {
        return vec![];
    }
    // only what a profile cuts out is a part, and what stands in a pocket: the scraps between parts are not
    let regions: Vec<_> = (0..n_ops)
        .filter(|j| {
            let p = &d.ops[*j].p;
            matches!(p.kind, OpKind::Outside | OpKind::Online) && !p.air
        })
        .map(|j| (j, region_of(d, j)))
        .collect();
    // a pocket that goes through: its shapes, and the area it clears
    let pockets: Vec<_> = (0..n_ops)
        .filter(|j| d.ops[*j].p.kind == OpKind::Pocket && sequence::through(d, *j))
        .map(|j| {
            let its = d.loops.iter().filter(|l| l.uses_operation(d.ops[j].id));
            let its: Vec<_> = its.filter(|l| l.closed()).map(|l| [l.path()]).collect();
            (j, its, region_of(d, j))
        })
        .collect();
    let mut wanted = vec![false; nx * ny];
    for (_, r) in &regions {
        inked(sim, r, |i| wanted[i] = true);
    }
    for (_, its, area) in &pockets {
        let mut clears = vec![false; nx * ny];
        inked(sim, area, |i| clears[i] = true);
        for shape in its {
            inked(sim, shape, |i| wanted[i] |= !clears[i]);
        }
    }
    let half = ((CHIP / sim.cell / 2.0).ceil() as usize).max(1);
    let mut parts: Vec<(u32, [f64; 2])> = Vec::new();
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
        let at = (piece.iter().map(|i| *i as usize))
            .filter(|i| (i % nx).is_multiple_of(half) && (i / nx).is_multiple_of(half) && thick(*i))
            .find(|i| wanted[*i])
            .map(place);
        parts.extend(at.map(|at| (id, at)));
    }
    if parts.is_empty() {
        return vec![];
    }
    let mut part_of: Vec<Option<usize>> = vec![None; pieces.len() + 2];
    for (k, (id, _)) in parts.iter().enumerate() {
        part_of[*id as usize] = Some(k);
    }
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
    // the operations that cut round each part all through, the last one first
    let mut by: Vec<Vec<usize>> = vec![Vec::new(); parts.len()];
    for m in out.moves.iter().rev().filter(|m| through(m)) {
        let reach = radius(m) + 1.5 * sim.cell;
        let l = (m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]);
        let n = (l / reach).ceil().max(1.0) as usize;
        for s in 0..=n {
            let p = [0, 1].map(|a| m.from[a] + (m.to[a] - m.from[a]) * s as f64 / n as f64);
            for k in beside(p, reach) {
                if !by[k].contains(&m.op) {
                    by[k].push(m.op);
                }
            }
        }
    }
    // of these, the ones with the part in their own shapes: another one beside it, round a hole in the part, frees what is in the hole
    let frees = |j: usize, at: [f64; 2]| {
        let has = |r: &[Path]| crate::toolpath::inside_eo(r, at[0], at[1]);
        (regions.iter()).any(|(i, r)| *i == j && has(r))
            || (pockets.iter()).any(|(i, its, _)| *i == j && its.iter().any(|s| has(s)))
            || d.ops[j].p.kind == OpKind::Inside && has(&region_of(d, j))
    };
    for ((_, at), ops) in parts.iter().zip(&mut by) {
        let own: Vec<usize> = ops.iter().copied().filter(|j| frees(*j, *at)).collect();
        if !own.is_empty() {
            *ops = own;
        }
    }
    // what the other checks have said already: of the parts with no tab at all, and of the tabs that are cut away
    let mut said = sequence::sequence(d, out);
    said.extend(separation::separation(d, out));
    let says = |kind, op| said.iter().any(|f| f.kind == kind && f.op == Some(op));
    // whether each of the tabs beside a part is cut away, with its operation
    let mut tabs: Vec<Vec<(usize, bool)>> = vec![Vec::new(); parts.len()];
    for (op, mid, cut) in separation::tabs_standing(d, out) {
        let r = tool_of(d, op, ToolRole::Main).map_or(0.0, |t| t.dia / 2.0) + 1.5 * sim.cell;
        // in a corner the wood is further from the middle of the cutter
        let mut on: Vec<usize> = beside(mid, r).chain(beside(mid, 1.5 * r)).collect();
        on.sort_unstable();
        on.dedup();
        on.iter().for_each(|k| tabs[*k].push((op, cut)));
    }
    let told = |k: usize, op: usize| {
        let mut own = tabs[k].iter().filter(|t| t.0 == op).peekable();
        match own.peek() {
            None => says(Kind::CutLoose, op),
            Some(_) => own.all(|t| t.1) && says(Kind::TabCut, op),
        }
    };
    let mut loose: Vec<(usize, Vec<[f64; 2]>)> = Vec::new();
    for (k, ((_, at), ops)) in parts.iter().zip(&by).enumerate() {
        let Some(&op) = ops.first() else { continue };
        if ops.iter().any(|o| told(k, *o)) {
            continue;
        }
        match loose.iter_mut().find(|l| l.0 == op) {
            Some(l) => l.1.push(*at),
            None => loose.push((op, vec![*at])),
        }
    }
    let say = |(op, at): (usize, Vec<[f64; 2]>)| {
        let args: [(&str, &dyn std::fmt::Display); 3] = [
            ("op", &op_name(d, op)),
            ("x", &format!("{:.1}", at[0][0])),
            ("y", &format!("{:.1}", at[0][1])),
        ];
        let n = at.len() as u64;
        let msg = if sequence::no_tabs(d, op).is_none() && d.ops[op].p.kind.is_profile() {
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
        f
    };
    loose.into_iter().map(say).collect()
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
