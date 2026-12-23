//! The solids of a STEP file, typed: names, counts, faces with what they lie on, and their edges flattened, all in millimetres
//! and with every direction flag of the file applied. A solid that cannot be read keeps its name and count and says why.
use super::curves::{flatten, Edge, Ends};
use super::geometry::{distance, point, Surface, P3};
use super::part21::{Depths, Entity, Table};
use super::units::Units;
use super::{assembly, Budget, Fault, TOL_MM};
use std::collections::HashMap;

/// What a file holds.
#[derive(Debug)]
pub struct Solids {
    /// In the order of the file.
    pub solids: Vec<Solid>,
    pub warnings: Vec<String>,
}

/// One solid, in its own coordinates: where it stands in an assembly is not read.
#[derive(Debug)]
pub struct Solid {
    /// The name of its product, with that of the body when the product has several.
    pub name: String,
    /// How often it occurs in the whole assembly.
    pub count: u32,
    /// Its boundary, or why it was not read.
    pub body: Result<Body, String>,
}

/// The boundary of a solid: closed, each edge between two faces (or twice in one, where a face meets itself).
#[derive(Debug, Default)]
pub struct Body {
    pub edges: Vec<Edge>,
    pub faces: Vec<Face>,
}

#[derive(Debug)]
pub struct Face {
    pub surface: Surface,
    /// Its closed boundaries, outer and inner in the order of the file: which is the outer one is not told. Seen from outside
    /// the material the face lies to the left of them. A boundary that is one point (the tip of a cone) is left out.
    pub bounds: Vec<Bound>,
}

/// A closed row of edges: each its place in [`Body::edges`] and whether it runs forwards.
#[derive(Debug)]
pub struct Bound(pub Vec<(usize, bool)>);

impl Body {
    /// The points along a boundary. The last is joined to the first again, which is not repeated.
    pub fn points(&self, b: &Bound) -> Vec<P3> {
        let mut out = vec![];
        for &(e, forwards) in &b.0 {
            let p = &self.edges[e].points;
            // each edge without its last point, which is the first of the next
            let n = p.len() - 1;
            if forwards {
                out.extend_from_slice(&p[..n]);
            } else {
                out.extend(p[1..].iter().rev());
            }
        }
        out
    }
}

/// Reads every solid of a file. An error refuses the whole file: a limit, a structure that cannot be followed, or lengths without
/// a unit.
pub fn read(t: &Table) -> Result<Solids, String> {
    let found = assembly::read(t)?;
    let mut depths = Depths::new(t);
    let mut budget = Budget::new();
    let mut solids = Vec::with_capacity(found.found.len());
    for f in found.found {
        let body = f
            .units
            .and_then(|u| depths.check(f.solid).map(|()| u))
            .map_err(Fault::Solid)
            .and_then(|u| body(f.solid, u, &mut budget));
        let body = match body {
            Ok(b) => Ok(b),
            Err(Fault::Solid(why)) => Err(why),
            Err(Fault::File(why)) => return Err(why),
        };
        solids.push(Solid {
            name: f.name,
            count: f.count,
            body,
        });
    }
    Ok(Solids {
        solids,
        warnings: found.warnings,
    })
}

struct Reader<'b> {
    units: Units,
    budget: &'b mut Budget,
    body: Body,
    /// The number of each edge of the body in the file, for messages.
    ids: Vec<u64>,
    /// The edges read so far, by their place in the file.
    known: HashMap<usize, usize>,
}

fn body(solid: Entity, units: Units, budget: &mut Budget) -> Result<Body, Fault> {
    let mut r = Reader {
        units,
        budget,
        body: Body::default(),
        ids: vec![],
        known: HashMap::new(),
    };
    let s = solid
        .simple()
        .ok_or_else(|| format!("{} is not supported", solid.label()))?;
    r.shell(s.entity(1)?)?;
    if s.name() == "BREP_WITH_VOIDS" {
        r.budget.work(s.list(2)?.len())?;
        for hollow in s.entities(2)? {
            r.shell(hollow)?;
        }
    }
    Ok(r.body)
}

/// An edge of a shell: how often its faces pass it, and the first two of them, each with the way it passes the edge.
struct Use {
    edge: usize,
    count: u32,
    by: [(usize, bool); 2],
}

impl Use {
    /// Both faces pass it the same way, while a closed boundary passes each edge once each way.
    fn clashes(&self) -> bool {
        self.by[0].1 == self.by[1].1
    }
}

#[derive(Default)]
struct Uses {
    of: Vec<Use>,
    /// Places in `of`, by edge.
    place: HashMap<usize, usize>,
}

impl Uses {
    fn count(&mut self, edge: usize, face: usize, forwards: bool) {
        let of = &mut self.of;
        let at = *self.place.entry(edge).or_insert_with(|| {
            of.push(Use {
                edge,
                count: 0,
                by: [(face, forwards); 2],
            });
            of.len() - 1
        });
        let u = &mut of[at];
        u.count += 1;
        if u.count == 2 {
            u.by[1] = (face, forwards);
        }
    }
}

impl Reader<'_> {
    fn shell(&mut self, e: Entity) -> Result<(), Fault> {
        let mut shell = e;
        // turned inside out: the inside of a hollow
        let mut outward = true;
        if let Some(r) = e.record("ORIENTED_CLOSED_SHELL") {
            outward = r.flag(3)?;
            shell = r.entity(2)?;
        }
        let r = shell.must_be("CLOSED_SHELL").map_err(|_| {
            format!(
                "shell {} is not supported (#{})",
                shell.type_name(),
                shell.id()
            )
        })?;
        // each list is paid for before it is read: many solids may share one
        self.budget.work(r.list(1)?.len())?;
        let faces = r.entities(1)?;
        if faces.is_empty() {
            return Err(r.error("has no faces").into());
        }
        let mut uses = Uses::default();
        let (first_face, first_edge) = (self.body.faces.len(), self.body.edges.len());
        for f in faces {
            self.face(f, outward, &mut uses)?;
        }
        for u in &uses.of {
            let id = self.ids[u.edge];
            if u.edge < first_edge {
                return Err(r
                    .error(format!("edge #{id} belongs to another shell too"))
                    .into());
            }
            if u.count != 2 {
                return Err(r
                    .error(format!(
                        "not a closed solid: edge #{id} belongs to {} faces instead of 2",
                        u.count
                    ))
                    .into());
            }
        }
        if let Some(edge) = self.turn(first_face, &uses.of) {
            let id = self.ids[edge];
            return Err(r
                .error(format!("the faces on edge #{id} do not face the same way"))
                .into());
        }
        Ok(())
    }

    /// Makes the faces from `first` on face the same way, or gives an edge on which they do not. Only a face on a surface of
    /// another kind is turned, because it says nothing about its own side: OpenCascade writes the bounds of some round fillets
    /// (a torus with its axis upside down) the wrong way round, and reads them back as the same valid solid.
    fn turn(&mut self, first: usize, uses: &[Use]) -> Option<usize> {
        if !uses.iter().any(Use::clashes) {
            return None;
        }
        let faces = &mut self.body.faces[first..];
        let mut beside: Vec<Vec<(usize, bool)>> = vec![vec![]; faces.len()];
        for u in uses {
            let [a, b] = u.by.map(|(f, _)| f - first);
            beside[a].push((b, u.clashes()));
            beside[b].push((a, u.clashes()));
        }
        // from the faces that know their side to their neighbours; what is only joined to others that do not keeps its own
        let mut turned: Vec<Option<bool>> = faces
            .iter()
            .map(|f| (f.surface != Surface::Other).then_some(false))
            .collect();
        let mut next: Vec<usize> = (0..faces.len()).filter(|&f| turned[f].is_some()).collect();
        for f in 0..=faces.len() {
            while let Some(a) = next.pop() {
                for &(b, clashes) in &beside[a] {
                    if turned[b].is_none() {
                        turned[b] = turned[a].map(|t| t != clashes);
                        next.push(b);
                    }
                }
            }
            if turned.get(f) == Some(&None) {
                turned[f] = Some(false);
                next.push(f);
            }
        }
        let is = |f: usize| turned[f - first] == Some(true);
        if let Some(u) = uses
            .iter()
            .find(|u| u.clashes() != (is(u.by[0].0) != is(u.by[1].0)))
        {
            return Some(u.edge);
        }
        for (f, _) in faces
            .iter_mut()
            .zip(&turned)
            .filter(|(_, t)| **t == Some(true))
        {
            for b in &mut f.bounds {
                b.0.reverse();
                b.0.iter_mut().for_each(|e| e.1 = !e.1);
            }
        }
        None
    }

    fn face(&mut self, e: Entity, outward: bool, uses: &mut Uses) -> Result<(), Fault> {
        self.budget.store(8)?;
        let r = e
            .simple()
            .filter(|r| matches!(r.name(), "ADVANCED_FACE" | "FACE_SURFACE"))
            .ok_or_else(|| format!("face {} is not supported (#{})", e.type_name(), e.id()))?;
        // the surface's normal points out of the face or into it, and the face's out of the shell or into it
        let surface = Surface::read(r.entity(2)?, r.flag(3)? == outward, &self.units)?;
        self.budget.work(r.list(1)?.len())?;
        let list = r.entities(1)?;
        if list.is_empty() {
            return Err(r.error("has no bounds").into());
        }
        let mut bounds = vec![];
        // its area as its bounds go round it, and their length
        let (mut area, mut length) = (0.0, 0.0);
        for b in list {
            let Some(bound) = self.bound(b, outward)? else {
                continue;
            };
            for &(edge, forwards) in &bound.0 {
                let points = &self.body.edges[edge].points;
                self.budget.work(points.len())?;
                let between = || {
                    points
                        .windows(2)
                        .find_map(|w| surface.off_between(w[0], w[1]))
                };
                if let Some(by) = points.iter().find_map(|p| surface.off(*p)).or_else(between) {
                    return Err(r
                        .error(format!("an edge lies {by:.3} mm off its surface"))
                        .into());
                }
                uses.count(edge, self.body.faces.len(), forwards);
                for w in points.windows(2) {
                    let swept = surface.swept(w[0], w[1]);
                    area += if forwards { swept } else { -swept };
                    length += distance(w[0], w[1]);
                }
            }
            bounds.push(bound);
        }
        // A face lies to the left of its bounds. One flag wrong in the file would turn a floor upside down, or a bore into a
        // pin. (A sliver may come out on either side of nothing.)
        if area < -TOL_MM * length {
            return Err(r.error("its bounds go round it the wrong way").into());
        }
        self.body.faces.push(Face { surface, bounds });
        Ok(())
    }

    /// `None` for a bound that is one point.
    fn bound(&mut self, e: Entity, outward: bool) -> Result<Option<Bound>, Fault> {
        let r = e
            .simple()
            .filter(|r| matches!(r.name(), "FACE_BOUND" | "FACE_OUTER_BOUND"))
            .ok_or_else(|| format!("bound {} is not supported (#{})", e.type_name(), e.id()))?;
        let along = r.flag(2)? == outward;
        let l = r.entity(1)?;
        if l.is("VERTEX_LOOP") {
            return Ok(None);
        }
        let l = l
            .simple()
            .filter(|r| r.name() == "EDGE_LOOP")
            .ok_or_else(|| format!("loop {} is not supported (#{})", l.type_name(), l.id()))?;
        self.budget.store(2)?;
        self.budget.work(l.list(1)?.len())?;
        let mut edges = vec![];
        for o in l.entities(1)? {
            let o = o.must_be("ORIENTED_EDGE")?;
            edges.push((self.edge(o.entity(3)?)?, o.flag(4)? == along));
        }
        if edges.is_empty() {
            return Err(l.error("has no edges").into());
        }
        if !along {
            edges.reverse();
        }
        let ends = |&(e, forwards): &(usize, bool)| {
            let p = &self.body.edges[e].points;
            let (a, b) = (p[0], p[p.len() - 1]);
            if forwards {
                (a, b)
            } else {
                (b, a)
            }
        };
        for (i, e) in edges.iter().enumerate() {
            let next = &edges[(i + 1) % edges.len()];
            let gap = distance(ends(e).1, ends(next).0);
            if gap > TOL_MM / 2.0 {
                return Err(l
                    .error(format!("its edges do not join: a gap of {gap:.3} mm"))
                    .into());
            }
        }
        Ok(Some(Bound(edges)))
    }

    /// The place in the body of an `EDGE_CURVE`, read at its first use.
    fn edge(&mut self, e: Entity) -> Result<usize, Fault> {
        self.budget.store(1)?;
        if let Some(&k) = self.known.get(&e.place()) {
            return Ok(k);
        }
        let r = e.must_be("EDGE_CURVE")?;
        let (a, b) = (r.entity(1)?, r.entity(2)?);
        let at = |v: Entity| point(v.must_be("VERTEX_POINT")?.entity(1)?, &self.units);
        let ends = Ends {
            from: at(a)?,
            to: at(b)?,
            closed: a.id() == b.id(),
            same_sense: r.flag(4)?,
        };
        let edge = flatten(r.entity(3)?, ends, &self.units, self.budget)?;
        let k = self.body.edges.len();
        self.body.edges.push(edge);
        self.ids.push(e.id());
        self.known.insert(e.place(), k);
        Ok(k)
    }
}
