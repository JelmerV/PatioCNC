//! Checks on a finished toolpath: things that would hurt the machine, the tool or the work. Some read the
//! moves and the settings alone (too deep for the tool, outside the machine); the others replay the moves on
//! the height-field simulation and look at what the tool touches (a rapid through material, a shank rubbing
//! the walls, a clamp in the way), and `separation` and `sequence` look at what comes loose. [`CHECKS`] registers them in
//! order by stage: [`drawing`] runs the drawing stage on the document, [`run`] the CAM stages (limits, then contacts) on the expanded cutting view and the generated output.
use crate::clip::{self, Path};
use crate::i18n::{tr, tr_f, tr_n, tr_nf};
use crate::model::{ProjectData, Tool};
use crate::opkind::OpKind;
use crate::role::ToolRole;
use crate::shapes::S;
use crate::sim::Sim;
use crate::toolpath::{inside_eo, num, to_fixed, Output, ShapeKind, ToolGeo};

/// How far (mm) the cutter may stray from the line before it counts as cutting past the design.
const TOL: f64 = 0.2;

/// Where a flat cutter's centre may not be, for one operation.
enum Guard {
    /// Outside profile: the centre must stay out of every part (own and other operations') grown by the cutter radius.
    Keep(Vec<Zone>),
    /// Inside profile or pocket: the centre must stay within the shape shrunk by the cutter radius.
    Stay(Zone),
}

/// Closed paths indexed for the point test, worked out once: checks test every sample of every cutting move against them, and
/// going through every point of every path per sample made a big job take minutes. A grid says which paths' boxes
/// reach each cell, and each path keeps its edges in horizontal bands, so a test looks at a few edges instead of all of them.
struct Zone {
    paths: Vec<Ring>,
    /// The box of all the paths, the grid's cell count per side and cell size, and per cell the paths whose box reaches it.
    bounds: [i64; 4],
    side: usize,
    cell: [i64; 2],
    cells: Vec<Vec<usize>>,
}

/// One closed path: its box (x0, x1, y0, y1), and per band of its height the edges (index of their first point) that reach it.
struct Ring {
    pts: Path,
    b: [i64; 4],
    band: i64,
    bands: Vec<Vec<u32>>,
}

impl Ring {
    fn new(pts: Path) -> Self {
        let mut b = [i64::MAX, i64::MIN, i64::MAX, i64::MIN];
        for q in pts.iter() {
            b[0] = b[0].min(q[0]);
            b[1] = b[1].max(q[0]);
            b[2] = b[2].min(q[1]);
            b[3] = b[3].max(q[1]);
        }
        let n = pts.len();
        let count = (n / 4).clamp(1, 256);
        let band = ((b[3].saturating_sub(b[2])) / count as i64 + 1).max(1);
        let mut bands = vec![vec![]; count];
        if n >= 3 {
            let mut j = n - 1;
            for i in 0..n {
                let (lo, hi) = (pts[i][1].min(pts[j][1]), pts[i][1].max(pts[j][1]));
                let (k0, k1) = (((lo - b[2]) / band) as usize, ((hi - b[2]) / band) as usize);
                for k in k0..=k1.min(count - 1) {
                    bands[k].push(i as u32);
                }
                j = i;
            }
        }
        Self {
            pts,
            b,
            band,
            bands,
        }
    }

    /// The even-odd test of `inside_eo` for this path alone, over the edges of the point's band (an edge that crosses the
    /// point's height reaches that band).
    fn contains(&self, x: f64, y: f64, yi_int: i64) -> bool {
        let n = self.pts.len();
        if n < 3 {
            return false;
        }
        let (xi, yi) = (x * S, y * S);
        let k = (((yi_int - self.b[2]) / self.band) as usize).min(self.bands.len() - 1);
        let mut c = false;
        for &i in &self.bands[k] {
            let i = i as usize;
            let j = if i == 0 { n - 1 } else { i - 1 };
            let (a, b) = (
                [self.pts[i][0] as f64, self.pts[i][1] as f64],
                [self.pts[j][0] as f64, self.pts[j][1] as f64],
            );
            if (a[1] > yi) != (b[1] > yi) && xi < a[0] + (yi - a[1]) * (b[0] - a[0]) / (b[1] - a[1])
            {
                c = !c;
            }
        }
        c
    }
}

impl Zone {
    fn new(paths: Vec<Path>) -> Self {
        let paths: Vec<Ring> = paths
            .into_iter()
            .filter(|p| !p.is_empty())
            .map(Ring::new)
            .collect();
        let mut bounds = [i64::MAX, i64::MIN, i64::MAX, i64::MIN];
        for r in &paths {
            let b = r.b;
            bounds = [
                bounds[0].min(b[0]),
                bounds[1].max(b[1]),
                bounds[2].min(b[2]),
                bounds[3].max(b[3]),
            ];
        }
        // about two cells per path on each side, so most cells hold one or two boxes
        let side = ((paths.len() as f64).sqrt().ceil() as usize * 2).clamp(1, 128);
        let cell = [
            ((bounds[1].saturating_sub(bounds[0])) / side as i64 + 1).max(1),
            ((bounds[3].saturating_sub(bounds[2])) / side as i64 + 1).max(1),
        ];
        let mut cells = vec![vec![]; side * side];
        for (i, r) in paths.iter().enumerate() {
            let b = r.b;
            let (x0, x1) = (
                ((b[0] - bounds[0]) / cell[0]) as usize,
                ((b[1] - bounds[0]) / cell[0]) as usize,
            );
            let (y0, y1) = (
                ((b[2] - bounds[2]) / cell[1]) as usize,
                ((b[3] - bounds[2]) / cell[1]) as usize,
            );
            for y in y0..=y1.min(side - 1) {
                for x in x0..=x1.min(side - 1) {
                    cells[y * side + x].push(i);
                }
            }
        }
        Self {
            paths,
            bounds,
            side,
            cell,
            cells,
        }
    }

    fn is_empty(&self) -> bool {
        self.paths.is_empty()
    }

    /// Even-odd test over all the paths, as `inside_eo` gives it, looking only at the paths whose bounding box holds the point
    /// (a closed path that does not hold it is crossed an even number of times, so leaving it out does not change the answer).
    fn contains(&self, x: f64, y: f64) -> bool {
        let (xi, yi) = ((x * S) as i64, (y * S) as i64);
        let b = self.bounds;
        if self.paths.is_empty() || xi < b[0] || xi > b[1] || yi < b[2] || yi > b[3] {
            return false;
        }
        let cx = (((xi - b[0]) / self.cell[0]) as usize).min(self.side - 1);
        let cy = (((yi - b[2]) / self.cell[1]) as usize).min(self.side - 1);
        self.cells[cy * self.side + cx]
            .iter()
            .map(|&i| &self.paths[i])
            .filter(|r| xi >= r.b[0] && xi <= r.b[1] && yi >= r.b[2] && yi <= r.b[3])
            .fold(false, |c, r| c ^ r.contains(x, y, yi))
    }
}

impl Guard {
    fn violates(&self, x: f64, y: f64) -> bool {
        match self {
            Guard::Keep(zones) => zones.iter().any(|z| z.contains(x, y)),
            Guard::Stay(safe) => !safe.contains(x, y),
        }
    }
}

fn region_of(data: &ProjectData, op: usize) -> Vec<Path> {
    let Some(o) = data.ops.get(op) else {
        return vec![];
    };
    // an outline drawn twice is cut once, as the generator does
    let mut seen = std::collections::HashSet::new();
    let closed: Vec<Path> = data
        .loops
        .iter()
        .filter(|l| {
            l.uses_operation(o.id)
                && l.closed()
                && l.pts.len() / 2 > 2
                && !crate::shapes::is_point(l)
                && seen.insert(crate::outlines::key(&l.pts))
        })
        .map(|l| l.path())
        .collect();
    clip::simplify_even_odd(&closed)
}

#[derive(Clone, Debug)]
pub struct Finding {
    pub kind: Kind,
    /// Index of the operation, when it belongs to one.
    pub op: Option<usize>,
    /// The first move that does it, and where the tool tip is then (mm, stock coordinates, z up from the top).
    pub mv: Option<usize>,
    pub at: [f64; 3],
    /// How many moves do it (1 for settings that are not about a move).
    pub count: usize,
    pub msg: String,
    /// For clamp findings: which clamps (indices into the project's list) the tool runs into.
    pub clamps: Vec<usize>,
    /// What resolves this one, when the check knows more than its kind says ([`Finding::leads_to`]).
    pub remedy: Option<crate::toolpath::note::Remedy>,
}

/// The tool that plays `role` in operation `op`, when the operation's kind has one and it is in the project's tools.
pub fn tool_of(d: &ProjectData, op: usize, role: ToolRole) -> Option<&Tool> {
    let id = d.ops.get(op)?.p.roles().id(role)?;
    d.tools.iter().find(|t| t.id == id)
}

pub(crate) fn op_name(d: &ProjectData, op: usize) -> String {
    let kind = d
        .ops
        .get(op)
        .map(|o| match o.p.kind {
            OpKind::Outside => tr("Profile outside"),
            OpKind::Inside => tr("Profile inside"),
            OpKind::Online => tr("Profile on the line"),
            OpKind::Pocket => tr("Pocket"),
            OpKind::VCarve => tr("V-carve"),
            OpKind::Drill => tr("Drill"),
            OpKind::Bore => tr("Bore (helical)"),
            OpKind::Chamfer => tr("Chamfer"),
            OpKind::Inlay => tr("Inlay pocket"),
            OpKind::Plug => tr("Inlay plug"),
            OpKind::Relief => tr("3D relief"),
            OpKind::Photo => tr("Photo V-carve"),
            OpKind::Draw => tr("Draw (pen)"),
            OpKind::Flute => tr("Stroke carving"),
        })
        .unwrap_or(tr("Operation"));
    tr_f(
        "Operation {n} ({kind})",
        &[("n", &(op + 1)), ("kind", &kind)],
    )
}

/// What of the tool is in a clamp's way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Cutter,
    Holder,
}

/// Whether a tool whose tip is at `at` (x, y and z up from the stock's top) is in the way of the clamp: the cutter (radius `r`) when
/// the tip is lower than the clamp's top, otherwise the holder when its underside is.
pub fn clamp_contact(
    c: &crate::model::Clamp,
    at: [f64; 3],
    r: f64,
    h: Option<Holder>,
) -> Option<Part> {
    clamp_contact_seg(c, at, at, r, h)
}

/// The same for a straight move from `a` to `b`.
pub fn clamp_contact_seg(
    c: &crate::model::Clamp,
    a: [f64; 3],
    b: [f64; 3],
    r: f64,
    h: Option<Holder>,
) -> Option<Part> {
    let low = a[2].min(b[2]);
    if low <= c.height && seg_near_rect([a[0], a[1]], [b[0], b[1]], c, r) {
        return Some(Part::Cutter);
    }
    let h = h?;
    if low + h.stick <= c.height && seg_near_rect([a[0], a[1]], [b[0], b[1]], c, h.r) {
        return Some(Part::Holder);
    }
    None
}

/// Where along the move from `a` to `b` the tool first touches the clamp (the start of the move if it is already in contact there).
pub fn clamp_first_contact(
    c: &crate::model::Clamp,
    a: [f64; 3],
    b: [f64; 3],
    r: f64,
    h: Option<Holder>,
) -> [f64; 3] {
    let at = |t: f64| {
        [
            a[0] + (b[0] - a[0]) * t,
            a[1] + (b[1] - a[1]) * t,
            a[2] + (b[2] - a[2]) * t,
        ]
    };
    if clamp_contact_seg(c, a, a, r, h).is_some() {
        return a;
    }
    // a longer piece of the move touches whenever a shorter one does, so the first touch is found by halving
    let (mut lo, mut hi) = (0.0_f64, 1.0_f64);
    for _ in 0..30 {
        let mid = 0.5 * (lo + hi);
        if clamp_contact_seg(c, a, at(mid), r, h).is_some() {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    at(hi)
}

/// Does the segment from a to b come within r of the rectangle?
fn seg_near_rect(a: [f64; 2], b: [f64; 2], c: &crate::model::Clamp, r: f64) -> bool {
    let (x0, y0, x1, y1) = (c.x - r, c.y - r, c.x + c.w + r, c.y + c.h + r);
    // clip the segment to the grown rectangle (Liang-Barsky); the corners are cut square, a little cautious
    let (mut t0, mut t1) = (0.0_f64, 1.0_f64);
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    for (p, q) in [
        (-dx, a[0] - x0),
        (dx, x1 - a[0]),
        (-dy, a[1] - y0),
        (dy, y1 - a[1]),
    ] {
        if p == 0.0 {
            if q < 0.0 {
                return false;
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                if t > t1 {
                    return false;
                }
                t0 = t0.max(t);
            } else {
                if t < t0 {
                    return false;
                }
                t1 = t1.min(t);
            }
        }
    }
    t0 <= t1
}

/// Stage and input contract travel together. Drawing checks receive the original
/// document, CAM checks the expanded cutting view and the corresponding output.
/// When a check runs and what it reads.
pub enum Stage {
    /// On the document alone, before any toolpath: [`drawing`].
    Drawing(fn(&ProjectData) -> Vec<Finding>),
    /// On the expanded cutting view and the generated output: [`run`].
    Cam(fn(&ProjectData, &Output) -> Vec<Finding>),
}
/// One registered check.
pub struct Check {
    /// Stable identifier, for adapters and the interface.
    pub id: &'static str,
    pub stage: Stage,
}
/// Registration order is presentation order within each stage.
pub static CHECKS: &[Check] = &[
    Check {
        id: "drawing",
        stage: Stage::Drawing(inspect_drawing),
    },
    Check {
        id: "limits",
        stage: Stage::Cam(limits),
    },
    Check {
        id: "contacts",
        stage: Stage::Cam(contacts),
    },
    Check {
        id: "sequence",
        stage: Stage::Cam(sequence::sequence),
    },
    Check {
        id: "separation",
        stage: Stage::Cam(separation::separation),
    },
    Check {
        id: "zeros",
        stage: Stage::Cam(zeros::zeros),
    },
    Check {
        id: "inlay",
        stage: Stage::Cam(inlay::inlay),
    },
];

pub fn run(data: &ProjectData, out: &Output) -> Vec<Finding> {
    let expanded = crate::expand::cutting(data);
    let mut findings = Vec::new();
    for check in CHECKS {
        if let Stage::Cam(run) = check.stage {
            findings.extend(run(expanded.as_ref(), out));
        }
    }
    findings
}

/// How deep an end mill whose cutting length is not set may cut, in diameters, before the too-deep check asks about its flutes
/// (maintainer decision on workspace audit P0-2): common end mills cut about three diameters deep.
const UNKNOWN_FLUTE_DIAS: f64 = 3.0;

fn limits(data: &ProjectData, out: &Output) -> Vec<Finding> {
    let mut found = Vec::new();
    let t_stock = data.stock.t;

    // ---- from the settings and the moves alone ----
    found.extend(bounds::safe_height(data));
    // how deep each operation goes with the cutting moves of each of its tools
    let mut deepest: std::collections::BTreeMap<(usize, ToolRole), (f64, usize)> =
        Default::default();
    for (i, m) in out.moves.iter().enumerate() {
        if !m.cut || data.ops.get(m.op).is_some_and(|o| o.p.kind == OpKind::Draw) {
            continue;
        }
        let z = m.from[2].min(m.to[2]);
        let d = deepest.entry((m.op, m.role)).or_insert((z, i));
        if z < d.0 {
            *d = (z, i);
        }
    }
    for ((op, role), (z, i)) in deepest.clone() {
        let Some(t) = tool_of(data, op, role) else {
            continue;
        };
        let tool = named(t);
        if t.flute > 0.0 && -z > t.flute + 0.01 {
            let m = &out.moves[i];
            found.push(Finding { remedy: None, clamps: vec![], kind: Kind::TooDeep, op: Some(op), mv: Some(i), at: m.to, count: 1,
                msg: tr_f("{op} cuts {d} mm deep, but the {tool} has only {flute} mm of cutting length: its shank can rub the work. Use a longer tool, or cut less deep.", &[("op", &op_name(data, op)), ("d", &format!("{:.1}", -z)), ("tool", &tool), ("flute", &format!("{:.1}", t.flute))]) });
        } else if t.flute <= 0.0
            && role == ToolRole::Main
            && matches!(t.shape.as_str(), "flat" | "ball" | "bull")
            && t.dia > 0.0
            && -z > UNKNOWN_FLUTE_DIAS * t.dia + 0.01
        {
            // the cutting length is not set (the starter tools have none): an end mill this deep for its size may well be past its
            // flutes, so say so rather than nothing
            let m = &out.moves[i];
            found.push(Finding { remedy: None, clamps: vec![], kind: Kind::TooDeep, op: Some(op), mv: Some(i), at: m.to, count: 1,
                msg: tr_f("{op} cuts {d} mm deep, more than {n} times the diameter of the {tool}, and its cutting length is not set. Check that its edges reach that deep, or set the length in the tool library.", &[("op", &op_name(data, op)), ("d", &format!("{:.1}", -z)), ("tool", &tool), ("n", &UNKNOWN_FLUTE_DIAS)]) });
        }
    }
    let mut lowest: std::collections::BTreeMap<usize, (f64, usize)> = Default::default();
    for ((op, _), d) in deepest {
        let low = lowest.entry(op).or_insert(d);
        if d.0 < low.0 {
            *low = d;
        }
    }
    for (z, i) in lowest.into_values() {
        if into_table(-z, t_stock) {
            let m = &out.moves[i];
            found.push(Finding { remedy: None, clamps: vec![], kind: Kind::Spoilboard, op: Some(m.op), mv: Some(i), at: m.to, count: 1,
                msg: tr_f("{op} cuts {d} mm into the table. To cut through, 0.1 to 0.3 mm is enough: reduce the depth.", &[("op", &op_name(data, m.op)), ("d", &num(to_fixed(-z - t_stock, 2)))]) });
        }
    }
    if let Some(mc) = &data.machine {
        // the stock's lower-left corner is the machine's origin, as the drawn work area shows
        let bad: Vec<usize> = out
            .moves
            .iter()
            .enumerate()
            .filter(|(_, m)| {
                [m.from, m.to].iter().any(|p| {
                    p[0] < -0.01 || p[1] < -0.01 || p[0] > mc.x + 0.01 || p[1] > mc.y + 0.01
                })
            })
            .map(|(i, _)| i)
            .collect();
        // one finding for each operation that leaves the area, at its first move out, so the Checks list names them all
        let mut ops: Vec<(usize, usize, usize)> = vec![]; // (operation, first move, moves out)
        for &i in &bad {
            let op = out.moves[i].op;
            match ops.iter_mut().find(|e| e.0 == op) {
                Some(e) => e.2 += 1,
                None => ops.push((op, i, 1)),
            }
        }
        for (op, i, count) in ops {
            found.push(Finding {
                remedy: None,
                clamps: vec![],
                kind: Kind::OutOfArea,
                op: Some(op),
                mv: Some(i),
                at: out.moves[i].to,
                count,
                msg: tr_f(
                    "{op} moves outside the machine's work area ({x} × {y} mm). Move its shapes further in.",
                    &[
                        ("op", &op_name(data, op)),
                        ("x", &format!("{:.0}", mc.x)),
                        ("y", &format!("{:.0}", mc.y)),
                    ],
                ),
            });
        }
        // the highest the program lifts above the stock: the safe height, an air cut's lift above it, or the parking height at the
        // end (not in the move list)
        found.extend(bounds::z_travel(data, out, mc));
    }

    found
}

fn contacts(data: &ProjectData, out: &Output) -> Vec<Finding> {
    let mut found = Vec::new();
    // ---- against the drawing ----
    let n_ops = data.ops.len();
    let kinds: Vec<&str> = (0..n_ops).map(|op| data.ops[op].p.kind.as_str()).collect();
    let regions: Vec<Vec<Path>> = (0..n_ops)
        .map(|op| {
            if matches!(kinds[op], "outside" | "inside" | "pocket") {
                region_of(data, op)
            } else {
                vec![]
            }
        })
        .collect();
    // shapes narrower than the cutter give no toolpath at all (a cone is skipped: it still cuts, shallower). A pocket's Corners tool,
    // where it runs, also cuts the shapes that only it fits in
    for op in 0..n_ops {
        if !matches!(kinds[op], "inside" | "pocket") || regions[op].is_empty() {
            continue;
        }
        let corners = kinds[op] == "pocket"
            && (out.moves.iter()).any(|m| m.op == op && m.cut && m.role == ToolRole::Second);
        let role = if corners {
            ToolRole::Second
        } else {
            ToolRole::Main
        };
        let Some(t) = tool_of(data, op, role) else {
            continue;
        };
        let g = ToolGeo::new(t);
        if g.cone {
            continue;
        }
        let r = match g.shape {
            ShapeKind::Ball | ShapeKind::Arc => {
                g.r_at(data.ops[op].p.effective_depth(data.stock.t))
            }
            _ => g.r,
        };
        if r <= 0.0 {
            continue;
        }
        let id = data.ops[op].id;
        let loops: Vec<Path> = data
            .loops
            .iter()
            .filter(|l| {
                l.uses_operation(id)
                    && l.closed()
                    && l.pts.len() / 2 > 2
                    && !crate::shapes::is_point(l)
            })
            .map(|l| l.path())
            .collect();
        let small = loops
            .iter()
            .enumerate()
            .filter(|(i, p)| {
                let others: Vec<Path> = loops
                    .iter()
                    .enumerate()
                    .filter(|(j, _)| j != i)
                    .map(|(_, q)| q.clone())
                    .collect();
                let nested = inside_eo(&others, p[0][0] as f64 / S, p[0][1] as f64 / S);
                !nested
                    && clip::offset(&clip::simplify_even_odd(&[(*p).clone()]), -r * S, S * 0.01)
                        .is_empty()
            })
            .count();
        if small > 0 {
            let remedy = Some(crate::toolpath::note::Remedy::Tool { op: Some(op), role });
            found.push(Finding { remedy, clamps: vec![], kind: Kind::TooSmall, op: Some(op), mv: None, at: [0.0; 3], count: small,
                msg: crate::i18n::tr_nf(small as u64, "{op} leaves out {n} shape: it is narrower than the {w} mm the {tool} cuts. Use a smaller tool, or remove it.", "{op} leaves out {n} shapes: they are narrower than the {w} mm the {tool} cuts. Use a smaller tool, or remove them.", &[("op", &op_name(data, op)), ("w", &format!("{:.2}", r * 2.0)), ("tool", &named(t))]) });
        }
    }
    // where a cutter's centre may not be, by operation and cutter radius at the surface (to 0.02 mm)
    let mut gcache: std::collections::HashMap<(usize, i64), Option<Guard>> =
        std::collections::HashMap::new();
    let mut guard_violated = |op: usize, rad: f64, x: f64, y: f64| -> bool {
        let g = gcache
            .entry((op, (rad * 50.0).round() as i64))
            .or_insert_with(|| {
                let reach = rad - TOL;
                if reach <= 0.0 {
                    return None;
                }
                match kinds[op] {
                    "outside" => Some(Guard::Keep(
                        (0..n_ops)
                            .filter(|&j| kinds[j] == "outside" && !regions[j].is_empty())
                            .map(|j| Zone::new(clip::offset(&regions[j], reach * S, S * 0.01)))
                            .collect(),
                    )),
                    "inside" | "pocket" => {
                        let safe = Zone::new(clip::offset(&regions[op], -reach * S, S * 0.01));
                        if safe.is_empty() {
                            None
                        } else {
                            Some(Guard::Stay(safe))
                        }
                    }
                    _ => None,
                }
            });
        g.as_ref().is_some_and(|g| g.violates(x, y))
    };
    let mut over_done = vec![false; n_ops];
    let mut watch = holder::Watch::default();
    // the corner reliefs each operation asks for: they leave the shape on purpose
    let reliefs: Vec<_> = (0..n_ops)
        .map(|op| corners::asked(data, op, &regions))
        .collect();

    // ---- by replaying the moves ----
    let mut sim = Sim::new(data, 250_000);
    let step = sim.cell.max(0.4);
    // one finding of a kind for each operation, and for each of its tools where it is the tool that it names
    let mut seen: std::collections::HashMap<(Kind, usize, Option<ToolRole>), usize> =
        std::collections::HashMap::new();
    let mut note = |found: &mut Vec<Finding>,
                    kind: Kind,
                    i: usize,
                    at: [f64; 3],
                    msg: String,
                    clamp: Option<usize>| {
        let op = out.moves[i].op;
        let role = matches!(kind, Kind::Shank | Kind::Holder).then_some(out.moves[i].role);
        let k = match seen.get(&(kind, op, role)) {
            Some(&k) => {
                found[k].count += 1;
                k
            }
            None => {
                seen.insert((kind, op, role), found.len());
                found.push(Finding {
                    remedy: None,
                    clamps: vec![],
                    kind,
                    op: Some(op),
                    mv: Some(i),
                    at,
                    count: 1,
                    msg,
                });
                found.len() - 1
            }
        };
        if let Some(c) = clamp {
            if !found[k].clamps.contains(&c) {
                found[k].clamps.push(c);
            }
        }
    };
    for (i, m) in out.moves.iter().enumerate() {
        let slot = m.slot();
        let tool = tool_of(data, m.op, m.role);
        let r = sim.tool_radius(slot);
        let holder = holder_of(data, m.op, m.role);
        let len = ((m.to[0] - m.from[0]).powi(2)
            + (m.to[1] - m.from[1]).powi(2)
            + (m.to[2] - m.from[2]).powi(2))
        .sqrt();
        let n = ((len / step).ceil() as usize).max(1);
        let at = |k: usize| {
            let f = k as f64 / n as f64;
            [
                m.from[0] + (m.to[0] - m.from[0]) * f,
                m.from[1] + (m.to[1] - m.from[1]) * f,
                m.from[2] + (m.to[2] - m.from[2]) * f,
            ]
        };

        for (ci, c) in data.clamps.iter().enumerate() {
            match clamp_contact_seg(c, m.from, m.to, r, holder) {
                Some(Part::Cutter) => note(&mut found, Kind::Clamp, i, clamp_first_contact(c, m.from, m.to, r, holder), tr_f("{op} runs into a clamp. Move the clamp or the shapes.", &[("op", &op_name(data, m.op))]), Some(ci)),
                Some(Part::Holder) => note(&mut found, Kind::Holder, i, clamp_first_contact(c, m.from, m.to, r, holder), tr_f("{op}: the holder of the {tool} runs into a clamp {height} mm high, with {stick} mm of the tool below it. Move the clamp, or let the tool stick out further.", &[("op", &op_name(data, m.op)), ("tool", &tool.map_or("", named)), ("stick", &format!("{:.0}", holder.map_or(0.0, |h| h.stick))), ("height", &format!("{:.0}", c.height))]), Some(ci)),
                None => {}
            }
        }
        if let Some(h) = holder {
            found.extend(watch.look(data, &sim, &out.moves, i, h, r));
        }
        if m.cut
            && m.role == ToolRole::Main
            && !over_done.get(m.op).copied().unwrap_or(true)
            && m.from[2].min(m.to[2]) < -0.01
            && matches!(kinds[m.op], "outside" | "inside" | "pocket")
        {
            if let Some(g) = tool.map(ToolGeo::new) {
                for k in 0..=n {
                    let p = at(k);
                    if p[2] >= -0.01 {
                        continue;
                    }
                    // how far the cutting edge reaches at the stock surface with the tip at this depth
                    let rad = match g.shape {
                        ShapeKind::Flat | ShapeKind::Bull => g.r,
                        _ => g.r_at(-p[2]),
                    };
                    if !guard_violated(m.op, rad, p[0], p[1]) || corners::holds(&reliefs[m.op], p) {
                        continue;
                    }
                    over_done[m.op] = true;
                    let args: [(&str, &dyn std::fmt::Display); 3] = [
                        ("op", &op_name(data, m.op)),
                        ("x", &format!("{:.1}", p[0])),
                        ("y", &format!("{:.1}", p[1])),
                    ];
                    let msg = if kinds[m.op] == "outside" {
                        tr_f("{op} cuts into a part near {x}, {y} mm: the shapes overlap or are too close together for the tool. Move them apart, or use a smaller tool.", &args)
                    } else {
                        tr_f("{op} cuts past the edge of its shape near {x}, {y} mm. Look at that place in the 3D view, or use a smaller tool.", &args)
                    };
                    note(&mut found, Kind::Overcut, i, p, msg, None);
                    break;
                }
            }
        }
        if !m.cut {
            if m.from[2].min(m.to[2]) < -0.02 && r > 0.0 {
                for k in 0..=n {
                    let p = at(k);
                    if p[2] >= -0.02 {
                        continue;
                    }
                    let ex = sim.inside_cutter(slot, p[0], p[1], p[2]);
                    if ex > 0.05 {
                        note(&mut found, Kind::RapidCut, i, p, tr_f("{op} moves at full speed {ex} mm deep through the stock: the tool would crash. Check the safe height.", &[("op", &op_name(data, m.op)), ("ex", &format!("{:.1}", ex))]), None);
                        break;
                    }
                }
            }
        } else if let Some(t) = tool {
            if t.flute > 0.0 && t.shank > t.dia + 0.01 && m.from[2].min(m.to[2]) + t.flute < 0.0 {
                for k in 0..=n {
                    let p = at(k);
                    let top = p[2] + t.flute;
                    if top >= 0.0 {
                        continue;
                    }
                    let ex = sim.above_in_ring(
                        p[0],
                        p[1],
                        r + sim.cell * 1.5 + 0.05,
                        t.shank / 2.0,
                        top,
                    );
                    if ex > 0.05 {
                        note(&mut found, Kind::Shank, i, p, tr_f("{op}: the {shank} mm shank of the {tool} rubs the walls, over {ex} mm above its {flute} mm of cutting length. Use a longer tool, or cut less deep.", &[("op", &op_name(data, m.op)), ("shank", &format!("{:.1}", t.shank)), ("tool", &named(t)), ("ex", &format!("{:.1}", ex)), ("flute", &format!("{:.1}", t.flute))]), None);
                        break;
                    }
                }
            }
        }
        sim.advance(&out.moves, i + 1);
    }
    for f in found.iter_mut().filter(|f| f.clamps.len() > 1) {
        several_clamps(data, out, f);
    }
    found.extend(loose::loose(data, out, &sim));
    found
}

/// Says of an operation that runs into more than one clamp how many there are.
fn several_clamps(data: &ProjectData, out: &Output, f: &mut Finding) {
    let (Some(op), Some(m)) = (f.op, f.mv.map(|i| &out.moves[i])) else {
        return;
    };
    let args: [(&str, &dyn std::fmt::Display); 3] = [
        ("op", &op_name(data, op)),
        ("n", &f.clamps.len()),
        ("tool", &tool_of(data, op, m.role).map_or("", named)),
    ];
    f.msg = if f.kind == Kind::Holder {
        tr_f("{op}: the holder of the {tool} runs into {n} clamps. Move the clamps, or let the tool stick out further.", &args)
    } else {
        tr_f(
            "{op} runs into {n} clamps. Move the clamps or the shapes.",
            &args,
        )
    };
}

/// A tool as a sentence calls it.
fn named(t: &crate::model::Tool) -> &str {
    if t.name.is_empty() {
        tr("tool")
    } else {
        &t.name
    }
}

/// Aggregates clamp-hitting findings into `(clamp_index, operation_indices)` pairs.
pub fn clamp_hits(findings: &[(usize, Finding)]) -> Vec<(usize, Vec<usize>)> {
    let mut hits: Vec<(usize, Vec<usize>)> = vec![];
    for x in findings
        .iter()
        .filter(|(_, x)| x.kind.about_clamps())
        .map(|(_, x)| x)
    {
        for &c in &x.clamps {
            match hits.iter_mut().find(|h| h.0 == c) {
                Some(h) => h.1.extend(x.op),
                None => hits.push((c, x.op.into_iter().collect())),
            }
        }
    }
    hits
}

/// What is wrong with the drawing itself, found without a toolpath, for Design (cheap: run it per edit). The marks are at the
/// first point of the first shape concerned (mm, stock coordinates).
pub fn drawing(d: &ProjectData) -> Vec<Finding> {
    let mut findings = Vec::new();
    for check in CHECKS {
        if let Stage::Drawing(run) = check.stage {
            findings.extend(run(d));
        }
    }
    if d.opened.is_some() {
        // for the rest
        findings.retain(|f| f.kind != Kind::EmptyOperation);
    }
    findings
}

fn inspect_drawing(d: &ProjectData) -> Vec<Finding> {
    // a Part placed only by skipped instances is not cut at all: said once per Part, before the expansion drops it. The groups in one
    // go with it: only what the drawing, or a Part that is cut, places itself counts
    let cut = crate::parts::cut_parts(d);
    let held = (d.parts.iter().filter(|p| cut.contains(&p.id))).flat_map(|p| &p.children);
    let placed: std::collections::HashSet<_> =
        d.instances.iter().chain(held).map(|i| i.part).collect();
    let all_skipped: Vec<&str> = d
        .parts
        .iter()
        .filter(|p| placed.contains(&p.id) && !cut.contains(&p.id))
        .map(|p| p.name.as_str())
        .collect();
    let skipped_finding = all_skipped.first().map(|name| Finding {
        remedy: None,
        kind: Kind::AllSkipped,
        op: None,
        mv: None,
        at: [0.0; 3],
        count: all_skipped.len(),
        clamps: vec![],
        msg: tr_nf(
            all_skipped.len() as u64,
            "The group {part} is set not to be cut, so nothing in it is cut.",
            "{n} groups (first {part}) are set not to be cut, so nothing in them is cut.",
            &[("part", name)],
        ),
    });
    // the shapes as they are cut: live-array copies and the shapes of placed Part instances count, skipped instances do not
    let cut = crate::expand::cutting(d);
    let d: &ProjectData = &cut;
    let mm = |l: &crate::model::LoopData| {
        l.pts
            .get(..2)
            .map_or([0.0; 3], |p| [p[0] as f64 / S, p[1] as f64 / S, 0.0])
    };
    let finding =
        |kind: Kind, op: Option<usize>, at: [f64; 3], count: usize, msg: String| Finding {
            remedy: None,
            kind,
            op,
            mv: None,
            at,
            count,
            msg,
            clamps: vec![],
        };
    let mut out = Vec::new();
    let outside = shapes_outside_stock(d);
    if let Some(&first) = outside.first() {
        out.push(finding(
            Kind::OutsideStock,
            None,
            mm(&d.loops[first]),
            outside.len(),
            tr_n(
                outside.len() as u64,
                "{n} shape reaches beyond the stock. Move it, or use a larger stock.",
                "{n} shapes reach beyond the stock. Move them, or use a larger stock.",
            ),
        ));
    }
    if let Some(why) = bounds::too_large(d, None) {
        out.push(finding(Kind::StockExceedsMachine, None, [0.0; 3], 1, why));
    }
    let unused: Vec<usize> = d
        .loops
        .iter()
        .enumerate()
        .filter(|(_, l)| !d.ops.iter().any(|o| l.uses_operation(o.id)))
        .map(|(i, _)| i)
        .collect();
    if let Some(&first) = unused.first() {
        out.push(finding(
            Kind::NoOperation,
            None,
            mm(&d.loops[first]),
            unused.len(),
            tr_n(
                unused.len() as u64,
                "{n} shape has no operation, so it is not cut.",
                "{n} shapes have no operation, so they are not cut.",
            ),
        ));
    }
    for (k, o) in d.ops.iter().enumerate() {
        let mine: Vec<&crate::model::LoopData> =
            d.loops.iter().filter(|l| l.uses_operation(o.id)).collect();
        if mine.is_empty() {
            // a relief and a photo cut a model or a picture and never have shapes
            if o.p.kind.cuts_model() {
                continue;
            }
            out.push(finding(
                Kind::EmptyOperation,
                Some(k),
                [0.0; 3],
                1,
                tr_f("Operation {n} has no shapes.", &[("n", &(k + 1))]),
            ));
            continue;
        }
        // the generator skips open paths in every operation that does not take them as they are
        if o.p.kind.takes_open_shapes() {
            continue;
        }
        let open: Vec<&&crate::model::LoopData> = mine.iter().filter(|l| !l.closed()).collect();
        if let Some(first) = open.first() {
            out.push(finding(
                Kind::OpenContour,
                Some(k),
                mm(first),
                open.len(),
                tr_nf(
                    open.len() as u64,
                    "Operation {op}: {n} open shape is left out: only closed shapes are cut here. Close it, or cut it with Profile on the line.",
                    "Operation {op}: {n} open shapes are left out: only closed shapes are cut here. Close them, or cut them with Profile on the line.",
                    &[("op", &(k + 1))],
                ),
            ));
        }
    }
    out.extend(skipped_finding);
    out
}
mod bounds;
mod corners;
pub use bounds::{into_table, shapes_outside_stock, stock_exceeds_machine, THROUGH_SLACK};
mod holder;
mod loose;
pub use holder::{holder_of, Holder};
mod inlay;
pub mod job;
mod kind;
pub use kind::{numbers, Kind};
mod remedy;
mod separation;
pub(crate) use separation::cuts_loose;
mod sequence;
#[cfg(test)]
mod tests;
mod zeros;
